//! Link Harness passes the conformance kit (`link_harness_conformance`,
//! in `link-core` beside this folder), the checks every harness's tests
//! run: it answers the adapter contract as a harness must.

#[test]
fn link_harness_conforms() {
    link_harness_conformance::check(std::path::Path::new(env!("CARGO_BIN_EXE_lnk-harness")));
}

/// It says it binds its calls to their work, so the sandbox's bridge and
/// the scheduler go on refusing one of its calls that carries no binding.
#[test]
fn link_harness_says_it_binds_its_work() {
    let home = link_test_kit::TempDir::new("link-harness-contract");
    let output = link_test_kit::env::command(env!("CARGO_BIN_EXE_lnk-harness"), &home)
        .arg("contract")
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let contract: link_harness_contract::harness::Contract =
        serde_json::from_slice(&output.stdout).unwrap();
    assert!(contract.work);
}

/// Asked how it's run, before it's given its agent's conversations, it
/// doesn't look for them: what keeps them is the host's to see. Looked at
/// by the harness itself, a folder that can't be opened is named.
#[test]
fn how_its_run_is_said_without_its_conversations() {
    let root = link_test_kit::TempDir::new("run-unread");
    let (home, data) = (root.join("home"), root.join("data"));
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&data).unwrap();
    std::fs::write(data.join("chats"), "not a folder").unwrap();
    let asked = |args: &[&str]| {
        let out = link_test_kit::env::command(env!("CARGO_BIN_EXE_lnk-harness"), &home)
            .args(args)
            .env("LNK_FILES", root.join("files"))
            .env(link_harness_contract::harness::AGENT_DATA_ENV, &data)
            .output()
            .unwrap();
        String::from_utf8(out.stderr).unwrap()
    };
    assert_eq!(asked(&["command"]), "");
    let said = asked(&["conversations", "list", "--json"]);
    assert!(
        said.contains(&format!("opening {}", data.join("chats").display())),
        "{said}"
    );
}
