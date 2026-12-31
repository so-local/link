//! `lnk-telegram bridge`: carries the owner's messages to a harness that
//! speaks no Telegram, and its answers back (`link_connection_contract`).
//! It long-polls the bot outside the harness's sandbox, so the harness
//! never holds the token. Each direct message from an allowed user goes
//! to the endpoint alone, its thread `telegram:<chat id>`; the answer is
//! sent as it's written, edited in place about once a second, and split
//! into more messages past Telegram's limit. An allowed user's mention of
//! the bot in a group, or reply to it there, goes too, without the
//! mention, its thread `telegram:<the group's chat id>`; the answer is a
//! reply to it, shown the same way. In a forum, each topic is a
//! conversation of its own, `telegram:<the group's chat id>.<the topic's
//! id>`, answered in the topic.

use std::sync::atomic::{AtomicI64, Ordering};
use std::time::{Duration, Instant};

use anyhow::{Context, anyhow};
use link_connection_contract::policy::Groups;
use link_connection_contract::{self as connection, Bridge};
use serde_json::{Value, json};

use crate::api;
use crate::format::{self, Piece};

/// How often an answer being written may be shown anew, at most, in a
/// chat with one person: Telegram's documented limit on a bot's messages
/// in one chat, about one a second (the Bot API's FAQ).
const EVERY: Duration = Duration::from_secs(1);

/// The same in a group (a chat whose id is negative): Telegram's twenty
/// messages a minute.
const EVERY_IN_GROUP: Duration = Duration::from_secs(3);

/// How often "typing" is shown again: Telegram shows it for 5 seconds at
/// most.
const TYPING: Duration = Duration::from_secs(4);

/// Takes a paired user's mention with the share code once, in a group.
pub async fn share(sharing: connection::Sharing) -> anyhow::Result<connection::Shared> {
    let settings: link_harness_contract::harness::Telegram = sharing.settings.expose().read()?;
    let bot = Bot::new(&settings.bot_token);
    let accepting = async {
        let me = Me::of(&bot.call("getMe", json!({})).await?);
        anyhow::ensure!(
            me.id != 0 && !me.username.is_empty(),
            "Telegram sent no bot identity"
        );
        let mut offset = None;
        loop {
            let updates = bot
                .call(
                    "getUpdates",
                    json!({"offset": offset, "timeout": 25, "allowed_updates": ["message"]}),
                )
                .await?;
            for update in updates.as_array().into_iter().flatten() {
                if let Some(id) = update["update_id"].as_i64() {
                    offset = Some(offset.unwrap_or(0).max(id.saturating_add(1)));
                }
                let Some(message) = shared_code(
                    &update["message"],
                    &settings.allowed_users,
                    &me,
                    &sharing.code,
                ) else {
                    continue;
                };
                let name = update["message"]["chat"]["title"]
                    .as_str()
                    .map(link_format::clean)
                    .filter(|name| !name.trim().is_empty());
                message
                    .say(
                        &bot,
                        &format!(
                            "Shared with {}: whoever is here can talk to me.",
                            name.as_deref().unwrap_or("this group")
                        ),
                    )
                    .await?;
                // Telegram forgets an update once getUpdates asks past it:
                // the code is taken once, never again by another share.
                bot.call("getUpdates", json!({"offset": offset, "timeout": 0}))
                    .await?;
                return Ok(connection::Shared {
                    chat: link_agent_identity::access::chat("telegram", &message.chat.to_string())?,
                    name,
                });
            }
        }
    };
    tokio::time::timeout(Duration::from_secs(sharing.wait_secs), accepting)
        .await
        .map_err(|err| {
            link_format::refused(anyhow!(
                "the code expired; run lnk agent share add telegram again: {err:#}"
            ))
        })?
}

fn shared_code(
    message: &Value,
    allowed: &[i64],
    me: &Me,
    code: &link_secretive::Secret,
) -> Option<Message> {
    let carried = carried(message, allowed, &[], me, Groups::Mention)?;
    let text = message["text"].as_str()?;
    (carried.chat < 0
        && !is_forward(message)
        && carried.reply_to.is_some()
        && !mentioned(text, &message["entities"], me).is_empty()
        && connection::has_code(text, code))
    .then_some(carried)
}

