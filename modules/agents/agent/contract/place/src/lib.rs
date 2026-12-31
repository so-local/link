//! Where an agent lives, when it isn't on a machine of yours: the
//! `agent-*` commands an adapter (`lnk-<kind>`) answers when its account
//! hosts agents, declared in this package's `actions.toml`, which an
//! adapter answering them lists under `[implements]`. The agent module
//! owns this interface; a cloud adapter is reached through the cloud
//! provider's contract ([`link_cloud_contract`]), which knows nothing of
//! agents. Its callers:
//! `lnk-agent` (moving an agent to an account that hosts it, and every
//! other action on one there), `lnk-secret` (where a moved agent's keys
//! went) and the agents' bucket store (a hosted agent's Home).
//!
//! ```text
//! lnk-<kind> agent-runs  {account} -> {"runs_agents": true}
//! lnk-<kind> agent-call  {account, call} stdout: JSON lines ([`Called`]):
//!                        each event of a streamed answer as it comes, then
//!                        how the call ended
//! lnk-<kind> agent-in    {account, agent: {id, name, owner}, size} -> {"move", "have"}
//!                        | {"refused": {"why", "retry_at"?}}
//! lnk-<kind> agent-out   {account, agent} -> {"move", "size"} | {"refused": {...}}
//! lnk-<kind> agent-receive  {account, move, phase} stdin: a format-4 stream
//!                        -> {"have"} (copy) | {"answers": true, "machine"} (switch)
//! lnk-<kind> agent-send  {account, move, phase, have?} stdout: a format-4 stream
//!                        (switch: the agent paused there first)
//! lnk-<kind> agent-left  {account, move} -> {"held": [message]}: its copy deleted
//! lnk-<kind> agent-abort {account, move} -> {"ended": "undone"}: a move in's
//!                        copy removed, or a move out's agent answering there
//!                        again; or {"ended": "switched", "machine"}
//! lnk-<kind> agent-backup  {account, agent} -> {"at"}: the agent backed up
//!                        where it's hosted, never stopped
//! lnk-<kind> agent-restore {account, agent} -> {"at"}: its last backup
//!                        restored there
//! ```
//!
//! An adapter answering the `agent-*` commands hosts agents, with no
//! box: an agent moves to its account and runs there (`lnk agent move
//! <account>`). One that doesn't (`agent-runs` fails with [`NoCommand`])
//! hosts none. The adapter owns the transport (its service's API, signed
//! in as the account's own sign-in); `lnk` only pipes a move's streams
//! (`link_core::moving`) to and from it. `agent-in` and `agent-out` start
//! a move ([`Request::agent`] is the agent; its `size` the bytes of its
//! Home and memory's index), and name it ([`Reply::move_id`]); `have` is
//! what the account holds of the agent already, by path and SHA-256.
//! `refused` is shown as it is, with `retry_at` (Unix seconds) as a local
//! time: `lnk` keeps no limit of its own. `agent-receive` reads its request as
//! one line, then the stream; `agent-send` writes the stream, the agent
//! paused there first for a switch, skipping what `have` holds the same.
//! `agent-left` ends a move out, the agent answering where it went: the
//! account deletes its copy and hands over `held`, the messages
//! ([`Held`]) that came while it was paused there, which `lnk` gives the
//! agent where it went. `agent-abort` ends a move that failed before the
//! other end answered, and says how it ended ([`Ended`]). Both are safe to
//! repeat, as an answer can be lost: a move that had ended already answers
//! the same way, `agent-left` with the same `held`, deleting nothing more.
//!
//! `agent-call` carries every other action on a hosted agent, listing
//! them among them, as one typed call (`link_actions::Call`): the adapter
//! builds its request from the action's declaration
//! (`link_actions::transport`) and sends it to its account's own API as
//! the account's customer. It writes a [`Called::Event`] a line for each
//! event of a streamed answer, then one last line: [`Called::Ended`], the
//! call's outcome; [`Called::Later`], the call refused for now, nothing
//! taken, with when it may be sent again (`retry_at`, Unix seconds), as
//! while the agent moves; or [`Called::Unsent`] alone, the call refused by
//! name before anything was sent, since its action isn't offered on that
//! API or it gives an argument the API doesn't take. [`send`] and
//! [`send_blocking`] run it.
//!
//! `agent-backup` and `agent-restore` are newer than the rest and
//! optional: a hosted agent's backup is its host's to keep, where it runs,
//! and `at` (Unix seconds) says when the backup restored was taken. An
//! adapter without them keeps no backups of the agents it hosts, and
//! the agent module says so.
//!
//! With phase `files`, `agent-receive` and `agent-send` carry a hosted
//! team's folder alone, for `lnk storage` ([`Request::team`] names it, and
//! no move): `agent-receive` first prints the folder's `{"have"}` as one
//! line, reads a stream of what's new, then prints `{}`; `agent-send`
//! writes what differs from `have`. A hosted agent's folders go through
//! `agent-call` instead.
//!
//! A hosted team's commands, its chat among them, are `agent-call`'s, as
//! a hosted agent's are; `agent-team` carries only a team's move (its
//! move in and out, and its folder's stream) and the listing and file
//! read a member's own move checks a team by.
//!
//! Every command reads one [`Request`] as JSON on stdin (`agent-receive`'s
//! as one line, its stream after it) and prints one [`Reply`] as JSON on
//! stdout, as every adapter command does, but `agent-call`, which prints
//! lines.

