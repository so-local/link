use super::*;

/// A button pressed is released though the work between fails, and
/// the work's failure is what's said; one never pressed isn't released.
#[test]
fn a_failed_drag_lets_go() {
    let released = std::cell::Cell::new(0);
    let failed = held(
        || Ok(()),
        || anyhow::bail!("the server hung"),
        || {
            released.set(released.get() + 1);
            Ok(())
        },
    );
    assert!(failed.unwrap_err().to_string().contains("hung"));
    assert_eq!(released.get(), 1);
    let unpressed = held(
        || anyhow::bail!("refused"),
        || Ok(()),
        || {
            released.set(released.get() + 1);
            Ok(())
        },
    );
    assert!(unpressed.is_err());
    assert_eq!(released.get(), 1);
}

/// Xvfb starts under the sandbox it's given, reading its program's
/// folder outside the system's and the cookie, writing X's folder of
/// sockets and nothing else of `/tmp`, its lock left to the tool.
#[test]
fn xvfb_starts_in_its_sandbox() {
    let config = Config {
        display: 120,
        auth: PathBuf::from("/home/u/.lnk/data/agents/main/desktop/auth"),
        xvfb: None,
        sandbox: vec!["lnk".into(), "sandbox".into(), "run".into()],
    };
    let argv = xvfb_argv(&config, Path::new("/opt/x/bin/Xvfb"));
    let (sandbox, program) = argv.split_at(argv.iter().position(|a| a == "--").unwrap());
    assert_eq!(
        sandbox,
        [
            "lnk",
            "sandbox",
            "run",
            "--files.read",
            "/opt/x/bin",
            "--files.read",
            "/home/u/.lnk/data/agents/main/desktop/auth",
            "--commands.allow",
            "/opt/x/bin/Xvfb",
            "--commands.toolchains",
            "desktop",
            "--files.write",
            limits().sockets.as_str(),
        ]
    );
    assert_eq!(
        program[1..3],
        ["/opt/x/bin/Xvfb".to_string(), ":120".into()]
    );
    assert!(program.iter().any(|a| a == "-nolock"));
    // The system's programs are every sandbox's already.
    let argv = xvfb_argv(&config, Path::new("/usr/bin/Xvfb"));
    assert!(!argv.iter().any(|a| a == "/usr/bin"));
}

/// The tool holds the display's lock as an X server does, once: a
/// second hold of it is refused.
#[test]
fn the_display_lock_is_held_once() {
    let dir = link_test_kit::TempDir::new("desktop-lock");
    let lock = dir.join(".X120-lock");
    hold(&lock).unwrap();
    let held = std::fs::read_to_string(&lock).unwrap();
    assert_eq!(held, format!("{:>10}\n", std::process::id()));
    assert!(hold(&lock).is_err());
}

/// A display is free once what a server that ended left is removed,
/// and a taken one says what holds it: a live process's lock with no
/// socket names the process, never the socket's missing file, and the
/// refusal is said only of a socket that's there.
#[test]
fn a_taken_display_says_what_holds_it() {
    let dir = link_test_kit::TempDir::new("desktop-holder");
    let (lock, socket) = (dir.join(".X120-lock"), dir.join("X120"));
    let refused = anyhow::anyhow!("No such file or directory (os error 2)");
    assert_eq!(holder(&lock, &socket, &refused), None);
    // A process that can't be running, past the system's largest
    // number: its lock and socket removed, the display free.
    let max = std::fs::read_to_string("/proc/sys/kernel/pid_max").unwrap();
    std::fs::write(&lock, format!("{:>10}\n", max.trim())).unwrap();
    std::fs::write(&socket, "").unwrap();
    assert_eq!(holder(&lock, &socket, &refused), None);
    assert!(!lock.exists() && !socket.exists());
    // This test's own process holds the lock, and no socket is there.
    hold(&lock).unwrap();
    let said = holder(&lock, &socket, &refused).unwrap();
    assert!(said.contains(&std::process::id().to_string()), "{said}");
    assert!(said.contains(".X120-lock"), "{said}");
    assert!(!said.contains("os error"), "{said}");
    // A socket there: why it was refused is said.
    std::fs::write(&socket, "").unwrap();
    let refused = anyhow::anyhow!("its server is another user's");
    let said = holder(&lock, &socket, &refused).unwrap();
    assert!(said.contains("another user's"), "{said}");
}

