//! `lnk-slack bridge`: carries the owner's messages to a harness that
//! speaks no Slack, and its answers back (`link_connection_contract`). It
//! listens in Socket Mode with the app-level token, outside the harness's
//! sandbox, so there's no public address and the harness never holds a
//! token. Each direct message from an allowed member goes to the endpoint
//! alone, its thread `slack:<channel id>`; the answer is posted as it's
//! written, edited in place about once a second, in Slack's mrkdwn
//! ([`crate::format`]), and split into more messages past its limit. An
//! allowed member's mention of the app in a channel goes too, without the
//! mention; the answer is shown the same way, in a Slack thread on the
//! mention. Each Slack thread in a channel
//! is a conversation of its own, `slack:<the channel's id>.<the thread's
//! ts>`: the mention's own, or the one it was made in.

use std::time::Duration;

use anyhow::{Context, anyhow};
use link_connection_contract::{self as connection, Bridge};
use serde_json::Value;
use tokio::sync::mpsc;

use crate::{call, call_waiting, format};
mod sending;
pub use sending::{send, send_file};

/// How often an answer being written may be shown anew, at most:
/// Slack's documented limit on `chat.update`, a Tier 3 method, fifty a
/// minute.
const EVERY: Duration = Duration::from_millis(1200);

/// Takes the share code once, from a paired user's mention in a channel.
pub async fn share(sharing: connection::Sharing) -> anyhow::Result<connection::Shared> {
    let settings: link_harness_contract::harness::Slack = sharing.settings.expose().read()?;
    let bot = Bot::new(settings.bot_token.duplicate());
    // The first mention with the code: it's taken once.
    let (found, mut mentions) = mpsc::channel::<Message>(1);
    let hear = |_: &Value, message: Message| {
        let text = message.text.as_deref().unwrap_or_default();
        if message.group && connection::has_code(text, &sharing.code) {
            // Full: the code was taken already.
            link_format::Reported::reported(found.try_send(message), "take the share code again");
        }
    };
    let accepting = async {
        if let Some(message) = mentions.recv().await {
            let info = call(
                settings.bot_token.expose(),
                "conversations.info",
                &[("channel", &message.connection)],
            )
            .await?;
            let name = info["channel"]["name"]
                .as_str()
                .map(link_format::clean)
                .filter(|name| !name.trim().is_empty())
                .map(|name| format!("#{name}"));
            let said = format!(
                "Shared with {}: whoever is here can talk to me.",
                name.as_deref().unwrap_or("this channel")
            );
            message.say(&bot, &said).await?;
            return Ok(connection::Shared {
                chat: link_agent_identity::access::chat("slack", &message.connection)?,
                name,
            });
        }
        anyhow::bail!("Slack stopped listening for the share code")
    };
    tokio::select! {
        result = tokio::time::timeout(Duration::from_secs(sharing.wait_secs), accepting) =>
            result.map_err(|err| link_format::refused(anyhow!(
                "the code expired; run lnk agent share add slack again: {err:#}"
            )))?,
        () = listen(&settings, &[], |_| {}, hear) => anyhow::bail!("Slack stopped listening"),
    }
}

/// The owner's direct conversation with the bot, `dm_channel`, if
/// connect saved one (`lnk-slack owner`).
pub fn owner(bridge: &Bridge) -> anyhow::Result<Vec<String>> {
    let settings: link_harness_contract::harness::Slack = bridge
        .settings
        .expose()
        .read()
        .context("reading the Slack settings")?;
    Ok(settings.dm_channel.into_iter().collect())
}

