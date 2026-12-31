//! `lnk-signal link` and `lnk-signal bridge`: Link linking the agent's
//! number and carrying its messages for a harness that speaks no Signal
//! (`link_connection_contract`).
//!
//! Both run `signal-cli`, linked as a device into the connection's own
//! folder ([`Bridge::state`]), which the harness never reaches: the one
//! `crate::native` installs there, or the program in
//! `LNK_SIGNAL_CLI`. The bridge speaks JSON-RPC with it over its stdin and
//! stdout (`signal-cli jsonRpc`), never its HTTP daemon: a port on the
//! loopback would let anyone on the machine send as the agent. Each direct
//! text message from an allowed number goes to the endpoint alone, its
//! thread `signal:<the number's digits>`. Signal limits how often a
//! message can be edited, so the answer isn't shown as it's written:
//! "typing" is, and then the whole answer, its formatting as Signal's
//! text styles ([`crate::format`]), split into more messages past its
//! limit. An allowed number's mention of the agent's in a group goes
//! too, without the mention, its thread `signal:g-<the group's id in
//! base64url>`; the answer is sent to the group the same way.
//!
//! `signal-cli` holds the account while the bridge runs, so `lnk-signal
//! send` (an answer nobody waits for) hands its message to the running
//! bridge ([`connection::send_through`]), which sends it through `signal-cli`.

use std::{
    collections::HashMap,
    path::Path,
    process::{Command, Stdio},
    sync::Arc,
    time::{Duration, Instant},
};

use anyhow::{Context, anyhow, bail};
use link_connection_contract as connection;
use link_connection_contract::{Bridge, rich};
use link_format::Out;
use link_harness_contract::harness::Signal;
use serde_json::{Value, json};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    process::ChildStdin,
    sync::{Mutex, oneshot},
};

use crate::kept::{Attachments, Kept};

/// How often "typing" is sent while an answer is written: Signal shows
/// it for 15 seconds.
const TYPING: Duration = Duration::from_secs(10);

/// The longest an answer waits for `signal-cli` to run again: it's started
/// at most a minute after it stopped.
const RESTARTED: Duration = Duration::from_secs(75);

/// The longest wait for `signal-cli` to answer a request.
const REPLY_TIMEOUT: Duration = Duration::from_secs(60);

/// The bytes a second a file's upload is waited for at, beyond
/// [`REPLY_TIMEOUT`]: `signal-cli` answers once it's up, and says nothing
/// of it before.
const SLOWEST_UPLOAD: u64 = 64 << 10;

/// What `signal-cli` is told not to download, which the bridge never
/// reads: whoever sent it. A message's attachments it can't leave to the
/// bridge: they're deleted instead ([`crate::kept`]).
const IGNORED: [&str; 3] = ["--ignore-stories", "--ignore-avatars", "--ignore-stickers"];

/// The variable naming a `signal-cli` of the user's own (or a test's)
/// to run instead of the one Link installs.
pub const PROGRAM_ENV: &str = "LNK_SIGNAL_CLI";

fn settings(bridge: &Bridge) -> anyhow::Result<Signal> {
    let settings: Signal = bridge
        .settings
        .expose()
        .read()
        .context("reading the Signal settings on stdin")?;
    anyhow::ensure!(
        connection::is_number(&settings.account),
        "the agent's Signal number {:?} isn't a phone number",
        settings.account
    );
    anyhow::ensure!(
        bridge.state.is_absolute(),
        "no folder to keep Signal's account in"
    );
    Ok(settings)
}

/// The command running `signal-cli` with its account in `state`: the
/// program in [`PROGRAM_ENV`], or the one Link installs there (the first
/// time, a download), run with `HOME` set to `state`.
fn signal_cli(state: &Path, account: &str) -> anyhow::Result<Command> {
    match std::env::var_os(PROGRAM_ENV) {
        Some(program) => {
            std::fs::create_dir_all(crate::native::data_in(state))?;
            let mut command = link_secretive::process::command(program);
            command.arg("--config").arg(crate::native::data_in(state));
            Ok(command)
        }
        None => {
            let program = crate::native::install_in(state, account)?;
            let mut command = link_secretive::process::command(program);
            command.env("HOME", state);
            Ok(command)
        }
    }
}

