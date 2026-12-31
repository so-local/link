//! `lnk agent tool`: which of Link's tools an agent has, giving it one
//! and taking one away; and the choice of them at its first start, so a
//! tool is found on the command line, not only in the docs.

use std::io::IsTerminal;

use link_agent::sandbox_file::{self, Sandbox};
use link_agent::settings::{self, Settings};
use link_format::{
    Done, Exit, Foreign, Name, Note, Out, Path, Prose, Question, Report, Sentence, Table, Value,
    WithinExt, cmd, prose, sentence, states,
};
use link_secretive::Secret;

use crate::{memory, run_file, screens};
mod granting;
mod setup;
mod web;
use granting::{given, taken};

/// What a tool command did: whether it changed what the agent has, so
/// that it restarts with it, and how it ended.
pub type Changed = (bool, Done);

states! {
    /// A tool of Link's, for an agent.
    enum ToolState {
        On("on") => Good,
        Off("off") => Quiet,
    }
}

/// One of Link's tools, as `lnk agent tool list` and the first start
/// offer it.
struct Offered {
    name: &'static str,
    about: &'static str,
    /// What it needs, said beside it.
    needs: &'static str,
    /// Whether its switch lives in the spec rather than the first-start picker.
    built_in: bool,
    /// The one OS it runs on, as `std::env::consts::OS` names it; none for
    /// any.
    only_on: Option<&'static str>,
}

/// What Link MCP does, said wherever it's chosen or listed: whoever has it
/// is an administrator of this installation.
pub(crate) const MCP_ABOUT: &str = "Runs any lnk command as you, outside its sandbox, without \
                                    asking you while only you talk to it";

const OFFERED: [Offered; 10] = [
    Offered {
        name: "mcp",
        about: MCP_ABOUT,
        needs: "",
        built_in: true,
        only_on: None,
    },
    Offered {
        name: "memory",
        about: "Search over its files and conversations",
        needs: "",
        built_in: false,
        only_on: None,
    },
    Offered {
        name: "notepad",
        about: "Notes it keeps for itself, in its instructions at every message",
        needs: "",
        built_in: true,
        only_on: None,
    },
    Offered {
        name: "web",
        about: "Pages fetched for it, and a web search",
        needs: "search needs a Brave Search or Tavily key",
        built_in: false,
        only_on: None,
    },
    Offered {
        name: "browser",
        about: "A browser of its own: pages opened, clicked, typed into and seen",
        needs: "Chromium or Google Chrome on this computer",
        built_in: false,
        only_on: None,
    },
    Offered {
        name: "desktop",
        about: "A desktop of its own, seen and worked: the programs it runs show there",
        needs: "Linux, with Xvfb",
        built_in: false,
        only_on: Some("linux"),
    },
    Offered {
        name: "scheduler",
        about: "Subagents, schedules, and messages from others",
        needs: "",
        built_in: true,
        only_on: None,
    },
    Offered {
        name: "run",
        about: "Programs it runs, each in a sandbox of its own",
        needs: "",
        built_in: true,
        only_on: None,
    },
    Offered {
        name: "file",
        about: "Reading and changing its files",
        needs: "",
        built_in: true,
        only_on: None,
    },
    Offered {
        name: "code",
        about: "Its project's language servers: problems, definitions, references",
        needs: "a language server its sandbox file allows",
        built_in: true,
        only_on: None,
    },
];

/// Whether `name` is one of Link's tools, which `lnk agent tool add`
/// gives, rather than one of your own.
pub(crate) fn offered(name: &str) -> bool {
    OFFERED.iter().any(|offered| offered.name == name)
}

/// The modules of the tools agent `settings`'s spec turns on (`scheduler`,
/// `run`, `file`, `code`, `notepad` and `mcp`), which its start serves: what a start
/// installs together, before it needs them one at a time.
pub(crate) fn spec_modules(settings: &Settings) -> Vec<&'static str> {
    let Ok(spec) = settings.spec() else {
        return Vec::new();
    };
    [
        ("scheduler", crate::scheduler::MODULE),
        ("run", run_file::RUN),
        ("file", run_file::FILE),
        ("code", run_file::CODE),
        ("notepad", crate::notepad::MODULE),
        ("mcp", crate::mcp_tool::MODULE),
    ]
    .into_iter()
    .filter(|(tool, _)| spec.tool(tool).enabled == Some(true))
    .map(|(_, module)| module)
    .collect()
}