/// Carries messages until it fails for good; a failure to reach Slack
/// is tried again.
pub async fn carry(bridge: Bridge) -> anyhow::Result<()> {
    let settings: link_harness_contract::harness::Slack = bridge
        .settings
        .expose()
        .read()
        .context("reading the Slack settings on stdin")?;
    let bot = Bot::new(settings.bot_token.duplicate());
    link_connection_contract::note(&format!("Carrying {}'s Slack messages", bridge.agent));
    // The socket is read (and each message acknowledged, once it's kept)
    // while answers are written: one at a time and in order in each thread, threads
    // side by side.
    let (queue, messages) = connection::queue::<Message>(&bridge);
    let answering = connection::per_thread(
        messages,
        |message| {
            let (bot, bridge) = (&bot, &bridge);
            async move { message.answer(bot, bridge, false).await.context("Slack") }
        },
        |message, text| {
            let bot = &bot;
            async move { message.say(bot, &text).await.context("Slack") }
        },
    );
    tokio::select! {
        () = connection::reading(listen(&settings, &bridge.shared, |read| queue.restore(read), |event, message| {
            let id = format!("{} {}", message.connection, message.ts);
            queue.take(&id, event, message);
        })) => {}
        () = answering => {}
    }
    Ok(())
}

/// Answers one event pushed by the Events API ([`crate::pushed::take`])
/// as `carry` answers each message it hears, once the answer is sent, or
/// as its answer failed ([`Message::answer`]).
pub(crate) async fn answer_event(bridge: &Bridge, event: &Value) -> anyhow::Result<()> {
    let settings: link_harness_contract::harness::Slack = bridge
        .settings
        .expose()
        .read()
        .context("reading the Slack settings on stdin")?;
    // The app's member id, which its mentions name.
    let me = crate::bot(settings.bot_token.expose()).await?;
    let message = carried(
        event,
        &settings.allowed_users,
        &bridge.shared,
        &me.id,
        &me.team_id,
    )
    .context("the event isn't a message from someone allowed: not answering it")?;
    message
        .answer(&Bot::new(settings.bot_token.duplicate()), bridge, true)
        .await
}

/// Listens in Socket Mode, connecting again whenever Slack asks or the
/// connection drops. `up` is given how an event is read each time the app
/// is known, and `hear` each event and the message it is, before Slack is
/// told it was taken.
#[expect(
    clippy::disallowed_methods,
    reason = "backs off before reconnecting to Slack"
)]
async fn listen(
    settings: &link_harness_contract::harness::Slack,
    shared: &[String],
    up: impl Fn(&dyn Fn(&Value) -> Option<Message>),
    hear: impl Fn(&Value, Message),
) {
    let mut wait = Duration::from_secs(1);
    loop {
        let started = std::time::Instant::now();
        if let Err(err) = session(settings, shared, &up, &hear).await {
            link_connection_contract::warn(&format!("Slack: {err:#}; connecting again"));
        }
        // Slack asks every few hours: then at once.
        if started.elapsed() > Duration::from_secs(60) {
            wait = Duration::from_secs(1);
            continue;
        }
        tokio::time::sleep(wait).await;
        wait = (wait * 2).min(Duration::from_secs(60));
    }
}

/// One Socket Mode connection, until Slack ends it.
async fn session(
    settings: &link_harness_contract::harness::Slack,
    shared: &[String],
    up: &impl Fn(&dyn Fn(&Value) -> Option<Message>),
    hear: &impl Fn(&Value, Message),
) -> anyhow::Result<()> {
    // The app's member id, which its mentions name.
    let me = crate::bot(settings.bot_token.expose()).await?;
    let read = |event: &Value| carried(event, &settings.allowed_users, shared, &me.id, &me.team_id);
    up(&read);
    let mut socket = crate::socket::open(settings.app_token.expose()).await?;
    let take = |payload: &Value| {
        if let Some(message) = read(&payload["event"]) {
            hear(&payload["event"], message);
        }
    };
    while crate::socket::event(&mut socket, take).await?.is_some() {}
    Ok(())
}

/// A message from the owner, for the agent.
#[derive(Debug, PartialEq)]
pub(crate) struct Message {
    /// A channel mention, distinct from a thread in an owner's DM.
    group: bool,
    /// The direct message's channel id (`D0...`), or the channel's it
    /// mentions the app in (`C0...`).
    pub(crate) connection: String,
    /// Its timestamp, which is its id in the channel.
    ts: String,
    text: Option<String>,
    /// Its files, by their private URLs on Slack.
    files: Vec<connection::Held<String>>,
    /// For a mention, the Slack thread the answer goes in: the mention's
    /// own, or the thread it's in.
    pub(crate) thread: Option<String>,
    pub(crate) from: Option<link_agent_identity::access::ChatMember>,
}