/// Links the agent's number, as `lnk-signal link [--again]`: whether it's
/// linked. Its code is shown on stdout, since stdin carries `bridge`.
pub fn link(bridge: Bridge, again: bool, out: &mut Out) -> anyhow::Result<bool> {
    let settings = settings(&bridge)?;
    let terminal = link_format::streams::stdout_is_terminal();
    let state = &bridge.state;
    crate::native::link_in(state, &settings.account, again, terminal, out, || {
        signal_cli(state, &settings.account)
    })
}

/// The owner's own chats: each allowed number's, its digits
/// (`lnk-signal owner`).
pub fn owner(bridge: &Bridge) -> anyhow::Result<Vec<String>> {
    let settings: Signal = bridge
        .settings
        .expose()
        .read()
        .context("reading the Signal settings")?;
    Ok(settings
        .allowed_users
        .iter()
        .filter_map(|number| number.strip_prefix('+'))
        .map(str::to_string)
        .collect())
}

/// Sends `text` to chat `chat` (as its thread names it: the number's
/// digits, or `g-<the group's id in base64url>`), a message nobody asked
/// for (an answer to a schedule or a subagent), through the running
/// bridge: only to an allowed number's own chat, or a group an allowed
/// number talked to the agent in while its spec lets it answer in groups;
/// never another group or anyone else.
pub async fn send(
    bridge: Bridge,
    chat: String,
    text: String,
) -> anyhow::Result<connection::SentMessages> {
    let settings = settings(&bridge)?;
    anyhow::ensure!(
        may_send(&settings, &bridge, &chat)?,
        "Signal chat {chat} isn't an allowed number's own, nor a group they talk to the agent \
         in: not sending there"
    );
    if text.is_empty() {
        // Asked only whether it would.
        return Ok(connection::SentMessages::default());
    }
    connection::send_through(&bridge.state, &bridge.binding(), &chat, &text, None).await?;
    Ok(connection::SentMessages::default())
}

/// Sends the file at `path` to `chat`, which [`send`] said it would.
pub async fn send_file(
    bridge: Bridge,
    chat: String,
    path: std::path::PathBuf,
) -> anyhow::Result<connection::SentMessages> {
    let file = Some(path.as_path());
    connection::send_through(&bridge.state, &bridge.binding(), &chat, "", file).await?;
    Ok(connection::SentMessages::default())
}

/// Whether `send` may send to `chat`: an allowed number's own chat, or a
/// group they talked to the agent in.
fn may_send(settings: &Signal, bridge: &Bridge, chat: &str) -> anyhow::Result<bool> {
    Ok(match chat.strip_prefix("g-") {
        Some(_) => bridge.answers_groups() && connection::knows_group(&bridge.state, chat)?,
        None => settings.allowed_users.contains(&format!("+{chat}")),
    })
}

/// Whom `signal-cli` sends to for `chat`, as its thread names it: a
/// number's digits (`{"recipient": ["+..."]}`), or `g-<id in base64url>`
/// (`{"groupId": "<id in base64>"}`).
fn recipient(chat: &str) -> Option<Value> {
    match chat.strip_prefix("g-") {
        Some(url) => {
            let mut id: String = url
                .chars()
                .map(|c| match c {
                    '-' => '+',
                    '_' => '/',
                    c => c,
                })
                .collect();
            while !id.len().is_multiple_of(4) {
                id.push('=');
            }
            (group_thread(&id)?.strip_prefix("signal:")? == chat).then(|| json!({"groupId": id}))
        }
        None => {
            let number = format!("+{chat}");
            connection::is_number(&number).then(|| json!({"recipient": [number]}))
        }
    }
}

