//! The current sandbox tool catalogue, shared by grants and read identity.

use link_format::WithinExt;

use std::sync::{Arc, Mutex};

use link_sandbox_contract::Ask;

#[derive(Clone, serde::Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct DefinedTool {
    pub name: String,
    pub argv: Vec<String>,
    ask: Ask,
    #[serde(default)]
    pub allow: Vec<String>,
    /// The calls that ask by one boolean argument (`schedule.recurring`).
    #[serde(default)]
    ask_if: Vec<String>,
    /// One server for every sandbox naming it.
    #[serde(default)]
    shared: bool,
    /// The variables it was given, by name.
    #[serde(default)]
    env: Vec<String>,
    /// Where each of its variables that holds an address points.
    #[serde(default)]
    pub addresses: std::collections::BTreeMap<String, String>,
    /// Whether what every tool runs with, its `PATH` and `HOME` among it,
    /// is as adding it now would save it.
    #[serde(default)]
    current: bool,
}

impl DefinedTool {
    /// What [`define_plain`] adds, as it's listed from then on.
    fn plain(name: &str, argv: &[String]) -> Self {
        Self {
            name: name.into(),
            argv: argv.into(),
            ask: Ask::None,
            allow: Vec::new(),
            ask_if: Vec::new(),
            shared: false,
            env: vec![INSTALLATION.into()],
            addresses: Default::default(),
            current: true,
        }
    }

    /// Whether it's what [`define_plain`] defines for `argv`.
    fn is_plain(&self, argv: &[String]) -> bool {
        self.argv == argv
            && self.ask == Ask::None
            && self.allow.is_empty()
            && self.ask_if.is_empty()
            && !self.shared
            && self.env == [INSTALLATION]
            && self.current
    }
}

/// What a tool of Link's is told: its installation's folder, where the
/// questions and grants of its calls are.
const INSTALLATION: &str = "LNK_INSTALLATION_DIR";

/// The tools as this process last listed them: a start asks once.
static LISTED: Mutex<Option<Arc<[DefinedTool]>>> = Mutex::new(None);

/// The tools of that listing that couldn't be read ([`unread`]).
static UNREAD: Mutex<Vec<(String, String)>> = Mutex::new(Vec::new());

/// The tools defined on this machine (`lnk sandbox tool list --json`), as
/// last listed by this process.
pub(crate) fn list_tools() -> anyhow::Result<Arc<[DefinedTool]>> {
    let mut listed = LISTED.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(tools) = &*listed {
        return Ok(tools.clone());
    }
    let tools: Arc<[DefinedTool]> = ask()?.into();
    *listed = Some(tools.clone());
    Ok(tools)
}

