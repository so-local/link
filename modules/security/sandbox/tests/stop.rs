//! The kill switch, `lnk sandbox stop`: after closing every wire, it runs
//! what asked to stop with it (`lnk sandbox on-stop`), naming no one.

use std::process::Command;

use link_test_kit::TempDir;

#[test]
#[expect(clippy::disallowed_methods, reason = "moves onto the testing kit")]
fn stop_runs_what_asked_to_stop_with_it() {
    let root = TempDir::new("stop");
    let home = root.join("home");
    std::fs::create_dir_all(&home).unwrap();
    // A fake lnk, noting what it's asked.
    let lnk = root.join("lnk");
    let asked = root.join("asked");
    link_test_kit::write_program(
        &lnk,
        format!(
            "#!/bin/sh\necho \"$*\" >> '{}'\n[ \"$4\" = broken ] && exit 1\nexit 0\n",
            asked.display()
        ),
    )
    .unwrap();
    let sandbox = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_lnk-sandbox"))
            .args(args)
            .env_clear()
            .env("HOME", &home)
            .env("XDG_RUNTIME_DIR", link_test_kit::env::made_runtime(&home))
            .env("LNK_SERVICES", "off")
            .envs(link_test_kit::keychain::isolated(&home))
            .env("PATH", "/usr/bin:/bin")
            .env("LNK_EXE", &lnk)
            .output()
            .unwrap()
    };
    for args in [
        &["on-stop", "agent-main", "--", "agent", "stop", "-a", "main"][..],
        &["on-stop", "agent-side", "--", "agent", "stop", "-a", "side"],
        &["on-stop", "agent-gone", "--", "agent", "stop", "-a", "gone"],
        &[
            "on-stop",
            "agent-worse",
            "--",
            "agent",
            "stop",
            "-a",
            "broken",
        ],
    ] {
        assert!(sandbox(args).status.success(), "{args:?}");
    }
    // Forgotten, and never the kill switch itself or a name that isn't one.
    assert!(sandbox(&["on-stop", "agent-gone"]).status.success());
    assert!(
        !sandbox(&["on-stop", "loop", "--", "sandbox", "stop"])
            .status
            .success()
    );
    assert!(
        !sandbox(&["on-stop", "../x", "--", "agent", "stop"])
            .status
            .success()
    );

    let stopped = sandbox(&["stop"]);
    assert!(stopped.status.success());
    // What it stopped is about the run: on stderr, beside the result.
    let said = String::from_utf8_lossy(&stopped.stderr);
    assert!(
        said.contains("Stopped agent-main and agent-side."),
        "{said}"
    );
    assert!(said.contains("Couldn't stop agent-worse"), "{said}");
    assert_eq!(
        std::fs::read_to_string(&asked).unwrap(),
        "agent stop -a main\nagent stop -a side\nagent stop -a broken\n"
    );
    assert!(home.join(".lnk/safe/sandboxes/stopped").exists());
    assert!(sandbox(&["start"]).status.success());
}

/// A question names the one session that asks (`dev-1a2b3c4d`), whose wire
/// goes by its specification's name: either name closes it and opens it.
#[test]
fn a_sessions_own_name_stops_its_wire() {
    let root = TempDir::new("stop-session");
    let home = root.join("home");
    let kept = home.join(".lnk/safe/sandboxes");
    std::fs::create_dir_all(&kept).unwrap();
    let called = serde_json::json!({
        "schema": 1, "time": 1, "sandbox": "dev", "verb": "CONNECT", "to": "a.example:443",
        "outcome": "allowed", "up": 0, "down": 0
    });
    std::fs::write(kept.join("wire.log"), format!("{called}\n")).unwrap();
    let sandbox = |args: &[&str]| {
        let mut command = link_test_kit::env::command(env!("CARGO_BIN_EXE_lnk-sandbox"), &home);
        let output = command.args(args).output().unwrap();
        let said = [output.stdout, output.stderr].concat();
        (
            output.status.success(),
            String::from_utf8_lossy(&said).into_owned(),
        )
    };
    let paused = kept.join("paused/dev");
    for name in ["dev-1a2b3c4d", "dev"] {
        let (stopped, said) = sandbox(&["stop", name]);
        assert!(stopped && said.contains("dev's wire"), "{name}: {said}");
        assert!(paused.exists(), "{name}: {said}");
        let (started, said) = sandbox(&["start", name]);
        assert!(started && !paused.exists(), "{name}: {said}");
    }
    // No sandbox's: another word, one too short, and one of no specification's.
    for name in ["dev-otter", "dev-1a2b", "other-1a2b3c4d", "-1a2b3c4d"] {
        assert!(!sandbox(&["stop", "--", name]).0, "{name}");
    }
}