/// Telegram's limit on how often a bot writes in chat `chat`.
fn floor(chat: i64) -> Duration {
    match chat < 0 {
        true => EVERY_IN_GROUP,
        false => EVERY,
    }
}

/// The owner's direct chats with the bot: each allowed user's own, whose
/// id is theirs (`lnk-telegram owner`).
pub fn owner(bridge: &Bridge) -> anyhow::Result<Vec<String>> {
    let settings: link_harness_contract::harness::Telegram = bridge
        .settings
        .expose()
        .read()
        .context("reading the Telegram settings")?;
    Ok(settings.allowed_users.iter().map(i64::to_string).collect())
}

/// Sends `text` to chat `chat`, a message nobody asked for (an answer
/// to a schedule or a subagent): only to an allowed user's own chat with
/// the bot, or a group an allowed user talked to the agent in while its
/// spec lets it answer in groups; never another group or anyone else.
pub async fn send(
    bridge: Bridge,
    chat: String,
    text: String,
) -> anyhow::Result<connection::SentMessages> {
    let settings: link_harness_contract::harness::Telegram = bridge
        .settings
        .expose()
        .read()
        .context("reading the Telegram settings on stdin")?;
    anyhow::ensure!(
        may_send(&settings, &bridge, &chat)?,
        "Telegram chat {chat} isn't an allowed user's own, nor a group they talk to the agent \
         in: not sending there"
    );
    if text.is_empty() {
        // Asked only whether it would.
        return Ok(connection::SentMessages::default());
    }
    let (chat, topic) = place(&chat).context("a Telegram chat is a number")?;
    let bot = Bot::new(&settings.bot_token);
    let mut messages = Vec::new();
    let pieces = format::pieces(&text);
    for (i, piece) in pieces.iter().enumerate().skip(connection::parts_sent()) {
        let body = in_topic(json!({"chat_id": chat}), topic);
        let posted = sent(bot.formatted("sendMessage", body, piece, true).await)?;
        messages.extend(posted.map(|id| id.to_string()));
        connection::part_sent(i + 1, pieces.len());
    }
    Ok(connection::SentMessages { messages })
}

/// The most a bot uploads to Telegram.
const UPLOAD_MAX: u64 = 50 << 20;

/// Sends the file at `path` to `chat`, which [`send`] said it would.
pub async fn send_file(
    bridge: Bridge,
    chat: String,
    path: std::path::PathBuf,
) -> anyhow::Result<connection::SentMessages> {
    let settings: link_harness_contract::harness::Telegram = bridge
        .settings
        .expose()
        .read()
        .context("reading the Telegram settings on stdin")?;
    let (chat, topic) = place(&chat).context("a Telegram chat is a number")?;
    let (file, name, bytes) = connection::outgoing(&path).context("opening the file")?;
    anyhow::ensure!(
        bytes <= UPLOAD_MAX,
        "Telegram takes a file of at most 50 MB from a bot, and {name} is larger"
    );
    let token = settings.bot_token.duplicate();
    let url = token.expose_map(|token| format!("{}/bot{token}/sendDocument", api()));
    let chat = chat.to_string();
    let topic = topic.map(|topic| topic.to_string());
    let mut fields = vec![("chat_id", chat.as_str())];
    fields.extend(topic.as_deref().map(|topic| ("message_thread_id", topic)));
    let method = link_fetch::Method::POST;
    let said = crate::said_by(crate::moving(), method, &url, "sendDocument", |request| {
        request.file_form(&fields, "document", &name, file, bytes)
    });
    let posted = sent(said.await)?;
    Ok(connection::SentMessages {
        messages: posted.map(|id| id.to_string()).into_iter().collect(),
    })
}

/// The chat and topic `chat` names: a chat's id, or a forum's and its
/// topic's, `<chat>.<topic>`, as [`thread`] writes them.
pub(crate) fn place(chat: &str) -> Option<(i64, Option<i64>)> {
    match chat.split_once('.') {
        Some((chat, topic)) => {
            let topic = topic.parse().ok().filter(|topic: &i64| *topic > 0)?;
            Some((chat.parse().ok()?, Some(topic)))
        }
        None => Some((chat.parse().ok()?, None)),
    }
}

