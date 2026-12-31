//! The contract between the harness module (`lnk-agent`) and a connection
//! module (`lnk-telegram`, `lnk-slack`, `lnk-discord`, ...): where you
//! talk to your agent.
//!
//! A connection module is a program answering:
//!
//! ```text
//! lnk-<connection> connect --agent <name> [--taken <json>]
//!         asks for what the connection needs (its token, from its LNK_<CONNECTION>_...
//!         variables, else on the terminal: questions on stderr), checks it,
//!         refuses a bot in `--taken` (a JSON list of [`Taken`]), and pairs the
//!         owner: whoever sends the bot the one-time code it prints. Prints
//!         [`Connected`] as JSON on stdout.
//! lnk-<connection> describe --json
//!         prints [`Describe`] as JSON: its title, which of its settings are
//!         secret, whether it's linked as a device, whether it carries
//!         messages (`bridge`), its hosts, and what disconnecting leaves.
//! lnk-<connection> cli install --home <dir> --json
//!         a connection whose `describe` says `cli` only: reads its section of
//!         [`crate::harness::Settings`] as JSON on stdin and installs the
//!         program a harness speaking it runs into that harness's home, `<dir>`;
//!         prints `{"program"}`, its path, which the harness is handed in the
//!         section. `lnk-agent` runs it in the harness's own sandbox.
//! lnk-<connection> cli link --home <dir> [--again]
//!         the same connections only: links the account in `<dir>` with that
//!         program, as `link` does; exits 0 once linked, and
//!         [`crate::harness::NOT_LINKED`] when it isn't and there's no terminal.
//! lnk-<connection> rule --json
//!         prints [`Rule`] as JSON, or `null`: how a harness that speaks the
//!         connection reaches it with a placeholder in place of its secret, which
//!         the harness's proxy adds outside its sandbox
//!         ([`crate::sandbox::Secret`]). `null`: the harness holds the secret
//!         (a connection whose secret goes over a connection the proxy can't read).
//! lnk-<connection> bridge
//!         a connection that carries messages ([`Describe::bridged`]) only:
//!         reads [`Bridge`] as one JSON line on stdin, then carries messages until stdin closes: each one from the
//!         owner goes to the harness's endpoint ([`ask`]), and the answer goes
//!         back, shown while it's written. The owner's mention of the bot
//!         in a group (a connection, a server) goes too, without the mention,
//!         each group a thread of its own, and is answered there; anyone
//!         else's gets nothing.
//! lnk-<connection> link [--again]
//!         a linked connection ([`Describe::linked`]) only: reads [`Bridge`] as
//!         one JSON line on stdin and links the connection's account as a device, into [`Bridge::state`], from a QR code
//!         on the terminal (stdout). Exits 0 at once when it's linked already
//!         (`--again`: links it anew), and [`crate::harness::NOT_LINKED`] when
//!         it isn't and stdout is no terminal to show the code on.
//! lnk-<connection> state
//!         a linked connection ([`Describe::linked`]) only: prints
//!         [`crate::harness::State`] as JSON, what of [`Bridge::state`] is the link, paths `~/`-relative to that
//!         folder. `lnk agent move` carries it to the other machine, so the
//!         connection answers there without linking again; what else is in the
//!         folder (a program it installed) stays, and the other machine
//!         makes its own.
//! ```
//!
//! A connection is the harness's own when its adapter speaks it: the module
//! only makes and pairs it. For a harness that speaks none, and answers a
//! chat completions endpoint instead (`lnk-<name> endpoint`), the module
//! carries the messages too, outside the harness's sandbox, so the
//! harness never holds the connection's token. `lnk-agent` keeps the
//! connection's settings (its section of [`crate::harness::Settings`]),
//! stops the agent while it pairs (the agent could answer the code
//! itself), and hands them to the adapters that speak it, or to
//! `bridge`.

use link_secretive::Duplicate;
use serde::{Deserialize, Serialize};

pub mod acp;
pub mod addressing;
mod app;
mod asking;
mod endpoint;
mod handoff;
mod pairing;
mod parts;
mod protocol;
pub mod pushed;
pub mod questions;
mod queue;
mod received;
pub mod rich;
mod run;
mod saving;
mod sends;
mod sharing;
mod showing;
mod terms;
mod threads;
mod waiting;
pub mod webhook;
pub mod work;

