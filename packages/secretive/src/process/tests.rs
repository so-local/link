use super::*;

/// What a test of descriptors' layout runs in a process of its own
/// (`LAYOUT`): no other test's descriptors move them meanwhile.
#[cfg(unix)]
const LAYOUT: &str = "LNK_TEST_DESCRIPTOR_LAYOUT";

/// Runs `scenario` alone, in this test program started again; true
/// where this is that process, so the caller runs it and returns.
#[cfg(unix)]
#[expect(clippy::disallowed_methods, reason = "moves onto the testing kit")]
fn alone(test: &str, scenario: &str) -> bool {
    if std::env::var(LAYOUT).as_deref() == Ok(scenario) {
        return true;
    }
    let output = Command::new(crate::process::program().unwrap())
        .args(["--exact", test, "--nocapture", "--test-threads=1"])
        .env(LAYOUT, scenario)
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&output.stdout).into_owned()
        + &String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success() && said.contains("1 passed"),
        "{scenario}: {said}"
    );
    false
}

/// `/dev/null` opened until it's given descriptor `fd`, every one
/// below it held open too.
#[cfg(unix)]
fn open_through(fd: libc::c_int) -> Vec<std::fs::File> {
    let mut opened = Vec::new();
    loop {
        let file = std::fs::File::open("/dev/null").unwrap();
        let at = std::os::fd::AsRawFd::as_raw_fd(&file);
        opened.push(file);
        if at >= fd {
            return opened;
        }
    }
}

/// Both ways a program is started, of one that isn't there.
#[cfg(unix)]
fn missing() -> [Command; 2] {
    [
        command("/nonexistent/lnk-program"),
        ours_with(
            "/nonexistent/lnk-program",
            [("A_SECRET", &Secret::new("x".to_string()))],
        ),
    ]
}

/// A program that isn't there fails to start, however this process's
/// descriptors lie as it's started: never taken for started because
/// the child closed or replaced, at the handed descriptor, the pipe
/// it says so on.
#[cfg(unix)]
#[test]
fn a_missing_program_fails_to_start_whatever_is_open() {
    let test = "process::tests::a_missing_program_fails_to_start_whatever_is_open";
    let scenarios = ["below", "through", "another-closed"];
    let Some(scenario) = scenarios.iter().find(|s| alone(test, s)) else {
        return;
    };
    let mut commands = missing();
    match *scenario {
        // Every descriptor below the handed one open but the one just
        // under it: a pipe takes that and the handed one's.
        "below" => {
            let mut opened = open_through(HANDED_FD - 1);
            opened.pop();
            for command in &mut commands {
                assert!(command.spawn().is_err(), "a missing program started");
            }
        }
        // Every one through the one under it open, then that one
        // closed between the command made and started.
        "through" => {
            let mut opened = open_through(HANDED_FD - 1);
            let mut commands = missing();
            opened.pop();
            for command in &mut commands {
                assert!(command.spawn().is_err(), "a missing program started");
            }
        }
        // Another's file at the handed descriptor as the command is
        // made, closed before it's started.
        _ => {
            let mut opened = open_through(HANDED_FD - 1);
            let other = std::fs::File::open("/dev/null").unwrap();
            // SAFETY: dup2 onto a descriptor number, the result checked.
            assert_eq!(
                unsafe { libc::dup2(std::os::fd::AsRawFd::as_raw_fd(&other), HANDED_FD) },
                HANDED_FD
            );
            let mut commands = missing();
            // SAFETY: the descriptor dup2 made, closed once.
            unsafe { libc::close(HANDED_FD) };
            opened.pop();
            for command in &mut commands {
                assert!(command.spawn().is_err(), "a missing program started");
            }
        }
    }
}

/// What a program is handed still reaches it, at the handed
/// descriptor, however this process's descriptors lie.
#[cfg(unix)]
#[test]
fn a_secret_handed_reaches_the_program() {
    let test = "process::tests::a_secret_handed_reaches_the_program";
    if !alone(test, "handed") {
        return;
    }
    let _opened = open_through(HANDED_FD - 2);
    let output = ours_with(
        "/bin/sh",
        [("A_SECRET", &Secret::new("handed-over".to_string()))],
    )
    .args(["-c", "tr '\\0' '\\n' < /dev/fd/60"])
    .output()
    .unwrap();
    let said = String::from_utf8_lossy(&output.stdout);
    assert!(said.contains("A_SECRET\nhanded-over"), "{said:?}");
}

