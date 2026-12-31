//! `lnk-discord bridge`: carries the owner's direct messages to a harness
//! that speaks no Discord, and its answers back (`link_connection_contract`).
//! It listens on Discord's Gateway with the direct messages and server
//! messages intents, outside the harness's sandbox, so the harness never
//! holds the token, and resumes its session after a cut, so Discord sends
//! what it missed. Each direct message from an allowed user goes to the
//! endpoint alone, its thread `discord:<channel id>`; the agent shows
//! typing until the answer starts, which is posted as it's written, edited
//! in place about once a second, in the Markdown Discord reads
//! ([`crate::format`]), and split into more messages past its limit. An
//! allowed user's mention of the bot in a server goes too,
//! without the mention, its thread `discord:<the channel's id>`; the
//! answer is shown the same way, as a reply to it.
//! In a channel the agent is shared with ([`Bridge::shared`]), anyone's
//! mention of the bot goes too, as theirs (`Link-From:
//! member:discord:<user id>` and their name), never as the owner's; a
//! bot's, a webhook's and Discord's own never do.

use std::time::Duration;

use anyhow::Context;
use link_connection_contract::{self as connection, Bridge};
use reqwest::Method;
use serde_json::{Value, json};

use crate::{DIRECT_MESSAGES, Event, GUILD_MESSAGES, Limited, format, keep, request};

/// How often an answer being written may be shown anew, at most:
/// Discord's documented global limit, 50 requests a second; its other
/// limits are in each answer's headers, and change, so they're followed
/// as a rate limit says when Discord answers with one.
const FLOOR: Duration = Duration::from_millis(20);

/// How long to wait to show an answer again after it failed (an edit
/// refused, Discord not reached) without Discord saying how long.
const RETRY: Duration = Duration::from_secs(1);

/// How often "typing" is shown again: Discord shows it for 10 seconds.
const TYPING: Duration = Duration::from_secs(8);

/// The owner's direct messages with the bot, `dm_channel`, if connect
/// saved one (`lnk-discord owner`).
pub fn owner(bridge: &Bridge) -> anyhow::Result<Vec<String>> {
    let settings: link_harness_contract::harness::Discord = bridge
        .settings
        .expose()
        .read()
        .context("reading the Discord settings")?;
    Ok(settings.dm_channel.into_iter().collect())
}

/// Carries messages until it fails for good; a failure to reach Discord
/// is tried again.
/// Sends `text` to Discord channel `chat`, a message nobody asked for
/// (an answer to a schedule or a subagent): only the owner's direct
/// messages with the bot (`dm_channel`), or, while its spec lets it answer
/// in groups, a server's channel an allowed user mentioned the bot in, or
/// one the agent is shared with now ([`Bridge::shared`]), which `unshare`
/// ends; never another channel.
pub async fn send(
    bridge: Bridge,
    chat: String,
    text: String,
) -> anyhow::Result<connection::SentMessages> {
    let settings: link_harness_contract::harness::Discord = bridge
        .settings
        .expose()
        .read()
        .context("reading the Discord settings on stdin")?;
    // On a bot that pairs by code (`pairs`), the owner is named by the user
    // ID the pairing allowed: its direct message with them is opened for
    // it. A bot of the owner's own names its direct message by `dm_channel`.
    let person = connection::pushed::pairs(bridge.settings.expose())
        && settings.allowed_users.contains(&chat);
    let ours = person
        || settings.dm_channel.as_deref() == Some(chat.as_str())
        || (bridge.answers_groups()
            && (bridge.shared.contains(&chat) || connection::knows_group(&bridge.state, &chat)?));
    anyhow::ensure!(
        ours,
        "Discord channel {chat} isn't the owner's direct messages, nor a channel they talk to \
         the agent in: not sending there"
    );
    if text.is_empty() {
        // Asked only whether it would.
        return Ok(connection::SentMessages::default());
    }
    let bot = Bot {
        token: settings.bot_token.duplicate(),
    };
    let chat = match person {
        true => answer_refused(bot.direct(&chat).await)?,
        false => chat,
    };
    let mut messages = Vec::new();
    let pieces = format::pieces(&text);
    for (i, piece) in pieces.iter().enumerate().skip(connection::parts_sent()) {
        let message = answer_refused(bot.post(&chat, None, piece).await)?;
        if let Some(id) = message["id"].as_str() {
            messages.push(id.into());
        }
        connection::part_sent(i + 1, pieces.len());
    }
    Ok(connection::SentMessages { messages })
}