pub mod declared;

pub mod relay;
pub mod teams;

use link_format::WithinExt;
use std::collections::BTreeMap;

use anyhow::{bail, ensure};
use link_secretive::Duplicate;
use serde::{Deserialize, Serialize};

pub use link_cloud_contract::{Account, NoCommand, account};

/// One `agent-*` command's input and output, and what they hold,
/// generated from the contract's declarations (`types.toml`).
pub use declared::{
    Called, CalledEnded, CalledEvent, CalledLater, CalledUnsent, Create, Ended, EndedSwitched,
    EndedUndone, Held, HostedAgent, Phase, Refused, Reply, Request,
};
pub use link_actions::value::Words;

#[expect(
    clippy::derivable_impls,
    reason = "the type is generated, so derives nothing"
)]
impl Default for Request {
    fn default() -> Self {
        Self {
            account: Account::default(),
            agent: None,
            call: None,
            create: None,
            have: BTreeMap::new(),
            r#move: None,
            phase: None,
            seal_to: None,
            size: None,
            team: None,
        }
    }
}

impl Duplicate for Request {
    fn duplicate(&self) -> Self {
        Self {
            account: self.account.duplicate(),
            agent: self.agent.clone(),
            call: self.call.clone(),
            create: self.create.clone(),
            have: self.have.clone(),
            r#move: self.r#move.clone(),
            phase: self.phase,
            seal_to: self.seal_to.clone(),
            size: self.size,
            team: self.team.clone(),
        }
    }
}

impl Phase {
    /// The phase written `word`, refusing any other word by name.
    pub fn of(word: &str) -> anyhow::Result<Phase> {
        match Phase::from_word(word) {
            Some(phase) => Ok(phase),
            None => {
                let words: Vec<_> = Phase::WORDS.iter().map(|(_, word)| *word).collect();
                bail!(
                    "{:?} isn't a phase of a move: {}",
                    link_format::clean(word),
                    words.join(", ")
                )
            }
        }
    }

    /// The word it's written as (`copy`, `switch` or `files`).
    pub fn name(self) -> &'static str {
        self.word()
    }

    /// The folders a stream of this phase holds, as an account that hosts
    /// agents sends it.
    pub fn folders(self) -> &'static [&'static str] {
        match self {
            Phase::Copy => &["files", "memory"],
            Phase::Switch => &["files", "memory", "schedule", "harness", "connections"],
            Phase::Files => &["files"],
        }
    }

    /// The folders a stream of this phase may hold, as it's read: a copy
    /// between machines carries the harness's state too (`lnk agent state-send
    /// --state`).
    pub fn accepts(self) -> &'static [&'static str] {
        match self {
            Phase::Copy => &["files", "memory", "harness"],
            phase => phase.folders(),
        }
    }
}

impl Reply {
    /// `agent-in`: whether the host supplies the agent's models.
    pub fn manages_models(&self) -> bool {
        self.managed_models == Some(true)
    }
}

