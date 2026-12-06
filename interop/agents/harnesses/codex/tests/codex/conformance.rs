//! `lnk-codex` passes the conformance kit (`link_harness_conformance`),
//! with the mini harness's ACP agent standing in for
//! `codex-acp`: Node's place in its home holds the stand-in, and
//! the package's files say the pinned release is installed, so nothing
//! is downloaded.

#![cfg(unix)]

#[test]
fn it_conforms_over_acp() {
    let pins: serde_json::Value =
        serde_json::from_str(include_str!("../../externals.json")).unwrap();
    let (node, acp) = (
        pins["node"]["version"].as_str().unwrap(),
        pins["codex"]["version"].as_str().unwrap(),
    );
    let package = ".lnk/exec/harnesses/codex/acp/lib/node_modules/@agentclientprotocol/codex-acp";
    let manifest = serde_json::json!({ "version": acp }).to_string();
    link_harness_conformance::Check::new(std::path::Path::new(env!("CARGO_BIN_EXE_lnk-codex")))
        .stand_in(
            &format!(".lnk/exec/harnesses/codex/node-v{node}/bin/node"),
            &[
                (&format!("{package}/package.json"), &manifest),
                (".lnk/exec/harnesses/codex/acp/bin/codex-acp", ""),
            ],
        )
        .run();
}