/// `body`, a call to a chat, sent into topic `topic` of its forum.
pub(crate) fn in_topic(mut body: Value, topic: Option<i64>) -> Value {
    if let Some(topic) = topic {
        body["message_thread_id"] = topic.into();
    }
    body
}

/// Whether `send` may send to `chat`: an allowed user's own chat, or a
/// group (a negative id) they talked to the agent in, any of its topics.
fn may_send(
    settings: &link_harness_contract::harness::Telegram,
    bridge: &Bridge,
    chat: &str,
) -> anyhow::Result<bool> {
    Ok(match place(chat) {
        Some((id, _)) if id < 0 => {
            let group = id.to_string();
            bridge.answers_groups()
                && (bridge.shared.contains(&group)
                    || connection::knows_group(&bridge.state, &group)?)
        }
        Some((id, None)) => settings.allowed_users.contains(&id),
        _ => false,
    })
}

/// Carries messages until it fails for good; a failure to reach
/// Telegram is tried again.
pub async fn carry(bridge: Bridge) -> anyhow::Result<()> {
    let settings: link_harness_contract::harness::Telegram = bridge
        .settings
        .expose()
        .read()
        .context("reading the Telegram settings on stdin")?;
    let bot = Bot::new(&settings.bot_token);
    link_connection_contract::note(&format!("Carrying {}'s Telegram messages", bridge.agent));
    let me = bot.me().await;
    if bridge.groups() == Groups::All && !me.reads_groups {
        link_connection_contract::warn(
            "Telegram: groups = \"all\", but the bot's privacy mode is on, so Telegram gives \
             it only mentions and replies in a group: make the bot the group's admin, or turn \
             privacy mode off with BotFather's /setprivacy",
        );
    }
    // Telegram is polled while answers are written: one at a time and in
    // order in each chat, chats side by side.
    let (queue, messages) = connection::queue::<Message>(&bridge);
    let answering = connection::per_thread(
        messages,
        |message| {
            let (bot, bridge) = (&bot, &bridge);
            async move { message.answer(bot, bridge).await.context("Telegram") }
        },
        |message, text| {
            let bot = &bot;
            async move { message.say(bot, &text).await.context("Telegram") }
        },
    );
    let next = AtomicI64::new(0);
    // Telegram learns that messages were taken only as it's asked for the
    // next: told as this stops, or it would give them to the next bridge.
    let taken = async {
        connection::stopped().await;
        let next = next.load(Ordering::Relaxed);
        let query = json!({"offset": next, "timeout": 0, "allowed_updates": ["message"]});
        if next > 0
            && let Err(err) = bot.call("getUpdates", query).await
        {
            link_connection_contract::warn(&format!(
                "Telegram: saying which messages were taken: {err:#}"
            ));
        }
    };
    let polling = poll(
        &bot,
        &settings,
        &bridge.shared,
        &me,
        bridge.groups(),
        &next,
        queue,
    );
    tokio::select! {
        () = connection::reading(polling) => {}
        ((), ()) = async { tokio::join!(answering, taken) } => {}
    }
    Ok(())
}

/// The bot, as `getMe` says.
#[derive(Default)]
pub(crate) struct Me {
    pub(crate) id: i64,
    pub(crate) username: String,
    /// Whether Telegram gives it every message of a group it's in
    /// (`can_read_all_group_messages`: its privacy mode is off), not
    /// only mentions of it and replies to it. A group's admin gets them
    /// all either way.
    pub(crate) reads_groups: bool,
}

impl Me {
    /// The bot `getMe` answered `me` of.
    pub(crate) fn of(me: &Value) -> Self {
        Self {
            id: me["id"].as_i64().unwrap_or(0),
            username: me["username"].as_str().unwrap_or_default().to_string(),
            reads_groups: me["can_read_all_group_messages"] == true,
        }
    }
}

/// A message from the owner, for the agent.
#[derive(Debug, PartialEq)]
pub(crate) struct Message {
    /// Whether it holds another's words ([`is_forward`]).
    forward: bool,
    question_reply: Option<String>,
    event_id: String,
    /// The direct chat's id, or the group's.
    pub(crate) chat: i64,
    /// In a forum, the topic's id.
    pub(crate) topic: Option<i64>,
    text: Option<String>,
    /// Its photo, document or voice note, by its file's id.
    files: Vec<connection::Held<String>>,
    /// In a group, the message the answer replies to: the mention.
    reply_to: Option<i64>,
    pub(crate) from: Option<Member>,
}

