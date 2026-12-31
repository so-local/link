//! `lnk-file-store`'s own screens, as a person or a script reads them: its
//! version and help on stdout, and a command it doesn't have a usage error
//! that says where its help is.

link_test_kit::program!(system);

use link_test_kit::TempDir;

fn run(args: &[&str]) -> std::process::Output {
    let dir = TempDir::new("file-program");
    link_test_kit::env::command(env!("CARGO_BIN_EXE_lnk-file-store"), &dir)
        .args(args)
        .output()
        .unwrap()
}

#[test]
fn it_prints_its_version_and_help_on_stdout_alone() {
    let version = run(&["--version"]);
    assert!(version.status.success());
    assert_eq!(
        String::from_utf8_lossy(&version.stdout),
        format!("lnk-file-store {}\n", env!("CARGO_PKG_VERSION"))
    );
    assert!(version.stderr.is_empty());
    let help = run(&["help"]);
    assert!(help.status.success());
    let help_text = String::from_utf8_lossy(&help.stdout);
    // Shown as a person types it, under `lnk`: the program never reads
    // its own namespace.
    assert!(help_text.contains("Usage: lnk file-store"), "{help_text}");
    assert!(help_text.contains("--help"), "{help_text}");
    assert!(help.stderr.is_empty());
}

#[test]
fn another_command_is_a_usage_error_that_points_to_its_help() {
    let said = run(&["bogus"]);
    assert_eq!(said.status.code(), Some(2));
    assert!(said.stdout.is_empty());
    let err = String::from_utf8_lossy(&said.stderr);
    assert!(err.contains(" bogus."), "{err}");
    assert!(err.contains("--help"), "{err}");
}

/// It holds its folder while it answers, so what waits for it to finish
/// knows when it has: here the other way round, a call waiting for it.
#[test]
fn a_call_holds_the_folder_it_works_in() {
    use std::io::Write;
    let dir = TempDir::new("file-working");
    let chats = dir.join("chats");
    std::fs::create_dir_all(&chats).unwrap();
    let folder = std::fs::File::open(&chats).unwrap();
    folder.lock().unwrap();
    let mut call = link_test_kit::process::ChildGroup::spawn(
        link_test_kit::env::command(env!("CARGO_BIN_EXE_lnk-file-store"), &dir)
            .arg("call")
            .env("LNK_STORE_DIR", &chats)
            .env("LNK_STORE_AGENT", "aaaaaaaaaaaa")
            .env("LNK_STORE_DATA", dir.join("data"))
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped()),
    )
    .unwrap();
    let request = br#"{"op":"last","agent":{"id":"aaaaaaaaaaaa","owner":"me"},"thread":"t"}"#;
    call.take_stdin().unwrap().write_all(request).unwrap();
    let second = std::time::Duration::from_secs(1);
    let early = link_test_kit::wait::within("it ending", second, || call.try_status().unwrap());
    assert!(early.is_err(), "{early:?}");
    drop(folder);
    let ended =
        link_test_kit::wait::eventually("its answer", 20 * second, || call.try_status().unwrap());
    assert!(ended.success());
    let said = std::io::read_to_string(call.take_stdout().unwrap()).unwrap();
    assert!(said.contains(r#""reply":"last""#), "{said}");
}