/// Sends the file at `path` to `chat`, which [`send`] said it would.
pub async fn send_file(
    bridge: Bridge,
    chat: String,
    path: std::path::PathBuf,
) -> anyhow::Result<connection::SentMessages> {
    let settings: link_harness_contract::harness::Discord = bridge
        .settings
        .expose()
        .read()
        .context("reading the Discord settings on stdin")?;
    let bot = Bot {
        token: settings.bot_token.duplicate(),
    };
    // A person's ID, as a paired bot names its owner, is no channel.
    let person = connection::pushed::pairs(bridge.settings.expose())
        && settings.allowed_users.contains(&chat);
    let chat = match person {
        true => answer_refused(bot.direct(&chat).await)?,
        false => chat,
    };
    let id = crate::upload(&settings.bot_token, &chat, &path).await?;
    Ok(connection::SentMessages { messages: vec![id] })
}

pub async fn carry(bridge: Bridge) -> anyhow::Result<()> {
    let settings: link_harness_contract::harness::Discord = bridge
        .settings
        .expose()
        .read()
        .context("reading the Discord settings on stdin")?;
    let bot = Bot {
        token: settings.bot_token.duplicate(),
    };
    link_connection_contract::note(&format!("Carrying {}'s Discord messages", bridge.agent));
    // The Gateway is read (and its heartbeats kept) while answers are
    // written: one at a time and in order in each thread, threads side
    // by side.
    let (queue, messages) = connection::queue::<Message>(&bridge);
    let answering = connection::per_thread(
        messages,
        |message| {
            let (bot, bridge) = (&bot, &bridge);
            async move { message.answer(bot, bridge, false).await.context("Discord") }
        },
        |message, text| {
            let bot = &bot;
            async move { message.say(bot, &text).await.context("Discord") }
        },
    );
    tokio::select! {
        () = connection::reading(keep_listening(&settings, &bridge.shared, queue)) => {}
        () = answering => {}
    }
    Ok(())
}

/// Listens on the Gateway for good, connecting again whenever Discord
/// asks or the connection drops, and resuming where it can.
async fn keep_listening(
    settings: &link_harness_contract::harness::Discord,
    shared: &[String],
    queue: connection::Queue<Message>,
) {
    // The bot's own user id, from READY.
    let mut me = String::new();
    let intents = DIRECT_MESSAGES | GUILD_MESSAGES;
    keep(
        settings.bot_token.expose(),
        intents,
        "Discord",
        || std::future::ready(()),
        |event| match event {
            Event::Up(id) => {
                me = id.to_string();
                queue.restore(|event| carried(event, &settings.allowed_users, shared, &me));
            }
            Event::Message(event) => {
                if let Some(message) = carried(event, &settings.allowed_users, shared, &me) {
                    let id = message.id.clone();
                    queue.take(&id, event, message);
                }
            }
            Event::Down | Event::Refused => {}
        },
    )
    .await
}

/// A message for the agent: the owner's, or a member's of a channel it's
/// shared with.
#[derive(Debug, PartialEq)]
pub(crate) struct Message {
    question_reply: Option<String>,
    /// The direct message's channel id, or the server channel's it
    /// mentions the bot in.
    pub(crate) connection: String,
    /// The message's own id.
    pub(crate) id: String,
    /// Its text; none when it holds only files or stickers.
    text: Option<String>,
    /// Its files, by their URLs on Discord's CDN.
    files: Vec<connection::Held<String>>,
    /// Whether it's a mention in a server, which the answer replies to.
    mention: bool,
    /// Who sent it, when it isn't the owner: someone in a channel the
    /// agent is shared with.
    pub(crate) from: Option<Member>,
}

/// Someone in a channel the agent is shared with.
#[derive(Debug, PartialEq)]
pub(crate) struct Member {
    /// A connection member is named `member:discord:<user id>`.
    pub(crate) person: link_agent_identity::access::ChatMember,
    /// The name they go by there: their nickname in the server, else
    /// their display name, else their username.
    name: Option<String>,
}

