//! Link sends an agent no instructions of its own, so a test of each of
//! Link's tool servers asks it what it says to a model ([`check`]).

use serde_json::{Value, json};

/// Where the rule's words belong instead, which each failure ends with.
const WHERE: &str = "Link sends an agent no instructions of its own: a fact about using a \
    call belongs in that call's description in actions.toml, and advice in a readymade \
    agent's instruction.md or a skill, where the person can edit it.";

/// The most each tool says, in `tool-texts.toml` beside this crate.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Limits {
    tools: std::collections::BTreeMap<String, usize>,
}

/// Holds tool `tool`'s server, one line of MCP in and its reply out by
/// `answer`, to the rule: its `initialize` sends no `instructions`, and
/// what `tools/list` says, as filled in for the grants it serves, is
/// within the bytes `tool-texts.toml` gives it.
///
/// # Panics
/// When the server breaks the rule or gives no answer.
pub fn check(tool: &str, mut answer: impl FnMut(&str) -> Option<Value>) {
    let mut ask = |method: &str| {
        let line = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": {}});
        let reply =
            answer(&line.to_string()).unwrap_or_else(|| panic!("{tool}: {method} got no answer"));
        assert!(reply["result"].is_object(), "{tool}: {method}: {reply}");
        reply["result"].clone()
    };
    let started = ask("initialize");
    assert!(
        started.get("instructions").is_none(),
        "{tool}: sends MCP `instructions`. {WHERE}"
    );
    let listed = ask("tools/list");
    let tools = listed["tools"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    assert!(!tools.is_empty(), "{tool}: offers no call: {listed}");
    let bytes: usize = tools.iter().map(described).sum();
    let limits: Limits = toml::from_str(include_str!("../tool-texts.toml"))
        .unwrap_or_else(|e| panic!("tool-texts.toml: {e}"));
    let limit = *limits
        .tools
        .get(tool)
        .unwrap_or_else(|| panic!("{tool}: tool-texts.toml gives it no limit. {WHERE}"));
    assert!(
        bytes <= limit,
        "{tool}: its calls say {bytes} bytes, over its {limit}: say it in fewer words. {WHERE}"
    );
}

/// The bytes of every `description` in `value`, its own and its
/// arguments'.
fn described(value: &Value) -> usize {
    match value {
        Value::Object(map) => map
            .iter()
            .map(|(key, value)| match value.as_str() {
                Some(text) if key == "description" => text.len(),
                _ => described(value),
            })
            .sum(),
        Value::Array(values) => values.iter().map(described).sum(),
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn server(initialized: Value, description: String) -> impl FnMut(&str) -> Option<Value> {
        move |line| {
            let result = if line.contains("initialize") {
                initialized.clone()
            } else {
                json!({"tools": [{"name": "one", "description": description}]})
            };
            Some(json!({ "result": result }))
        }
    }

    fn refused(answer: impl FnMut(&str) -> Option<Value> + std::panic::UnwindSafe) -> String {
        let panic = std::panic::catch_unwind(|| check("notepad-tool", answer)).unwrap_err();
        panic.downcast_ref::<String>().cloned().unwrap_or_default()
    }

    #[test]
    fn a_server_saying_more_than_its_calls_need_is_refused() {
        check("notepad-tool", server(json!({}), "Note a line.".into()));
        let said = refused(server(json!({"instructions": "Be good."}), "x".into()));
        assert!(said.contains("sends MCP `instructions`"), "{said}");
        let said = refused(server(json!({}), "x".repeat(100_000)));
        assert!(said.contains("over its"), "{said}");
    }
}
