//! A command about an agent that moved away from here, run where it went,
//! and the words that name an agent on the command line.

use std::io::Write;

use link_agent::cli::{Chat, Command};
use link_agent::settings::{self, Settings};

use link_format::{Done, Exit, Name, Out, Report, Text, WithinExt, cmd, prose, sentence};

use crate::listing::moved_json;
use crate::{moved, moving};

/// A command about agent `name`, which moved away from here to where its
/// `note` says: run on its box as typed (`lnk box run`), or refused for a
/// cloud hosting it, which answers only what it hosts.
pub(super) fn moved_away(
    out: &mut Out,
    command: &Command,
    chat: Option<&Chat>,
    name: &str,
    note: &moved::Note,
    arguments: &[std::ffi::OsString],
) -> Result<Done, Report> {
    // A move of it from here cut once its copy here had gone: its start
    // finishes it first, and so does `left`, which is this machine's
    // alone, never run where it went, where it would delete the agent.
    if matches!(command, Command::AgentStart(_) | Command::AgentLeft(_))
        && let Some(id) = &note.id
    {
        moving::journal::recover_before_start(out, id)?;
    }
    match command {
        Command::AgentLeft(_) => Ok(Done::success(sentence!(
            "{} left this machine already: it runs on {}.",
            Name::new("agent", name),
            note.place()
        ))),
        // Its entry, where it went: as the list gives it.
        Command::AgentShow(args) if args.json => {
            link_actions::answer::reply::<link_agent_spec::declared::LifeAgentEntry>(
                out,
                &moved_json(note),
            )?;
            Ok(Done::shown())
        }
        Command::AgentShow(_) if note.to.cloud => {
            out.block(Text(prose!(
                "{} runs on {}.",
                Name::new("agent", name),
                note.place()
            )));
            Ok(Done::shown())
        }
        Command::AgentShow(_) => {
            // What it shows where it runs, its place as this computer
            // says it.
            let shown = ["show".to_string(), "--on".into(), note.place()];
            out.hand_over();
            let status = link_core::lnk()
                .args(["box", "run", &note.to.name, "--", "agent"])
                .args(moving::naming(name))
                .args(&shown)
                .status()
                .within("running lnk box run")?;
            ran_there(name, note, status)
        }
        // A chat goes where the agent is: nothing new on the box.
        // The message, if given, on its stdin.
        _ if let Some(chat) = chat
            && !note.to.cloud =>
        {
            let mut there = link_core::lnk();
            there
                .args(["box", "run", &note.to.name, "--", "agent"])
                .args(moving::naming(name))
                .args(chat.args());
            if chat.piped() {
                there.stdin(std::process::Stdio::piped());
            }
            let mut child = there.spawn().within("running lnk box run")?;
            if let (true, Some(message), Some(mut stdin)) =
                (chat.piped(), chat.message(), child.stdin.take())
            {
                stdin
                    .write_all(message.as_bytes())
                    // Not a refusal: writing to a program Link just started failed.
                    .within("handing the message to lnk box run")?;
            }
            let status = child.wait().within("running lnk box run")?;
            ran_there(name, note, status)
        }
        // Any other command runs where the agent is, as typed: its
        // box answers it, as this computer would for an agent here.
        _ if !note.to.cloud => {
            out.hand_over();
            let status = link_core::lnk()
                .args(["box", "run", &note.to.name, "--", "agent"])
                .args(moving::naming(name))
                .args(without_agent(arguments))
                .status()
                .within("running lnk box run")?;
            ran_there(name, note, status)
        }
        // A cloud hosting it answers only what it hosts: the agent
        // comes back for the rest, which this says in words, since
        // every command ends here.
        _ => Err(Report::error(sentence!(
            "{} runs on {}.",
            Name::new("agent", name),
            note.place()
        ))
        .why(prose!(
            "lnk agent move here --agent {} brings it back.",
            Name::new("agent", name)
        ))
        .exit(Exit::Usage)),
    }
}

/// How a command run on agent `name`'s box (its `note`) ended: as the box
/// said, unless it failed because the box's cloud no longer has it
/// (deleted there, outside Link), which `lnk box run` keeps as its state:
/// then where the agent was, and how to bring it back here.
fn ran_there(
    name: &str,
    note: &moved::Note,
    status: std::process::ExitStatus,
) -> Result<Done, Report> {
    let gone = !status.success()
        && crate::moving::machines::boxes(true).is_ok_and(|boxes| {
            boxes
                .iter()
                .any(|b| b.name == note.to.name && b.state == link_cloud_contract::GONE)
        });
    if !gone {
        return Ok(Done::passed(status.code().unwrap_or(1)));
    }
    let agent = Name::new("agent", name);
    Err(Report::error(sentence!(
        "{} was on your box {}, which its cloud no longer has.",
        &agent,
        Name::new("box", &note.to.name)
    ))
    // Said in words, as any command about it may end here. What its
    // bucket holds isn't known here (a push from the box leaves no record
    // on this computer), so both ways are said.
    .why(prose!(
        "{} brings it back here when lnk agent backup saved it there; when only lnk storage \
         push did, only its files come back.",
        cmd!("lnk agent restore --agent {}", agent)
    ))
    .exit(Exit::Usage))
}