/// Carries messages until it fails for good; `signal-cli` is started
/// again whenever it stops.
pub async fn carry(bridge: Bridge) -> anyhow::Result<()> {
    let settings = settings(&bridge)?;
    if crate::native::linked_in(&bridge.state).as_deref() != Some(settings.account.as_str()) {
        return Err(link_format::refused(anyhow!(
            "Signal isn't linked to {}: lnk agent connect signal in a terminal links it",
            settings.account
        )));
    }
    link_connection_contract::note(&format!("Carrying {}'s Signal messages", bridge.agent));
    let rpc = Rpc::default();
    // signal-cli is read while answers are written: one at a time and in
    // order in each thread, threads side by side.
    let attachments = Attachments::new(bridge.state.clone());
    let (queue, messages) = connection::queue::<Received>(&bridge);
    let answering = connection::per_thread(
        messages,
        |received| {
            let (rpc, bridge, attachments) = (&rpc, &bridge, &attachments);
            async move {
                received
                    .answer(rpc, bridge, attachments)
                    .await
                    .context("Signal")
            }
        },
        |received, text| {
            let rpc = &rpc;
            async move {
                rpc.answer(&received.message.to(), &text)
                    .await
                    .context("Signal")
            }
        },
    );
    // What `send` hands it, sent in its chat.
    let sends = async {
        let sent =
            connection::take_sends(&bridge.state, bridge.sends_keys(), |chat, text, file| {
                let rpc = &rpc;
                async move {
                    let to = recipient(&chat)
                        .with_context(|| format!("{chat:?} isn't a Signal chat"))?;
                    match file {
                        Some(file) => rpc.send_file(to, &file).await,
                        None => rpc.say(&to, &text).await,
                    }
                }
            });
        if let Err(err) = sent.await {
            link_connection_contract::warn(&format!("Signal: not taking what's sent: {err:#}"));
        }
        std::future::pending::<()>().await
    };
    // Before any message is let go of: what's kept for the next bridge
    // needs its files.
    let staying = async {
        if !connection::stopped().await.pausing {
            attachments.stay();
        }
        std::future::pending::<()>().await
    };
    tokio::select! {
        biased;
        () = staying => {}
        () = listen(&attachments, &bridge.state, &settings, &rpc, queue) => {}
        () = answering => {}
        () = sends => {}
    }
    Ok(())
}

/// Runs `signal-cli`, starting it again whenever it stops.
#[expect(
    clippy::disallowed_methods,
    reason = "backs off before starting signal-cli's connection again"
)]
async fn listen(
    attachments: &Arc<Attachments>,
    state: &Path,
    settings: &Signal,
    rpc: &Rpc,
    queue: connection::Queue<Received>,
) {
    // Read back before `signal-cli` starts, so their files stay.
    queue.restore(|received| read(attachments, received, settings));
    let mut wait = Duration::from_secs(1);
    loop {
        let started = Instant::now();
        if let Err(err) = session(attachments, state, settings, rpc, &queue).await {
            link_connection_contract::warn(&format!(
                "signal-cli: {err:#}; starting it again in {}s",
                wait.as_secs()
            ));
        }
        rpc.close().await;
        if started.elapsed() > Duration::from_secs(60) {
            wait = Duration::from_secs(1);
        }
        tokio::time::sleep(wait).await;
        wait = (wait * 2).min(Duration::from_secs(60));
    }
}

/// One run of `signal-cli jsonRpc`, until it stops.
async fn session(
    attachments: &Arc<Attachments>,
    state: &Path,
    settings: &Signal,
    rpc: &Rpc,
    queue: &connection::Queue<Received>,
) -> anyhow::Result<()> {
    let mut command = tokio::process::Command::from(signal_cli(state, &settings.account)?);
    command
        .args(["-a", &settings.account, "jsonRpc"])
        .args(IGNORED)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .kill_on_drop(true);
    link_format::Reported::reported(
        attachments.clear(),
        "clear what signal-cli kept of an earlier run",
    );
    let mut child = command.spawn().context("running signal-cli")?;
    let stdin = child.stdin.take().context("no stdin for signal-cli")?;
    let stdout = child.stdout.take().context("no stdout from signal-cli")?;
    rpc.open(stdin).await;
    let mut lines = BufReader::new(stdout).lines();
    let mut spoke = false;
    while let Some(line) = lines.next_line().await.context("reading signal-cli")? {
        let Ok(value) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        spoke = true;
        if value["method"] == "receive" {
            if let Some(received) = read(attachments, &value["params"], settings) {
                let id = format!("{} {}", received.message.from, received.message.timestamp);
                queue.take(&id, &value["params"], received);
            }
        } else if value.get("id").is_some() {
            rpc.answered(value).await;
        }
    }
    let status = child.wait().await?;
    if !spoke && status.code() == Some(1) && std::env::var_os(PROGRAM_ENV).is_some() {
        bail!(
            "the one {PROGRAM_ENV} names stopped at once ({status}); if it refused an option above, \
             it's too old: signal-cli {} takes them all",
            crate::native::VERSION
        );
    }
    bail!("it stopped ({status})")
}