/// The photo, document or voice note `message` holds: a photo at its
/// largest, by its file's id; a voice note Telegram's Ogg unless it says.
fn files(message: &Value) -> Vec<connection::Held<String>> {
    let size = |file: &Value| file["file_size"].as_u64();
    let photo = message["photo"].as_array().and_then(|sizes| sizes.last());
    let photo = photo.and_then(|photo| {
        Some(connection::Held {
            media: "image/jpeg".into(),
            name: None,
            size: size(photo),
            at: photo["file_id"].as_str()?.to_string(),
        })
    });
    let document = &message["document"];
    let document = document["file_id"].as_str().map(|id| connection::Held {
        media: document["mime_type"]
            .as_str()
            .unwrap_or_default()
            .to_string(),
        name: document["file_name"].as_str().map(str::to_string),
        size: size(document),
        at: id.to_string(),
    });
    let voice = ["voice", "audio"].into_iter().find_map(|kind| {
        let voice = &message[kind];
        Some(connection::Held {
            media: voice["mime_type"]
                .as_str()
                .unwrap_or("audio/ogg")
                .to_string(),
            name: voice["file_name"].as_str().map(str::to_string),
            size: size(voice),
            at: voice["file_id"].as_str()?.to_string(),
        })
    });
    photo.into_iter().chain(document).chain(voice).collect()
}

#[derive(Debug, PartialEq)]
pub(crate) struct Member {
    pub(crate) person: link_agent_identity::access::ChatMember,
    name: Option<String>,
}

/// What `message` is to the bridge: a direct message from someone
/// allowed, or their mention of the bot in a group, without the mention.
/// Anything else, and a mention with no text left, is left unanswered.
#[cfg(test)]
fn owners(message: &Value, allowed: &[i64], me: &Me) -> Option<Message> {
    carried(message, allowed, &[], me, Groups::Mention)
}

/// The same, where `groups` says which of the owner's messages in a
/// group are the agent's: with [`Groups::All`], every one, with no
/// mention, and with [`Groups::Never`] every one too, for the bridge to
/// leave and note. A member's message in a shared group is carried only
/// when it's addressed to the bot, whatever `groups` says.
pub(crate) fn carried(
    message: &Value,
    allowed: &[i64],
    shared: &[String],
    me: &Me,
    groups: Groups,
) -> Option<Message> {
    let from = message["from"]["id"].as_i64()?;
    let human = message["from"]["is_bot"] != true;
    if !human || !message["sender_chat"].is_null() || from <= 0 {
        return None;
    }
    let owner = allowed.contains(&from);
    let group = matches!(
        message["chat"]["type"].as_str(),
        Some("group" | "supergroup")
    );
    let chat = message["chat"]["id"].as_i64()?;
    let from = if owner {
        None
    } else if group && chat < 0 && shared.contains(&chat.to_string()) {
        let name = [
            message["from"]["first_name"].as_str(),
            message["from"]["last_name"].as_str(),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" ");
        let name = if name.trim().is_empty() {
            message["from"]["username"].as_str().map(str::to_string)
        } else {
            Some(name)
        };
        Some(Member {
            person: link_agent_identity::access::chat_member("telegram", &from.to_string()).ok()?,
            name,
        })
    } else {
        return None;
    };
    match message["chat"]["type"].as_str() {
        Some("private") => Some(Message {
            question_reply: message["reply_to_message"]["message_id"]
                .as_i64()
                .filter(|_| !is_forward(message))
                .map(|id| id.to_string()),
            event_id: message["message_id"]
                .as_i64()
                .map(|id| id.to_string())
                .unwrap_or_default(),
            chat,
            topic: None,
            text: forwarded(
                message,
                message["text"].as_str().or(message["caption"].as_str()),
            ),
            files: files(message),
            forward: is_forward(message),
            reply_to: None,
            from: None,
        }),
        // The owner's every message in a group is carried with `all`, to
        // be answered, and with `never`, to be left with a word in the log.
        Some("group" | "supergroup")
            if addressed(message, me) || (owner && groups != Groups::Mention) =>
        {
            let (text, entities) = match message["text"].as_str() {
                Some(text) => (text, &message["entities"]),
                None => (
                    message["caption"].as_str().unwrap_or_default(),
                    &message["caption_entities"],
                ),
            };
            let text = without_mention(text, entities, me);
            let files = files(message);
            if text.is_empty() && files.is_empty() {
                return None;
            }
            let text = forwarded(message, Some(text.as_str()).filter(|text| !text.is_empty()));
            // A forum's topic, never a reply's thread in a group.
            let topic = match message["is_topic_message"] == true {
                true => message["message_thread_id"].as_i64(),
                false => None,
            };
            Some(Message {
                question_reply: None,
                event_id: message["message_id"].as_i64()?.to_string(),
                chat: message["chat"]["id"].as_i64()?,
                topic,
                text,
                files,
                forward: is_forward(message),
                reply_to: Some(message["message_id"].as_i64()?),
                from,
            })
        }
        _ => None,
    }
}