/// What `event` is to the bridge: a new direct message from someone
/// allowed, or their mention of the app `me` (its member id) in a channel
/// (`app_mention`), without the mention. Anything else (a bot's, an edit,
/// a message in a channel, a mention with no text left) is left
/// unanswered. Pushed messages are sifted by it too
/// ([`crate::pushed::sift`]).
pub(crate) fn carried(
    event: &Value,
    allowed: &[String],
    shared: &[String],
    me: &str,
    team: &str,
) -> Option<Message> {
    let user = event["user"].as_str()?;
    let connection = event["channel"].as_str()?;
    let new = event["bot_id"].is_null()
        && event["edited"].is_null()
        && (event["subtype"].is_null() || event["subtype"] == "file_share");
    let id = |id: &str| !id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric());
    if !new || !id(connection) || !id(user) || user == me {
        return None;
    }
    let owner = allowed.iter().any(|a| a == user);
    let workspace = event["user_team"]
        .as_str()
        .or_else(|| event["team"].as_str());
    if [
        event["user_team"].as_str(),
        event["team"].as_str(),
        event["source_team"].as_str(),
    ]
    .into_iter()
    .flatten()
    .any(|workspace| !team.is_empty() && workspace != team)
    {
        return None;
    }
    let from = if owner {
        None
    } else if event["type"] == "app_mention"
        && shared.iter().any(|c| c == connection)
        && id(team)
        && workspace == Some(team)
    {
        Some(link_agent_identity::access::chat_member("slack", &format!("{team}/{user}")).ok()?)
    } else {
        return None;
    };
    let ts = event["ts"].as_str().unwrap_or_default().to_string();
    match event["type"].as_str() {
        Some("message") if event["channel_type"] == "im" => {
            let thread = event["thread_ts"].as_str();
            if thread.is_some_and(|thread| !stamp(thread)) {
                return None;
            }
            Some(Message {
                group: false,
                connection: connection.to_string(),
                ts,
                text: event["text"]
                    .as_str()
                    .filter(|text| !text.trim().is_empty())
                    .map(unescape),
                files: files(event),
                thread: thread.map(str::to_string),
                from: None,
            })
        }
        Some("app_mention") if stamp(&ts) => {
            let text = without_mention(event["text"].as_str().unwrap_or_default(), me);
            let files = files(event);
            let thread = event["thread_ts"].as_str().unwrap_or(&ts);
            if (text.is_empty() && files.is_empty()) || !stamp(thread) {
                return None;
            }
            Some(Message {
                group: true,
                connection: connection.to_string(),
                thread: Some(thread.to_string()),
                ts,
                text: Some(unescape(&text)),
                files,
                from,
            })
        }
        _ => None,
    }
}

/// The files `event` holds, each at its private URL on Slack, which the
/// bot's token downloads; one anywhere else is left out.
fn files(event: &Value) -> Vec<connection::Held<String>> {
    event["files"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|file| {
            let url = file["url_private_download"]
                .as_str()
                .or(file["url_private"].as_str())
                .filter(|url| crate::on_slack(url))?;
            Some(connection::Held {
                media: file["mimetype"].as_str().unwrap_or_default().to_string(),
                name: file["name"].as_str().map(str::to_string),
                size: file["size"].as_u64(),
                at: url.to_string(),
            })
        })
        .collect()
}

/// `text` without its mentions of the app `me` (`<@U0BOT>`, or
/// `<@U0BOT|name>`), trimmed.
fn without_mention(text: &str, me: &str) -> String {
    if me.is_empty() {
        return text.trim().to_string();
    }
    let mut kept = String::new();
    let mut rest = text;
    let mention = format!("<@{me}");
    while let Some(start) = rest.find(&mention) {
        let after = &rest[start + mention.len()..];
        let end = match after.chars().next() {
            Some('>') => Some(1),
            Some('|') => after.find('>').map(|i| i + 1),
            _ => None,
        };
        match end {
            Some(end) => {
                kept.push_str(&rest[..start]);
                rest = &after[end..];
            }
            None => {
                kept.push_str(&rest[..start + mention.len()]);
                rest = after;
            }
        }
    }
    kept.push_str(rest);
    kept.trim().to_string()
}