/// The message `received` (a `receive`'s params) is, with the files kept of
/// it: whatever comes of it, they go with it.
fn read(attachments: &Arc<Attachments>, received: &Value, settings: &Signal) -> Option<Received> {
    let kept = attachments.of(received);
    let message = owners(&received["envelope"], settings)?;
    Some(Received {
        message,
        kept: std::sync::Mutex::new(Some(kept)),
    })
}

/// Whether `error`, `signal-cli`'s, is one that sending again won't end:
/// what was asked can't be done (code -1: a group gone or left, a number
/// not on Signal), or everyone's safety number changed and isn't trusted
/// (-4). It says -1 too where it couldn't reach Signal for one person, and
/// then says so of each.
fn refused(error: &Value) -> bool {
    let lasts = |result: &Value| {
        matches!(
            result["type"].as_str(),
            Some("UNREGISTERED_FAILURE" | "IDENTITY_FAILURE")
        )
    };
    let results = error["data"]["response"]["results"].as_array();
    match error["code"].as_i64() {
        Some(-4) => true,
        Some(-1) => results.is_none_or(|results| results.iter().all(lasts)),
        _ => false,
    }
}

/// Requests to the running `signal-cli`, and the answers it owes.
#[derive(Default)]
struct Rpc(Mutex<Calls>, tokio::sync::watch::Sender<bool>);

#[derive(Default)]
struct Calls {
    stdin: Option<ChildStdin>,
    next: u64,
    waiting: HashMap<u64, oneshot::Sender<Value>>,
}

impl Rpc {
    async fn open(&self, stdin: ChildStdin) {
        self.0.lock().await.stdin = Some(stdin);
        self.1.send_replace(true);
    }

    /// Forgets the `signal-cli` that stopped: what it owed fails.
    async fn close(&self) {
        self.1.send_replace(false);
        let mut calls = self.0.lock().await;
        calls.stdin = None;
        calls.waiting.clear();
    }

    /// Waits until `signal-cli` runs: one that stopped is started again
    /// within a minute.
    async fn running(&self) -> anyhow::Result<()> {
        let mut runs = self.1.subscribe();
        tokio::time::timeout(RESTARTED, runs.wait_for(|runs| *runs))
            .await
            .context("signal-cli isn't running")??;
        Ok(())
    }

    /// Says the agent's `answer` to `to` ([`Rpc::say`]), once `signal-cli`
    /// runs.
    async fn answer(&self, to: &Value, answer: &str) -> anyhow::Result<()> {
        self.running().await?;
        self.say(to, answer).await
    }

    /// Hands `reply` to the request it answers.
    async fn answered(&self, reply: Value) {
        let Some(id) = reply["id"].as_u64() else {
            return;
        };
        if let Some(waiting) = self.0.lock().await.waiting.remove(&id)
            && waiting.send(reply).is_err()
        {
            link_format::aside_failed("send to a listener", &"nothing is listening");
        }
    }

    /// Sends the file at `path` to `to`.
    async fn send_file(&self, mut to: Value, path: &Path) -> anyhow::Result<()> {
        let bytes = std::fs::metadata(path)
            .context("reading the file to send")?
            .len();
        let within = REPLY_TIMEOUT + Duration::from_secs(bytes / SLOWEST_UPLOAD);
        to["attachments"] = json!([path]);
        let reply = self.asked("send", to).await?;
        Self::result(reply, within)
            .await
            .map(drop)
            .map_err(|err| match err.is::<tokio::time::error::Elapsed>() {
                true => err.context("the file may still arrive: ask before sending it again"),
                false => err,
            })
    }