pub use app::App;
use asking::accepted;
pub use asking::shown;
pub use asking::{
    Accepted, AnswerTo, Asked, Fired, Firing, Gave, GivenUp, HeldFirst, NAME_MAX, Older, Recover,
    Recovered, Speaker, WayInAction, ask, ask_accepted, ask_for, ask_from, ask_held, ask_with,
    env_prefix, fire, give_up, held_first, is_from, is_model_name, is_name, is_person_name,
    is_sender_name, kept_words, name_header, name_of, recovered, recovered_beside, recovered_done,
    shortened, teammates_thread, teams_thread, unanswered, way_in,
};
pub use endpoint::{Refusal, Refused, UNIX_ENDPOINT, Unproved, Unreached};

/// The harness's ACP, opened as `bridge` reaches it: proved first with
/// [`Bridge::proof`], then opened with the agent's headers and key on that
/// same connection. For a relay that carries the socket to a connection
/// module elsewhere, so neither the key nor the proof leaves the machine
/// the harness is on.
pub async fn harness_acp(bridge: &Bridge) -> anyhow::Result<acp::Socket> {
    endpoint::upgraded(bridge).await
}

/// The harness's ACP, opened as `bridge` reaches it ([`harness_acp`]),
/// carried for an app that starts the agent as a program of its own: each
/// line of `app` a message to the harness, and each message of the
/// harness a line of `answers`, as ACP over standard input and output has
/// it, until either side ends. A line is at most
/// [`crate::constants::ACP_LINE_MAX`] bytes. A call to the bridge's own
/// methods, or a message in a conversation that isn't the owner's own
/// ([`is_owners_thread`]), is answered with an error and never carried. Each
/// message carried is recorded as a turn, as any the owner sends is.
pub async fn relay_acp(
    bridge: &Bridge,
    app: impl tokio::io::AsyncRead + Unpin,
    answers: impl tokio::io::AsyncWrite + Unpin,
) -> anyhow::Result<()> {
    let socket = endpoint::upgraded(bridge).await?;
    let begins = |thread: &str, said: &acp::Said| bridge.begins(thread, said, false);
    let line_max = crate::constants::ACP_LINE_MAX;
    // What saving an app's files takes of it.
    let saving = Bridge {
        files: bridge.files.clone(),
        spec: bridge.spec.clone(),
        parts: true,
        ..Default::default()
    };
    acp::relay::carried(socket, app, answers, line_max, saving, begins).await
}
pub use crate::constants::{FILE_MAX, FILE_STALL};
use endpoint::{MAX_WHOLE, Sent, started};
pub use handoff::{Leaving, arriving, leaving};
pub use link_agent_identity::access::ChatMember;
pub use pairing::{
    Expired, answered_first, couldnt_answer, couldnt_answer_owner, has_code, is_code, is_number,
    looks_like_code, normalize_number, note, open, pairing_code, qr, steps_aside, unwrapped, warn,
};
pub use parts::*;
pub use protocol::{PROTOCOL, Stated, VERSION_KEY, read, stated};
pub use queue::{Carried, Messages, Queue, Reply, at_once, queue};
pub use received::Received;
pub use run::{
    Operation, REPLY_REFUSED, ReplyRefused, Request, TOKEN_REFUSED, TokenRefused, WEBHOOK_REFUSED,
    WebhookRefused, connect_request, document, failed, main, main_linked, main_with_bridge,
    reply_refused, token_refused, webhook_refused,
};
pub use saving::{Download, NoFile, TooLarge, outgoing};
pub use sends::{SENDS, knows_group, remember_group, send_through, sends_at, take_sends};
use sharing::take_share;
pub use sharing::{SHARE_WAIT, Shared, Sharing};
pub use showing::{Marks, Shows, answering, hints};
pub use terms::Terms;
pub use threads::{
    MAX_ANSWERING, MAX_URGENT, SseLines, aside, check_taken, part_sent, parts_sent, per_thread,
    reading, stopped,
};
pub use waiting::{Begun, Failing, forget_waiting, unsent};

/// What `connect` made.
#[derive(Duplicate, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Connected {
    /// The connection's section of [`crate::harness::Settings`]
    /// (`{"bot_token", "allowed_users"}` for Telegram, ...): the owner
    /// alone allowed.
    #[serde(with = "link_secretive::bare")]
    #[duplicate]
    pub settings: link_secretive::Secret<link_secretive::Json>,
    pub bot: Bot,
}