/// Whether agent `settings`'s `spec`, with its `sandbox` file, has `name`,
/// one of Link's tools that a spec switches, on now. A screen is on until
/// its spec says otherwise: whether it has one is its definition's to say.
pub(crate) fn switched_on(
    settings: &Settings,
    spec: &link_agent_spec::Resolved,
    sandbox: &sandbox_file::Sandbox,
    name: &str,
) -> bool {
    let enabled = spec.tool(name).enabled;
    match name {
        "browser" | "desktop" => enabled != Some(false),
        // Run's calls run in a shell: without one its sandbox file
        // allows, a start hands no run, so the agent hasn't it.
        "run" => enabled == Some(true) && run_file::shell_allowed(settings, sandbox),
        _ => enabled == Some(true),
    }
}

/// Whether agent `settings` has tool `name` now.
pub(crate) fn has(settings: &Settings, name: &str) -> bool {
    match name {
        "memory" => settings.memory.is_some(),
        "scheduler" | "run" | "file" | "code" | "mcp" | "notepad" => {
            settings.spec().is_ok_and(|spec| {
                switched_on(settings, &spec, &sandbox_file::of(&settings.name), name)
            })
        }
        // Defined, and runnable here: a desktop on a Mac is off.
        "browser" | "desktop" => screens::on_here(name, run_file::tool(settings, name).is_some()),
        // Named in its sandbox file, and defined on this machine: a tool
        // named but never defined here is one a start leaves out.
        other => {
            settings
                .tools_of(settings.harness())
                .iter()
                .any(|t| t == other)
                && crate::confine::defined_tools().is_ok_and(|d| d.iter().any(|t| t == other))
        }
    }
}

/// Whether agent `settings` has tool `name`, and hasn't started since it
/// was given, or since its sandbox file was given what the tool opens now:
/// its next start is what defines it, so what runs now goes on without it.
/// False for a tool no start of it would serve, and for one that leaves no
/// record of being served (memory, web and your own).
fn waits_for_restart(settings: &Settings, name: &str) -> anyhow::Result<bool> {
    let contract = link_agent::adapter::Adapter::find(settings.harness())?.contract()?;
    let missing = match name {
        "run" | "file" | "code" => {
            contract.folders && settings.sandbox && !run_file::has_its_grants(settings, name)?
        }
        "notepad" => {
            sandbox_file::of(&settings.name).folders().writes_notes()
                && run_file::tool(settings, name).is_none()
        }
        "scheduler" => contract.from && crate::scheduler::tool(settings).is_none(),
        "mcp" => match crate::mcp_tool::handed(settings, &settings.spec()?) {
            Some((_, tool)) => !crate::confine::defined_tools()?.contains(&tool),
            None => false,
        },
        _ => false,
    };
    Ok(missing && has(settings, name))
}

/// What a start says of agent `settings`'s run, where its spec turns run
/// on and the start serves it (`served`: in its sandbox, for a harness
/// keeping to its folders), but its sandbox file allows no shell for
/// run's calls to run in: the agent starts without it.
pub fn run_without_shell(settings: &Settings, served: bool) -> Option<Report> {
    let on = settings
        .spec()
        .is_ok_and(|spec| spec.tool("run").enabled == Some(true));
    if !served || !on || run_file::shell_allowed(settings, &sandbox_file::of(&settings.name)) {
        return None;
    }
    Some(
        Report::warning(sentence!(
            "Tool {} is on, but its sandbox file allows no shell for its commands to run in, so your agent starts without it.",
            Name::new("tool", "run")
        ))
        .next(
            cmd!(
                "lnk agent permission add --agent {} --commands.toolchains shell",
                Name::new("agent", &settings.name)
            ),
            "allow a shell",
        ),
    )
}

/// Link's tools agent `settings`'s sandbox file names that this machine
/// hasn't defined yet, such as web on a machine its archive was just
/// imported to: defined by its start, as `lnk agent tool add` defines
/// them, so it starts with what it names. One that can't be is said
/// once, and the agent starts without it.
pub fn provide(out: &mut Out, settings: &Settings) -> Result<(), Report> {
    let named = settings.tools_of(settings.harness());
    if !named.iter().any(|t| t == "web") {
        return Ok(());
    }
    if crate::confine::defined_tools()?.iter().any(|t| t == "web") {
        return Ok(());
    }
    if let Err(refused) = define_web(out) {
        crate::confine::say_gone_once(
            Report::warning(sentence!(
                "Tool {} isn't added on this machine, so your agent starts without it.",
                Name::new("tool", "web")
            ))
            .why(Sentence::adopt(&refused.headline.to_string()))
            .next(
                cmd!(
                    "lnk agent tool add {} --agent {}",
                    Name::new("tool", "web"),
                    Name::new("agent", &settings.name)
                ),
                "add it",
            ),
            "web",
            &settings.name,
        );
    }
    Ok(())
}