/// What `message` (a `MESSAGE_CREATE`'s) is to the bridge, and to
/// `sift` and `take` ([`crate::held`]): a direct message from a person
/// allowed, or their mention of the bot `me` (its user id) in a server,
/// without the mention; or anyone's mention of the bot in a channel
/// `shared` names, as theirs ([`Member`]). Anything else (the bot's own,
/// another bot's, a webhook's, a stranger's, a member's direct message,
/// an empty one, a server's that doesn't mention the bot, a mention with
/// no text left) is left unanswered. A channel's id names one channel of
/// one server, so a shared channel's messages are that server's alone; a
/// thread in it has an id of its own, and isn't shared.
pub(crate) fn carried(
    message: &Value,
    allowed: &[String],
    shared: &[String],
    me: &str,
) -> Option<Message> {
    let author = &message["author"];
    let user = author["id"].as_str()?;
    let connection = message["channel_id"].as_str()?;
    let direct = message["guild_id"].is_null();
    let human =
        author["bot"] != true && author["system"] != true && message["webhook_id"].is_null();
    // A plain message, or a reply; not a pin, a call or a member joining.
    let plain = matches!(message["type"].as_u64(), None | Some(0 | 19));
    let snowflake = |id: &str| !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit());
    let id = message["id"].as_str().unwrap_or_default();
    if !(human && plain && user != me && snowflake(user) && snowflake(connection) && snowflake(id))
    {
        return None;
    }
    let from = match allowed.iter().any(|a| a == user) {
        true => None,
        // Only a mention in a channel it's shared with.
        false if !direct && shared.iter().any(|c| c == connection) => Some(Member {
            person: link_agent_identity::access::chat_member("discord", user).ok()?,
            name: [
                &message["member"]["nick"],
                &author["global_name"],
                &author["username"],
            ]
            .into_iter()
            .filter_map(Value::as_str)
            .find(|name| !name.trim().is_empty())
            .map(str::to_string),
        }),
        false => return None,
    };
    if !direct {
        let mentioned = message["mentions"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|user| !me.is_empty() && user["id"] == me);
        let text = without_mention(message["content"].as_str().unwrap_or_default(), me);
        let files = files(message);
        return (mentioned && !(text.is_empty() && files.is_empty())).then(|| Message {
            question_reply: None,
            connection: connection.to_string(),
            id: id.to_string(),
            text: Some(text),
            files,
            mention: true,
            from,
        });
    }
    let text = message["content"]
        .as_str()
        .filter(|text| !text.trim().is_empty())
        .map(str::to_string);
    let held = [&message["attachments"], &message["sticker_items"]]
        .iter()
        .any(|v| v.as_array().is_some_and(|a| !a.is_empty()));
    // A reply's reference, never a forward's.
    let reference = &message["message_reference"];
    let reply = matches!(reference["type"].as_u64(), None | Some(0));
    (text.is_some() || held).then(|| Message {
        question_reply: reference["message_id"]
            .as_str()
            .filter(|_| reply)
            .map(str::to_owned),
        connection: connection.to_string(),
        id: id.to_string(),
        text,
        files: files(message),
        mention: false,
        from,
    })
}

/// The files `message` holds, each at its URL on Discord's CDN; one
/// anywhere else is left out.
fn files(message: &Value) -> Vec<connection::Held<String>> {
    message["attachments"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|file| {
            let url = file["url"].as_str().filter(|url| on_cdn(url))?;
            Some(connection::Held {
                media: file["content_type"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
                name: file["filename"].as_str().map(str::to_string),
                size: file["size"].as_u64(),
                at: url.to_string(),
            })
        })
        .collect()
}

/// Whether `url` is on Discord's CDN, whose URLs are signed and need no
/// token: the bot's is never sent there. `LNK_DISCORD_API`'s host is
/// taken too (tests).
fn on_cdn(url: &str) -> bool {
    [
        "https://cdn.discordapp.com/",
        "https://media.discordapp.net/",
    ]
    .iter()
    .any(|cdn| url.starts_with(cdn))
        || std::env::var("LNK_DISCORD_API").is_ok_and(|api| url.starts_with(&format!("{api}/")))
}

/// `text` without its mentions of the bot `me` (`<@id>`, or `<@!id>`),
/// trimmed.
fn without_mention(text: &str, me: &str) -> String {
    if me.is_empty() {
        return text.trim().to_string();
    }
    text.replace(&format!("<@{me}>"), "")
        .replace(&format!("<@!{me}>"), "")
        .trim()
        .to_string()
}

/// The thread of messages in `channel`: a direct message's, or a server
/// channel's.
pub(crate) fn thread(connection: &str) -> String {
    format!("discord:{connection}")
}

impl connection::Carried for Message {
    fn thread(&self) -> String {
        thread(&self.connection)
    }

    fn chat(&self) -> String {
        self.connection.clone()
    }

    fn in_group(&self) -> bool {
        self.mention
    }

    fn member(&self) -> Option<&connection::ChatMember> {
        self.from.as_ref().map(|member| &member.person)
    }

    fn text(&self) -> Option<&str> {
        self.text.as_deref()
    }

    fn replies(&self) -> Option<connection::Reply<'_>> {
        self.question_reply.as_deref().map(|to| connection::Reply {
            route: thread(&self.connection),
            to,
            event: &self.id,
        })
    }

    fn id(&self) -> Option<String> {
        Some(self.id.clone())
    }
}