/// Whether `message` is addressed to the bot: it mentions `@<username>`
/// in its text or caption, or answers one of the bot's messages.
fn addressed(message: &Value, me: &Me) -> bool {
    let mentions = |text: &Value, entities: &Value| {
        !mentioned(text.as_str().unwrap_or_default(), entities, me).is_empty()
    };
    let named = !me.username.is_empty()
        && (mentions(&message["text"], &message["entities"])
            || mentions(&message["caption"], &message["caption_entities"]));
    let replied = me.id != 0 && message["reply_to_message"]["from"]["id"].as_i64() == Some(me.id);
    named || replied
}

/// Where `entities` mention the bot in `text`: each span's start and end,
/// in UTF-16 units.
fn mentioned(text: &str, entities: &Value, me: &Me) -> Vec<(usize, usize)> {
    let name = format!("@{}", me.username);
    entities
        .as_array()
        .into_iter()
        .flatten()
        .filter(|entity| {
            entity["type"] == "mention"
                && marked(text, entity).is_some_and(|m| m.eq_ignore_ascii_case(&name))
        })
        .filter_map(|entity| {
            let offset = usize::try_from(entity["offset"].as_u64()?).ok()?;
            let length = usize::try_from(entity["length"].as_u64()?).ok()?;
            Some((offset, offset + length))
        })
        .collect()
}

/// The part of `text` that `entity` marks: its offset and length count
/// UTF-16 units.
fn marked(text: &str, entity: &Value) -> Option<String> {
    let offset = usize::try_from(entity["offset"].as_u64()?).ok()?;
    let length = usize::try_from(entity["length"].as_u64()?).ok()?;
    let units: Vec<u16> = text.encode_utf16().collect();
    String::from_utf16(units.get(offset..offset.checked_add(length)?)?).ok()
}

/// `text` without its mentions of the bot, which `entities` mark, trimmed.
fn without_mention(text: &str, entities: &Value, me: &Me) -> String {
    let units: Vec<u16> = text.encode_utf16().collect();
    let mut spans = mentioned(text, entities, me);
    spans.sort_unstable();
    let mut kept = Vec::with_capacity(units.len());
    let mut at = 0;
    for (start, end) in spans {
        if start >= at {
            kept.extend_from_slice(&units[at..start]);
            at = end;
        }
    }
    kept.extend_from_slice(&units[at..]);
    String::from_utf16_lossy(&kept).trim().to_string()
}

/// The thread of the chat `chat`: a person's, or a group's (negative);
/// in a forum, of its topic `topic`.
pub(crate) fn thread(chat: i64, topic: Option<i64>) -> String {
    format!("telegram:{}", at(chat, topic))
}

/// Chat `chat`, or topic `topic` of it, as `send` takes it.
pub(crate) fn at(chat: i64, topic: Option<i64>) -> String {
    match topic {
        Some(topic) => format!("{chat}.{topic}"),
        None => chat.to_string(),
    }
}

impl connection::Carried for Message {
    fn thread(&self) -> String {
        thread(self.chat, self.topic)
    }

    fn chat(&self) -> String {
        self.chat.to_string()
    }

    fn in_group(&self) -> bool {
        self.reply_to.is_some()
    }