/// What a team's start does, before any member starts, about Link's
/// tools its members' sandbox files name that this machine hasn't
/// defined, such as web for a team just imported: asked once, in a
/// terminal, whether they get it. Given, it's defined once for them all,
/// as [`provide`] defines it for one; declined, it's taken out of each
/// member's sandbox file, so nothing warns of it again. Each tool that
/// couldn't be defined, with the members that start without it.
pub(crate) fn provide_team(
    out: &mut Out,
    members: &mut [Settings],
) -> Result<crate::confine::LeftOut, Report> {
    let mut left_out = crate::confine::LeftOut::new();
    let naming: Vec<String> = members
        .iter()
        .filter(|m| m.tools_of(m.harness()).iter().any(|t| t == "web"))
        .map(|m| m.name.clone())
        .collect();
    if naming.is_empty() || crate::confine::defined_tools()?.iter().any(|t| t == "web") {
        return Ok(left_out);
    }
    if may_ask() {
        let web = OFFERED
            .iter()
            .find(|o| o.name == "web")
            .within("Link's web tool")?;
        let give = Question::confirm(
            sentence!(
                "Give your agents the {} tool: {} ({})?",
                Name::new("tool", web.name),
                web.about,
                web.needs
            ),
            true,
        )
        .why(prose!(
            "{} name it in their sandbox files, and No starts them without it.",
            Value::List(
                naming
                    .iter()
                    .map(|n| Name::new("agent", n).into())
                    .collect()
            )
        ));
        if !out.ask(give)? {
            for agent in members.iter_mut().filter(|m| naming.contains(&m.name)) {
                taken(agent, "web")?;
            }
            return Ok(left_out);
        }
    }
    if define_web(out).is_err() {
        left_out.insert("web".into(), naming);
    }
    Ok(left_out)
}

/// `lnk agent tool list`.
pub fn list(out: &mut Out, settings: &Settings) -> Result<Done, Report> {
    let harness = settings.harness();
    let mut table = Table::new(
        ["Tool", "State", "What it does"],
        sentence!("There are no tools."),
    );
    for offered in &OFFERED {
        let state: Value = match has(settings, offered.name) {
            true => ToolState::On.into(),
            false => ToolState::Off.into(),
        };
        let about = match offered.needs {
            "" => offered.about.to_string(),
            needs => format!("{} ({needs})", offered.about),
        };
        table.row([Value::from(offered.name), state, Value::from(about)]);
    }
    // Tools of your own (`lnk sandbox tool add`) it may call.
    for tool in settings.tools_of(harness) {
        if !OFFERED.iter().any(|o| o.name == tool) {
            table.row([
                Name::new("tool", &tool).into(),
                ToolState::On.into(),
                Value::from("Yours"),
            ]);
        }
    }
    out.block(table);
    Ok(Done::shown()
        .next(cmd!("lnk agent tool add <tool>"), "give it one")
        .next(cmd!("lnk agent tool remove <tool>"), "take one away")
        .next(
            cmd!("lnk sandbox tool add <name> -- <command>"),
            "make your own MCP server, then add it here by its name",
        ))
}

/// `lnk agent tool add <tool>`: whether it changed what the agent has.
pub fn add(
    out: &mut Out,
    settings: &mut Settings,
    tool: &str,
    yes: bool,
) -> Result<Changed, Report> {
    match tool {
        "memory" => memory::start_engine(out, settings, None),
        "web" => add_web(out, settings),
        "browser" | "desktop" => add_screen(settings, tool),
        "scheduler" | "run" | "file" | "code" | "mcp" | "notepad" => {
            set_builtin(out, settings, tool, true, yes)
        }
        other => allow(settings, other),
    }
}

