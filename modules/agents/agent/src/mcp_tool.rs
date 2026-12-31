//! Link MCP, the tool `[tool.mcp]` gives an agent: one call, `lnk`, which
//! runs any Local Link command as the owner, outside the agent's sandbox,
//! and asks nothing until someone but the owner may have told the agent to
//! run it.
use link_agent::settings::Settings;

/// The Link MCP module, `lnk-mcp`, which serves the tool.
pub(crate) const MODULE: &str = "mcp";

pub(crate) fn handed(
    agent: &Settings,
    spec: &link_agent_spec::Resolved,
) -> Option<(String, String)> {
    (spec.tool("mcp").enabled == Some(true)).then(|| ("mcp".into(), format!("mcp-{}", agent.key())))
}

pub(crate) fn define(agent: &Settings) -> anyhow::Result<()> {
    let name = format!("mcp-{}", agent.key());
    let Some(_) = handed(agent, &agent.spec()?) else {
        // Its grant is gone whatever this does: nothing can call it.
        crate::defined::remove(&name);
        return Ok(());
    };
    let program = crate::run_file::program(MODULE)?;
    let output = link_core::lnk()
        .env("LNK_INSTALLATION_DIR", link_files::try_installation_dir()?)
        .args(registering(&name, "others"))
        .arg(program)
        .output()?;
    anyhow::ensure!(
        output.status.success(),
        "registering the Link MCP tool failed: {}",
        link_format::clean(&String::from_utf8_lossy(&output.stderr))
    );
    crate::defined::forget_listed();
    Ok(())
}

/// What `lnk sandbox tool add` is given to register Link MCP or a namespace
/// as `name`, before its program, asking as `ask` says: Link MCP's once
/// someone but the owner may have told the agent to run a command
/// (`others`), a namespace's never (`none`), since it checks each provider's
/// policy. It's told its installation's folder, where the questions and
/// grants of its calls are.
pub(crate) fn registering(name: &str, ask: &str) -> Vec<String> {
    let mut add = crate::defined::adding(name);
    add.extend(["--ask", ask, "--env", "LNK_INSTALLATION_DIR", "--"].map(String::from));
    add
}

#[cfg(test)]
mod tests {
    /// Link MCP is registered asking once someone else may have told the agent
    /// to call it, told its installation, and its program serves with no
    /// argument.
    #[test]
    fn link_mcp_is_registered_asking_for_others() {
        let args = super::registering("mcp-main", "others");
        let ask = args.iter().position(|a| *a == "--ask").unwrap();
        assert_eq!(args[ask + 1], "others");
        let env = args.iter().position(|a| *a == "--env").unwrap();
        assert_eq!(args[env + 1], "LNK_INSTALLATION_DIR");
        assert_eq!(args.last().unwrap(), "--");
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