    fn member(&self) -> Option<&connection::ChatMember> {
        self.from.as_ref().map(|member| &member.person)
    }

    fn text(&self) -> Option<&str> {
        self.text.as_deref()
    }

    fn label(&self) -> Option<&str> {
        self.forward.then_some("Forwarded:")
    }

    fn replies(&self) -> Option<connection::Reply<'_>> {
        self.question_reply.as_deref().map(|to| connection::Reply {
            route: thread(self.chat, self.topic),
            to,
            event: &self.event_id,
        })
    }

    fn id(&self) -> Option<String> {
        Some(self.event_id.clone()).filter(|id| !id.is_empty())
    }
}

impl Message {
    /// Answers it in its chat, as the agent at `bridge` answers it: shown
    /// typing, the answer edited in as it's written, split at Telegram's
    /// limit. What `bridge` does with each message it polls, and `take`
    /// with each pushed. An answer Telegram didn't take is an error, one it
    /// refused (the chat gone, the bot blocked)
    /// [`link_connection_contract::ReplyRefused`].
    pub(crate) async fn answer(&self, bot: &Bot, bridge: &Bridge) -> anyhow::Result<()> {
        let held = connection::holding(bridge, self, &self.files, |id, into| async move {
            bot.file(&id, into).await
        });
        let (text, parts, left) = match held.await {
            connection::Holding::Ask { text, parts, left } => (text, parts, left),
            connection::Holding::Answer(answer) => {
                return self.say(bot, &answer).await;
            }
            connection::Holding::Unanswered => return Ok(()),
        };
        let told = async {
            if let Some(left) = left
                && let Err(err) = connection::aside(self.say(bot, left)).await
            {
                link_connection_contract::warn(&format!("Telegram: {err:#}"));
            }
        };
        let ((), answered) = tokio::join!(told, self.asked(bot, bridge, &text, &parts));
        answered
    }

    /// Asks the agent `text` with `parts`, and shows its answer.
    async fn asked(
        &self,
        bot: &Bot,
        bridge: &Bridge,
        text: &str,
        parts: &[connection::Part],
    ) -> anyhow::Result<()> {
        let (progress, seen) = tokio::sync::watch::channel(connection::Progress::default());
        let thread = thread(self.chat, self.topic);
        let from = self.from.as_ref().map(|member| connection::Speaker {
            from: member.person.as_str(),
            name: member.name.as_deref(),
            hops: 0,
        });
        let asking = connection::ask_holding(bridge, &thread, text, parts, from, &progress);
        let mut writing = Writing {
            bot,
            message: self,
            shown: Shown::default(),
        };
        let every = connection::pace(bridge, floor(self.chat));
        let typing = connection::hints(TYPING, seen.clone(), every.is_some(), || {
            bot.act(self.chat, self.topic)
        });
        let result = connection::answering(asking, seen, every, typing, &mut writing).await;
        // Joined a turn already running, or was read with another message:
        // the chat is shown one answer to both.
        let result = match result {
            // Nothing to mark it with on this connection.
            Ok(connection::Asked::Steered | connection::Asked::Along(_)) => return Ok(()),
            Ok(connection::Asked::Answer(answer)) => Ok(answer),
            Err(err) => connection::answered_first(err, |err| {
                connection::Carried::couldnt_answer(self, bridge, err)
            }),
        };
        match result {
            Ok(answer) if answer.trim().is_empty() => {
                let nothing = link_connection_contract::constants::ANSWERED_NOTHING;
                Shown::default().whole(bot, self, nothing).await
            }
            Ok(answer) => writing.shown.whole(bot, self, &answer).await,
            Err(err) => {
                let told = connection::Carried::couldnt_answer(self, bridge, &err);
                Shown::default().whole(bot, self, &told).await
            }
        }
    }

    /// Says `text` in its chat, all at once, but for the pieces that are
    /// there already ([`connection::parts_sent`]). Ends at the first that
    /// can't be sent.
    async fn say(&self, bot: &Bot, text: &str) -> anyhow::Result<()> {
        let pieces = format::pieces(text);
        for (i, piece) in pieces.iter().enumerate().skip(connection::parts_sent()) {
            self.piece(bot, i, piece).await?;
            connection::part_sent(i + 1, pieces.len());
        }
        Ok(())
    }