/// `lnk agent tool remove <tool>`: whether it changed what the agent has.
pub fn remove(out: &mut Out, settings: &mut Settings, tool: &str) -> Result<Changed, Report> {
    let agent = Name::new("agent", &settings.name);
    match tool {
        "memory" => memory::off(out, settings),
        "browser" | "desktop" => {
            let take = |settings: &mut Settings| -> anyhow::Result<bool> {
                let had = screens::remove(settings, tool);
                // A spec that gave it is changed too, so a start doesn't again.
                Ok(settings.set_tool_enabled(tool, false)? || had)
            };
            Ok(match settings.losing_if(has(settings, tool), take)? {
                true => (
                    true,
                    Done::success(sentence!(
                        "{} has no {} now.",
                        &agent,
                        Name::new("tool", tool)
                    )),
                ),
                false => {
                    out.block(Note(sentence!(
                        "{} has no {}.",
                        &agent,
                        Name::new("tool", tool)
                    )));
                    (false, Done::shown())
                }
            })
        }
        "scheduler" | "run" | "file" | "code" | "mcp" | "notepad" => settings
            .losing_if(has(settings, tool), |settings| {
                set_builtin(out, settings, tool, false, false)
            }),
        other => {
            let name = settings.name.clone();
            if !taken(settings, other)? {
                let tool = Name::new("tool", other);
                out.block(Note(sentence!("{} doesn't have {}.", &agent, &tool)));
                return Ok((false, Done::shown()));
            }
            Ok((true, removed_tool(&name, other, &sandbox_file::path(&name))))
        }
    }
}

fn removed_tool(agent: &str, tool: &str, grant: &std::path::Path) -> Done {
    let tool = Name::new("tool", tool);
    Done::success(sentence!(
        "{} can't call {} anymore.",
        Name::new("agent", agent),
        &tool
    ))
    .changed("Taken from its sandbox file", Path::new(grant))
    .next(
        cmd!("lnk sandbox tool remove {}", &tool),
        "remove it for your other agents too",
    )
}

fn set_builtin(
    out: &mut Out,
    settings: &Settings,
    tool: &str,
    enabled: bool,
    yes: bool,
) -> Result<Changed, Report> {
    let granted = if enabled {
        let granted = match setup::prepare(out, settings, tool, yes)? {
            setup::Prepared::Cancelled => return Ok((false, Done::shown())),
            setup::Prepared::Unchanged => false,
            setup::Prepared::Changed => true,
        };
        // Before the spec turns it on, so the restart finds it.
        setup::install(tool)?;
        granted
    } else {
        false
    };
    let changed = settings.set_tool_enabled(tool, enabled)?;
    let state = match enabled {
        true => ToolState::On,
        false => ToolState::Off,
    };
    let mut done = Done::success(sentence!(
        "{}: {} is {}.",
        Name::new("agent", &settings.name),
        Name::new("tool", tool),
        Value::from(state)
    ));
    if enabled && tool == "mcp" {
        out.block(Report::warning(sentence!("{}.", MCP_ABOUT.to_string())));
    }
    if changed {
        done = done.changed(
            "Written to its spec",
            Path::new(Settings::path_of(&settings.name)),
        );
    }
    if granted {
        done = done.changed(
            "Sandbox access saved in",
            Path::new(sandbox_file::path(&settings.name)),
        );
    }
    // Given before, and its restart never answered: offered it again.
    let waits = enabled && !changed && !granted && waits_for_restart(settings, tool)?;
    Ok((changed || granted || waits, done))
}

/// `[tools] names = [tool]`.
fn tool_spec(tool: &str) -> link_sandbox_client::Spec {
    link_sandbox_client::Spec {
        tools: Some(link_sandbox_contract::spec::Tools {
            names: Some(vec![tool.to_string()]),
            ..Default::default()
        }),
        ..Default::default()
    }
}

/// A tool `lnk sandbox tool add` made, allowed for the agent.
fn allow(settings: &mut Settings, tool: &str) -> Result<Changed, Report> {
    sandbox_file::check_tool(tool)?;
    let shown = Name::new("tool", tool);
    if !crate::confine::defined_tools()?.iter().any(|t| t == tool) {
        return Err(unknown_tool(tool));
    }
    let agent = settings.name.clone();
    if !given(settings, tool)? {
        return Ok((
            false,
            Done::success(sentence!(
                "{} has {} already.",
                Name::new("agent", &agent),
                &shown
            )),
        ));
    }
    Ok((
        true,
        Done::success(sentence!(
            "{} has {} now.",
            Name::new("agent", &agent),
            &shown
        ))
        .changed(
            "Written to its sandbox file",
            Path::new(sandbox_file::path(&agent)),
        ),
    ))
}