/// On a box, only its owner, the one root's launcher record names (or
/// root), reaches its users' wires: anyone else, whatever their `HOME`,
/// runs nothing as a user and so is never asked for sudo.
#[cfg(target_os = "linux")]
#[test]
fn only_the_boxs_owner_reaches_its_users_wires() {
    use link_sandbox_contract::box_users::{Places, TEST_ROOT};
    use link_sandbox_contract::box_workers::{Controller, Settings, TEST_SETTINGS};
    use std::os::unix::fs::PermissionsExt;
    use std::os::unix::process::CommandExt;

    let temp = TempDir::new("box-owner");
    let open = |path: &std::path::Path, mode| {
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
    };
    let places = Places {
        root: temp.join("box"),
        owners: vec![0],
    };
    std::fs::create_dir_all(places.user("alice")).unwrap();
    let asked = temp.join("asked");
    std::fs::write(&asked, "").unwrap();
    let theirs = places.sandbox();
    std::fs::create_dir_all(theirs.parent().unwrap()).unwrap();
    link_test_kit::write_program(
        &theirs,
        format!(
            "#!/bin/sh\necho \"$*\" >> '{}'\necho '[]'\n",
            asked.display()
        ),
    )
    .unwrap();
    // Root reaches every wire, so this runs as nobody where root runs it.
    // SAFETY: geteuid has no failure.
    let me = unsafe { libc::geteuid() };
    let uid = if me == 0 { 65534 } else { me };
    let home = temp.join("home");
    std::fs::create_dir_all(&home).unwrap();
    let program = temp.join("lnk-sandbox");
    std::fs::copy(env!("CARGO_BIN_EXE_lnk-sandbox"), &program).unwrap();
    for path in [&temp.join("."), &places.root] {
        open(path, 0o755);
    }
    open(&program, 0o755);
    open(&asked, 0o666);
    if me == 0 {
        std::os::unix::fs::chown(&home, Some(uid), Some(uid)).unwrap();
    }
    let settings = temp.join("workers.json");
    let run = |controller: u32, args: &[&str]| {
        let ordinary = Settings::Ordinary {
            controller: Controller {
                uid: controller,
                gid: controller,
                groups: vec![controller],
            },
        };
        std::fs::write(&settings, link_files::saved::print_json(&ordinary).unwrap()).unwrap();
        open(&settings, 0o644);
        std::fs::write(&asked, "").unwrap();
        let mut sandbox = link_test_kit::env::command(&program, &home);
        sandbox
            .args(args)
            .env(TEST_ROOT, &places.root)
            .env(TEST_SETTINGS, &settings);
        if me == 0 {
            sandbox.uid(uid).gid(uid);
        }
        let output = sandbox.output().unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let said = [&output.stdout[..], &output.stderr[..]].concat();
        let ran = std::fs::read_to_string(&asked).unwrap();
        (ran, String::from_utf8(said).unwrap())
    };
    let shown = |controller| run(controller, &["show", "--json"]).0;
    assert_eq!(shown(uid), "show --json\n", "the owner reads each user's");
    assert_eq!(shown(uid + 1), "", "anyone else runs nothing as a user");
    // Their stop says what it left, to its last line.
    let (ran, said) = run(uid + 1, &["stop"]);
    assert_eq!(ran, "");
    assert!(!said.contains("Every wire"), "{said}");
    assert!(said.contains("Your own wires are stopped"), "{said}");
    assert!(
        said.contains("sandbox stop") && said.contains("sudo "),
        "{said}"
    );
    let (_, said) = run(uid + 1, &["list"]);
    assert!(said.contains("box's users"), "{said}");
    assert!(!said.contains("Every wire"), "{said}");
}