    /// Asks `method` with `params`; its result.
    async fn call(&self, method: &str, params: Value) -> anyhow::Result<Value> {
        Self::result(self.asked(method, params).await?, REPLY_TIMEOUT).await
    }

    /// Writes the request for `method` with `params`, in its turn; where
    /// its reply comes.
    async fn asked(&self, method: &str, params: Value) -> anyhow::Result<oneshot::Receiver<Value>> {
        let (send, reply) = oneshot::channel();
        let mut calls = self.0.lock().await;
        calls.next += 1;
        let id = calls.next;
        let request = json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params});
        let stdin = calls.stdin.as_mut().context("signal-cli isn't running")?;
        stdin
            .write_all(format!("{request}\n").as_bytes())
            .await
            .context("writing to signal-cli")?;
        stdin.flush().await?;
        calls.waiting.insert(id, send);
        Ok(reply)
    }

    /// The result `reply` holds, once it comes.
    async fn result(reply: oneshot::Receiver<Value>, within: Duration) -> anyhow::Result<Value> {
        let reply = tokio::time::timeout(within, reply)
            .await
            .context("signal-cli didn't answer")?
            .context("signal-cli stopped")?;
        if let Some(error) = reply.get("error") {
            let why = link_format::clean(error["message"].as_str().unwrap_or("failed"));
            if refused(error) {
                return Err(anyhow::Error::from(connection::ReplyRefused).context(why));
            }
            bail!(why);
        }
        Ok(reply["result"].clone())
    }

    /// Says `text`, Markdown, to `to`: each of its messages sent in
    /// turn, its formatting as Signal's styles, but for those that are
    /// there already ([`connection::parts_sent`]). Ends at the first that
    /// can't be sent.
    async fn say(&self, to: &Value, text: &str) -> anyhow::Result<()> {
        let pieces = crate::format::pieces(text);
        for (i, piece) in pieces.iter().enumerate().skip(connection::parts_sent()) {
            self.send(to, piece).await?;
            connection::part_sent(i + 1, pieces.len());
        }
        Ok(())
    }

    /// Sends `message` to `to` (`{"recipient": [...]}` or `{"groupId": ...}`),
    /// trying again a few times, unless it's refused
    /// ([`connection::ReplyRefused`]).
    #[expect(
        clippy::disallowed_methods,
        reason = "backs off before sending again through signal-cli"
    )]
    async fn send(&self, to: &Value, message: &rich::Styled) -> anyhow::Result<()> {
        let params = crate::format::with(to.clone(), message);
        let mut sent = Ok(());
        for wait in [0, 1, 2].map(Duration::from_secs) {
            tokio::time::sleep(wait).await;
            match self.call("send", params.clone()).await {
                Ok(_) => return Ok(()),
                Err(err) if connection::reply_refused(&err) => return Err(err),
                Err(err) => {
                    link_connection_contract::warn(&format!("signal-cli send: {err:#}"));
                    sent = Err(err);
                }
            }
        }
        sent.context("signal-cli didn't send it")
    }

    /// Shows `to` "typing", or stops it. The request is written before what
    /// follows it, and only a hint, so its reply is waited for aside: one
    /// that's slow or fails holds nothing.
    async fn typing(&self, to: &Value, stop: bool) {
        let mut params = to.clone();
        params["stop"] = stop.into();
        let failed = |err: anyhow::Error| {
            link_connection_contract::warn(&format!("signal-cli sendTyping: {err:#}"));
        };
        match self.asked("sendTyping", params).await {
            Ok(reply) => {
                tokio::spawn(async move {
                    if let Err(err) = Self::result(reply, REPLY_TIMEOUT).await {
                        failed(err);
                    }
                });
            }
            Err(err) => failed(err),
        }
    }
}

/// A message from someone allowed, for the agent.
#[derive(Debug, PartialEq)]
struct Message {
    /// Their number (`+15551234567`).
    from: String,
    /// When they sent it: its id, with the number.
    timestamp: u64,
    /// None: something without text (a picture, a sticker).
    text: Option<String>,
    /// Its attachments, by the ids signal-cli keeps them under.
    files: Vec<connection::Held<String>>,
    /// The group it mentions the agent in (its id, base64), where the
    /// answer goes; none for a direct message.
    group: Option<String>,
}