/// What a connection module is, for [`main`]: its name (`telegram`, as in
/// `lnk-telegram`), what `describe` says of it, and its `rule`.
#[derive(Clone, Debug, Default)]
pub struct About {
    pub name: &'static str,
    pub describe: Describe,
    pub rule: Option<Rule>,
    /// How it sends a message nobody asked for (`send`): an agent's
    /// answer to a schedule or a subagent. None: it can't.
    pub send: Option<Sender>,
    /// How it sends a file (`send`, [`SendingOn::file`]). None: it can't.
    pub send_file: Option<FileSender>,
    /// How its messages are pushed to a machine that packs agents
    /// (`hook`, `unhook`, `sift`, `take`, `hold`: [`pushed`]). None: they
    /// aren't, and only `bridge` carries them.
    pub pushed: Option<pushed::Pushed>,
    /// How it takes a share's code in a chat (`share`, [`Sharing`]): the
    /// chat a paired user mentioned the bot in with the code. None: no
    /// chat of it can be shared, and its `describe` says so
    /// ([`Describe::share`]).
    pub share: Option<Sharer>,
    /// The owner's direct chats, as its threads name them after the
    /// connection (`42` of `telegram:42`), from a bridge's settings (`owner`):
    /// where the owner is asked what only they can answer. None: it has
    /// none Link can ask on.
    pub owner: Option<Owners>,
}

/// The owner's direct chats on a connection whose settings `Bridge` holds,
/// as `lnk-<connection> owner` prints them.
pub type Owners = fn(&Bridge) -> anyhow::Result<Vec<String>>;

/// Waits for a share's code in a chat of the connection, as `lnk-<connection>
/// share` does ([`Sharing`]), and says which chat it came in. Handed its
/// wait already capped at [`SHARE_WAIT`], and stopped when it's over.
pub type Sharer =
    fn(
        Sharing,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = anyhow::Result<Shared>> + Send>>;

/// Sends `text` to chat `chat` of a connection whose settings `Bridge`
/// holds, as `lnk-<connection> send` does: only to a chat of the owner's
/// alone (a direct chat), or a group the owner talks to the agent in
/// ([`knows_group`]) while the agent's spec lets it answer in groups;
/// never another group's or a stranger's.
pub type Sender = fn(
    Bridge,
    String,
    String,
) -> std::pin::Pin<
    Box<dyn std::future::Future<Output = anyhow::Result<SentMessages>> + Send>,
>;

/// Uploads the file at `path`, a copy of one the agent may read, to chat
/// `chat`, under the path's name. It's run only once [`Sender`] said it
/// would send there.
pub type FileSender = fn(
    Bridge,
    String,
    std::path::PathBuf,
) -> std::pin::Pin<
    Box<dyn std::future::Future<Output = anyhow::Result<SentMessages>> + Send>,
>;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SentMessages {
    pub messages: Vec<String>,
}

/// What `lnk-<connection> send` says on stdout, one JSON line each, as soon
/// as some of a text's messages are in the chat and more are to go.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SentParts {
    pub parts: usize,
}

fn is_none_sent(sent: &usize) -> bool {
    *sent == 0
}

/// What `lnk-<connection> send` reads on stdin, one JSON line.
#[derive(Duplicate, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Sending {
    #[duplicate]
    pub bridge: Bridge,
    /// The chat, as its thread names it after the connection
    /// (`telegram:42`: `42`).
    pub chat: String,
    /// Empty: nothing is sent and the service isn't reached, and it only
    /// says whether `send` would send to `chat`, failing as it would.
    pub text: String,
}

/// A [`Sending`] tried before, which goes on from what went then: `send`
/// reads either, one JSON line.
#[derive(Duplicate, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SendingOn {
    #[duplicate]
    pub bridge: Bridge,
    pub chat: String,
    pub text: String,
    /// How many of the messages `text` makes are in the chat already, as an
    /// earlier `send` of it said ([`SentParts`]): none, it's a [`Sending`].
    #[serde(default, skip_serializing_if = "is_none_sent")]
    pub sent: usize,
    /// A file to send in place of `text`, which is then empty.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<std::path::PathBuf>,
}

