//! What `lnk-openclaw native` says of OpenClaw's own install, and how it
//! leaves a home it sets up.

/// Its gateway's service on disk is named wherever it's asked: with no
/// service manager answering, as over SSH, it runs again at the next login.
#[test]
fn a_service_on_disk_is_named_with_no_manager_answering() {
    let root = link_test_kit::TempDir::new("native-service");
    let home = root.join("home");
    let service = home.join(match cfg!(target_os = "macos") {
        true => "Library/LaunchAgents/ai.openclaw.gateway.plist",
        false => ".config/systemd/user/openclaw-gateway.service",
    });
    std::fs::create_dir_all(service.parent().unwrap()).unwrap();
    std::fs::write(&service, "").unwrap();
    let nothing = root.join("bin");
    std::fs::create_dir(&nothing).unwrap();
    let mut command = link_test_kit::env::command(env!("CARGO_BIN_EXE_lnk-openclaw"), &home);
    let said = command
        .env("PATH", &nothing)
        .arg("native")
        .arg(home.join(".openclaw"))
        .arg("--check")
        .output()
        .unwrap();
    let answer: serde_json::Value = serde_json::from_slice(&said.stdout)
        .unwrap_or_else(|_| panic!("{}", String::from_utf8_lossy(&said.stderr)));
    assert_eq!(answer["service"], service.display().to_string(), "{answer}");
}

/// A home written as OpenClaw's own is a copy, whose credentials OpenClaw
/// takes for another's until its doctor has run: it runs once the settings
/// are its own. One that fails is said, and the home is still set up.
#[test]
fn its_doctor_runs_on_a_home_that_was_written() {
    for (ends, told) in [(0, false), (1, true)] {
        let root = link_test_kit::TempDir::new("native-doctor");
        let home = root.join("home");
        let state = home.join(".openclaw");
        std::fs::create_dir_all(&state).unwrap();
        std::fs::write(state.join("openclaw.json"), r#"{"cron":{"enabled":false}}"#).unwrap();
        let bin = root.join("bin");
        std::fs::create_dir(&bin).unwrap();
        let ran = root.join("ran");
        let program = bin.join("openclaw");
        // Only its doctor ends in `ends`: on a Mac its gateway service is
        // turned on after.
        link_test_kit::write_program(
            &program,
            format!(
                "#!/bin/sh\n[ -z \"$OPENCLAW_HOME$OPENCLAW_STATE_DIR$OPENCLAW_CONFIG_PATH$OPENCLAW_PROFILE\" ] || exit 9\necho \"$@\" >> {0}\n/bin/cat {1} >> {0}\n[ \"$1\" != doctor ] || exit {ends}\n",
                ran.display(),
                state.join("openclaw.json").display()
            ),
        )
        .unwrap();
        let mut command = link_test_kit::env::command(env!("CARGO_BIN_EXE_lnk-openclaw"), &home);
        command.env("PATH", &bin).arg("native").arg(&state);
        // Another install the person's shell names is never the one it's for.
        for name in [
            "OPENCLAW_HOME",
            "OPENCLAW_STATE_DIR",
            "OPENCLAW_CONFIG_PATH",
            "OPENCLAW_PROFILE",
        ] {
            command.env(name, root.join("another"));
        }
        let (done, said) = answered(command, b"null");
        assert!(done, "{said}");
        let ran = std::fs::read_to_string(&ran).unwrap_or_default();
        let (asked, settings) = ran.split_once('\n').unwrap_or_default();
        assert_eq!(asked, "doctor --fix --non-interactive", "{ran}");
        assert!(settings.contains(r#""enabled": true"#), "{ran}");
        assert_eq!(said.contains("doctor --fix"), told, "{said}");
    }
}

/// Runs `command` with `input` on stdin: whether it succeeded, and all it said.
fn answered(mut command: std::process::Command, input: &[u8]) -> (bool, String) {
    use std::io::Write;
    use std::process::Stdio;
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(input).unwrap();
    let output = child.wait_with_output().unwrap();
    let said = [output.stdout, output.stderr].concat();
    (
        output.status.success(),
        String::from_utf8_lossy(&said).into_owned(),
    )
}
