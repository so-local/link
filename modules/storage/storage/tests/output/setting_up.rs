//! `lnk storage create <type>` of an rclone type: Link asks what rclone
//! would, on a terminal, by the real rclone where one is on the `PATH`.

use super::*;
use link_test_kit::terminal::Terminal;
use std::time::Duration;

const LIMIT: Duration = Duration::from_secs(20);

/// rclone on the `PATH`; None where there is none, which nothing requires.
fn rclone() -> Option<std::path::PathBuf> {
    let found = std::env::split_paths(&std::env::var_os("PATH")?)
        .map(|folder| folder.join("rclone"))
        .find(|program| program.is_file());
    if found.is_none() {
        link_test_kit::gate::lacks("rclone", "none is on the PATH", None);
    }
    found
}

/// What rclone marks secret or sensitive is typed unseen, never on a
/// command line, and connects the storage: a WebDAV server of this test's
/// that takes only that user and password.
#[test]
fn an_rclone_types_secrets_are_typed_unseen() {
    let Some(rclone) = rclone() else {
        return;
    };
    let home = TempDir::new("storage-setting-up");
    std::fs::create_dir_all(home.join("served")).unwrap();
    let served = std::fs::File::create(home.join("served.log")).unwrap();
    let _server = link_test_kit::process::ChildGroup::spawn(
        env::command(&rclone, &home)
            .args(["serve", "webdav", "--addr", "127.0.0.1:0"])
            .args(["--user", "made-up-user", "--pass", "made-up-password"])
            .arg(home.join("served"))
            .stderr(served),
    )
    .unwrap();
    let url = link_test_kit::wait::eventually("the server's address", LIMIT, || {
        let log = std::fs::read_to_string(home.join("served.log")).unwrap();
        log.split_once("http://")
            .and_then(|(_, rest)| rest.split_once('/'))
            .map(|(address, _)| format!("http://{address}"))
            .ok_or(log)
    });
    // The real rclone, each run's arguments kept.
    let logged = home.join("rclone");
    write_program(
        &logged,
        format!(
            "#!/bin/sh\necho \"$*\" >> '{}'\nexec '{}' \"$@\"\n",
            home.join("rclone.log").display(),
            rclone.display()
        ),
    )
    .unwrap();
    let mut terminal = Terminal::open().unwrap();
    let program = std::env::var_os("LNK_TEST_STORAGE_PROGRAM")
        .unwrap_or_else(|| env!("CARGO_BIN_EXE_lnk-storage").into());
    let mut command = env::command(program, &home);
    command
        .env("LNK_RCLONE", &logged)
        .args(["create", "webdav", "--name", "nas", "--setting"])
        .arg(format!("url={url}"))
        .args(["--setting", "vendor=other"])
        .stdin(terminal.stdio().unwrap())
        .stdout(terminal.stdio().unwrap())
        .stderr(terminal.stdio().unwrap());
    let create = link_test_kit::process::ChildGroup::spawn(&mut command).unwrap();
    drop(command);
    // A setting given isn't asked for again.
    terminal.shows("User name", LIMIT);
    terminal.types_hidden("made-up-user", LIMIT);
    terminal.shows("Password", LIMIT);
    terminal.types_hidden("made-up-password", LIMIT);
    terminal.shows("Bearer token", LIMIT);
    terminal.types_hidden("", LIMIT);
    terminal.shows("advanced config", LIMIT);
    terminal.types(&["n"]).unwrap();
    let says = terminal.said(LIMIT);
    let ended = link_test_kit::wait::eventually("create ending", LIMIT, || {
        create.try_status().unwrap().ok_or("running")
    });
    assert!(ended.success() && says.contains("Connected nas"), "{says}");
    let ran = std::fs::read_to_string(home.join("rclone.log")).unwrap();
    for secret in ["made-up-user", "made-up-password"] {
        assert!(!says.contains(secret), "{says}");
        assert!(!ran.contains(secret), "{ran}");
    }
    let config = std::fs::read_to_string(home.join(".lnk/safe/storage/rclone.conf")).unwrap();
    assert!(config.contains("user = made-up-user"), "{config}");
    assert!(!config.contains("made-up-password"), "obscured: {config}");
}

/// Signing in to a type of the real rclone's on another computer, with a
/// client of your own: its secret is in nothing the terminal shows, encoded
/// or not.
#[test]
fn a_sign_in_on_another_computer_shows_no_secret() {
    let Some(rclone) = rclone() else {
        return;
    };
    let home = TempDir::new("storage-sign-in-elsewhere");
    let mut terminal = Terminal::open().unwrap();
    let program = std::env::var_os("LNK_TEST_STORAGE_PROGRAM")
        .unwrap_or_else(|| env!("CARGO_BIN_EXE_lnk-storage").into());
    let mut command = env::command(program, &home);
    command
        .env("LNK_RCLONE", &rclone)
        .args(["create", "dropbox", "--name", "drop"])
        .stdin(terminal.stdio().unwrap())
        .stdout(terminal.stdio().unwrap())
        .stderr(terminal.stdio().unwrap());
    let create = link_test_kit::process::ChildGroup::spawn(&mut command).unwrap();
    drop(command);
    terminal.shows("client_id", LIMIT);
    terminal.types_hidden("made-up-id", LIMIT);
    terminal.shows("client_secret", LIMIT);
    terminal.types_hidden("made-up-secret", LIMIT);
    terminal.shows("advanced config", LIMIT);
    terminal.types(&["n"]).unwrap();
    terminal.shows("Use web browser", LIMIT);
    terminal.types(&["n"]).unwrap();
    terminal.shows("Then paste the result", LIMIT);
    drop(create);
    let says = terminal.said(LIMIT);
    // What rclone's own command holds: both, encoded.
    let encoded = "eyJjbGllbnRf";
    for secret in ["made-up-id", "made-up-secret", encoded] {
        assert!(!says.contains(secret), "{says}");
    }
    for told in [
        "rclone authorize \"dropbox\"",
        "RCLONE_DROPBOX_CLIENT_SECRET",
    ] {
        assert!(says.contains(told), "{says}");
    }
}