/// What `describe --json` prints: what the harness module needs to keep,
/// show and carry the connection without knowing it by name.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Describe {
    /// Its name as people write it (`Telegram`).
    pub title: String,
    /// The fields of its settings ([`Connected::settings`]) that are
    /// secret: a Mac keeps them in the Keychain, never in the settings
    /// file.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub secret_fields: Vec<String>,
    /// Whether its account is linked as a device (`link`, `state`), not
    /// given by a token.
    #[serde(default)]
    pub linked: bool,
    /// Whether it carries messages (`bridge`) for a harness that speaks
    /// none.
    #[serde(default)]
    pub bridged: bool,
    /// Whether it installs a program into the home of a harness that
    /// speaks it, and links the account there (`cli install`, `cli
    /// link`), as `lnk-signal` does `signal-cli`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub cli: bool,
    /// Whether its messages can be pushed over HTTPS to a machine that
    /// packs agents (`hook`, `unhook`, `sift`, `take`: [`pushed`]).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub pushed: bool,
    /// Whether its messages come only on a connection held open, which
    /// `hold` holds for many bots at once ([`pushed`]).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub held: bool,
    /// The hosts a harness speaking it reaches (`api.telegram.org`,
    /// `*.slack.com`), for `lnk agent permission add host`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hosts: Vec<String>,
    /// What `lnk agent disconnect` says of what stays the user's (the
    /// bot, the app, the linked device) and where to remove it.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub disconnect_hint: String,
    /// Whether a chat of it can be shared with the agent: `share` takes a
    /// share's code there ([`Sharing`]), and its bridge answers whoever
    /// is in a chat it's handed ([`Bridge::shared`]).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub share: bool,
    /// How a cloud holding the bot's token learns which bot it names
    /// ([`Identity`]), for a connection whose bot a token names.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub identity: Option<Identity>,
    /// The connection's own app a cloud has its owner make, its messages
    /// pushed to the cloud ([`App`]), for a connection whose bot comes
    /// from an app the owner makes from a manifest.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app: Option<App>,
}

/// How a cloud that holds a bot's token, and never shows it, learns which
/// bot it names: one HTTPS call with the token where the call says, and
/// where its answer holds the bot's ID and name (`describe --json`'s
/// `identity`). Each connection declares its own, as data in its folder.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Identity {
    /// The call's address, over HTTPS, `{secret}` where the token goes
    /// when it goes in the path (`https://api.telegram.org/bot{secret}/getMe`).
    pub url: String,
    /// `GET` or `POST`.
    pub method: IdentityMethod,
    /// The header the token goes in, when it goes in one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub header: Option<crate::secrets::route::SecretHeader>,
    /// Where the answer holds the bot's ID, a JSON pointer (`/result/id`).
    pub id: String,
    /// Where the answer holds the bot's name, a JSON pointer.
    pub name: String,
    /// Where the answer holds the bot's workspace, where the connection
    /// has them (Slack's `/team_id`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub team: Option<String>,
}

/// An [`Identity`] call's method.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum IdentityMethod {
    #[serde(rename = "GET")]
    Get,
    #[serde(rename = "POST")]
    Post,
}

impl Identity {
    /// Its declaration, as a connection keeps it in a TOML file of its
    /// own: an error unless it's whole and its call goes over HTTPS with
    /// the token in exactly one place.
    pub fn parse(text: &str) -> anyhow::Result<Self> {
        let identity: Identity = toml::from_str(text)?;
        identity.check()?;
        Ok(identity)
    }

    /// An error unless its call is over HTTPS, the token in its path or
    /// its header and never both, and each place it reads a JSON pointer.
    pub fn check(&self) -> anyhow::Result<()> {
        anyhow::ensure!(
            self.url.starts_with("https://"),
            "an identity's call is over HTTPS"
        );
        let in_path = self.url.matches("{secret}").count();
        let in_header = self
            .header
            .as_ref()
            .map_or(0, |header| header.value.matches("{secret}").count());
        anyhow::ensure!(
            in_path + in_header == 1,
            "an identity's call holds {{secret}} once, in its path or its header"
        );
        for pointer in [Some(&self.id), Some(&self.name), self.team.as_ref()]
            .into_iter()
            .flatten()
        {
            anyhow::ensure!(pointer.starts_with('/'), "{pointer:?} isn't a JSON pointer");
        }
        Ok(())
    }

    /// The bot its call's `answer` names: its ID, name and workspace,
    /// each read where it says, a number's ID as its digits.
    pub fn bot(&self, answer: &serde_json::Value) -> anyhow::Result<Bot> {
        let read = |pointer: &str| -> anyhow::Result<String> {
            match answer.pointer(pointer) {
                Some(serde_json::Value::String(text)) if !text.is_empty() => Ok(text.clone()),
                Some(serde_json::Value::Number(number)) => Ok(number.to_string()),
                _ => anyhow::bail!("the answer holds nothing at {pointer}"),
            }
        };
        Ok(Bot {
            id: read(&self.id)?,
            name: link_format::clean(&read(&self.name)?),
            team: self.team.as_deref().map(read).transpose()?,
        })
    }
}