/// A lock that's a pipe nobody writes to is said to hold the display, at
/// once.
#[test]
fn a_lock_that_is_a_pipe_holds_the_display() {
    let dir = link_test_kit::TempDir::new("desktop-pipe");
    let (lock, socket) = (dir.join(".X121-lock"), dir.join("X121"));
    let pipe = std::ffi::CString::new(lock.as_os_str().as_encoded_bytes()).unwrap();
    // SAFETY: a path in this test's folder.
    assert_eq!(unsafe { libc::mkfifo(pipe.as_ptr(), 0o600) }, 0);
    let (told, told_by) = std::sync::mpsc::channel();
    std::thread::spawn(move || told.send(holder(&lock, &socket, &anyhow::anyhow!("none"))));
    let said = told_by.recv_timeout(Duration::from_secs(5)).unwrap();
    assert!(said.unwrap().contains("names no process"));
}

/// Xvfb is taken only where root keeps it: a program another may
/// write, or a link to one, is passed over, whoever runs the test.
#[test]
fn xvfb_is_taken_only_where_root_keeps_it() {
    use std::os::unix::fs::PermissionsExt;
    assert!(roots(Path::new("/bin/sh")), "the system's shell");
    let dir = link_test_kit::TempDir::new("desktop-xvfb");
    let open = dir.join("open");
    std::fs::create_dir_all(&open).unwrap();
    // Group and others may write it, as well as its owner.
    let mut anyone = std::fs::metadata(&open).unwrap().permissions();
    anyone.set_mode(anyone.mode() | 0o022);
    std::fs::set_permissions(&open, anyone).unwrap();
    let program = open.join("Xvfb");
    std::fs::write(&program, "").unwrap();
    assert!(!roots(&program));
    let linked = open.join("linked");
    std::os::unix::fs::symlink("/bin/sh", &linked).unwrap();
    assert!(!roots(&linked), "a link in a folder anyone writes");
    assert!(!roots(&dir.join("nowhere")));
    assert!(
        limits()
            .xvfb_folders
            .iter()
            .all(|folder| system(Path::new(folder)))
    );
}

/// Only the end of a server's errors is kept, however much it wrote.
#[test]
fn only_the_end_of_the_errors_is_kept() {
    let said = vec![b'a'; 10_000]
        .into_iter()
        .chain(*b"last")
        .collect::<Vec<u8>>();
    let kept = keep_errors(said.as_slice(), 8);
    assert_eq!(kept, b"aaaalast");
}

/// A borrowed key's keysym is kept in the call's keymap until it's
/// given back, so two borrowed at once take two keys.
#[test]
fn the_keymap_follows_what_is_borrowed() {
    let mut map = Keymap {
        min: 8,
        per: 2,
        keysyms: vec![0x61, 0x41, 0, 0, 0, 0],
    };
    map.set(9, 0x0100_20ac);
    assert_eq!(map.keysyms, [0x61, 0x41, 0x0100_20ac, 0x0100_20ac, 0, 0]);
    map.set(9, 0);
    assert_eq!(map.keysyms, [0x61, 0x41, 0, 0, 0, 0]);
    // A key a program mapped since is copied as the display has it.
    map.copy(10, &[0x62]);
    assert_eq!(map.keysyms, [0x61, 0x41, 0, 0, 0x62, 0]);
    map.copy(7, &[0x63]);
    assert_eq!(map.keysyms, [0x61, 0x41, 0, 0, 0x62, 0]);
}

/// Without a sandbox, Xvfb isn't started.
#[test]
fn xvfb_never_starts_unconfined() {
    let dir = link_test_kit::TempDir::new("desktop-unconfined");
    let err = start(&Config {
        display: 0,
        auth: dir.join("auth"),
        xvfb: Some(dir.join("Xvfb")),
        sandbox: Vec::new(),
    })
    .err()
    .unwrap()
    .to_string();
    assert!(err.contains("only in a sandbox"), "{err}");
}