#[expect(
    clippy::derivable_impls,
    reason = "the type is generated, so derives nothing"
)]
impl Default for HostedAgent {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            owner: None,
            state: None,
            since: None,
        }
    }
}

impl HostedAgent {
    /// What the cloud says it's doing, or nothing.
    pub fn state(&self) -> &str {
        self.state.as_deref().unwrap_or_default()
    }
}

/// Runs `agent-*` command `command` of `kind`'s adapter with `request`,
/// its errors on this terminal, and reads its reply.
pub fn call(kind: &str, command: &str, request: &Request) -> anyhow::Result<Reply> {
    link_cloud_contract::call_as(kind, command, request)
}

/// [`call`], what the adapter says on stderr kept for the caller to show
/// or not ([`link_cloud_contract::call_quietly`]).
pub fn call_quietly(kind: &str, command: &str, request: &Request) -> anyhow::Result<Reply> {
    link_cloud_contract::call_quietly_as(kind, command, request)
}

/// `agent-abort` of the move `request` names, by `kind`'s adapter: how the
/// move ended. An error, anything else it answers included, leaves that
/// unknown.
pub fn abort(kind: &str, request: &Request) -> anyhow::Result<Ended> {
    let ended: Ended = link_cloud_contract::call_quietly_as(kind, "agent-abort", request)?;
    link_actions::value::Validate::validate(&ended, "")
        .map_err(|refusal| anyhow::anyhow!("what lnk-{kind} agent-abort printed: {refusal}"))?;
    Ok(ended)
}

/// In an adapter: reads the [`Request`] on the first line of `input`,
/// leaving what follows it (a stream) to read.
pub fn read_request_line(input: &mut impl std::io::BufRead) -> anyhow::Result<Request> {
    link_cloud_contract::read_request_line(input)
}

/// In an adapter: prints `reply`, a [`Reply`] or `agent-abort`'s
/// [`Ended`].
pub fn reply(reply: &impl Serialize) -> anyhow::Result<()> {
    link_cloud_contract::reply(reply)
}

/// Starts `agent-*` command `command` with `request` as one line on its
/// stdin, left open for its stream ([`link_cloud_contract::spawn`]).
pub fn spawn(kind: &str, command: &str, request: &Request) -> anyhow::Result<std::process::Child> {
    link_cloud_contract::spawn(kind, command, request)
}

/// One line of a chat's answer as a cloud's services stream it: a piece
/// of the answer, or its end.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub enum Chatting {
    /// A piece of the answer, as it comes, after the pieces before it.
    Piece(String),
    /// The end: the answer, whole.
    Answer(String),
    /// The end: the message joined a turn already running, whose answer
    /// goes where that turn's does.
    Steered,
    /// The end: the account won't take a message for the agent now.
    Refused(Refused),
    /// The end: the agent failed before its answer, through no fault of
    /// the caller's, saying what failed. Never a refusal: the message was
    /// taken.
    Failed(String),
}

/// The longest message a chat sends: a megabyte.
pub const CHAT_MESSAGE_MAX: usize = 1 << 20;

/// The longest answer a chat or a call takes: 16 megabytes, as a connection's
/// bridge takes from a harness.
pub const CHAT_ANSWER_MAX: usize = 16 << 20;

/// The most `agent-call` writes for one call, every line together: four
/// longest answers, as a stream's events and its end carry them, and a
/// megabyte more. An answer that isn't streamed, a file read whole among
/// them, is read up to this too.
pub const CALLED_MAX: u64 = 4 * CHAT_ANSWER_MAX as u64 + (1 << 20);

impl Held {
    /// An error unless it's a message `lnk` gives an agent: an ID, a
    /// connection's name, a chat and a sender of printable text, and a text at most
    /// a megabyte.
    pub fn check(&self) -> anyhow::Result<()> {
        let id = &self.id;
        let one = (1..=64).contains(&id.len())
            && id
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
        if !one {
            bail!("{:?} isn't a held message's ID", link_format::clean(id));
        }
        let connection = &self.connection;
        let plain = !connection.is_empty()
            && connection.len() <= 40
            && connection.starts_with(|c: char| c.is_ascii_lowercase())
            && connection
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
        if !plain {
            bail!("{:?} isn't a connection", link_format::clean(connection));
        }
        for (what, text) in [("chat", &self.chat), ("sender", &self.from)] {
            if text.is_empty() || text.len() > 256 || text.chars().any(char::is_control) {
                bail!(
                    "a held message's {what} isn't one: {:?}",
                    link_format::clean(text)
                );
            }
        }
        if self.text.len() > 1 << 20 {
            bail!("a held message is over a megabyte: not given");
        }
        if let Some(generation) = &self.generation
            && !(generation.len() == 32
                && generation
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)))
        {
            bail!(
                "a held message's generation isn't a move's ID: {:?}",
                link_format::clean(generation)
            );
        }
        Ok(())
    }
}