/// Forgets [`list_tools`], after a tool is added or removed.
pub(crate) fn forget_listed() {
    *LISTED.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

/// Whether tool `name` is defined here, with the variables adding it now
/// would save: one added with an older `PATH` is added again.
pub(crate) fn is_current(name: &str) -> bool {
    list_tools().is_ok_and(|tools| tools.iter().any(|tool| tool.name == name && tool.current))
}

/// `lnk sandbox tool add` of tool `name`, one Link defines itself: what
/// names it is granted this one, whatever had the name before.
pub(crate) fn adding(name: &str) -> Vec<String> {
    ["sandbox", "tool", "add", name, "--keep-grants"]
        .map(String::from)
        .into()
}

/// Defines tool `name` as `argv`, told where its installation is and its
/// calls asking nothing, unless it's defined so already. The listing is
/// kept with it, not asked again.
pub(crate) fn define_plain(name: &str, argv: &[String]) -> anyhow::Result<()> {
    if list_tools()?
        .iter()
        .any(|tool| tool.name == name && tool.is_plain(argv))
    {
        return Ok(());
    }
    let others: Vec<DefinedTool> = list_tools()?
        .iter()
        .filter(|tool| tool.name != name)
        .cloned()
        .collect();
    // Listed again should it fail.
    forget_listed();
    let output = link_core::lnk()
        .env(INSTALLATION, link_files::try_installation_dir()?)
        .args(crate::mcp_tool::registering(name, "none"))
        .args(argv)
        .output()
        .within("running lnk sandbox tool add")?;
    anyhow::ensure!(
        output.status.success(),
        "defining the tool {name} failed: {}",
        link_format::clean(String::from_utf8_lossy(&output.stderr).trim())
    );
    let mut tools = others;
    tools.push(DefinedTool::plain(name, argv));
    *LISTED.lock().unwrap_or_else(|e| e.into_inner()) = Some(tools.into());
    Ok(())
}

/// Removes tool `name`, unless the listing says there's none.
pub(crate) fn remove(name: &str) {
    if list_tools().is_ok_and(|tools| tools.iter().all(|tool| tool.name != name))
        && unread(name).is_none()
    {
        return;
    }
    crate::answered::run_noted(
        link_core::lnk().args(["sandbox", "tool", "remove", name]),
        "forget a tool",
    );
    forget_listed();
}

fn ask() -> anyhow::Result<Vec<DefinedTool>> {
    let output = link_core::lnk()
        .args(["sandbox", "tool", "list", "--json"])
        .stderr(std::process::Stdio::inherit())
        .output()
        .within("running lnk sandbox tool list")?;
    // Not a refusal: the program Link runs for its own list failed.
    anyhow::ensure!(output.status.success(), "lnk sandbox tool list failed");
    let (tools, unread) = read(&String::from_utf8(output.stdout)?);
    *UNREAD.lock().unwrap_or_else(|e| e.into_inner()) = unread;
    Ok(tools)
}

/// The listing's tools, and of each line that can't be read, the tool it
/// names and why: one bad entry is its own agent's trouble, never every
/// agent's.
fn read(listing: &str) -> (Vec<DefinedTool>, Vec<(String, String)>) {
    let (mut tools, mut unread) = (Vec::new(), Vec::new());
    for line in listing.lines() {
        match serde_json::from_str::<DefinedTool>(line) {
            Ok(tool) => tools.push(tool),
            Err(err) => {
                let name = serde_json::from_str::<serde_json::Value>(line)
                    .ok()
                    .and_then(|entry| Some(entry.get("name")?.as_str()?.to_string()))
                    .unwrap_or_default();
                link_format::daemon::warn!("tool {name:?} can't be read: {err}");
                unread.push((name, err.to_string()));
            }
        }
    }
    (tools, unread)
}

/// Why tool `name` couldn't be read, at the last listing.
pub(crate) fn unread(name: &str) -> Option<String> {
    let unread = UNREAD.lock().unwrap_or_else(|e| e.into_inner());
    let found = unread.iter().find(|(tool, _)| tool == name);
    found.map(|(_, why)| why.clone())
}

#[cfg(test)]
mod tests {
    /// Every field `lnk sandbox tool list --json` writes is read, and the
    /// ones it leaves out when empty are optional: a scheduler's asking
    /// argument once made every listing unreadable.
    #[test]
    fn a_listed_tool_is_read_whatever_it_sets() {
        for line in [
            r#"{"name":"scheduler","argv":["/s"],"ask":"none","allow":["list"],"ask_if":["schedule.recurring"],"shared":true,"env":["API"],"addresses":{"API":"https://a.example"}}"#,
            r#"{"name":"bare","argv":["/b"],"ask":"all"}"#,
            r#"{"name":"mcp","argv":["/m"],"ask":"others","env":["LNK_INSTALLATION_DIR"]}"#,
        ] {
            let tool: super::DefinedTool = serde_json::from_str(line).unwrap();
            assert!(!tool.name.is_empty() && !tool.argv.is_empty());
        }
    }

    /// Every way a tool asks is read, and an entry that can't be is told
    /// apart by name, the others read all the same: Notepad's `owners`
    /// once stopped every agent on the machine from starting.
    #[test]
    fn one_tool_that_cant_be_read_leaves_the_others() {
        let asks = ["all", "none", "others", "owners"];
        let mut listing: String = asks
            .iter()
            .map(|ask| format!("{{\"name\":\"{ask}\",\"argv\":[\"/a\"],\"ask\":\"{ask}\"}}\n"))
            .collect();
        listing.push_str(r#"{"name":"odd","argv":["/o"],"ask":"sometimes"}"#);
        let (tools, unread) = super::read(&listing);
        assert_eq!(tools.len(), asks.len());
        assert_eq!(unread.len(), 1);
        assert_eq!(unread[0].0, "odd");
        assert!(unread[0].1.contains("sometimes"), "{}", unread[0].1);
    }

    /// A tool defined with an older `PATH` is defined again, though the
    /// rest of it is the same.
    #[test]
    fn a_tool_saved_with_older_variables_is_defined_again() {
        for current in [true, false] {
            let line = format!(
                r#"{{"name":"n","argv":["/n"],"ask":"none","env":["{}"],"current":{current}}}"#,
                super::INSTALLATION
            );
            let tool: super::DefinedTool = serde_json::from_str(&line).unwrap();
            assert_eq!(tool.is_plain(&["/n".into()]), current);
        }
        let argv = ["/n".to_string()];
        assert!(super::DefinedTool::plain("n", &argv).is_plain(&argv));
    }
}