fn unknown_tool(tool: &str) -> Report {
    let shown = Name::new("tool", tool);
    Report::error(sentence!("There is no tool {}.", &shown))
        .why(prose!(
            "Link's are {}.",
            Value::List(OFFERED.iter().map(|o| Value::from(o.name)).collect())
        ))
        .exit(Exit::Usage)
        .next(cmd!("lnk agent tool list"), "see them")
        .next(
            cmd!("lnk sandbox tool add {} -- <command>", &shown),
            "make one of your own",
        )
}

/// Link Web: its module installed, defined with a search key if one is
/// given (from its variable, or asked for), and allowed for the agent.
fn add_web(out: &mut Out, settings: &mut Settings) -> Result<Changed, Report> {
    let (key, searched) = define_web(out)?;
    let agent = settings.name.clone();
    let had = !given(settings, "web")?;
    let (search, offer_search) = web_search(key, searched);
    Ok((
        !had || key.is_some(),
        added_web(&agent, search, &sandbox_file::path(&agent), offer_search),
    ))
}

/// Link Web defined on this machine: its module installed, and defined
/// with a search key if one is given (from its variable, or asked for in
/// a terminal), keeping what a definition already had. The key's
/// variable when one was given, and whether it searched before.
fn define_web(out: &mut Out) -> Result<(Option<&'static str>, bool), Report> {
    let program = link_core::modules::add("web-tool", "Link Web")?;
    let tools = crate::defined::list_tools()?;
    let had_web = tools.iter().find(|t| t.name == "web");
    let defined = had_web.is_some();
    // What it had: whether it searched, and its own arguments (the
    // private hosts it may reach), carried over to a new definition.
    let searched = had_web
        .as_ref()
        .is_some_and(|t| t.allow.iter().any(|call| call == "search"));
    let address = had_web
        .as_ref()
        .and_then(|t| t.addresses.get(web::SEARCH_URL))
        .cloned();
    let carried = match had_web {
        Some(tool) => served(&tool.argv).map_err(|refused| {
            Report::error(sentence!("Web's definition isn't a serve line Link reads.")).why(
                Sentence::adopt(&link_format::clean(refused.to_string().trim())),
            )
        })?,
        None => link_web_tool_contract::WebToolServeArgs {
            private_host: Vec::new(),
        },
    };
    let key = search_key(out, searched, address.as_deref())?;
    // Defined again only with a new key, or for the first time: adding it
    // again without its key would drop the search it had.
    if key.is_some() || !defined {
        web::define(out, &program, key.as_ref(), carried.argv())?;
        crate::defined::forget_listed();
    }
    Ok((key.map(|(var, _)| var), searched))
}

/// What adding Web says of its search, and whether it offers a key:
/// by the variable of the key given (`key`), else by whether its
/// definition already searched (`searched`).
fn web_search(key: Option<&str>, searched: bool) -> (&'static str, bool) {
    match key {
        Some("TAVILY_API_KEY") => ("it searches with your Tavily key", false),
        Some(_) => ("it searches with your Brave Search key", false),
        None if searched => ("it searches as it did", false),
        None => ("it fetches pages without search", true),
    }
}

/// The `serve` line of Web's definition `argv`, from its program on,
/// read by the contract's own table: what a new definition keeps, such
/// as its private hosts.
fn served(
    argv: &[String],
) -> Result<link_web_tool_contract::WebToolServeArgs, link_actions::cli::Error> {
    let at = argv
        .iter()
        .position(|arg| arg == "serve")
        .unwrap_or(argv.len());
    link_web_tool_contract::WebToolServeArgs::from_argv(&argv[at..])
}

fn added_web(agent: &str, search: &str, grant: &std::path::Path, offer_search: bool) -> Done {
    let mut done = Done::success(sentence!(
        "{} has Web: {}.",
        Name::new("agent", agent),
        search
    ))
    .changed("Its grant is in", Path::new(grant))
    .next(
        cmd!("lnk sandbox tool list"),
        "see the tool, with its key outside your agent",
    );
    if offer_search {
        done = done.next(
            cmd!("lnk agent tool add web"),
            "add it again with a key, for search",
        );
    }
    done
}