impl Message {
    /// Answers it: the agent typing, its answer shown as it's written,
    /// split past Discord's limit. Ends once the answer is sent, or Discord
    /// refused it (the channel gone, the bot blocked or not let in):
    /// [`link_connection_contract::ReplyRefused`].
    pub(crate) async fn answer(
        &self,
        bot: &Bot,
        bridge: &Bridge,
        wait: bool,
    ) -> anyhow::Result<()> {
        // A channel the owner talks to the agent in is kept for answers
        // nobody waits for. A member's is sent to only while it's shared
        // (`send`), never kept.
        let held = connection::holding(bridge, self, &self.files, |url, into| async move {
            crate::download(&url, into).await
        });
        let (text, parts, left) = match held.await {
            connection::Holding::Ask { text, parts, left } => (text, parts, left),
            connection::Holding::Answer(answer) => {
                return self.say(bot, &answer).await;
            }
            connection::Holding::Unanswered => return Ok(()),
        };
        // A reaction on the message while it's answered, as the agent's
        // spec says: none unless it names one.
        let working = bridge.spec.as_ref().and_then(|s| s.working.clone());
        let mut marks = connection::Marks::default();
        let token = bot.token.duplicate();
        let (connection, id) = (self.connection.clone(), self.id.clone());
        marks.begin(working, move |on, name| {
            let method = if on { Method::PUT } else { Method::DELETE };
            react(
                token.duplicate(),
                method,
                connection.clone(),
                id.clone(),
                name,
            )
        });
        let told = async {
            if let Some(left) = left
                && let Err(err) = connection::aside(self.say(bot, left)).await
            {
                link_connection_contract::warn(&format!("Discord: {err:#}"));
            }
        };
        let ((), answered) = tokio::join!(told, self.asked(bot, bridge, &text, &parts));
        let (steered, answered) = match answered {
            Ok(steered) => (steered, Ok(())),
            Err(err) => (None, Err(err)),
        };
        marks.end(steered, wait).await;
        answered
    }

    /// Asks the agent `text` with `parts`, and shows its answer. Returns
    /// what to mark the message with, where it joined a turn already
    /// running.
    async fn asked(
        &self,
        bot: &Bot,
        bridge: &Bridge,
        text: &str,
        parts: &[connection::Part],
    ) -> anyhow::Result<Option<String>> {
        let (progress, seen) = tokio::sync::watch::channel(connection::Progress::default());
        let thread = thread(&self.connection);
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
        let every = connection::pace(bridge, FLOOR);
        let typing = connection::hints(TYPING, seen.clone(), every.is_some(), || {
            bot.typing(&self.connection)
        });
        let result = connection::answering(asking, seen, every, typing, &mut writing).await;
        // Joined a turn already running, or was read with another message:
        // the chat is shown one answer to both.
        let result = match result {
            Ok(connection::Asked::Steered | connection::Asked::Along(_)) => {
                return Ok(bridge.spec.as_ref().and_then(|s| s.steered.clone()));
            }
            Ok(connection::Asked::Answer(answer)) => Ok(answer),
            Err(err) => connection::answered_first(err, |err| {
                connection::Carried::couldnt_answer(self, bridge, err)
            }),
        };
        self.show_answer(bot, bridge, &mut writing.shown, result)
            .await?;
        Ok(None)
    }

