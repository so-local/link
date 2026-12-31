//! The marks a harness is handed of its tools' lists ([`ToolMark`]): what
//! decides what each tool lists, digested, so a harness starts none only
//! to be told the same again. A mark is only compared, and grants nothing:
//! a tool's start and its calls are checked as ever.

use std::path::Path;

use link_agent::settings::Settings;
use link_format::WithinExt;
use link_harness_contract::harness::ToolMark;
use link_sandbox_client::namespace::Namespace;
use serde_json::{Value, json};

use crate::defined::DefinedTool;

/// The largest file marked by what it holds: a larger one, a program, is
/// marked by its size and when it changed.
const READ_MAX: u64 = 1 << 20;

/// The marks of the tools harness `harness`, speaking the connections
/// `speaks` itself, is handed for `agent`. A tool with none is asked for
/// its list at each start.
pub(crate) fn of(agent: &Settings, harness: &str, speaks: &[String]) -> Vec<ToolMark> {
    let (Ok(defined), Ok(secret)) = (crate::defined::list_tools(), agent.url_secret()) else {
        return Vec::new();
    };
    let memory = agent.memory_tool();
    let namespaces = crate::namespaces::handed(agent);
    // This start's: the plan kept is the last one's until this one's is.
    let carried = link_agent::bridge::carried(agent, speaks);
    // Another engine's list may hang on what isn't known here.
    let links = agent.memory.as_deref() == Some(link_agent::settings::DEFAULT_MEMORY);
    let whole = |tool: &String| {
        (links && memory.as_ref() == Some(tool))
            || namespaces.iter().any(|(_, namespace)| namespace == tool)
            || ["run", "file", "code"]
                .iter()
                .any(|own| crate::run_file::tool(agent, own).as_ref() == Some(tool))
    };
    let mut marks = Vec::new();
    let tools = crate::confine::tools_for(agent, harness);
    for tool in tools
        .iter()
        .chain(memory.iter().filter(|m| !tools.contains(m)))
    {
        let Some(one) = defined.iter().find(|one| one.name == *tool) else {
            continue;
        };
        match decided_by(agent, one, &defined, &carried) {
            Ok(by) => marks.push(ToolMark {
                endpoint: link_sandbox_client::routes::tool_url(agent.proxy_port(), tool, &secret),
                digest: link_digest::sha256(by.to_string().as_bytes()),
                whole: whole(tool),
            }),
            // Asked, as one with no mark is.
            Err(err) => link_format::daemon::warn!("marking the list of tool {tool}: {err:#}"),
        }
    }
    marks
}

/// What decides what `tool` lists: this Link, its definition and the files
/// it names, and the same of each provider a namespace joins; for the
/// agent's own context, the connections `carried` too.
fn decided_by(
    agent: &Settings,
    tool: &DefinedTool,
    defined: &[DefinedTool],
    carried: &[String],
) -> anyhow::Result<Value> {
    let mut by = vec![
        json!(env!("CARGO_PKG_VERSION")),
        serde_json::to_value(tool)?,
        json!(files(&tool.argv)?),
    ];
    if agent.memory_tool().as_ref() == Some(&tool.name) {
        // Its command names no more than the agent.
        by.push(json!(file(
            &link_agent::settings::config_of(&agent.name).join("memory.json")
        )?));
    }
    if crate::scheduler::tool(agent).as_ref() == Some(&tool.name) {
        // It says what this machine's clock is from UTC today.
        by.push(json!(file(Path::new("/etc/localtime"))?));
        by.push(json!(link_interactions::now() / (24 * 60 * 60)));
    }
    if crate::namespaces::serves_context(agent, &tool.name) {
        by.push(crate::context_mcp::offered_tools(carried));
    }
    let namespace = crate::namespaces::handed(agent)
        .into_iter()
        .find(|(_, namespace)| *namespace == tool.name);
    if let Some((namespace, _)) = namespace {
        let bytes = std::fs::read(crate::namespaces::file(agent, &namespace))?;
        let namespace: Namespace = link_files::saved::parse_json(&bytes)?;
        let targets = namespace.actions.values().flat_map(|a| a.targets.values());
        let servers: std::collections::BTreeSet<_> = targets.map(|t| &t.server).collect();
        for server in servers {
            let provider = defined.iter().find(|one| one.name == *server);
            let provider = provider.within(format!("provider {server} isn't defined"))?;
            by.push(decided_by(agent, provider, defined, carried)?);
        }
    }
    Ok(by.into())
}

/// Each file `argv` names by its whole path, as it is now.
fn files(argv: &[String]) -> anyhow::Result<Vec<Option<String>>> {
    let named = argv.iter().map(Path::new).filter(|path| path.is_absolute());
    named.map(file).collect()
}

/// The file at `path` as it is now: none where there's none, or it's no
/// file.
fn file(path: &Path) -> anyhow::Result<Option<String>> {
    let meta = match std::fs::metadata(path) {
        Ok(meta) if meta.is_file() => meta,
        Ok(_) => return Ok(None),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(err).within(format!("reading {}", path.display())),
    };
    Ok(Some(match meta.len() > READ_MAX {
        true => format!("{} {:?}", meta.len(), meta.modified()?),
        false => {
            link_digest::sha256(&std::fs::read(path).within(format!("reading {}", path.display()))?)
        }
    }))
}