/// How the proxy adds a connection's secret for a harness that speaks it
/// (`rule --json`): the harness hands its adapter the connection's settings
/// with a placeholder in `field` and the proxy's address in `root`, and
/// hands the proxy the secret with `wire`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Rule {
    /// The field of the connection's settings holding the secret
    /// (`bot_token`).
    pub field: String,
    /// The field of the connection's settings its adapter reads the
    /// service's root from, in place of the service's own
    /// (`api_root`).
    pub root: String,
    /// Where the proxy sends the secret, and what it refuses.
    #[serde(flatten)]
    pub wire: crate::secrets::route::SecretRule,
}

/// What `rule --json` answers: the connection's [`Rule`], left out when
/// the harness holds the secret itself, so the answer is always an object.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Ruled {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rule: Option<Rule>,
}

/// A connection's bot: none of it secret.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Bot {
    /// Its id on the connection, the same whichever token names it.
    pub id: String,
    /// Its name (a Telegram bot's username).
    pub name: String,
    /// Its workspace, where the connection has them (Slack).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub team: Option<String>,
}

/// A bot another agent has: `connect` refuses it, since two agents on one
/// bot would each miss messages or both answer.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Taken {
    /// Its [`Bot::id`].
    pub id: String,
    pub agent: String,
    /// The machine the agent runs on; none: this one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub machine: Option<String>,
}

pub use link_harness_wire::message::{
    ACP, CHAT, COMMAND_LINE, LINK, MESSAGE, Progress, chat_from, check_chat, connection_of,
    is_chat, is_message, is_owners_thread, new_chat, new_message,
};

/// The header naming the agent a message is for: `Link-Agent: <agent>`
/// (`main`, `work`), on every request a bridge sends a harness's
/// endpoint, its proof's too. A harness whose contract says
/// [`crate::harness::Contract::agent`] answers it as that agent's, and
/// refuses one naming an agent it doesn't run; any other answers every
/// request as its own agent's.
pub const AGENT_HEADER: &str = "Link-Agent";

/// The agent's ID ([`link_id::candidate`]), beside its name in
/// [`AGENT_HEADER`], on every request a bridge sends, its proof's too,
/// when the agent has one. Names are unique only to an owner, so a
/// harness serving more than one owner's agents keys on this; one that
/// serves one agent may ignore it.
pub const AGENT_ID_HEADER: &str = "Link-Agent-Id";

/// What a bridge may be told on stdin before it closes, which stops it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Ending {
    /// The agent is paused, and may be away for a while.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub pausing: bool,
}