/// What a program is handed reaches it however many files this
/// process held before handing it, none of them a device: the handed
/// descriptor was held for it as the program loaded, so none of them
/// took it.
#[cfg(unix)]
#[test]
fn a_secret_is_handed_however_many_files_are_open() {
    let test = "process::tests::a_secret_is_handed_however_many_files_are_open";
    if !alone(test, "busy") {
        return;
    }
    let exe = crate::process::program().unwrap();
    let _opened: Vec<_> = (0..HANDED_FD + 8)
        .map(|_| std::fs::File::open(&exe).unwrap())
        .collect();
    let output = ours_with(
        "/bin/sh",
        [("A_SECRET", &Secret::new("handed-over".to_string()))],
    )
    .args(["-c", "tr '\\0' '\\n' < /dev/fd/60"])
    .output()
    .unwrap();
    let said = String::from_utf8_lossy(&output.stdout);
    assert!(said.contains("A_SECRET\nhanded-over"), "{said:?}");
}

/// A child that ends with its parent ends once the thread that
/// started it does, the process still running.
#[cfg(target_os = "linux")]
#[test]
#[expect(clippy::disallowed_methods, reason = "moves onto the testing kit")]
fn a_child_ends_with_the_thread_that_started_it() {
    let mut child = std::thread::spawn(|| {
        let mut sleep = Command::new("sleep");
        sleep.arg("30");
        ends_with_parent(&mut sleep, libc::SIGTERM);
        sleep.spawn().unwrap()
    })
    .join()
    .unwrap();
    let start = std::time::Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break status;
        }
        assert!(start.elapsed() < std::time::Duration::from_secs(10));
        std::thread::sleep(std::time::Duration::from_millis(20));
    };
    use std::os::unix::process::ExitStatusExt;
    assert_eq!(status.signal(), Some(libc::SIGTERM));
}

#[test]
fn names_say_whether_they_hold_a_secret() {
    for name in [
        "LNK_TOKEN",
        "ANTHROPIC_API_KEY",
        "LNK_HOOK_AUTH",
        "CLOUD_CREDENTIALS",
        "DATABASE_URL",
        "lnk_secret",
        // A word ending as one does.
        "OPENAI_APIKEY",
        "GHTOKEN",
        "AZURE_CLIENTSECRET",
        // Words of their own.
        "GH_PAT",
        "HOOK_BEARER",
        "SENTRY_DSN",
    ] {
        assert!(names_a_secret(name), "{name}");
    }
    for name in [
        "HOME",
        "PATH",
        "SSH_AUTH_SOCK",
        "LNK_GCS_TOKEN_FILE",
        "GOOGLE_APPLICATION_CREDENTIALS",
        "TOKENIZERS_PARALLELISM",
        "LNK_AGENT",
        "GIT_CONFIG_KEY_0",
        "MAX_TOKENS",
        "PATCH_LEVEL",
        // Where one is, ending as one does.
        "LNK_APIKEY_FILE",
        "SENTRY_DSN_PATH",
    ] {
        assert!(!names_a_secret(name), "{name}");
    }
}

/// A test runs on threads: the variable stays, but no child is
/// given it, nor any other named for a secret.
#[test]
fn a_child_is_given_no_secret() {
    // SAFETY: these tests alone set or read these variables.
    unsafe {
        std::env::set_var("LNK_PROCESS_TEST_TOKEN", "hunter2");
        std::env::set_var("LNK_PROCESS_TEST_TAKEN", "taken-2");
        std::env::set_var("LNK_PROCESS_TEST_PLAIN", "plain");
    }
    let read = Secret::from_env("LNK_PROCESS_TEST_TAKEN").unwrap();
    assert_eq!(read.expose(), "taken-2");
    let out = command("env").output().unwrap();
    let env = String::from_utf8(out.stdout).unwrap();
    assert!(env.contains("LNK_PROCESS_TEST_PLAIN=plain"), "{env}");
    assert!(
        !env.contains("hunter2") && !env.contains("taken-2"),
        "{env}"
    );
    // Given on purpose, it's there.
    let mut given = command("env");
    give(&mut given, "LNK_PROCESS_TEST_GIVEN", &read);
    let env = String::from_utf8(given.output().unwrap().stdout).unwrap();
    assert!(env.contains("LNK_PROCESS_TEST_GIVEN=taken-2"), "{env}");
}