/// An error unless `agents`, as an account listed them, are agents: each
/// with an ID and a name Link's own could be, and a state of plain words.
pub fn check_hosted(agents: &[HostedAgent]) -> anyhow::Result<()> {
    for agent in agents {
        link_machine::names::check_id(&agent.id)?;
        link_machine::names::check_name(&agent.name)?;
        if agent.state().len() > 32
            || !agent
                .state()
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b == b'-')
        {
            bail!(
                "{:?} isn't a state an agent is in",
                link_format::clean(agent.state())
            );
        }
    }
    Ok(())
}

/// A typed call of an action on a hosted agent, as [`send`] takes it.
pub type Call = link_actions::call::Call<serde_json::Value, serde_json::Value>;

/// How a call sent through `agent-call` ended.
#[derive(Clone, Debug, PartialEq)]
pub enum Sent {
    /// Its outcome, as the account's API answered it.
    Ended(link_actions::call::Outcome<serde_json::Value>),
    /// Refused for now, nothing taken: why, and when it may be sent
    /// again, to wherever what it acts on is then.
    Later(Later),
    /// Refused by name before anything was sent: why, naming the action
    /// or its argument.
    Unsent(String),
}

/// `agent-call`'s request: `call`, as the contract carries it, on
/// `account`.
fn call_request(account: &Account, call: &Call) -> Request {
    Request {
        account: link_secretive::Duplicate::duplicate(account),
        call: Some(declared::Call {
            action: call.action.to_string(),
            args: call.args.clone(),
            spec: (!call.spec.is_null()).then(|| call.spec.clone()),
            resource: call.resource.clone(),
        }),
        ..Request::default()
    }
}

/// Sends `call` to `account`'s API through its adapter's `agent-call`,
/// each event of a streamed answer to `event` as it comes; how it ended.
/// The adapter's errors are shown as it says them. The adapter lives no
/// longer than the call: dropped before it ends (Ctrl-C), it's killed.
pub async fn send(
    account: &Account,
    call: &Call,
    event: impl FnMut(serde_json::Value) -> anyhow::Result<()> + Send + 'static,
) -> anyhow::Result<Sent> {
    let mut child = spawn(&account.kind, "agent-call", &call_request(account, call))?;
    drop(child.stdin.take());
    let said = child.stdout.take().within("no output from the adapter")?;
    let mut adapter = KilledWhenDropped(child);
    let read =
        tokio::task::spawn_blocking(move || read_called(std::io::BufReader::new(said), event))
            .await
            .within("reading the adapter's answer")?;
    let status = adapter.0.wait()?;
    ended(&account.kind, read, status.success())
}

/// [`send`], waiting on this thread, for a caller that holds no runtime.
pub fn send_blocking(
    account: &Account,
    call: &Call,
    event: impl FnMut(serde_json::Value) -> anyhow::Result<()>,
) -> anyhow::Result<Sent> {
    let mut child = spawn(&account.kind, "agent-call", &call_request(account, call))?;
    drop(child.stdin.take());
    let said = child.stdout.take().within("no output from the adapter")?;
    let mut adapter = KilledWhenDropped(child);
    let read = read_called(std::io::BufReader::new(said), event);
    let status = adapter.0.wait()?;
    ended(&account.kind, read, status.success())
}

/// What came of an adapter's `agent-call` that exited as `succeeded`
/// says, having written `read`.
fn ended(kind: &str, read: anyhow::Result<Sent>, succeeded: bool) -> anyhow::Result<Sent> {
    match read {
        Ok(sent) if succeeded => Ok(sent),
        Err(err) if succeeded => Err(err),
        _ => bail!("lnk-{kind} agent-call failed (above)"),
    }
}

