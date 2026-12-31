//! `lnk sandbox tool`: tools a sandboxed program calls outside.

use link_format::{
    Done, Foreign, Name, Note, Out, Report, Sentence, Table, Text, Value, WithinExt, cmd, phrase,
    prose, sentence,
};
use link_sandbox::bridges::tools;
use link_sandbox::cli::{self};
use link_sandbox_client::grants::{GRANTS, TOOL_REMOVED, Ungranted};
use link_sandbox_proxy::wire;

use super::*;

mod keeping;
use keeping::keep_from_agents;

pub(crate) fn mcp_shared(
    cli::SandboxMcpSharedArgs {
        name,
        defined,
        dir,
        runtime,
    }: cli::SandboxMcpSharedArgs,
) -> Result<Done, Report> {
    link_format::daemon::keeps_running();
    // Link's settings as its proxy was handed them: it runs with
    // that proxy's HOME, its harness's.
    let dir = match dir {
        Some(dir) => link_sandbox::bridges::shared::check_dir(&dir)?,
        None => wire::dir()?,
    };
    let settings = link_sandbox::settings::read_from(&dir)?;
    let runtime = match runtime {
        Some(runtime) => runtime,
        None => link_files::layout::Root::Runtime.try_path()?,
    };
    // The agents' keyring beside those settings: the hub ends with the
    // last agent bound.
    let keys = dir
        .ancestors()
        .find(|hidden| link_files::layout::Hidden::Sandboxes.at(hidden) == dir)
        .map(|hidden| {
            link_sandbox_binding::Keyring::at(
                &link_files::layout::Hidden::AgentCredentials.at(hidden),
            )
        });
    link_sandbox::bridges::shared::serve(
        &runtime,
        &dir,
        &name,
        &defined,
        settings.shared_idle,
        keys,
    )?;
    Ok(Done::shown())
}

/// The stored secret `variable`, for `tool`'s server, which runs outside
/// every sandbox as you: your own plain one, after your yes. Its value
/// goes in the tool's file alone, never printed and never to an agent.
fn lend(
    out: &mut Out,
    tool: &str,
    variable: &str,
    yes: bool,
) -> Result<link_secretive::Secret, Report> {
    let secret = Name::new("secret", variable);
    let listed = link_secret_contract::list().within("reading your secrets")?;
    let kept = listed
        .iter()
        .find(|l| l.kept && l.name.as_deref() == Some(variable));
    let create = cmd!("lnk secret create {}", secret.clone());
    if kept.is_none() && !link_secretive::process::names_a_secret(variable) {
        return Err(
            Report::error(sentence!("${} isn't set here.", variable.to_string()))
                .why(prose!(
                    "Set it in this shell, or give its value: --env NAME=value."
                ))
                .next(
                    cmd!(
                        "lnk sandbox tool add {} -- <command>",
                        Name::new("tool", tool)
                    ),
                    "add it with the value",
                ),
        );
    }
    let Some(kept) = kept else {
        return Err(Report::error(sentence!(
            "{} isn't set here, and no secret by that name is kept.",
            secret
        ))
        .why(prose!(
            "Keep it, which asks you for its value privately, then add the tool again."
        ))
        .next(create, "keep it, with no --internet-host"));
    };
    if let Some(sealing) = &kept.sealed {
        return Err(Report::error(sentence!(
            "{} is kept sealed for {}, so its value goes only there, never to a tool's server.",
            secret,
            Foreign::new(&sealing.host)
        ))
        .why(prose!(
            "Export it in this shell and add the tool again, or keep it plain in the sealed \
             one's place, which takes it from what was given it."
        ))
        .next(create, "keep it plain"));
    }
    let allowed = out.ask(
        link_format::Question::confirm(
            sentence!(
                "Give tool {}'s server your secret {}?",
                Name::new("tool", tool),
                secret.clone()
            ),
            false,
        )
        .why(prose!(
            "The server runs outside the sandbox, as you, and keeps its own copy until the tool \
             is removed. No agent is given the value."
        ))
        .yes(yes),
    )?;
    if !allowed {
        return Err(Report::error(sentence!(
            "Nothing changed: {} wasn't given.",
            secret
        )));
    }
    out.now(Note(sentence!(
        "Tool {} keeps its own copy of {}: add the tool again when it changes.",
        Name::new("tool", tool),
        secret.clone()
    )));
    link_secret_contract::for_you(std::slice::from_ref(&kept.id))
        .within("reading your secret")?
        .pop()
        .map(|yours| yours.value)
        .ok_or_else(|| Report::error(sentence!("{} isn't kept anymore.", secret)))
}