    /// Shows the finished answer, `result`, or why there's none.
    #[expect(
        clippy::disallowed_methods,
        reason = "waits out Discord's rate limit before the rest of the answer"
    )]
    async fn show_answer(
        &self,
        bot: &Bot,
        bridge: &Bridge,
        shown: &mut Shown,
        result: anyhow::Result<String>,
    ) -> anyhow::Result<()> {
        match result {
            Ok(answer) if answer.trim().is_empty() => {
                self.say(bot, link_connection_contract::constants::ANSWERED_NOTHING)
                    .await
            }
            Ok(answer) => {
                // The whole answer, even past a rate limit.
                for _ in 0..3 {
                    match shown.show(bot, self, &answer, true).await? {
                        None => return Ok(()),
                        Some(wait) => tokio::time::sleep(wait.max(RETRY)).await,
                    }
                }
                anyhow::bail!("Discord's rate limit held the rest of an answer up")
            }
            Err(err) => {
                self.say(
                    bot,
                    &connection::Carried::couldnt_answer(self, bridge, &err),
                )
                .await
            }
        }
    }

    /// Says `text`, Markdown, in its channel, all at once: each piece
    /// posted, the first as a reply to a mention, but for those that are
    /// there already ([`connection::parts_sent`]).
    async fn say(&self, bot: &Bot, text: &str) -> anyhow::Result<()> {
        let pieces = format::pieces(text);
        for (i, piece) in pieces.iter().enumerate().skip(connection::parts_sent()) {
            match i {
                0 => self.post(bot, piece).await?,
                _ => answer_refused(bot.post(&self.connection, None, piece).await)?,
            };
            connection::part_sent(i + 1, pieces.len());
        }
        Ok(())
    }

    /// Posts `text`, Discord's Markdown, in its channel, as a reply to a
    /// mention.
    async fn post(&self, bot: &Bot, text: &str) -> anyhow::Result<Value> {
        let reply = self.mention.then_some(self.id.as_str());
        answer_refused(bot.post(&self.connection, reply, text).await)
    }
}

/// `posted`, Discord refusing it the connection refusing the answer
/// ([`link_connection_contract::ReplyRefused`]).
fn answer_refused<T>(posted: anyhow::Result<T>) -> anyhow::Result<T> {
    match posted {
        Err(err) if err.is::<crate::Refused>() => {
            Err(anyhow::Error::from(connection::ReplyRefused).context(format!("{err:#}")))
        }
        posted => posted,
    }
}

/// `message`'s answer in its chat, as it's written.
struct Writing<'a> {
    bot: &'a Bot,
    message: &'a Message,
    shown: Shown,
}

impl connection::Shows for Writing<'_> {
    async fn show(&mut self, so_far: String) -> Option<Duration> {
        // Shown again a second on, or once a rate limit ends. On the way:
        // what wasn't posted goes with the whole.
        self.shown
            .show(self.bot, self.message, &so_far, false)
            .await
            .unwrap_or(None)
    }
}

/// An answer's messages as they're shown: each one's id and text.
#[derive(Default)]
struct Shown {
    messages: Vec<(String, String)>,
}

impl Shown {
    /// Shows `answer` to `message`: each piece posted (the first as a
    /// reply to a mention), or edited where it changed. None when all of
    /// it is shown; else how long to wait before trying again, from the
    /// first piece that isn't; a piece Discord refused,
    /// [`link_connection_contract::ReplyRefused`]. Only the `whole`
    /// answer's pieces are counted as sent.
    async fn show(
        &mut self,
        bot: &Bot,
        message: &Message,
        answer: &str,
        whole: bool,
    ) -> anyhow::Result<Option<Duration>> {
        let connection = &message.connection;
        let pieces = format::pieces(answer);
        let of = pieces.len();
        for (i, piece) in pieces.into_iter().enumerate() {
            let path = format!("/channels/{connection}/messages");
            match self.messages.get_mut(i) {
                Some((_, text)) if *text == piece => {}
                Some((id, text)) => {
                    let path = format!("{path}/{id}");
                    match bot.send(Method::PATCH, &path, &piece).await {
                        Ok(_) => *text = piece,
                        Err(err) => return Ok(Some(waited(&err))),
                    }
                }
                None => {
                    let sent = match i {
                        0 => message.post(bot, &piece).await,
                        _ => answer_refused(bot.post(connection, None, &piece).await),
                    };
                    match sent {
                        Ok(sent) => match sent["id"].as_str() {
                            Some(id) => self.messages.push((id.to_string(), piece)),
                            None => return Ok(Some(RETRY)),
                        },
                        Err(err) if connection::reply_refused(&err) => return Err(err),
                        Err(err) => return Ok(Some(waited(&err))),
                    }
                }
            }
            if whole {
                connection::part_sent(i + 1, of);
            }
        }
        Ok(None)
    }
}