/// What `envelope` is to the bridge: a new direct message from an allowed
/// number, or its mention of the agent's number in a group, without the
/// mention. Anything else (a group's message not mentioning it, a mention
/// with no text left, a copy of the agent's own from another of its
/// devices, a reaction, a receipt) is left unanswered.
fn owners(envelope: &Value, settings: &Signal) -> Option<Message> {
    let from = envelope["sourceNumber"].as_str()?;
    let data = envelope["dataMessage"].as_object()?;
    let allowed = settings.allowed_users.iter().any(|a| a == from);
    let own = from == settings.account;
    if own || !allowed || !connection::is_number(from) {
        return None;
    }
    let timestamp = envelope["timestamp"].as_u64()?;
    let group = data.get("groupInfo").filter(|v| !v.is_null());
    if let Some(group) = group {
        let id = group["groupId"].as_str().filter(|id| !id.is_empty())?;
        let mentions: Vec<&Value> = data
            .get("mentions")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter(|mention| mention["number"] == settings.account.as_str())
            .collect();
        if mentions.is_empty() {
            return None;
        }
        let text = data
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let text = without_mentions(text, &mentions);
        let files = files(data);
        let held = !(text.is_empty() && files.is_empty());
        return (held && group_thread(id).is_some()).then(|| Message {
            from: from.to_string(),
            timestamp,
            text: Some(text),
            files,
            group: Some(id.to_string()),
        });
    }
    let text = data
        .get("message")
        .and_then(Value::as_str)
        .filter(|text| !text.trim().is_empty())
        .map(str::to_string);
    let attached = data
        .get("attachments")
        .and_then(Value::as_array)
        .is_some_and(|a| !a.is_empty())
        || data.get("sticker").is_some_and(|s| !s.is_null());
    if text.is_none() && !attached {
        return None;
    }
    Some(Message {
        from: from.to_string(),
        timestamp,
        text,
        files: files(data),
        group: None,
    })
}

/// The attachments `data` holds, each by the id signal-cli keeps it
/// under ([`crate::kept`]); one whose id would name another file is left
/// out.
fn files(data: &serde_json::Map<String, Value>) -> Vec<connection::Held<String>> {
    data.get("attachments")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|file| {
            let at = file["id"].as_str().filter(|at| crate::kept::is_file(at))?;
            Some(connection::Held {
                media: file["contentType"].as_str().unwrap_or_default().to_string(),
                name: file["filename"].as_str().map(str::to_string),
                size: file["size"].as_u64(),
                at: at.to_string(),
            })
        })
        .collect()
}

/// `text` without the spans `mentions` mark (each its `start` and
/// `length`, in UTF-16 units, over a placeholder), trimmed; as it is if
/// one doesn't fit it.
fn without_mentions(text: &str, mentions: &[&Value]) -> String {
    let units: Vec<u16> = text.encode_utf16().collect();
    let mut spans = Vec::new();
    for mention in mentions {
        let start = mention["start"]
            .as_u64()
            .and_then(|s| usize::try_from(s).ok());
        let length = mention["length"]
            .as_u64()
            .and_then(|l| usize::try_from(l).ok());
        match (start, length) {
            (Some(start), Some(length)) if start + length <= units.len() => {
                spans.push((start, start + length));
            }
            _ => return text.trim().to_string(),
        }
    }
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

/// The thread of messages with `number`: a thread takes no `+`.
fn thread(number: &str) -> String {
    format!("signal:{}", number.trim_start_matches('+'))
}

/// The thread of group `id` (base64, `+`, `/` and `=` in it): the id in
/// base64url without padding, after `g-`, which keeps it apart from a
/// number. None for an id that isn't base64, or too long for a thread.
fn group_thread(id: &str) -> Option<String> {
    let base64 = !id.is_empty()
        && id.len() <= 160
        && id
            .trim_end_matches('=')
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'+' || b == b'/');
    let url: String = id
        .trim_end_matches('=')
        .chars()
        .map(|c| match c {
            '+' => '-',
            '/' => '_',
            c => c,
        })
        .collect();
    let thread = format!("signal:g-{url}");
    (base64 && thread.len() <= 128).then_some(thread)
}

