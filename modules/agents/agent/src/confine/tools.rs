//! Which tools a harness is handed and the addresses it receives for them.
use super::*;
use crate::{memory, run_file, screens};

/// The names of the tools defined on this machine.
pub(crate) fn defined_tools() -> anyhow::Result<Vec<String>> {
    let tools = crate::defined::list_tools()?;
    Ok(tools.iter().map(|tool| tool.name.clone()).collect())
}

/// Of harness `name`'s tools, those still defined: one removed since
/// (`lnk sandbox tool remove`) is left out, said once, rather than keep
/// the agent from starting.
///
/// Its memory's tool too (`lnk agent memory`), whichever harness runs it.
pub(crate) fn tools_for(settings: &Settings, name: &str) -> Vec<String> {
    let named = settings.tools_of(name);
    let own = own_tools(settings);
    if named.is_empty() && own.is_empty() {
        return named;
    }
    let Ok(defined) = defined_tools() else {
        return Vec::new();
    };
    let (mut kept, gone): (Vec<String>, Vec<String>) =
        named.into_iter().partition(|t| defined.contains(t));
    // A tool of Link's own whose module isn't here (taken off this
    // machine, or never brought to it by a move) installed again, as a
    // start installs its other tools' modules: left out, said once, only
    // when that fails.
    kept.retain(|tool| match served_by(tool) {
        Some(module) if link_core::find_module(module).is_none() => {
            match crate::run_file::program(module) {
                Ok(_) => true,
                Err(err) => {
                    say_gone_once(
                        Report::warning(sentence!(
                            "Tool {}'s module isn't installed here, so your agent starts without it.",
                            Name::new("tool", tool.as_str())
                        ))
                        .why(link_format::Sentence::adopt(&format!("{err:#}")))
                        .next(
                            cmd!("lnk module add {}", Name::new("module", module)),
                            "install it",
                        ),
                        tool,
                        &settings.name,
                    );
                    false
                }
            }
        }
        _ => true,
    });
    for tool in gone {
        say_gone_once(gone_tool(settings, name, &tool), &tool, &settings.name);
    }
    for tool in own {
        if defined.contains(&tool) && !kept.contains(&tool) {
            kept.push(tool);
        }
    }
    kept
}

/// The module serving `tool`, one of Link's defined as a sandbox tool
/// whose server is that module's program.
fn served_by(tool: &str) -> Option<&'static str> {
    match tool {
        "web" => Some("web-tool"),
        "browser" => Some("browser-tool"),
        "desktop" => Some("desktop-tool"),
        "memory" => Some("memory-tool"),
        _ => None,
    }
}

/// The tools this process said are left out: a start sets its sandbox up
/// more than once, and says each once.
static SAID_GONE: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

/// Says `report` of `tool`, left out of agent `agent`'s start, unless
/// this process said one of it already. While a team starts
/// ([`gather_left_out`]), it's kept for the team to say once, with every
/// member it applies to, instead.
pub(crate) fn say_gone_once(report: Report, tool: &str, agent: &str) {
    if let Ok(mut gathered) = LEFT_OUT.lock()
        && let Some(gathered) = gathered.as_mut()
    {
        keep_left_out(gathered, tool, agent);
        return;
    }
    if let Ok(mut said) = SAID_GONE.lock() {
        if said.iter().any(|t| t == tool) {
            return;
        }
        said.push(tool.to_string());
    }
    aside(report);
}

/// The tools left out of team members' starts, each with the members
/// that start without it: gathered while a team starts, and said once
/// after its last member, never once a member. None while no team starts.
static LEFT_OUT: std::sync::Mutex<Option<LeftOut>> = std::sync::Mutex::new(None);

/// Each tool left out, with the agents that start without it, in the
/// order they started.
pub(crate) type LeftOut = std::collections::BTreeMap<String, Vec<String>>;

/// From now until [`left_out`], what [`say_gone_once`] would say is kept
/// instead: a team's members start, and the team says it once.
pub(crate) fn gather_left_out() {
    if let Ok(mut gathered) = LEFT_OUT.lock() {
        *gathered = Some(LeftOut::new());
    }
}

/// What was left out since [`gather_left_out`], which ends the gathering.
pub(crate) fn left_out() -> LeftOut {
    LEFT_OUT
        .lock()
        .ok()
        .and_then(|mut gathered| gathered.take())
        .unwrap_or_default()
}

/// Notes `agent` starting without `tool` in `gathered`, once.
fn keep_left_out(gathered: &mut LeftOut, tool: &str, agent: &str) {
    let agents = gathered.entry(tool.to_string()).or_default();
    if !agents.iter().any(|a| a == agent) {
        agents.push(agent.to_string());
    }
}

