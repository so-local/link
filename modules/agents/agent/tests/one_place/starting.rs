//! What two starts of one agent leave of each other: one key, and one
//! install.

use std::path::PathBuf;
use std::time::Duration;

use super::{brought_in, settings_of};
use crate::schedules::{can_run, ok};

/// Two starts of one agent at once, as when a team is made while its
/// harness still installs: the second waits for the first, then sets up
/// with what the agent has by then. Its harness and its bridge end with one
/// key: with two, the bridge takes the harness for another program.
#[test]
fn two_starts_at_once_leave_one_key() {
    if !can_run() {
        return;
    }
    let world = brought_in();
    let program = world.bin.join("lnk-openclaw");
    let at = "  configure)\n    cat >/dev/null\n";
    let script = std::fs::read_to_string(&program).unwrap();
    assert!(script.contains(at));
    let handed = world.bin.join("handed.json");
    let go = world.bin.join("go");
    let reached = world.bin.join("reached");
    // The first to configure goes on only once it's let.
    let holds = format!(
        "  configure)\n    cat > '{}'\n    if mkdir '{}' 2>/dev/null; then while [ ! -e '{}' ]; do sleep 0.02; done; fi\n",
        handed.display(),
        reached.display(),
        go.display()
    );
    // An endpoint, so it has a bridge with a key.
    let script = script
        .replacen(at, &holds, 1)
        .replacen(
            r#"endpoint) echo '""'"#,
            r#"endpoint) printf '"http://127.0.0.1:%s"' "$LNK_PORT""#,
            1,
        )
        .replacen(
            r#"command) echo '{"argv""#,
            r#"command) echo '{"ports":['"$LNK_PORT"'],"argv""#,
            1,
        );
    assert!(script.contains("127.0.0.1:%s") && script.contains("\"ports\""));
    link_test_kit::write_program(&program, script).unwrap();
    let begin = |said: &std::path::Path| {
        let mut start = world.command(&["start", "--agent", "openclaw"]);
        start.stdout(std::process::Stdio::null());
        start.stderr(std::fs::File::create(said).unwrap());
        link_test_kit::ChildGroup::spawn(&mut start).unwrap()
    };
    let said = ["first", "second"].map(|name| world.bin.join(name));
    let first = begin(&said[0]);
    link_test_kit::wait::appears("the first to configure", &reached, Duration::from_secs(60));
    let second = begin(&said[1]);
    let words = |n: usize| std::fs::read_to_string(&said[n]).unwrap();
    link_test_kit::wait::eventually("the second waits, or ends", Duration::from_secs(60), || {
        let ended = second.try_status().unwrap().is_some();
        (ended || words(1).contains("Waiting for another")).then_some(())
    });
    let ends = |start: &link_test_kit::ChildGroup| {
        link_test_kit::wait::eventually("a start ends", Duration::from_secs(60), || {
            start.try_status().unwrap()
        })
    };
    // What the agent has by the time the second goes on.
    let settings = settings_of(&world);
    let had = std::fs::read_to_string(&settings).unwrap();
    let mut has: toml::Table = had.parse().unwrap();
    has["model"]["name"] = "changed-meanwhile".into();
    std::fs::write(&settings, toml::to_string(&has).unwrap()).unwrap();
    std::fs::write(&go, "").unwrap();
    assert!(ends(&first).success(), "{}", words(0));
    assert!(ends(&second).success(), "{}", words(1));
    let json = |path: &std::path::Path| -> serde_json::Value {
        serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
    };
    let handed = json(&handed);
    let bridge = json(&world.home.join(".lnk/safe/agents/openclaw/bridge.json"));
    assert!(handed["endpoint_key"].is_string(), "{handed}");
    assert_eq!(handed["endpoint_key"], bridge["key"], "{}", words(1));
    assert_eq!(handed["model"]["name"], "changed-meanwhile");
}

/// A new release's adapter installs its harness anew, and the install
/// before it goes once the agent is stopped for the new one: each is a
/// gigabyte or more.
#[test]
fn a_new_adapters_start_leaves_one_install() {
    if !can_run() {
        return;
    }
    let world = brought_in();
    let start = ["start", "--agent", "openclaw"];
    let installs = || -> Vec<PathBuf> {
        let all = world.home.join(".lnk/exec/harnesses/openclaw");
        let agents = std::fs::read_dir(all).unwrap().map(|a| a.unwrap().path());
        agents
            .flat_map(|agent| std::fs::read_dir(agent).unwrap())
            .map(|install| install.unwrap().path())
            .collect()
    };
    ok(world.run(&start));
    let before = installs();
    assert_eq!(before.len(), 1, "{before:?}");
    let program = world.bin.join("lnk-openclaw");
    let script = std::fs::read_to_string(&program).unwrap();
    link_test_kit::write_program(&program, format!("{script}# newer\n")).unwrap();
    let said = ok(world.run(&start));
    let after = installs();
    assert_eq!(after.len(), 1, "{after:?}\n{said}");
    assert_ne!(before, after);
    assert!(said.contains("earlier install"), "{said}");
}