/// The thread of messages in `connection`: a direct message's, or a
/// channel's; in a channel, of its Slack thread `in_thread` (its first
/// message's `ts`).
pub(crate) fn thread(connection: &str, in_thread: Option<&str>) -> String {
    format!("slack:{}", at(connection, in_thread))
}

/// Channel `connection`, or its Slack thread `in_thread`, as `send` takes
/// it: `<channel>.<ts>`.
pub(crate) fn at(connection: &str, in_thread: Option<&str>) -> String {
    match in_thread {
        Some(ts) => format!("{connection}.{ts}"),
        None => connection.to_string(),
    }
}

/// The channel and Slack thread `chat` names, as [`at`] writes them; none
/// for what isn't a channel's id, or a thread's `ts` after it.
pub(crate) fn place(chat: &str) -> Option<(&str, Option<&str>)> {
    let id = |id: &str| !id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric());
    let (channel, ts) = match chat.split_once('.') {
        Some((channel, ts)) => (channel, Some(ts)),
        None => (chat, None),
    };
    (id(channel) && ts.is_none_or(stamp)).then_some((channel, ts))
}

/// Whether `ts` is a message's timestamp, as Slack writes one
/// (`1700000000.000200`).
fn stamp(ts: &str) -> bool {
    ts.split_once('.').is_some_and(|(secs, part)| {
        [secs, part]
            .iter()
            .all(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
    })
}

impl connection::Carried for Message {
    fn thread(&self) -> String {
        self.conversation()
    }

    fn chat(&self) -> String {
        self.connection.clone()
    }

    fn in_group(&self) -> bool {
        self.group
    }

    fn member(&self) -> Option<&connection::ChatMember> {
        self.from.as_ref()
    }

    fn text(&self) -> Option<&str> {
        self.text.as_deref()
    }

    fn replies(&self) -> Option<connection::Reply<'_>> {
        let to = self.thread.as_deref().filter(|_| !self.group)?;
        Some(connection::Reply {
            route: format!("slack:{}", self.connection),
            to,
            event: &self.ts,
        })
    }

    fn id(&self) -> Option<String> {
        Some(self.ts.clone())
    }
}

