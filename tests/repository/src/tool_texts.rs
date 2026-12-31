//! Link sends an agent no instructions of its own. Each of Link's tool
//! servers has a test that asks it what it says
//! (`link_test_kit::tool_texts::check`, which holds the rule): this check
//! finds a server with none.

use std::path::Path;

/// Each tool server of the workspace at `root` that no test asks: every
/// tool whose `actions.toml` offers a model a call, and the agent's own.
pub fn problems(root: &Path) -> Vec<String> {
    let files = crate::tracked::tracked(root);
    let read = |file: &str| {
        // A file deleted in the working tree is still tracked.
        std::fs::read_to_string(root.join(file)).ok()
    };
    let asked = |folder: &str, name: &str| {
        let call = format!("tool_texts::check(\"{name}\"");
        files
            .iter()
            .filter(|file| file.starts_with(folder) && file.ends_with(".rs"))
            .any(|file| read(file).is_some_and(|text| text.contains(&call)))
    };
    let tools = files.iter().filter_map(|file| {
        let name = file
            .strip_prefix("modules/agents/tools/")?
            .strip_suffix("/actions.toml")?;
        offers_a_call(&read(file)?).then(|| (format!("modules/agents/tools/{name}/"), name))
    });
    tools
        .chain([("modules/agents/agent/src/".to_string(), "agent-context")])
        .filter(|(folder, name)| !asked(folder, name))
        .map(|(folder, name)| {
            format!(
                "{folder}: no test asks its server what it says to a model: add one calling \
                 link_test_kit::tool_texts::check(\"{name}\", ..)"
            )
        })
        .collect()
}

/// Whether `actions`, a tool's `actions.toml`, offers a model a call.
fn offers_a_call(actions: &str) -> bool {
    let table: toml::Table = toml::from_str(actions).expect("a tool's actions.toml parses");
    table
        .get("actions")
        .and_then(toml::Value::as_table)
        .is_some_and(|actions| actions.values().any(|action| action.get("tool").is_some()))
}