/// What's said of `tool`, named for harness `name` but not defined
/// here. One of Link's (`lnk agent tool add`), such as web on a machine an
/// agent was just imported to, was never added here: adding it is the
/// step. A tool of your own was removed since: forgetting it is.
fn gone_tool(settings: &Settings, name: &str, tool: &str) -> Report {
    if let Some(why) = crate::defined::unread(tool) {
        let shown = Name::new("tool", tool);
        let report = Report::warning(sentence!(
            "Tool {} can't be read, so your agent starts without it.",
            &shown
        ))
        .why(link_format::Sentence::adopt(&link_format::clean(&why)));
        return match crate::tools::offered(tool) {
            true => report.next(
                cmd!(
                    "lnk agent tool add {} --agent {}",
                    &shown,
                    Name::new("agent", &settings.name)
                ),
                "add it again",
            ),
            false => report.next(
                cmd!("lnk sandbox tool add {} -- <command>", &shown),
                "add it again",
            ),
        };
    }
    if crate::tools::offered(tool) {
        let shown = Name::new("tool", tool);
        return Report::warning(sentence!(
            "Tool {} isn't added on this machine, so your agent starts without it.",
            &shown
        ))
        .next(
            cmd!(
                "lnk agent tool add {} --agent {}",
                &shown,
                Name::new("agent", &settings.name)
            ),
            "add it",
        );
    }
    // You grant an agent its tools, or a harness is allowed one it asks for.
    let granted = sandbox_file::of(&settings.name).spec.tools;
    let yours = granted
        .and_then(|tools| tools.names)
        .is_some_and(|names| names.iter().any(|name| name == tool));
    Report::warning(sentence!(
        "Tool {} isn't defined anymore.",
        Foreign::new(tool)
    ))
    .next(
        match yours {
            true => cmd!(
                "lnk agent permission remove --agent {} --tools.names {}",
                Name::new("agent", &settings.name),
                Foreign::new(tool)
            ),
            false => cmd!(
                "lnk agent harness-permission remove --harness {} --tools.names {}",
                Name::new("harness", name),
                Foreign::new(tool)
            ),
        },
        "forget it",
    )
}

/// The tools Link hands an agent of its own, whichever harness runs it:
/// its memory's, its Notepad's, its namespaces', its screens' and its
/// teams'.
fn own_tools(settings: &Settings) -> Vec<String> {
    settings
        .memory_tool()
        .into_iter()
        .chain(
            crate::namespaces::handed(settings)
                .into_iter()
                .map(|(_, tool)| tool),
        )
        .chain(
            settings
                .spec()
                .ok()
                .and_then(|spec| crate::mcp_tool::handed(settings, &spec))
                .into_iter()
                .map(|(_, tool)| tool),
        )
        .chain(screens::handed(settings).into_iter().map(|(_, tool)| tool))
        .chain(
            crate::notepad::handed(settings)
                .into_iter()
                .map(|(_, tool)| tool),
        )
        .chain(
            team_tools(settings, &sandbox_file::of(&settings.name))
                .into_iter()
                .map(|(_, tool)| tool),
        )
        .collect()
}

/// The tools its teams bring an agent, each by the name its harness is
/// handed it as (`<team>-memory`, at `$LNK_TOOL_<TEAM>_MEMORY`), and the
/// tool's own: each team's memory, once it's defined, for a team whose
/// whole shared folder it's granted (`.`, read or written). The memory
/// searches all of the folder, so a member granted only some of it
/// isn't handed it.
pub(crate) fn team_tools(
    settings: &Settings,
    sandbox: &sandbox_file::Sandbox,
) -> Vec<(String, String)> {
    let Some(id) = settings.agent_id() else {
        return Vec::new();
    };
    let granted = &sandbox.spec.teams;
    settings::teams_of(id)
        .unwrap_or_default()
        .iter()
        .filter(|team| {
            granted
                .get(&team.name)
                .is_some_and(link_harness_contract::harness::TeamFolders::whole)
        })
        .filter_map(|team| Some((format!("{}-memory", team.name), memory::team_tool(team)?)))
        .collect()
}

/// What harness `name`'s grants hand it as it's configured, `sandboxed`
/// or not: its tools and the marks of their lists, the risks of its own you allowed, whether it runs
/// with no sandbox, and whether behind its proxy.
pub(crate) fn hand_grants(
    handed: &mut link_harness_contract::harness::Settings,
    settings: &Settings,
    name: &str,
    sandboxed: bool,
    speaks: &[String],
) {
    handed.tools = harness_tools(settings, name);
    handed.read_sources = crate::read_sources::registrations(settings, handed);
    handed.tool_marks = crate::tool_marks::of(settings, name, speaks);
    handed.allowed = Grants::of(name).risks.into_iter().collect();
    handed.unsandboxed = !sandboxed;
    handed.proxied = sandboxed && settings.behind_proxy(name);
}