impl Message {
    /// Answers it where it was said, as the agent at `bridge` answers it.
    /// An answer Slack didn't take is an error, one it refused (the
    /// channel gone or archived, the app removed from it)
    /// [`link_connection_contract::ReplyRefused`].
    async fn answer(&self, bot: &Bot, bridge: &Bridge, wait: bool) -> anyhow::Result<()> {
        let held = connection::holding(bridge, self, &self.files, |url, into| async move {
            crate::download(&bot.token, &url, into).await
        });
        let (text, parts, left) = match held.await {
            connection::Holding::Ask { text, parts, left } => (text, parts, left),
            connection::Holding::Answer(answer) => {
                return self.say(bot, &answer).await;
            }
            connection::Holding::Unanswered => return Ok(()),
        };
        // A bot shows no "typing" in Slack: a reaction on the message
        // instead, while it's answered, as the agent's spec says.
        let working = bridge.spec.as_ref().and_then(|s| s.working.clone());
        let mut marks = connection::Marks::default();
        let token = bot.token.duplicate();
        let (connection, ts) = (self.connection.clone(), self.ts.clone());
        marks.begin(working, move |on, name| {
            let method = if on {
                "reactions.add"
            } else {
                "reactions.remove"
            };
            react(
                token.duplicate(),
                method,
                connection.clone(),
                ts.clone(),
                name,
            )
        });
        let told = async {
            if let Some(left) = left
                && let Err(err) = connection::aside(self.say(bot, left)).await
            {
                link_connection_contract::warn(&format!("Slack: {err:#}"));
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
    #[expect(
        clippy::disallowed_methods,
        reason = "waits out Slack's rate limit before the rest of the answer"
    )]
    async fn asked(
        &self,
        bot: &Bot,
        bridge: &Bridge,
        text: &str,
        parts: &[connection::Part],
    ) -> anyhow::Result<Option<String>> {
        let (progress, seen) = tokio::sync::watch::channel(connection::Progress::default());
        let thread = self.conversation();
        let name = match &self.from {
            Some(person) => Some(
                bot.name(person.as_str().rsplit('/').next().unwrap_or_default())
                    .await,
            ),
            None => None,
        };
        let from = self.from.as_ref().map(|person| connection::Speaker {
            from: person.as_str(),
            name: name.as_deref(),
            hops: 0,
        });
        let asking = connection::ask_holding(bridge, &thread, text, parts, from, &progress);
        let mut writing = Writing {
            bot,
            message: self,
            shown: Shown::default(),
        };
        let every = connection::pace(bridge, EVERY);
        // Nothing to hint at beside it: `working` marks it already.
        let hints = std::future::ready(());
        let result = connection::answering(asking, seen, every, hints, &mut writing).await;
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
        match result {
            Ok(answer) if answer.trim().is_empty() => {
                self.say(bot, link_connection_contract::constants::ANSWERED_NOTHING)
                    .await?;
                Ok(None)
            }
            Ok(answer) => {
                // The whole answer, even past a rate limit; never again
                // once Slack refused it.
                let mut shown_all = Ok(false);
                for _ in 0..3 {
                    shown_all = writing.shown.show(bot, self, &answer, true).await;
                    match &shown_all {
                        Ok(true) => break,
                        Err(err) if connection::reply_refused(err) => break,
                        _ => tokio::time::sleep(EVERY).await,
                    }
                }
                anyhow::ensure!(
                    shown_all?,
                    "Slack's rate limit held the rest of an answer up"
                );
                Ok(None)
            }
            Err(err) => {
                self.say(
                    bot,
                    &connection::Carried::couldnt_answer(self, bridge, &err),
                )
                .await?;
                Ok(None)
            }
        }
    }

    /// Its conversation: a direct message's, or in a channel, its Slack
    /// thread's.
    pub(crate) fn conversation(&self) -> String {
        thread(&self.connection, self.thread.as_deref())
    }

    /// Says `text`, Markdown, where its answer goes, all at once: each
    /// piece posted, but for those that are there already
    /// ([`connection::parts_sent`]).
    async fn say(&self, bot: &Bot, text: &str) -> anyhow::Result<()> {
        let pieces = format::pieces(text);
        for (i, piece) in pieces.iter().enumerate().skip(connection::parts_sent()) {
            self.post(bot, piece).await?;
            connection::part_sent(i + 1, pieces.len());
        }
        Ok(())
    }

    /// Posts `text`, mrkdwn, where its answer goes: its channel, in the
    /// Slack thread for a mention; its message's `ts`. Slack refusing it
    /// is the connection refusing the answer
    /// ([`link_connection_contract::ReplyRefused`]).
    async fn post(&self, bot: &Bot, text: &str) -> anyhow::Result<Option<String>> {
        let posted = bot.post(&self.connection, self.thread.as_deref(), text);
        answer_refused(posted.await)
    }
}

/// `posted`, Slack refusing it the connection refusing the answer
/// ([`link_connection_contract::ReplyRefused`]).
fn answer_refused(posted: anyhow::Result<Option<String>>) -> anyhow::Result<Option<String>> {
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
        // Told to wait: no edit until then, and the next one shows what's
        // new by then.
        if !self.bot.held() {
            // On the way: what wasn't posted goes with the whole.
            link_format::Reported::reported(
                self.shown
                    .show(self.bot, self.message, &so_far, false)
                    .await,
                "show the answer so far in Slack",
            );
        }
        None
    }
}

/// An answer's messages as they're shown: each one's `ts` and text.
#[derive(Default)]
struct Shown {
    messages: Vec<(String, String)>,
}

