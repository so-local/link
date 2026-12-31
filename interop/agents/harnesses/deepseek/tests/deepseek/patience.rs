//! How long `dsh` waits for a tool with Link's plugin: its MCP client, and
//! Node's `fetch` under it. Node runs the plugin with a stand-in for `dsh`
//! and for what `fetch` sends its requests through.

use std::time::Duration;

use link_test_kit::{Deadline, TempDir, env, gate};
use serde_json::{Value, json};

/// The plugin, given a tool's settings and another plugin's, then asked for
/// the tool's address and another's: what each was given.
const ASKER: &str = r#"
const hooks = {};
const given = [];
const { apply } = await import("./guard.mjs");
apply({
  on: (name, hook) => { hooks[name] = hook; },
  provide: () => {},
  agents: { list: () => [] },
}, { preset: "none", toolWaitMs: 1000000 });
const configure = (name, config) =>
  hooks["internal/config"]({ runtime: { name } }, () => config);
new Request("http://127.0.0.1:8099");
globalThis[Symbol.for("undici.globalDispatcher.1")] = {
  dispatch(request) {
    given.push([request.path, request.headersTimeout ?? 0, request.bodyTimeout ?? 0]);
    throw new Error("not sent");
  },
};
const tool = "http://127.0.0.1:8099/_link/mcp/web?a=1";
const configs = [
  configure("mcp-client", { url: tool, toolCallTimeoutMs: 60000 }),
  configure("mcp-client", { command: "tool" }),
  configure("llm", { url: "http://127.0.0.1:8099/v1" }),
];
for (const url of [tool, "http://127.0.0.1:8099/v1"]) {
  await fetch(url).then(() => { throw new Error("sent"); }, () => {});
}
console.log(JSON.stringify({ configs, given }));
"#;

#[test]
fn only_a_tool_is_waited_for_as_long_as_link_s_may_take() {
    if !gate::program("node", &["--version"]) {
        return;
    }
    let dir = TempDir::new("deepseek-patience");
    std::fs::write(dir.join("guard.mjs"), include_str!("../../src/guard.mjs")).unwrap();
    let asker = dir.join("asker.mjs");
    std::fs::write(&asker, ASKER).unwrap();
    let mut node = env::command("node", &dir);
    let deadline = Deadline::new("node with the plugin", Duration::from_secs(30));
    let out = deadline.output(node.arg(&asker));
    let complaint = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{complaint}");
    let said: Value = serde_json::from_slice(&out.stdout).unwrap();
    let wait = 1_000_000;
    assert_eq!(
        said["configs"],
        json!([
            {"url": "http://127.0.0.1:8099/_link/mcp/web?a=1", "toolCallTimeoutMs": wait},
            {"command": "tool", "toolCallTimeoutMs": wait},
            {"url": "http://127.0.0.1:8099/v1"},
        ])
    );
    assert_eq!(
        said["given"],
        json!([["/_link/mcp/web?a=1", wait, wait], ["/v1", 0, 0]])
    );
}