/// What `agent-call` wrote on `said`, read a line at a time, each event
/// to `event`: an error unless every line is a [`Called`], at most
/// [`CALLED_MAX`] together, and it ends with one end, nothing after.
pub fn read_called(
    said: impl std::io::BufRead,
    mut event: impl FnMut(serde_json::Value) -> anyhow::Result<()>,
) -> anyhow::Result<Sent> {
    use std::io::BufRead;
    let mut lines = said.take(CALLED_MAX).split(b'\n');
    while let Some(line) = lines.next() {
        let line = line.within("reading the account's answer (the connection broke?)")?;
        if line.iter().all(u8::is_ascii_whitespace) {
            continue;
        }
        let sent = match serde_json::from_slice::<Called>(&line)
            .within("the adapter's answer isn't one agent-call writes")?
        {
            Called::Event(CalledEvent { event: said, .. }) => {
                event(said)?;
                continue;
            }
            Called::Ended(CalledEnded { outcome, .. }) => {
                Sent::Ended(serde_json::from_value(outcome).within("the call's outcome isn't one")?)
            }
            Called::Later(CalledLater { why, retry_at, .. }) => Sent::Later(Later {
                why: link_format::clean(&why).to_string(),
                at: retry_at,
            }),
            Called::Unsent(CalledUnsent { why, .. }) => {
                Sent::Unsent(link_format::clean(&why).to_string())
            }
        };
        ensure!(
            lines.all(|line| line.is_ok_and(|l| l.iter().all(u8::is_ascii_whitespace))),
            "the adapter wrote more after the call's end"
        );
        return Ok(sent);
    }
    bail!("the account's answer stopped before its end (the connection broke?)")
}

/// An adapter's process, killed when dropped unless it has ended.
struct KilledWhenDropped(std::process::Child);

impl Drop for KilledWhenDropped {
    fn drop(&mut self) {
        if let Ok(None) = self.0.try_wait() {
            link_format::Reported::reported(self.0.kill(), "stop a child program");
            link_format::Reported::reported(self.0.wait(), "wait for a child program");
        }
    }
}

/// A call or a chat refused for now ([`CalledLater`],
/// [`Refused::retry_at`]): nothing was taken, and it may be sent again at
/// `at` (Unix seconds). It's what [`Sent::Later`] holds, for its caller to
/// downcast.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Later {
    pub why: String,
    pub at: u64,
}

impl std::fmt::Display for Later {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.why)
    }
}

impl std::error::Error for Later {}

#[cfg(test)]
mod tests {
    use super::*;

    /// A call refused for now ends with when it may be sent again,
    /// typed, apart from an outcome; nothing may follow it.
    #[test]
    fn a_call_refused_for_now_says_when_typed() {
        let read = |said: &str| read_called(said.as_bytes(), |_| Ok(()));
        let later = read("{\"kind\":\"later\",\"why\":\"it's moving\",\"retry_at\":7}\n");
        assert_eq!(
            later.unwrap(),
            Sent::Later(Later {
                why: "it's moving".into(),
                at: 7
            })
        );
        // Its time is a part of it, never inferred.
        assert!(read("{\"kind\":\"later\",\"why\":\"it's moving\"}\n").is_err());
        let more = "{\"kind\":\"later\",\"why\":\"x\",\"retry_at\":7}\n{\"kind\":\"unsent\",\"why\":\"y\"}\n";
        assert!(
            read(more)
                .unwrap_err()
                .to_string()
                .contains("after the call's end")
        );
    }

    #[test]
    fn a_chat_goes_only_to_a_chat() {
        assert!(link_harness_wire::message::check_chat("chat:k7m2p9q4r8s3").is_ok());
        for bad in [
            "telegram:42",
            "chat:",
            "link:main",
            "chat:k7m2 p9q4r8s",
            "main",
            "chat:k7m2p9q4r8s3:x",
        ] {
            assert!(
                link_harness_wire::message::check_chat(bad).is_err(),
                "{bad}"
            );
        }
    }
}

#[cfg(test)]
mod wire_tests;

#[cfg(test)]
link_test_kit::program!(unit);