impl Shown {
    /// Shows `answer` to `message`: each piece posted, or edited where it
    /// changed, up to the first that couldn't be; whether all of it is
    /// shown, or why a piece couldn't be posted. Only for the `whole` answer does an edit wait when told to.
    async fn show(
        &mut self,
        bot: &Bot,
        message: &Message,
        answer: &str,
        whole: bool,
    ) -> anyhow::Result<bool> {
        let pieces = format::pieces(answer);
        let of = pieces.len();
        for (i, piece) in pieces.into_iter().enumerate() {
            match self.messages.get_mut(i) {
                Some((_, text)) if *text == piece => {}
                Some((ts, text)) => {
                    if bot.update(&message.connection, ts, &piece, whole).await {
                        *text = piece;
                    } else {
                        return Ok(false);
                    }
                }
                None => match message.post(bot, &piece).await? {
                    Some(ts) => self.messages.push((ts, piece)),
                    None => return Ok(false),
                },
            }
            if whole {
                connection::part_sent(i + 1, of);
            }
        }
        Ok(true)
    }
}

/// A message's text as the person typed it.
fn unescape(text: &str) -> String {
    text.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

struct Bot {
    token: link_secretive::Secret,
    /// Until when Slack said to wait, told so by an edit that didn't.
    held: std::sync::Mutex<Option<std::time::Instant>>,
    names: tokio::sync::Mutex<std::collections::HashMap<String, String>>,
}

impl Bot {
    fn new(token: impl Into<link_secretive::Secret>) -> Self {
        Self {
            token: token.into(),
            held: std::sync::Mutex::new(None),
            names: Default::default(),
        }
    }

    async fn name(&self, user: &str) -> String {
        let mut names = self.names.lock().await;
        if let Some(name) = names.get(user) {
            return name.clone();
        }
        let name = crate::name_of(self.token.expose(), user).await;
        let name = if name == "you" {
            user.to_string()
        } else {
            name
        };
        if names.len() >= 256 {
            names.clear();
        }
        names.insert(user.to_string(), name.clone());
        name
    }

    /// Whether Slack said to wait, and that time hasn't passed.
    fn held(&self) -> bool {
        let held = self.held.lock().unwrap_or_else(|e| e.into_inner());
        held.is_some_and(|until| std::time::Instant::now() < until)
    }

    /// Posts `text`, mrkdwn ([`crate::format`]), in `thread` if one is
    /// given; its message's `ts`, or its failure: a refused token as
    /// [`link_connection_contract::TokenRefused`].
    async fn post(
        &self,
        connection: &str,
        thread: Option<&str>,
        text: &str,
    ) -> anyhow::Result<Option<String>> {
        let mut form = vec![("channel", connection), ("text", text)];
        if let Some(thread) = thread {
            form.push(("thread_ts", thread));
        }
        let message = call(self.token.expose(), "chat.postMessage", &form).await?;
        Ok(message["ts"].as_str().map(str::to_string))
    }

    /// Edits message `ts` to `text`, mrkdwn; whether it was. Told to
    /// wait, it waits only for the `whole` answer: an edit on the way is
    /// out of date by then.
    async fn update(&self, connection: &str, ts: &str, text: &str, whole: bool) -> bool {
        let updated = call_waiting(
            self.token.expose(),
            "chat.update",
            &[("channel", connection), ("ts", ts), ("text", text)],
            (!whole).then_some(&self.held),
        )
        .await;
        if let Err(err) = &updated {
            link_connection_contract::warn(&format!("chat.update: {err:#}"));
        }
        updated.is_ok()
    }
}

/// Adds or removes (`method`) the reaction `name` on the message at `ts`.
async fn react(
    token: link_secretive::Secret,
    method: &'static str,
    connection: String,
    ts: String,
    name: String,
) {
    let form = [
        ("channel", &*connection),
        ("timestamp", &*ts),
        ("name", &*name),
    ];
    link_format::Reported::reported(
        call(token.expose(), method, &form).await,
        "react to the Slack message",
    );
}

#[cfg(test)]
mod tests;
