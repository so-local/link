//! What the adapter says a home outside Link runs from.
use link_test_kit::{TempDir, env};
use serde_json::Value;

/// The install's service is the one this system's manager runs, and a
/// profile's is its own alone. One that's there is named though no manager
/// answers now: it would run once one does.
#[test]
fn a_homes_service_is_the_one_this_system_runs() {
    let home = TempDir::new("hermes-native-check");
    let bin = home.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let (at, name, kind) = match cfg!(target_os = "macos") {
        true => ("Library/LaunchAgents", "ai.hermes.gateway", "plist"),
        false => (".config/systemd/user", "hermes-gateway", "service"),
    };
    let at = home.join(at);
    let service = |more: &str| at.join(format!("{name}{more}.{kind}"));
    let check = |profile: &[&str]| -> Option<String> {
        let output = env::command(env!("CARGO_BIN_EXE_lnk-hermes"), &home)
            .env("PATH", format!("{}:/usr/bin:/bin", bin.display()))
            .arg("native")
            .arg(home.join(".hermes"))
            .arg("--check")
            .args(profile)
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        let answer: Value = serde_json::from_slice(&output.stdout).unwrap();
        answer["service"].as_str().map(String::from)
    };
    let said = |at: std::path::PathBuf| Some(at.display().to_string());
    let manager = |answers: &str| {
        link_test_kit::write_program(&bin.join("systemctl"), format!("#!/bin/sh\n{answers}\n"))
            .unwrap();
    };
    manager("exit 0");
    assert_eq!(check(&[]), said(service("")));
    std::fs::create_dir_all(&at).unwrap();
    for there in ["", "-robot", "-work"] {
        std::fs::write(service(there), "").unwrap();
    }
    manager("exit 1");
    assert_eq!(check(&[]), said(service("")));
    assert_eq!(check(&["--profile", "work"]), said(service("-work")));
    assert_eq!(check(&["--profile", "bot"]), None);
}