/// Keeps in `tool`, added again with a secret among the variables it names
/// (`named`), what else its last definition was given, and says so: a
/// secret renewed goes where the last one did. One it never had is another
/// service's, so whether it goes to an address the tool has is asked.
fn keep_given(
    out: &mut Out,
    dir: &std::path::Path,
    tool: &mut tools::Tool,
    named: &[String],
) -> Result<(), Report> {
    let name = Name::new("tool", &tool.name);
    let old = match tools::defined(dir, &tool.name) {
        Ok(Some(old)) => old,
        Ok(None) => return Ok(()),
        // Adding it again is what mends it.
        Err(err) => {
            out.block(
                Report::warning(sentence!(
                    "{}'s last definition can't be read, so none of it is kept.",
                    &name
                ))
                .cause(err),
            );
            return Ok(());
        }
    };
    let mut before = tools::renewing::before(&old, tool, named);
    if !before.renewed {
        before.given.retain(|(_, address)| address.is_some());
    }
    if before.given.is_empty() {
        return Ok(());
    }
    let given = before
        .given
        .iter()
        .map(|(variable, address)| match address {
            Some(address) => format!("{variable} ({address})"),
            None => variable.clone(),
        })
        .collect::<Vec<_>>()
        .join(", ");
    let given = Value::from(Foreign::new(&given));
    if !before.renewed {
        let secrets = Value::from(Foreign::new(&before.new.join(", ")));
        if !out.can_ask() {
            return Err(Report::error(sentence!(
                "{} has an address {} wasn't given for: {}.",
                &name,
                &secrets,
                &given
            ))
            .why(prose!(
                "Nothing changed. Add it again with the address too: --env NAME=<address> \
                 sends it there. To leave the address out, remove the tool first."
            ))
            .exit(link_format::Exit::Usage)
            .next(
                cmd!("lnk sandbox tool remove {}", name),
                "forget the address, then add it",
            ));
        }
        let there = link_format::Question::choose(
            sentence!("Where is {} for?", &secrets),
            vec![
                (given.clone(), phrase!("the address it has")),
                (
                    Value::from("The server's own"),
                    phrase!("the address is left out"),
                ),
            ],
        );
        if out.ask(there)? != 0 {
            return Ok(());
        }
    }
    for (variable, value) in &old.env {
        if before.given.iter().any(|(given, _)| given == variable) {
            tool.env.insert(
                variable.clone(),
                link_secretive::Duplicate::duplicate(value),
            );
        }
    }
    out.now(Note(sentence!("{} keeps {}.", name, given)));
    Ok(())
}

/// One of `lnk sandbox tool`'s commands, with its arguments.
pub(crate) enum ToolCommand {
    Add(cli::ToolAddArgs),
    List(cli::ToolListArgs),
    Calls(cli::ToolCallListArgs),
    Remove(cli::ToolRemoveArgs),
}