/// `$LNK_MEMORY` for a harness behind its proxy on `port`, calling
/// `tools`: its memory's address, when it has one among them, and its
/// run's, file's and code's beside it.
pub(crate) fn memory_env(
    settings: &Settings,
    tools: &[String],
    port: u16,
    env: &mut std::collections::BTreeMap<String, String>,
) {
    let Ok(secret) = settings.url_secret() else {
        return;
    };
    if let Some(tool) = settings.memory_tool().filter(|t| tools.contains(t)) {
        env.insert(
            link_memory_tool_contract::MEMORY_ENV.to_string(),
            link_sandbox_client::routes::tool_url(port, &tool, &secret),
        );
    }
    rename_tool_env(
        &handed_names(settings),
        tools,
        |tool| link_sandbox_client::routes::tool_url(port, tool, &secret),
        env,
    );
    // Its run, file and code, beside memory: its scheduler only through
    // its namespaces.
    let own = [
        (
            run_file::tool(settings, "run"),
            link_harness_contract::harness::RUN_ENV,
        ),
        (
            run_file::tool(settings, "file"),
            link_harness_contract::harness::FILE_ENV,
        ),
        (
            run_file::tool(settings, "code"),
            link_harness_contract::harness::CODE_ENV,
        ),
    ];
    for (tool, variable) in own {
        if let Some(tool) = tool.filter(|t| tools.contains(t)) {
            env.insert(
                variable.to_string(),
                link_sandbox_client::routes::tool_url(port, &tool, &secret),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A tool of Link's an agent names but this machine never added, such
    /// as web on a machine it was just imported to, says to add it; a tool
    /// of your own removed since says to forget it.
    #[test]
    fn a_missing_tool_names_the_step_that_helps() {
        let mut settings = Settings::default();
        settings.name = "main".into();
        let said = |tool: &str| {
            let report = gone_tool(&settings, "link", tool);
            (
                report.headline.to_string(),
                report
                    .next
                    .0
                    .iter()
                    .map(|n| n.command.text())
                    .collect::<Vec<_>>(),
            )
        };
        let (headline, next) = said("web");
        assert!(
            headline.contains("isn't added on this machine"),
            "{headline}"
        );
        assert_eq!(next, ["lnk agent tool add web --agent main"]);
        let (headline, next) = said("example");
        assert!(headline.contains("isn't defined anymore"), "{headline}");
        assert_eq!(
            next,
            ["lnk agent harness-permission remove --harness link --tools.names example"]
        );
    }

    /// A tool left out of a start is said once a process, though a start
    /// sets its sandbox up more than once.
    #[test]
    fn a_left_out_tool_is_said_once() {
        let said = |tool: &str| {
            let before = SAID_GONE.lock().unwrap().len();
            say_gone_once(Report::warning(sentence!("Left out.")), tool, "main");
            SAID_GONE.lock().unwrap().len() - before
        };
        assert_eq!(said("test-said-once"), 1);
        assert_eq!(said("test-said-once"), 0);
    }

    /// While a team starts, a tool left out is kept with every member
    /// that starts without it, each once, for the team to say once.
    #[test]
    fn a_tool_left_out_of_members_is_kept_with_each() {
        let mut gathered = LeftOut::new();
        for (tool, agent) in [
            ("web", "ceo"),
            ("web", "coo"),
            ("web", "ceo"),
            ("own", "coo"),
        ] {
            keep_left_out(&mut gathered, tool, agent);
        }
        assert_eq!(gathered["web"], ["ceo", "coo"]);
        assert_eq!(gathered["own"], ["coo"]);
    }

    /// A team's memory searches all its shared folder: only a member
    /// granted all of it, read or written, is handed it.
    #[test]
    fn team_memory_only_for_the_whole_folder() {
        let folders = |write: &[&str], read: &[&str]| link_harness_contract::harness::TeamFolders {
            write: write.iter().map(|s| s.to_string()).collect(),
            read: read.iter().map(|s| s.to_string()).collect(),
        };
        assert!(folders(&["."], &[]).whole());
        assert!(folders(&["drafts"], &["."]).whole());
        assert!(!folders(&["drafts"], &["notes"]).whole());
        assert!(!folders(&[], &[]).whole());
    }
}