/// What `bridge` is handed on stdin: where to carry the messages, and
/// the connection's settings (they hold its token, so never on a command
/// line).
#[derive(Duplicate, Default, PartialEq, Serialize, Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct Bridge {
    /// The agent's name: each request's [`AGENT_HEADER`], and its log
    /// lines.
    pub agent: String,
    /// Who the agent is ([`crate::bridge::Identity`]): each request's
    /// [`AGENT_ID_HEADER`] is its ID, and every call this bridge takes
    /// (what `send` hands it) must be proved as this agent's, with `key`.
    #[serde(default, skip_serializing_if = "is_nobody")]
    pub identity: crate::bridge::Identity,
    /// The harness's ACP ([`crate::acp`]), a WebSocket at its address's
    /// [`crate::acp::ACP_PATH`] (`http://127.0.0.1:18800/acp`), or a Unix
    /// socket it's reached through ([`UNIX_ENDPOINT`]): each message a
    /// prompt, its session the thread.
    pub endpoint: String,
    /// Sent as `Authorization: Bearer <key>`; empty, not sent.
    #[serde(default)]
    #[serde(with = "link_secretive::bare")]
    #[duplicate]
    pub key: link_secretive::Secret,
    /// Whether the endpoint proves it's the harness before it's sent the
    /// key and a message ([`crate::harness::Contract::proof`]): then
    /// whatever else answers on its port gets neither.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub proof: bool,
    /// Whether the endpoint takes a message's images and documents
    /// ([`ask_holding`]); no, it reads text only.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub parts: bool,
    /// The agent's files folder, whose `work` folder takes the files of a
    /// message. Left out, none is saved, and only what the model takes
    /// reaches it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub files: Option<std::path::PathBuf>,
    /// Whether the harness keeps the answer of a turn nobody waits for any
    /// more, which the agent's bridge then sends
    /// ([`crate::harness::Contract::recover`]): a bridge that stops leaves
    /// a turn begun to it. No: its answer is lost.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub recover: bool,
    /// The connection's section of [`crate::harness::Settings`]: its token
    /// and who may talk to it.
    #[serde(with = "link_secretive::bare")]
    #[duplicate]
    pub settings: link_secretive::Secret<link_secretive::Json>,
    /// A folder of the agent's for this connection alone, readable only by
    /// the user and never by the harness: what links a linked connection (a
    /// device's keys) is kept there.
    #[serde(default)]
    pub state: std::path::PathBuf,
    /// The agent's opinions for this connection (its spec's
    /// `[connection.<name>]` over `[connections]`): a reaction while it
    /// answers, whether an answer shows as it's written, and how often.
    /// None: a bridge's own way, with no spec.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spec: Option<crate::policy::Connection>,
    /// The chats on this connection the agent is shared with, by the
    /// connection's own ids (its spec's `[access] message`,
    /// [`crate::access::Access::chats`]): whoever is in one may talk to it
    /// there, unless `groups` is `never`, each message
    /// [`crate::acp::Said::from`]'s `member:`. Empty: its owner alone.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub shared: Vec<String>,
    /// Where the agent's conversations' chains are kept
    /// ([`link_interactions::chains`]): ended as a person speaks there.
    /// Left out, the machine's.
    #[serde(default, skip_serializing_if = "Chains::is_machine")]
    pub chains: Chains,
    /// The approvals folder, which has the agent's stops and its open
    /// questions ([`link_interactions::stops`]). Left out, the machine's.
    /// With [`Chains::Nowhere`] it keeps neither.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub approvals: Option<std::path::PathBuf>,
    /// What a person is told when the agent couldn't answer and its
    /// endpoint didn't say ([`couldnt_answer`]): where its log is, or the
    /// words of whoever runs the bridge where the person can't read it.
    /// Left out, its log.
    #[serde(default, skip_serializing_if = "Unanswered::is_log")]
    pub unanswered: Unanswered,
    /// Where the account of the agent's model buys more, as its settings
    /// name it: the one page its owner is told. A harness's own is never
    /// told, since a page it names could be anyone's.
    #[serde(
        default,
        deserialize_with = "link_model_contract::route::account::kept",
        skip_serializing_if = "Option::is_none"
    )]
    pub account_url: Option<link_model_contract::route::account::AccountUrl>,
    /// The model the agent's own key is for, as its settings name it: what
    /// its owner is told when the provider refuses the key. A harness's own
    /// word of it is never told.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keyed: Option<link_model_contract::chat::refusal::Keyed>,
}

/// What a bridge tells a person whose agent couldn't answer, when its
/// endpoint's refusal didn't say ([`Refused::told`]).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase", deny_unknown_fields)]
pub enum Unanswered {
    /// That the bridge's log on the agent's computer says why
    /// (`~/.lnk/data/agents/<agent>/logs/bridge.log`): for a bridge on the
    /// person's own machine.
    #[default]
    Log,
    /// `text`, whoever runs the bridge's words: for a bridge on a machine
    /// the person can't open, saying what failed and whose fault it is.
    Told { text: String },
}

impl Unanswered {
    fn is_log(&self) -> bool {
        *self == Unanswered::Log
    }
}

/// Where a bridge keeps its agent's conversations' chains, which a
/// person's message ends ([`link_interactions::chains`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Chains {
    /// This machine's, beside its interactions' records, where its way in
    /// counts them ([`link_interactions::chains::Chains::machine`]).
    #[default]
    Machine,
    /// Kept nowhere: for a bridge whose home is read-only, where nothing
    /// counts them and each agent's message is bounded by its own hops
    /// instead.
    Nowhere,
}

impl Chains {
    fn is_machine(&self) -> bool {
        *self == Chains::Machine
    }

    /// Where they are, none when kept nowhere: an error when the
    /// machine's can't be found.
    pub fn kept(self) -> anyhow::Result<Option<link_interactions::chains::Chains>> {
        match self {
            Chains::Machine => link_interactions::chains::Chains::machine().map(Some),
            Chains::Nowhere => Ok(None),
        }
    }

    /// Where the agent's turns are recorded, beside them
    /// ([`link_interactions::turns`]).
    fn turns(self) -> anyhow::Result<Option<link_interactions::turns::Turns>> {
        match self {
            Chains::Machine => link_interactions::turns::Turns::machine().map(Some),
            Chains::Nowhere => Ok(None),
        }
    }
}

fn is_nobody(identity: &crate::bridge::Identity) -> bool {
    *identity == crate::bridge::Identity::default()
}

impl Bridge {
    /// Who the agent is.
    pub fn identity(&self) -> crate::bridge::Identity {
        self.identity.clone()
    }