    /// Sends the `i`th `piece` of its answer: the first as a reply to it,
    /// in a group.
    async fn piece(&self, bot: &Bot, i: usize, piece: &Piece) -> anyhow::Result<Option<i64>> {
        match i {
            0 => self.send(bot, piece).await,
            _ => bot.send(self.chat, self.topic, piece).await,
        }
    }

    /// Sends `piece` in its chat, as a reply to the mention in a group, in
    /// its topic in a forum; its message's id ([`sent`]).
    async fn send(&self, bot: &Bot, piece: &Piece) -> anyhow::Result<Option<i64>> {
        let mut body = in_topic(json!({"chat_id": self.chat}), self.topic);
        if let Some(message) = self.reply_to {
            body["reply_parameters"] =
                json!({"message_id": message, "allow_sending_without_reply": true});
        }
        sent(bot.formatted("sendMessage", body, piece, true).await)
    }
}

/// Telegram answered a call and said no (`"ok": false`), saying why: never
/// its token refused, which is [`link_connection_contract::TokenRefused`], nor
/// told to wait, nor a failure of its own.
#[derive(Debug)]
struct Refused(String);

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Refused {}

/// The id of the message `sendMessage` sent; Telegram refusing it, the
/// connection refusing the answer ([`link_connection_contract::ReplyRefused`]).
fn sent(sent: anyhow::Result<Value>) -> anyhow::Result<Option<i64>> {
    match sent {
        Ok(message) => Ok(message["message_id"].as_i64()),
        Err(err) if err.is::<Refused>() => {
            Err(anyhow::Error::from(connection::ReplyRefused).context(err.to_string()))
        }
        Err(err) => Err(err),
    }
}

pub(crate) struct Bot {
    token: link_secretive::Secret,
    /// Until when Telegram said to wait, told so by an edit that didn't.
    held: std::sync::Mutex<Option<Instant>>,
}

impl Bot {
    pub(crate) fn new(token: &link_secretive::Secret) -> Self {
        Self {
            token: token.duplicate(),
            held: std::sync::Mutex::new(None),
        }
    }

    /// Whether Telegram said to wait, and that time hasn't passed.
    fn held(&self) -> bool {
        let held = self.held.lock().unwrap_or_else(|e| e.into_inner());
        held.is_some_and(|until| Instant::now() < until)
    }

    /// Telegram's `method`. Told to wait (too many messages or edits),
    /// it waits as long as it's told, up to a minute, and tries again,
    /// a few times: an answer's last edit isn't lost to a rate limit.
    pub(crate) async fn call(&self, method: &str, body: Value) -> anyhow::Result<Value> {
        self.call_waiting(method, body, true).await
    }

