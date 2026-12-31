//! A chat with an agent on one of your boxes, through `lnk box run`. Sent by
//! an agent's tool, it's no less one there: the box's `lnk` is told so, and a
//! question the turn asks comes to the owner here, never to the tool.

use std::collections::BTreeSet;
use std::ffi::OsString;
use std::io::{BufRead as _, Write as _};
use std::process::{Command, ExitStatus, Stdio};

use link_agent::chat;
use link_agent::cli::Chat;
use link_format::{Report, WithinExt, streams};
use link_interactions::{delivery::DeliveryEnvelope, reply};
use link_sandbox_contract::run_by_an_agents_tool;

/// The agent a chat goes to.
pub(crate) struct There<'a> {
    pub(crate) box_name: &'a str,
    /// Its name there.
    pub(crate) agent: &'a str,
    /// What names it in a command typed here.
    pub(crate) named: String,
}

/// Runs `command`, the chat, `message` on its input where one is given: how
/// it ended. An agent's tool gives no answer there, and is told of none of
/// the questions it asks but that they wait.
pub(crate) fn run(
    mut command: Command,
    there: &There<'_>,
    message: Option<&str>,
) -> anyhow::Result<ExitStatus> {
    let caller = std::env::var_os(link_core::CALLER_ID);
    if caller.is_some() {
        if let Some(answer) = message.and_then(reply::code_reply)
            && waiting(there)?
                .iter()
                .any(|q| q.response_code == answer.code)
        {
            return Err(chat::only_the_owner());
        }
        command.stderr(Stdio::piped());
    }
    if message.is_some() {
        command.stdin(Stdio::piped());
    }
    let mut child = command.spawn().within("running lnk box run")?;
    if let (Some(message), Some(mut stdin)) = (message, child.stdin.take()) {
        stdin
            .write_all(message.as_bytes())
            // Not a refusal: writing to a program Link just started failed.
            .within("handing the message to lnk box run")?;
    }
    if let (Some(caller), Some(said)) = (caller, child.stderr.take()) {
        let waits = chat::waits_for_owner(there.agent);
        let mut errors = streams::passed(streams::Stream::Err);
        let mut asked = BTreeSet::new();
        let since = link_interactions::now();
        for line in std::io::BufReader::new(said).split(b'\n') {
            let line = line.within("reading what lnk box run said")?;
            errors.write_all(&[&line[..], b"\n"].concat())?;
            if String::from_utf8_lossy(&line).trim() == waits {
                ask_here(there, &caller.to_string_lossy(), since, &mut asked);
            }
        }
    }
    child.wait().within("running lnk box run")
}

/// The message `chat` sends on its input. An agent's tool's, given on this
/// command's own, is read here, to be told from an answer.
pub(crate) fn message(chat: &Chat) -> Result<Option<String>, Report> {
    match chat.piped() {
        true => Ok(chat.message()),
        false if !chat.live && run_by_an_agents_tool() => crate::conversations::message_of(chat),
        false => Ok(None),
    }
}

/// Shows the questions asked there `since` the message to the owner of
/// `caller`, each once (`asked`), with the command that answers it from here.
/// Where the clocks differ so that none looks new, each that waits.
fn ask_here(there: &There<'_>, caller: &str, since: u64, asked: &mut BTreeSet<String>) {
    let ask = |text| {
        let agent = there.named.clone();
        chat::ask_owner(caller, &chat::Asked { agent, text });
    };
    match waiting(there) {
        Ok(mut waiting) => {
            waiting.retain(|question| !asked.contains(&question.response_code));
            let (new, before): (Vec<_>, Vec<_>) = waiting
                .into_iter()
                .partition(|waits| waits.question.created_at >= since);
            for question in if new.is_empty() { before } else { new } {
                ask(chat::told(&there.named, &question));
                asked.insert(question.response_code);
            }
        }
        Err(err) => {
            link_format::aside_failed("read the questions on a box", &format!("{err:#}"));
            ask(format!(
                "{0} asks you something. Read and answer it with lnk agent question list --agent {0}.",
                there.named
            ));
        }
    }
}

/// The questions that wait for the owner of the agent there.
fn waiting(there: &There<'_>) -> anyhow::Result<Vec<DeliveryEnvelope>> {
    let listed = link_core::lnk()
        .args(["box", "run", there.box_name, "--", "agent"])
        .args(crate::moving::naming(there.agent))
        .args(["question", "list", "--json"])
        .stdin(Stdio::null())
        .output()
        .within("running lnk box run")?;
    if !listed.status.success() {
        let said = String::from_utf8_lossy(&listed.stderr);
        let why = said.lines().rfind(|line| !line.trim().is_empty());
        anyhow::bail!(
            "the questions waiting on {} weren't listed ({}): {}",
            there.box_name,
            listed.status,
            link_format::clean(why.unwrap_or("it said nothing"))
        );
    }
    let lines = listed.stdout.split(|byte| *byte == b'\n');
    lines
        .filter(|line| !line.is_empty())
        .map(|line| serde_json::from_slice(line).within("reading a question on a box"))
        .collect()
}

/// `lnk box run <box> -- agent` and `args`, still an agent's tool's there
/// where one typed this.
pub(crate) fn command(
    box_name: &str,
    args: impl IntoIterator<Item = impl Into<OsString>>,
) -> Command {
    let mut command = link_core::lnk_for_caller();
    command.args(["box", "run", box_name, "--", "agent"]);
    command.args(args.into_iter().map(Into::into));
    command
}
