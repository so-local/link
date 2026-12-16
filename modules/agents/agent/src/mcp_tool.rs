//! Link MCP, the tool `[tool.mcp]` gives an agent: one call, `lnk`, which
//! runs any Local Link command as the owner, outside the agent's sandbox,
//! and asks nothing.
use link_agent::settings::Settings;

/// The Link MCP module, `lnk-mcp`, which serves the tool.
pub(crate) const MODULE: &str = "mcp";

pub(crate) fn handed(agent: &Settings) -> Option<(String, String)> {
    (agent.spec().ok()?.tool("mcp").enabled == Some(true))
        .then(|| ("mcp".into(), format!("mcp-{}", agent.key())))
}

pub(crate) fn define(agent: &Settings) -> anyhow::Result<()> {
    let name = format!("mcp-{}", agent.key());
    let Some(_) = handed(agent) else {
        let _ = link_core::lnk()
            .args(["sandbox", "tool", "remove", &name])
            .output();
        return Ok(());
    };
    let program = crate::run_file::program(MODULE)?;
    let output = link_core::lnk()
        .env("LNK_INSTALLATION_DIR", link_files::try_installation_dir()?)
        .args(registering(&name))
        .arg(program)
        .output()?;
    anyhow::ensure!(
        output.status.success(),
        "registering the Link MCP tool failed: {}",
        link_format::clean(&String::from_utf8_lossy(&output.stderr))
    );
    crate::confine::forget_defined_tools();
    Ok(())
}

/// What `lnk sandbox tool add` is given to register Link MCP as `name`,
/// before its program: its call asks nothing, as an administrator's
/// commands don't.
fn registering(name: &str) -> [&str; 9] {
    [
        "sandbox",
        "tool",
        "add",
        name,
        "--ask",
        "none",
        "--env",
        "LNK_INSTALLATION_DIR",
        "--",
    ]
}

#[cfg(test)]
mod tests {
    /// Link MCP is registered asking nothing, and its program serves with
    /// no argument.
    #[test]
    fn link_mcp_is_registered_asking_nothing() {
        let args = super::registering("mcp-main");
        let ask = args.iter().position(|a| *a == "--ask").unwrap();
        assert_eq!(args[ask + 1], "none");
        assert_eq!(args.last(), Some(&"--"));
    }

    /// The harness cuts a call at the tool's `timeout`, and Link MCP kills
    /// its command at its own `time_ms`: Link's specification gives the
    /// tool the time Link MCP allows, so a long command isn't cut short.
    #[test]
    fn links_specification_gives_link_mcp_the_time_it_allows_a_command() {
        let settings =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../tools/mcp/settings.toml");
        let settings: toml::Table = std::fs::read_to_string(settings).unwrap().parse().unwrap();
        let allowed = u128::try_from(settings["time_ms"].as_integer().unwrap()).unwrap();
        let given = link_agent_spec::link().tool("mcp").timeout.unwrap();
        assert_eq!(given.get().as_millis(), allowed);
    }
}