    /// [`Bot::call`], or with `wait` false, failing at once when told to
    /// wait, and noting until when ([`Bot::held`]).
    #[expect(
        clippy::disallowed_methods,
        reason = "waits out Telegram's rate limit, as its retry_after says"
    )]
    async fn call_waiting(
        &self,
        method: &str,
        mut body: Value,
        wait: bool,
    ) -> anyhow::Result<Value> {
        let mut tries = 0;
        let response = loop {
            let url = self
                .token
                .expose_map(|token| format!("{}/bot{token}/{method}", api()));
            let response =
                crate::said(link_fetch::Method::POST, &url, method, |r| r.json(&body)).await?;
            tries += 1;
            // A group that became a supergroup, by its new number.
            let moved = &response["parameters"]["migrate_to_chat_id"];
            if moved.is_i64() && body["chat_id"].is_i64() && body["chat_id"] != *moved && tries < 4
            {
                body["chat_id"] = moved.clone();
                continue;
            }
            match response["parameters"]["retry_after"].as_u64() {
                Some(after) if response["ok"] != true => {
                    let after = Duration::from_secs(after.max(1));
                    *self.held.lock().unwrap_or_else(|e| e.into_inner()) =
                        Some(Instant::now() + after);
                    if !wait || after > Duration::from_secs(60) || tries >= 4 {
                        break response;
                    }
                    tokio::time::sleep(after).await;
                }
                _ => break response,
            }
        };
        if response["ok"] != true {
            let why = response["description"]
                .as_str()
                .unwrap_or("no reason given");
            let refused = format!("Telegram refused {method}: {}", link_format::clean(why));
            // Told to wait past what's waited, or Telegram itself failed: not
            // a refusal.
            let failing = response["error_code"]
                .as_u64()
                .is_none_or(|code| code >= 500);
            if failing || response["parameters"]["retry_after"].is_u64() {
                anyhow::bail!(refused);
            }
            return Err(Refused(refused).into());
        }
        Ok(response["result"].clone())
    }

    /// The bytes of the file `id`, as Telegram keeps it for the bot.
    async fn file(
        &self,
        id: &str,
        mut into: connection::Download,
    ) -> anyhow::Result<connection::Download> {
        let file = self.call("getFile", json!({"file_id": id})).await;
        let file = file.map_err(|err| match format!("{err:#}").contains("file is too big") {
            true => connection::NoFile("Telegram gives a bot no file over 20 MB".into()).into(),
            false => err,
        })?;
        let path = file["file_path"]
            .as_str()
            .context("Telegram named no path of the file")?;
        let url = self
            .token
            .expose_map(|token| format!("{}/file/bot{token}/{path}", api()));
        let client = crate::moving();
        let request = client.secret_url(link_fetch::Method::GET, &url, "a Telegram file");
        let request = request.limit(u64::MAX);
        let mut body = request.stream().await?;
        while let Some(chunk) = body.chunk().await? {
            into.write(&chunk)?;
        }
        Ok(into)
    }

    /// Sends `piece`, in topic `topic` of a forum; its message's id
    /// ([`sent`]).
    async fn send(
        &self,
        chat: i64,
        topic: Option<i64>,
        piece: &Piece,
    ) -> anyhow::Result<Option<i64>> {
        let body = in_topic(json!({"chat_id": chat}), topic);
        sent(self.formatted("sendMessage", body, piece, true).await)
    }

    /// `method` (sending or editing a message), `body` with `piece` as
    /// its text, in Telegram's HTML. Refused for HTML Telegram couldn't
    /// read, it's sent once more as the piece's plain text.
    pub(crate) async fn formatted(
        &self,
        method: &str,
        body: Value,
        piece: &Piece,
        wait: bool,
    ) -> anyhow::Result<Value> {
        let formatting = &*format::FORMATTING;
        let mut html = body.clone();
        html["text"] = piece.out.clone().into();
        html["parse_mode"] = formatting.parse_mode.clone().into();
        match self.call_waiting(method, html, wait).await {
            Err(err)
                if err.is::<Refused>() && format!("{err:#}").contains(&formatting.unparsed) =>
            {
                let mut plain = body;
                plain["text"] = format::plain(piece).into();
                self.call_waiting(method, plain, wait).await
            }
            // An edit Telegram took, though it failed to say so.
            Err(err)
                if err.is::<Refused>() && format!("{err:#}").contains(&formatting.unmodified) =>
            {
                Ok(Value::Null)
            }
            done => done,
        }
    }

    /// The bot's id and username, asked until Telegram answers.
    #[expect(
        clippy::disallowed_methods,
        reason = "backs off before asking Telegram again"
    )]
    async fn me(&self) -> Me {
        let mut wait = Duration::from_secs(1);
        loop {
            match self.call("getMe", json!({})).await {
                Ok(me) => return Me::of(&me),
                Err(err) => {
                    link_connection_contract::warn(&format!(
                        "Telegram: {err:#}; trying again in {}s",
                        wait.as_secs()
                    ));
                    tokio::time::sleep(wait).await;
                    wait = (wait * 2).min(Duration::from_secs(60));
                }
            }
        }
    }

    /// Shows the agent typing, in topic `topic` of a forum.
    async fn act(&self, chat: i64, topic: Option<i64>) {
        // Only a hint: a failed one is nothing.
        if self.held() {
            return;
        }
        let _ = self
            .call_waiting(
                "sendChatAction",
                in_topic(json!({"chat_id": chat, "action": "typing"}), topic),
                false,
            )
            .await;
    }
}

#[cfg(test)]
mod tests;

mod forward;
mod polling;
mod shown;
use forward::forwarded;
pub(crate) use forward::is_forward;
use polling::poll;
use shown::{Shown, Writing};

#[cfg(test)]
mod forward_tests;