    /// Whether anyone but the owner writes in conversation `thread`: a
    /// chat the agent is shared with, a group the owner talks to it in, or
    /// one of agents'. One that can't be told counts as shared, and the log
    /// says why.
    pub fn shares(&self, thread: &str) -> bool {
        let Some((_, chat)) = thread.split_once(':') else {
            return ["agent-", "team-"].iter().any(|of| thread.starts_with(of));
        };
        // A topic's, or a Slack thread's, is its chat's.
        let chat = chat.split('.').next().unwrap_or(chat);
        self.shared.iter().any(|shared| shared == chat)
            || knows_group(&self.state, chat).unwrap_or_else(|err| {
                warn(&format!("telling who writes in {thread}: {err:#}"));
                true
            })
    }

    /// Records that the agent is about to answer a message in `thread`,
    /// which says `said` of itself: none where its home is read-only, or the
    /// agent has no ID. One that can't be recorded isn't sent.
    pub(crate) fn begins(
        &self,
        thread: &str,
        said: &acp::Said,
        shared: bool,
    ) -> anyhow::Result<Option<link_interactions::turns::Running>> {
        use link_interactions::turns::{Start, Turn};
        if self.identity.agent.is_empty() {
            return Ok(None);
        }
        let Some(turns) = self.chains.turns()? else {
            return Ok(None);
        };
        let start = Start {
            agent: &self.identity.agent,
            key: &self.key,
        };
        let parents = match said.parent.as_deref() {
            // A subagent's own: as its turn says, and as shared once that's
            // over, when nothing says whose it was.
            Some(parent) if parent.starts_with("task-") => {
                let turns = turns.running(start, parent)?;
                turns.is_empty() || turns.iter().any(|open| open.turn.shared)
            }
            Some(parent) => self.shares(parent),
            None => false,
        };
        let from = link_agent_identity::access::standing_from(said.from.as_deref());
        let turn = Turn {
            thread: thread.into(),
            standing: said.standing.map_or(from, |most| from.at_most(most)),
            from: said.from.clone(),
            hops: said.hops,
            shared: shared || parents || self.shares(thread),
        };
        turns.begin(start, &turn).map(Some)
    }

    /// What the agent proves its calls to this bridge with: its identity
    /// and its key for this start.
    pub fn binding(&self) -> crate::bridge::Binding {
        crate::bridge::Binding {
            identity: self.identity(),
            key: self.key.duplicate(),
        }
    }

    /// Whose calls its `send.sock` takes ([`take_sends`]): its agent's,
    /// proved with its key for this start, and only while this machine's
    /// keyring holds that key: once the agent stops, or its key is bound
    /// anew, a bridge still running takes nothing proved with it.
    pub fn sends_keys(
        &self,
    ) -> crate::bridge::Both<crate::bridge::Binding, crate::bridge::Keyring> {
        crate::bridge::Both(self.binding(), crate::bridge::Keyring::here())
    }

    /// Whether it answers anyone in a group, the owner or a member, as the
    /// agent's spec says (`[connection.<name>] groups`): yes, to a mention,
    /// unless `never`.
    pub fn answers_groups(&self) -> bool {
        self.groups() != crate::policy::Groups::Never
    }

    /// Which of the owner's messages in a group it answers, as the
    /// agent's spec says (`[connection.<name>] groups`): a mention, where
    /// the spec says nothing.
    pub fn groups(&self) -> crate::policy::Groups {
        self.spec
            .as_ref()
            .and_then(|spec| spec.groups)
            .unwrap_or(crate::policy::Groups::Mention)
    }
}

/// How often an answer being written is shown again on `bridge`'s
/// connection: its spec's `pace`, never more often than `floor`, the
/// platform's documented limit on a bot's messages (a fact, so the
/// bridge's; zero where the platform documents none). None when its spec
/// says not to stream: the answer is shown once it's done.
pub fn pace(bridge: &Bridge, floor: std::time::Duration) -> Option<std::time::Duration> {
    let spec = bridge.spec.clone().unwrap_or_default();
    if spec.stream == Some(false) {
        return None;
    }
    let paced = spec
        .pace
        .map(link_actions::value::Duration::get)
        .unwrap_or(floor);
    Some(paced.max(floor))
}

pub use link_connection_policy::{TOOLS_MAX, is_tool_name, tools_header, tools_of};

pub use asking::{Outcome, ask_occurrence, number_of};

#[cfg(test)]
mod tests {
    use super::*;