/// Refuses an agent's tool adding a program that runs outside the sandbox,
/// with the command as typed, for the owner's own terminal.
fn for_the_owner(name: &str) -> Report {
    #[expect(
        clippy::disallowed_methods,
        reason = "shown back as typed, never parsed"
    )]
    let typed: Vec<String> = std::env::args()
        .skip(1)
        .filter(|arg| arg != "--yes")
        .map(|arg| {
            let plain = !arg.is_empty()
                && arg
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-_./=:,@".contains(&b));
            match plain {
                true => arg,
                false => format!("'{}'", arg.replace('\'', r"'\''")),
            }
        })
        .collect();
    let line = format!("lnk sandbox {}", typed.join(" "));
    Report::error(sentence!(
        "Only you add a tool that runs a program, so {} wasn't saved.",
        Name::new("tool", name)
    ))
    .why(prose!(
        "Read what it runs, then type {} in your own terminal.",
        Foreign::new(&line)
    ))
    .exit(link_format::Exit::Usage)
    .next(
        cmd!(
            "lnk sandbox tool add {} -- <command>",
            Name::new("tool", name)
        ),
        "in your own terminal",
    )
}

/// `lnk sandbox tool`.
pub(crate) fn tool(out: &mut Out, command: ToolCommand) -> Result<Done, Report> {
    let dir = wire::dir()?;
    match command {
        ToolCommand::Add(cli::ToolAddArgs {
            name,
            add: allow,
            ask,
            ask_if,
            ask_if_hint,
            mut env,
            shared,
            keep_grants,
            url,
            header_file,
            yes,
            command,
        }) => {
            // Left out, every call asks.
            let ask = match ask {
                Some(cli::ToolAddArgsAsk::None) => tools::Ask::None,
                Some(cli::ToolAddArgsAsk::Others) => tools::Ask::Others,
                Some(cli::ToolAddArgsAsk::Owners) => tools::Ask::Owners,
                Some(cli::ToolAddArgsAsk::All) | None => tools::Ask::All,
            };
            if url.is_none() && link_sandbox_contract::run_by_an_agents_tool() {
                return Err(for_the_owner(&name));
            }
            let headers = match &header_file {
                Some(file) => link_secretive::read_secret(file)?,
                None => link_secretive::Secret::default(),
            };
            let command = match &url {
                Some(url) => {
                    link_sandbox::bridges::remote::check_url(url)?;
                    let lines = headers.expose().lines().filter(|l| !l.trim().is_empty());
                    for (i, header) in lines.enumerate() {
                        link_sandbox::bridges::remote::check_header(header)
                            .within(format!("line {} of --header-file", i + 1))?;
                        env.push(format!(
                            "{}{i}={header}",
                            link_sandbox::bridges::remote::HEADER_ENV
                        ));
                    }
                    let exe = link_secretive::process::program()
                        .and_then(|exe| exe.canonicalize())
                        .within("finding this program")?;
                    vec![exe.display().to_string(), "mcp-remote".into(), url.clone()]
                }
                None => command,
            };
            // Why a secret wasn't lent, as it's told.
            let mut refused = None;
            let tool = tools::Tool::here_lent(&name, command, &env, ask, allow, &mut |variable| {
                lend(out, &name, variable, yes).map_err(|report| {
                    refused = Some(report);
                    anyhow::anyhow!("{variable} wasn't given")
                })
            });
            if let Some(report) = refused {
                return Err(report);
            }
            let mut tool = tool?.asking_if(ask_if)?.hinting(ask_if_hint)?;
            tool.shared = shared;
            // Before anything is saved: what it runs, no agent can change.
            if url.is_none() {
                keep_from_agents(out, &dir, &mut tool)?;
            }
            if url.is_none() {
                keep_given(out, &dir, &mut tool, &env)?;
            }
            if !keep_grants && tools::is_another(&dir, &name)? {
                clear_left(out, &dir, &name)?;
            }
            let replaced = tools::save(&dir, &tool)?;
            out.block(Note(Sentence::adopt(&asking(&tool))));
            let tool_name = Name::new("tool", &name);
            Ok(Done::success(sentence!(
                "{} {}: {}.",
                if replaced {
                    "Replaced tool"
                } else {
                    "Added tool"
                },
                tool_name.clone(),
                Foreign::new(&tool.argv.join(" "))
            ))
            .next(
                cmd!(
                    "lnk sandbox run --commands.toolchains {} --tools.names {} -- <command>",
                    "shell",
                    tool_name.clone()
                ),
                "a sandbox calls it once it names it",
            )
            .next(
                cmd!(
                    "lnk agent permission add --tools.names {}",
                    tool_name.clone()
                ),
                "let an agent call it",
            )
            .next(
                cmd!("lnk sandbox tool-call list {}", tool_name),
                "list its calls",
            ))
        }
        ToolCommand::List(cli::ToolListArgs { json }) => {
            let all = tools::list(&dir);
            if json {
                // A line each, as its readers parse it.
                for tool in &all {
                    let addresses: std::collections::BTreeMap<&str, String> = tool
                        .env
                        .iter()
                        .filter(|(name, _)| !link_secretive::process::names_a_secret(name))
                        .filter_map(|(name, value)| {
                            let address = tools::renewing::address(name, value.expose())?;
                            Some((name.as_str(), address))
                        })
                        .collect();
                    link_actions::answer::line::<link_sandbox_contract::spec::Tool>(
                        out,
                        &serde_json::json!({
                            "name": tool.name, "argv": tool.argv, "ask": tool.ask, "allow": tool.allow,
                            "ask_if": tool.ask_if, "shared": tool.shared, "env": tool.given(),
                            "addresses": addresses, "current": tool.is_current(),
                        }),
                    )?;
                }
                return Ok(Done::shown());
            }
            let mut table = Table::new(
                ["TOOL", "COMMAND", "ASKS"],
                sentence!("There are no tools."),
            );
            for tool in &all {
                table.row([
                    Value::from(Name::new("tool", &tool.name)),
                    Value::from(Foreign::new(&tool.argv.join(" "))),
                    Value::from(asking(tool)),
                ]);
            }
            out.block(table);
            Ok(Done::shown().next(
                cmd!("lnk sandbox tool add <name> -- <command>"),
                "add a tool",
            ))
        }
        ToolCommand::Calls(cli::ToolCallListArgs { name }) => {
            let tool = tools::load(&dir, &name)?;
            let calls = runtime()
                .within("starting a runtime")?
                .block_on(tools::calls(&tool))?;
            let mut table = Table::new(
                ["CALL", "ASKS", "SERVER SAYS", "ABOUT"],
                sentence!("{} has no calls.", Name::new("tool", &name)),
            );
            for (call, hints, about) in &calls {
                let flag =
                    |k: &str| hints.get(k).and_then(serde_json::Value::as_bool) == Some(true);
                let said = match (flag("readOnlyHint"), flag("destructiveHint")) {
                    (true, _) => "says it reads",
                    (_, true) => "says it may delete",
                    _ => "",
                };
                let asks = if tool.asks(call) { "asks" } else { "allowed" };
                table.row([
                    Value::from(Foreign::new(call)),
                    Value::from(asks),
                    Value::from(said),
                    Value::from(Foreign::new(about)),
                ]);
            }
            out.block(table);
            if !calls.is_empty() {
                out.block(Text(prose!(
                    "What a server says of its calls is its own word: it never skips asking."
                )));
            }
            Ok(Done::shown())
        }
        ToolCommand::Remove(cli::ToolRemoveArgs { name }) => remove(out, &dir, &name),
    }
}