/// A message for the agent, and the files signal-cli kept of it, until
/// they're read.
struct Received {
    message: Message,
    kept: std::sync::Mutex<Option<Kept>>,
}

impl connection::Carried for Received {
    fn thread(&self) -> String {
        match &self.message.group {
            Some(group) => group_thread(group).unwrap_or_default(),
            None => thread(&self.message.from),
        }
    }

    fn chat(&self) -> String {
        let thread = connection::Carried::thread(self);
        thread.trim_start_matches("signal:").to_string()
    }

    fn in_group(&self) -> bool {
        self.message.group.is_some()
    }

    /// Only the owner's are carried.
    fn member(&self) -> Option<&connection::ChatMember> {
        None
    }

    fn text(&self) -> Option<&str> {
        self.message.text.as_deref()
    }

    /// A question is answered here by its code alone.
    fn replies(&self) -> Option<connection::Reply<'_>> {
        None
    }

    /// When they sent it, which names it among their messages.
    fn id(&self) -> Option<String> {
        Some(self.message.timestamp.to_string())
    }
}

impl Message {
    /// Where its answer goes: the group, or the sender.
    fn to(&self) -> Value {
        match &self.group {
            Some(group) => json!({"groupId": group}),
            None => json!({"recipient": [self.from]}),
        }
    }
}

impl Received {
    /// Answers it where it was said. Its files are gone once it's answered,
    /// as the next bridge reads them if this one stops before.
    async fn answer(
        &self,
        rpc: &Rpc,
        bridge: &Bridge,
        attachments: &Arc<Attachments>,
    ) -> anyhow::Result<()> {
        let to = self.message.to();
        let held = connection::holding(bridge, self, &self.message.files, |id, into| {
            let attachments = attachments.clone();
            async move { tokio::task::spawn_blocking(move || attachments.read(&id, into)).await? }
        })
        .await;
        let _files = self.kept.lock().unwrap_or_else(|e| e.into_inner()).take();
        let (text, parts, left) = match held {
            connection::Holding::Ask { text, parts, left } => (text, parts, left),
            connection::Holding::Answer(answer) => {
                return rpc.answer(&to, &answer).await;
            }
            connection::Holding::Unanswered => return Ok(()),
        };
        let told = async {
            if let Some(left) = left
                && let Err(err) = connection::aside(rpc.say(&to, left)).await
            {
                link_connection_contract::warn(&format!("Signal: {err:#}"));
            }
        };
        let ((), answered) = tokio::join!(told, self.asked(rpc, bridge, &to, &text, &parts));
        answered
    }

    /// Asks the agent `text` with `parts`, and sends `to` its answer.
    async fn asked(
        &self,
        rpc: &Rpc,
        bridge: &Bridge,
        to: &Value,
        text: &str,
        parts: &[connection::Part],
    ) -> anyhow::Result<()> {
        let thread = connection::Carried::thread(self);
        let (progress, _) = tokio::sync::watch::channel(connection::Progress::default());
        // It waits for the harness to answer, which signal-cli, handing
        // over what came while it was off as soon as it starts, is often
        // ahead of.
        let asking = connection::ask_holding(bridge, &thread, text, parts, None, &progress);
        tokio::pin!(asking);
        let mut tick = tokio::time::interval(TYPING);
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let result = loop {
            tokio::select! {
                result = &mut asking => break result,
                _ = tick.tick() => rpc.typing(to, false).await,
            }
        };
        rpc.typing(to, true).await;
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
                rpc.answer(to, link_connection_contract::constants::ANSWERED_NOTHING)
                    .await
            }
            Ok(answer) => rpc.answer(to, &answer).await,
            Err(err) => {
                rpc.answer(to, &connection::Carried::couldnt_answer(self, bridge, &err))
                    .await
            }
        }
    }
}

#[cfg(test)]
mod tests;