/// How long to wait after `err`: as long as a rate limit says.
fn waited(err: &anyhow::Error) -> Duration {
    err.downcast_ref::<Limited>()
        .map_or(RETRY, |limited| limited.0)
}

/// The bot, as its token: what answers go out as.
pub(crate) struct Bot {
    pub(crate) token: link_secretive::Secret,
}

impl Bot {
    /// Sends `text` to `path` (`method`: a new message, or an edit), able
    /// to mention no one: not @everyone, a role or a person.
    async fn send(&self, method: Method, path: &str, text: &str) -> anyhow::Result<Value> {
        let body = json!({"content": text, "allowed_mentions": {"parse": []}});
        self.sent(method, path, body).await
    }

    /// Sends `body` to `path`, its error printed.
    async fn sent(&self, method: Method, path: &str, body: Value) -> anyhow::Result<Value> {
        let sent = request(self.token.expose(), method.clone(), path, Some(body)).await;
        if let Err(err) = &sent {
            link_connection_contract::warn(&format!("{method} {path}: {err:#}"));
        }
        sent
    }

    /// Posts `text` in `channel`, as a reply to message `reply` if one is
    /// given, which it doesn't ping; able to mention no one.
    async fn post(
        &self,
        connection: &str,
        reply: Option<&str>,
        text: &str,
    ) -> anyhow::Result<Value> {
        let path = format!("/channels/{connection}/messages");
        let mut body = json!({"content": text, "allowed_mentions": {"parse": []}});
        if let Some(message) = reply {
            body["message_reference"] = json!({"message_id": message, "fail_if_not_exists": false});
        }
        self.sent(Method::POST, &path, body).await
    }

    /// The channel of the bot's direct message with user `user`, opened
    /// where it isn't yet.
    async fn direct(&self, user: &str) -> anyhow::Result<String> {
        let opened = self
            .sent(
                Method::POST,
                "/users/@me/channels",
                json!({"recipient_id": user}),
            )
            .await
            .context("Discord didn't open the direct message")?;
        opened["id"]
            .as_str()
            .map(str::to_string)
            .context("Discord answered no direct message's channel")
    }

    /// Shows the agent typing in `channel`.
    async fn typing(&self, connection: &str) {
        let path = format!("/channels/{connection}/typing");
        link_format::Reported::reported(
            request(self.token.expose(), Method::POST, &path, None).await,
            "show the agent typing in Discord",
        );
    }
}

/// Adds (`PUT`) or removes (`DELETE`) the bot's reaction `name` on message
/// `id`, by the emoji [`reaction`] names: a name it doesn't know is warned
/// of, and a reaction Discord refused only warned of.
async fn react(
    token: link_secretive::Secret,
    method: Method,
    connection: String,
    id: String,
    name: String,
) {
    let Some(emoji) = reaction(&name) else {
        link_connection_contract::warn(&format!(
            "Discord: no reaction is named {:?}",
            link_format::clean(&name)
        ));
        return;
    };
    let path = format!(
        "/channels/{connection}/messages/{id}/reactions/{}/@me",
        encoded(emoji)
    );
    if let Err(err) = request(token.expose(), method.clone(), &path, None).await {
        link_connection_contract::warn(&format!("{method} {path}: {err:#}"));
    }
}

/// The emoji reaction `name` (`eyes`) is on Discord, as
/// `reactions.toml` says.
pub(crate) fn reaction(name: &str) -> Option<&'static str> {
    static EMOJI: std::sync::LazyLock<std::collections::BTreeMap<String, String>> =
        std::sync::LazyLock::new(|| {
            link_spec::parse(include_str!("reactions.toml")).expect("reactions.toml reads")
        });
    EMOJI.get(name).map(String::as_str)
}

/// `emoji` as a URL's path holds it: each byte but a letter or digit
/// percent-encoded.
fn encoded(emoji: &str) -> String {
    emoji
        .bytes()
        .map(|b| match b.is_ascii_alphanumeric() {
            true => (b as char).to_string(),
            false => format!("%{b:02X}"),
        })
        .collect()
}

#[cfg(test)]
mod tests;