/// A screen, Link browser or Link desktop: its module installed, and
/// defined for the agent alone.
fn add_screen(settings: &mut Settings, tool: &str) -> Result<Changed, Report> {
    let agent = Name::new("agent", &settings.name);
    if !screens::runs_here(tool) {
        return Err(no_desktop(&agent));
    }
    let added = screens::add(settings, tool).map_err(|why| {
        match why.downcast_ref::<screens::NoBrowser>() {
            Some(none) => no_browser(&agent, none),
            None => Report::from(why),
        }
    })?;
    // Its spec says it, so a start gives it again wherever the agent goes.
    let switched = settings.set_tool_enabled(tool, true)?;
    if !added && !switched {
        return Ok((
            false,
            Done::success(sentence!(
                "{} has a {} already.",
                &agent,
                Name::new("tool", tool)
            )),
        ));
    }
    let (has, kept) = match tool {
        "desktop" => (
            "a desktop: it sees and works it, and the programs it runs show there",
            "Its display takes only programs with its cookie, kept in",
        ),
        _ => (
            "a browser: it opens, reads, clicks and sees pages",
            "It runs in a sandbox of its own, reaching the internet only, and keeps its sign-ins in",
        ),
    };
    let dir = match tool {
        "desktop" => screens::desktop_dir(settings),
        _ => screens::profile(settings),
    };
    let mut done =
        Done::success(sentence!("{} has {}.", &agent, has)).changed(kept, Path::new(dir));
    if switched {
        done = done.changed(
            "Written to its spec",
            Path::new(Settings::path_of(&settings.name)),
        );
    }
    Ok((true, done))
}

/// Why `agent` can't have a desktop on a computer that isn't Linux.
fn no_desktop(agent: &Name) -> Report {
    Report::error(sentence!("Couldn't give {} a desktop.", agent))
        .why(prose!(
            "Its desktop is a virtual screen, made by Linux's Xvfb, and this computer isn't Linux."
        ))
        .next(
            cmd!("lnk agent tool list"),
            "see the tools it can have here",
        )
        .next(
            cmd!("lnk agent move"),
            "move it to a Linux machine, where it can",
        )
}

fn no_browser(agent: &Name, why: &screens::NoBrowser) -> Report {
    Report::error(sentence!("Couldn't give {} a browser.", agent))
        .why(Prose::from(Sentence::adopt(&format!("{why}."))))
        .next(
            cmd!(
                "lnk agent start --agent {} --tool.browser.enabled true",
                agent
            ),
            "start it with its browser once that's done",
        )
}

/// What the question for Web's search key says, for a tool that has
/// one already (`searches`) or not, and where a key goes if it searches at
/// an `address` of its own.
fn search_why(searches: bool, address: Option<&str>) -> Prose {
    if let Some(address) = address {
        return prose!(
            "Web searches at an address of its own, {}. A new key for the same service goes \
             there, and for another you're asked first. No changes nothing.",
            Value::from(Foreign::new(address))
        );
    }
    match searches {
        true => prose!(
            "Web fetches pages for free. To search too, it needs a key from Brave Search \
             (https://brave.com/search/api) or Tavily (https://tavily.com). No keeps the one it has."
        ),
        false => prose!(
            "Web fetches pages for free. To search too, it needs a key from Brave Search \
             (https://brave.com/search/api) or Tavily (https://tavily.com). No gives it pages only."
        ),
    }
}

/// A search key for Link Web, with its variable: from the environment,
/// else asked for in a terminal. None for fetch only, or to keep the key
/// the tool searches with (`searches`). Where Web has an `address` of its
/// own, where the key goes is said first.
fn search_key(
    out: &mut Out,
    searches: bool,
    address: Option<&str>,
) -> Result<Option<(&'static str, Secret)>, Report> {
    for (var, _) in web::SEARCH_KEYS {
        let key = Secret::from_env(var).map(|k| k.expose_map(|k| k.trim().to_string()));
        if let Some(key) = key.filter(|k| !k.is_empty()) {
            return Ok(Some((var, key)));
        }
    }
    if !std::io::stdin().is_terminal() {
        return Ok(None);
    }
    let why = search_why(searches, address);
    let wants = Question::confirm(sentence!("Give Web a search key?"), false).why(why);
    if !out.ask(wants)? {
        return Ok(None);
    }
    let key = out
        .ask(Question::hidden(sentence!("What is the search key?")))?
        .expose_map(|k| k.trim().to_string());
    Ok(match key.expose().as_str() {
        k if k.starts_with("tvly-") => Some(("TAVILY_API_KEY", key)),
        _ => Some(("BRAVE_API_KEY", key)),
    })
}