/// Takes back what an earlier tool called `name` was granted and kept, as
/// a removal that couldn't take it all leaves, or a definition that can't
/// be read: the one about to be added is another, and starts with none.
/// Never for a tool Link defines itself as an agent starts, which would
/// take it from that agent. What stays is said, and never keeps
/// a tool from being added, since one agent's file no one can read would
/// keep every other's from starting.
fn clear_left(out: &mut Out, dir: &std::path::Path, name: &str) -> anyhow::Result<()> {
    let shown = Name::new("tool", name);
    let took = ungranted(name);
    if !took.from.is_empty() {
        out.block(Note(sentence!(
            "An earlier tool {} was still granted to {}, which doesn't get this one: grant it again if it should.",
            &shown,
            took.from.join(", ")
        )));
    }
    if !took.stays.is_empty() {
        out.block(
            Report::warning(sentence!(
                "An earlier tool {}'s grants may give this one to an agent.",
                &shown
            ))
            .why(Sentence::adopt(&took.stays.join(" "))),
        );
    }
    tools::keep_left(dir, name, !took.stays.is_empty())
}

/// `lnk sandbox tool remove`: every grant of the tool taken, then the tool
/// gone, so another added under its name later starts with none, and a
/// removal cut short leaves a tool with no grant, never a grant with no
/// tool. The grants are asked for even where the tool is gone already, as
/// after a removal that couldn't take them all.
fn remove(out: &mut Out, dir: &std::path::Path, name: &str) -> Result<Done, Report> {
    link_sandbox_client::routes::check_tool_name(name)?;
    let shown = Name::new("tool", name);
    let took = ungranted(name);
    if !took.from.is_empty() {
        out.block(Note(sentence!(
            "Its grant went with it, from {}.",
            took.from.join(", ")
        )));
    }
    // Kept first: cut short after it, the tool goes with nothing said.
    tools::keep_left(dir, name, !took.stays.is_empty())?;
    let removed = tools::remove(dir, name)?;
    if !took.stays.is_empty() {
        return Err(Report::error(sentence!(
            "Tool {} is gone, but may still be granted.",
            &shown
        ))
        .why(Sentence::adopt(&took.stays.join(" ")))
        .next(
            cmd!("lnk sandbox tool remove {}", &shown),
            "take the rest back, before you add another tool by that name",
        ));
    }
    if removed {
        return Ok(Done::success(sentence!(
            "Removed tool {}: no sandbox reaches it anymore.",
            &shown
        )));
    }
    out.block(Note(sentence!(
        "There's no tool {}.",
        Name::typed("tool", name)
    )));
    Ok(Done::shown().next(
        cmd!("lnk sandbox tool list"),
        phrase!("see the tools there are"),
    ))
}