/// This program's `arguments` without the agent they name (`-a`,
/// `--agent`), which the box names again by its name there.
pub(super) fn without_agent(arguments: &[std::ffi::OsString]) -> Vec<std::ffi::OsString> {
    let mut kept = Vec::new();
    let mut words = arguments.iter();
    while let Some(word) = words.next() {
        let text = word.to_string_lossy();
        if text == "--" {
            kept.push(word.clone());
            kept.extend(words.cloned());
            break;
        }
        if text == "-a" || text == "--agent" {
            words.next();
        } else if !(text.starts_with("--agent=")
            || (text.starts_with("-a") && text.len() > 2 && !text.starts_with("--")))
        {
            kept.push(word.clone());
        }
    }
    kept
}

/// Agent `named`, `name@machine` naming the machine it's on: here (`here`,
/// or this computer's name or ID), or the box its note says it moved to.
/// Refused, naming where to look, when it isn't on that machine.
pub(super) fn at_machine(named: String) -> anyhow::Result<String> {
    let Some((name, machine)) = named.split_once('@') else {
        return Ok(named);
    };
    let this = link_machine::installation::installation().ok();
    let here = machine == "here"
        || this
            .as_ref()
            .is_some_and(|t| t.name == machine || t.id == machine);
    let there = moved::of_name(name)?
        .is_some_and(|note| note.to.name == machine || note.to.id.as_deref() == Some(machine));
    if !(here && Settings::path_of(name).exists() || there) {
        return Err(link_format::refused(anyhow::anyhow!(
            "no agent named {name} on {machine}: lnk agent list says where each agent is"
        )));
    }
    Ok(name.to_string())
}

/// The name of the agent `named` names: by its ID, `agent:<id>`, the agent
/// here that has it; else `named`, a name.
pub(super) fn by_id(named: &str) -> anyhow::Result<String> {
    match named.starts_with(&format!("{}:", settings::ids::KIND)) {
        true => crate::naming::name_of(named),
        false => Ok(named.to_string()),
    }
}

/// The meta an owner's namespace call carries: every conversation's work
/// or schedules, the owner's view, said only here, for `task list` with
/// --all or with no conversation named, and for `cron list` naming none,
/// which a person's command line never names; and for the browser, whose
/// pages are each conversation's, the chat `lnk agent chat send` talks in,
/// the page the owner's own chat opened.
pub(super) fn owners_view(
    command: &Command,
    path: &str,
    input: &serde_json::Value,
) -> serde_json::Value {
    let named = input.get("thread").is_some();
    if path.starts_with("browser ") && !named {
        return serde_json::json!({"link.local/thread": link_agent::chat::thread(link_agent::chat::MAIN).ok()});
    }
    match command {
        Command::TaskList(args) if args.all || !named => {
            serde_json::json!({"link.local/all": true})
        }
        Command::CronList(_) if !named => serde_json::json!({"link.local/all": true}),
        _ => serde_json::json!({}),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_command_run_on_the_box_names_its_agent_once() {
        let words = |list: &[&str]| -> Vec<std::ffi::OsString> {
            list.iter().map(|w| (*w).into()).collect()
        };
        for given in [
            &["-a", "pa@b1", "chat", "list"][..],
            &["chat", "list", "--agent", "pa"],
            &["--agent=pa", "chat", "list"],
            &["-apa", "chat", "list"],
        ] {
            assert_eq!(
                without_agent(&words(given)),
                words(&["chat", "list"]),
                "{given:?}"
            );
        }
        assert_eq!(
            without_agent(&words(&["harness", "run", "--", "env", "-a", "x"])),
            words(&["harness", "run", "--", "env", "-a", "x"])
        );
    }

    #[test]
    fn the_owners_cron_list_naming_no_chat_lists_every_chats_schedules() {
        let all = serde_json::json!({"link.local/all": true});
        let cron = Command::CronList(Default::default());
        assert_eq!(owners_view(&cron, "cron list", &serde_json::json!({})), all);
        let one = serde_json::json!({"thread": "link:qualification"});
        assert_eq!(owners_view(&cron, "cron list", &one), serde_json::json!({}));
        let read = Command::CronList(Default::default());
        assert_eq!(
            owners_view(&read, "browser read", &serde_json::json!({})),
            serde_json::json!({"link.local/thread": "link:main"})
        );
        let tasks = Command::TaskList(Default::default());
        assert_eq!(
            owners_view(&tasks, "task list", &serde_json::json!({})),
            all
        );
        assert_eq!(
            owners_view(&tasks, "task list", &one),
            serde_json::json!({})
        );
    }
}