    /// In a group, a bridge answers a mention unless the spec says never;
    /// one with no spec, as it did.
    #[test]
    fn groups_are_answered_as_the_spec_says() {
        use crate::agent_spec::{Connection, Groups};
        let bridge = |groups| Bridge {
            spec: Some(Connection {
                groups,
                ..Default::default()
            }),
            ..Default::default()
        };
        assert!(bridge(Some(Groups::Mention)).answers_groups());
        assert!(bridge(None).answers_groups());
        assert!(Bridge::default().answers_groups());
        assert!(!bridge(Some(Groups::Never)).answers_groups());
        assert!(bridge(Some(Groups::All)).answers_groups());
        assert_eq!(bridge(Some(Groups::All)).groups(), Groups::All);
        assert_eq!(bridge(None).groups(), Groups::Mention);
        let spec =
            crate::agent_spec::parse("schema = 1\n[connection.telegram]\ngroups = \"never\"\n")
                .unwrap();
        assert_eq!(spec.connection("telegram").groups, Some(Groups::Never));
        assert_eq!(
            crate::agent_spec::link().connection("slack").groups,
            Some(Groups::Mention)
        );
        assert!(crate::agent_spec::parse("[connections]\ngroups = \"every\"\n").is_err());
    }

    /// A bridge keeps its chains on the machine unless its line says
    /// `"nowhere"`: then it names none, so a person's message writes
    /// nothing under a home it may not write.
    #[test]
    fn a_bridge_keeps_its_chains_where_its_line_says() {
        let line = |chains: &str| {
            format!(
                r#"{{"agent":"main","endpoint":"unix:/s/0/in.sock","key":"","settings":{{}}{chains}}}"#
            )
        };
        let machine: Bridge = serde_json::from_str(&line("")).unwrap();
        assert_eq!(machine.chains, Chains::Machine);
        let written = serde_json::to_value(&machine).unwrap();
        assert!(written.get("chains").is_none(), "{written}");
        let nowhere: Bridge = serde_json::from_str(&line(r#","chains":"nowhere""#)).unwrap();
        assert_eq!(nowhere.chains, Chains::Nowhere);
        assert_eq!(serde_json::to_value(&nowhere).unwrap()["chains"], "nowhere");
        assert!(Chains::Nowhere.kept().unwrap().is_none());
        assert!(serde_json::from_str::<Bridge>(&line(r#","chains":"home""#)).is_err());
    }

    /// An identity's call holds the token once, over HTTPS, and its
    /// answer is read where it says: a number's ID as its digits, and an
    /// answer missing one is refused.
    #[test]
    fn an_identity_reads_the_bot_its_answer_names() {
        let path = Identity::parse(
            "url = 'https://api.example/bot{secret}/me'\nmethod = 'GET'\nid = '/result/id'\nname = '/result/username'\n",
        )
        .unwrap();
        let bot = path
            .bot(&serde_json::json!({"result": {"id": 42, "username": "coach_bot"}}))
            .unwrap();
        assert_eq!(
            (bot.id.as_str(), bot.name.as_str(), bot.team),
            ("42", "coach_bot", None)
        );
        assert!(path.bot(&serde_json::json!({"result": {}})).is_err());
        let header = Identity::parse(
            "url = 'https://api.example/me'\nmethod = 'POST'\nid = '/user_id'\nname = '/user'\nteam = '/team_id'\n[header]\nname = 'Authorization'\nvalue = 'Bearer {secret}'\n",
        )
        .unwrap();
        let bot = header
            .bot(&serde_json::json!({"user_id": "U1", "user": "coach", "team_id": "T1"}))
            .unwrap();
        assert_eq!(bot.team.as_deref(), Some("T1"));
        for refused in [
            "url = 'http://api.example/bot{secret}/me'\nmethod = 'GET'\nid = '/id'\nname = '/n'\n",
            "url = 'https://api.example/me'\nmethod = 'GET'\nid = '/id'\nname = '/n'\n",
            "url = 'https://api.example/bot{secret}'\nmethod = 'GET'\nid = 'id'\nname = '/n'\n",
            "url = 'https://api.example/bot{secret}'\nmethod = 'PUT'\nid = '/id'\nname = '/n'\n",
        ] {
            assert!(Identity::parse(refused).is_err(), "{refused}");
        }
    }

    #[test]
    fn connected_round_trips() {
        let connected = Connected {
            settings: serde_json::json!({"bot_token": "123:x", "allowed_users": [42]}).into(),
            bot: Bot {
                id: "123".into(),
                name: "my_ai_bot".into(),
                team: None,
            },
        };
        let json = serde_json::to_string(&connected).unwrap();
        assert!(!json.contains("team"));
        assert_eq!(serde_json::from_str::<Connected>(&json).unwrap(), connected);
    }
}