/// The tools a start on `os` offers: those Link Harness doesn't have built
/// in, the agent doesn't already have (`has`), and that run there.
fn to_offer(os: &str, has: impl Fn(&str) -> bool) -> Vec<&'static Offered> {
    OFFERED
        .iter()
        .filter(|o| !o.built_in && !has(o.name) && o.only_on.is_none_or(|only| only == os))
        .collect()
}

/// At an agent's first start, in a terminal: which of Link's tools it
/// gets, memory picked unless you say otherwise. Each one's failure is
/// said and skipped: the agent still starts.
pub fn pick(out: &mut Out, settings: &mut Settings) -> Result<(), Report> {
    let picks = to_offer(std::env::consts::OS, |tool| has(settings, tool));
    // Link Harness's own, those its spec leaves on.
    let built_in: Vec<&str> = match settings.harness() == settings::DEFAULT_HARNESS {
        true => {
            let spec = settings.spec()?;
            OFFERED
                .iter()
                .filter(|o| o.built_in && spec.tool(o.name).enabled == Some(true))
                .map(|o| o.name)
                .collect()
        }
        false => Vec::new(),
    };
    if !built_in.is_empty() {
        out.block(Note(sentence!(
            "Tools already on: {}.",
            Value::List(built_in.iter().map(|b| Value::from(*b)).collect())
        )));
    }
    let mut chosen = Vec::new();
    for (i, offered) in picks.iter().enumerate() {
        let needs = match offered.needs {
            "" => Value::from(""),
            needs => Value::from(format!(" ({needs})")),
        };
        // Memory unless you say otherwise.
        let give = Question::confirm(
            sentence!(
                "Give your agent the {} tool: {}{}?",
                Name::new("tool", offered.name),
                offered.about,
                needs
            ),
            i == 0,
        );
        if out.ask(give)? {
            chosen.push(offered.name);
        }
    }
    if chosen.is_empty() {
        out.block(Note(sentence!(
            "{} adds one later.",
            cmd!("lnk agent tool add <tool>")
        )));
    }
    for tool in chosen {
        if let Err(err) = add(out, settings, tool, false) {
            out.block(
                Report::warning(sentence!("{} wasn't added.", Name::new("tool", tool)))
                    .why(Sentence::adopt(&err.headline.to_string()))
                    .next(
                        cmd!("lnk agent tool add {}", Name::new("tool", tool)),
                        "try again",
                    ),
            );
        }
    }
    Ok(())
}

/// What a start does about Link's tools agent `settings` doesn't have:
/// asks once, in a terminal ([`pick`]), remembering it asked whatever
/// the answer; without one, says once, at its `first` start, what adds
/// them, which isn't an answer, so a later start in a terminal asks.
pub fn offer(out: &mut Out, settings: &mut Settings, first: bool) -> Result<(), Report> {
    let picks = to_offer(std::env::consts::OS, |tool| has(settings, tool));
    match offering(settings.tools_offered, picks.is_empty(), first, may_ask()) {
        Offer::Ask => {
            pick(out, settings)?;
            settings.tools_offered = true;
        }
        Offer::Say => {
            let names: Vec<Value> = picks.iter().map(|o| Value::from(o.name)).collect();
            out.block(Note(sentence!(
                "Your agent can also have {}, and {} adds one.",
                Value::List(names),
                cmd!("lnk agent tool add <tool>")
            )));
        }
        Offer::Nothing => {}
    }
    Ok(())
}

#[derive(Debug, PartialEq)]
enum Offer {
    Ask,
    Say,
    Nothing,
}

/// [`offer`]'s choice: asked once if it can be, else said at the first
/// start, else nothing.
fn offering(offered: bool, none_left: bool, first: bool, may_ask: bool) -> Offer {
    match (offered || none_left, may_ask, first) {
        (true, ..) => Offer::Nothing,
        (false, true, _) => Offer::Ask,
        (false, false, true) => Offer::Say,
        (false, false, false) => Offer::Nothing,
    }
}

/// Whether a first start may ask which tools: in a terminal, and not
/// told yes to everything (`--yes`, a script).
pub fn may_ask() -> bool {
    std::io::stdin().is_terminal()
        && !crate::permissions::YES.load(std::sync::atomic::Ordering::Relaxed)
}

#[cfg(test)]
mod tests;