/// Tool `name` taken from what every module keeping grants granted
/// ([`TOOL_REMOVED`]): who had it, and what couldn't be taken back.
fn ungranted(name: &str) -> Ungranted {
    let mut all = Ungranted::default();
    let Some(modules) = link_core::modules::listed() else {
        all.stays
            .push("The modules that keep grants couldn't be listed.".into());
        return all;
    };
    let keepers = TOOL_REMOVED.answerers_in(&modules);
    // One that says what agents are granted keeps grants, whether or not
    // it's new enough to take one back.
    for keeper in GRANTS.answerers_in(&modules) {
        if !keepers.iter().any(|asked| asked.module == keeper.module) {
            all.stays.push(format!(
                "The {} module here is too old to take it back: lnk upgrade brings the new one.",
                keeper.module
            ));
        }
    }
    for keeper in keepers {
        let asked = keeper.reply(
            &TOOL_REMOVED,
            &name.to_string(),
            std::process::Stdio::piped(),
        );
        match asked {
            Ok(took) => {
                all.from.extend(took.from);
                all.stays.extend(took.stays);
            }
            Err(err) => all.stays.push(format!(
                "The {} module couldn't take it back: {}",
                keeper.module,
                link_format::clean(&format!("{err:#}"))
            )),
        }
    }
    all
}

/// Which of `tool`'s calls ask, in a line.
pub(crate) fn asking(tool: &tools::Tool) -> String {
    let said = match (tool.ask, tool.allow.as_slice()) {
        (tools::Ask::None, _) => return "No call asks you (--ask none).".into(),
        (tools::Ask::Others | tools::Ask::Owners, _) => {
            return "A call asks you once someone else may have told the agent to make it.".into();
        }
        (tools::Ask::All, []) => "Every call asks you first.".to_string(),
        (tools::Ask::All, allowed) => {
            format!("Every call asks you first but {}.", allowed.join(", "))
        }
    };
    match tool.ask_if.as_slice() {
        [] => said,
        by => format!(
            "{said} Asked whatever that says, unless given false: {}.",
            by.join(", ")
        ),
    }
}