/// With no Xvfb in the system's folders, the start says so in one line:
/// where it looked and the packages that bring it, never a bare failure.
/// The test is the bare machine's, so one with Xvfb installed skips.
#[test]
fn no_xvfb_in_the_systems_folders_says_how_to_get_one() {
    if system_xvfb().is_some() {
        link_test_kit::gate::lacks(
            "a machine with no Xvfb in the system's folders",
            "this host has Xvfb, so the start would run it",
            None,
        );
        return;
    }
    let dir = link_test_kit::TempDir::new("desktop-no-xvfb");
    let auth = dir.join("auth");
    // A display of the test's own, past any a person runs; nothing is
    // started for it, so its socket and lock are never made.
    let display = 4990;
    auth::renew(&auth, display).unwrap();
    let said = start(&Config {
        display,
        auth,
        xvfb: None,
        sandbox: vec!["lnk".into(), "sandbox".into(), "run".into()],
    })
    .err()
    .map(|err| format!("{err:#}"))
    .expect("a start with no Xvfb is refused");
    assert!(said.contains("no Xvfb in the system's folders"), "{said}");
    for folder in &limits().xvfb_folders {
        assert!(said.contains(folder.as_str()), "{folder}: {said}");
    }
    assert!(said.contains("apt install xvfb"), "{said}");
    assert!(said.contains("dnf install xorg-x11-server-Xvfb"), "{said}");
    assert!(said.contains("--xvfb"), "{said}");
}

/// An Xvfb that couldn't listen says why in the lines before its fatal
/// error, which X frames with bare "(EE)" markers: what's said keeps the
/// why, never only the frame.
#[test]
fn an_ended_xvfb_says_why_not_only_its_frame() {
    let errors = "Warning: the -nolock option can only be used by root\n\
        _XSERVTransSocketUNIXCreateListener: ...SocketCreateListener() failed\n\
        _XSERVTransMakeAllCOTSServerListeners: server already running\n\
        (EE) \n\
        Fatal server error:\n\
        (EE) Cannot establish any listening sockets - Make sure an X server isn't already running(EE) \n\
        (EE) \n";
    let said = ended_said(errors);
    assert!(said.contains("server already running"), "{said}");
    assert!(
        said.contains("Cannot establish any listening sockets"),
        "{said}"
    );
    assert!(
        !said.contains("/ (EE) /") && !said.starts_with("(EE)"),
        "{said}"
    );
}

/// A server that couldn't listen is told what's at its socket, and
/// whose: nothing when nothing is there.
#[test]
fn what_is_left_at_the_socket_is_said_with_its_owner() {
    use std::os::unix::fs::MetadataExt;
    let dir = link_test_kit::TempDir::new("desktop-left");
    let socket = dir.join("X120");
    assert_eq!(left_at(&socket), "");
    std::fs::write(&socket, "").unwrap();
    let uid = std::fs::metadata(&socket).unwrap().uid();
    let said = left_at(&socket);
    assert!(said.contains(&socket.display().to_string()), "{said}");
    assert!(said.contains(&format!("user {uid}'s")), "{said}");
}

/// A display this tool started before its process ended (idle, the
/// agent's restart) is started again by the next process, which says so
/// at its first call: the programs that were on it are gone.
#[test]
fn a_display_a_process_before_started_is_said_restarted() {
    let dir = link_test_kit::TempDir::new("desktop-restarted");
    let config = Config {
        display: 121,
        auth: dir.join("desktop").join("auth"),
        xvfb: None,
        sandbox: vec!["lnk".into()],
    };
    let mut first = Desktop::new(config.clone());
    first.started(false, true);
    assert!(!first.restarted(), "a first start has nothing to say");
    drop(first);
    // A process after: nothing in its memory of the first.
    let mut second = Desktop::new(config.clone());
    second.started(false, true);
    assert!(second.restarted(), "its programs ended with the first");
    assert!(!second.restarted(), "said once");
    // A display already there isn't this tool's, and its start says nothing.
    let mut shared = Desktop::new(config);
    shared.started(false, false);
    assert!(!shared.restarted());
}
