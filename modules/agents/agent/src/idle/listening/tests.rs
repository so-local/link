//! The door of an agent that sleeps, before a harness that stands in.

use super::*;

/// An agent whose answer, in chunks, pauses past `idle_after` is
/// never stopped before the answer is all through, nor its connection
/// cut; then, its client's connection open and idle, it's stopped.
#[test]
fn an_agent_answering_slowly_is_never_stopped_mid_answer() {
    answering_slowly(
        b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n6\r\nI see \r\n",
        b"4\r\nyou.\r\n0\r\n\r\n",
    );
}

/// One a move holds is never woken: its job isn't started, and its
/// message waits for whatever ends the hold.
#[test]
fn an_agent_a_move_holds_is_never_woken() {
    let dir = link_test_kit::TempDir::short("idle-held");
    let control = dir.join("control");
    let start = std::os::unix::net::UnixListener::bind(&control).unwrap();
    // Its start says it runs nothing, and keeps what else it's told.
    let (tells, told) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for stream in start.incoming().flatten() {
            let mut line = String::new();
            std::io::BufReader::new(&stream)
                .read_line(&mut line)
                .unwrap();
            let answer = match line.trim() {
                "pid" => "ok -\n",
                _ => "ok\n",
            };
            if line.trim() != "pid" && tells.send(line).is_err() {
                return;
            }
            (&stream).write_all(answer.as_bytes()).unwrap();
        }
    });
    let bound = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = bound.local_addr().unwrap().port();
    let sleep = Sleep {
        agent: String::new(),
        access: access(""),
        port,
        net: dir.join("net"),
        after_ms: 300,
        run: dir.join("run"),
        conversations: dir.join("chats"),
        job: Job::Terminal(control),
        handoff: false,
        shared: None,
    };
    let door = Door::open_on(
        (&format!("idle-held-{}", std::process::id()), "main"),
        sleep,
        |name| anyhow::bail!("{name} is paused for a move"),
        Some(bound),
        Arc::new(Carrying::none()),
        None,
    );
    let why = door.state.wake().unwrap_err();
    assert!(format!("{why:#}").contains("paused for a move"), "{why:#}");
    assert!(*door.state.asleep.lock().unwrap());
    // Told before it's answered, so a wake would be here already.
    assert!(told.try_recv().is_err(), "its start was told to wake it");
    door.close();
}

/// The same of an answer of a length.
#[test]
fn an_agent_answering_slowly_by_length_is_never_stopped_mid_answer() {
    answering_slowly(
        b"HTTP/1.1 200 OK\r\nContent-Length: 10\r\n\r\nI see ",
        b"you.",
    );
}

/// A harness whose answer is `first`, then, 2.5 s later (two looks
/// past a 300 ms `idle_after`), `rest`, its connection then kept open:
/// the answer comes whole, the agent stopped only once it has.
#[expect(clippy::disallowed_methods, reason = "moves onto the testing kit")]
fn answering_slowly(first: &'static [u8], rest: &'static [u8]) {
    let dir = link_test_kit::TempDir::short(&format!("idle-answering-{}", first.len()));
    let net = dir.join("net");
    std::fs::create_dir_all(&net).unwrap();
    // Its proxy runs: it's awake.
    let _proxy = std::os::unix::net::UnixListener::bind(net.join("out.sock")).unwrap();
    let harness = std::os::unix::net::UnixListener::bind(net.join("in.sock")).unwrap();
    // Its start in a terminal, which hears each `sleep` and `wake`.
    let control = dir.join("control");
    let listener = std::os::unix::net::UnixListener::bind(&control).unwrap();
    let told = Arc::new(Mutex::new(Vec::<String>::new()));
    let hearing = told.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut line = String::new();
            let _ = std::io::BufReader::new(&stream).read_line(&mut line);
            // Which process it runs as is asked before it's stopped.
            if line.trim() != "pid" {
                hearing.lock().unwrap().push(line.trim().to_string());
            }
            let _ = (&stream).write_all(b"ok\n");
        }
    });
    // The harness: a probe's HEAD answered at once; the ask's answer
    // in two pieces, 2.5 s apart, its connection then kept open.
    std::thread::spawn(move || {
        for mut inside in harness.incoming().flatten() {
            let mut port = [0u8; 2];
            inside.read_exact(&mut port).unwrap();
            let mut head = Vec::new();
            let mut byte = [0u8; 1];
            while !head.ends_with(b"\r\n\r\n") && inside.read(&mut byte).unwrap_or(0) == 1 {
                head.push(byte[0]);
            }
            if head.starts_with(b"HEAD") {
                let _ = inside.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n");
                continue;
            }
            inside.write_all(first).unwrap();
            std::thread::sleep(Duration::from_millis(2500));
            inside.write_all(rest).unwrap();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_secs(30));
                drop(inside);
            });
        }
    });
    // Bound here and handed over, never let go in between: a port
    // found free and dropped is another test's to take meanwhile, its
    // client then talking to whatever listens there.
    let bound = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = bound.local_addr().unwrap().port();
    let key = format!("idle-answering-{}-{}", std::process::id(), first.len());
    let sleep = Sleep {
        agent: String::new(),
        access: String::new(),
        port,
        net,
        after_ms: 300,
        run: dir.join("run"),
        conversations: dir.join("chats"),
        job: Job::Terminal(control),
        handoff: false,
        shared: None,
    };
    let door = Door::open_on(
        (&key, "main"),
        sleep,
        |_| Ok(None),
        Some(bound),
        Arc::new(Carrying::none()),
        None,
    );
    let mut client = link_test_kit::eventually("the door", Duration::from_secs(10), || {
        TcpStream::connect(("127.0.0.1", port))
    });
    client
        .write_all(b"POST /v1/chat/completions HTTP/1.1\r\nContent-Length: 2\r\n\r\nhi")
        .unwrap();
    let whole = [first, rest].concat();
    let mut answer = Vec::new();
    let mut buffer = [0u8; 1024];
    while answer.len() < whole.len() {
        match client.read(&mut buffer) {
            Ok(0) | Err(_) => break,
            Ok(n) => answer.extend_from_slice(&buffer[..n]),
        }
    }
    assert_eq!(
        String::from_utf8_lossy(&answer),
        String::from_utf8_lossy(&whole),
        "cut; its start told {:?}",
        told.lock().unwrap()
    );
    assert!(
        told.lock().unwrap().is_empty(),
        "stopped mid-answer: {told:?}"
    );
    // All through, its connection idle: stopped, the connection ended.
    let _ = client.set_read_timeout(Some(Duration::from_secs(5)));
    assert_eq!(client.read(&mut buffer).ok(), Some(0));
    // Its connections end first, then its job is told.
    link_test_kit::eventually("its job to be told", Duration::from_secs(5), || {
        !told.lock().unwrap().is_empty()
    });
    assert_eq!(*told.lock().unwrap(), ["sleep"]);
    door.close();
    let _ = std::fs::remove_file(mark_of(&key));
}

/// An agent whose job runs is awake as its door opens, its proxy up
/// yet or not: it's starting. One in a terminal whose start says it
/// runs nothing is asleep, its bridge started again since.
#[test]
fn an_agent_starting_is_not_asleep() {
    for (says, asleep) in [("ok 7\n", false), ("ok -\n", true)] {
        let dir = link_test_kit::TempDir::short("idle-opening");
        let control = dir.join("control");
        let listener = std::os::unix::net::UnixListener::bind(&control).unwrap();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                std::io::BufReader::new(&stream)
                    .read_line(&mut String::new())
                    .unwrap();
                (&stream).write_all(says.as_bytes()).unwrap();
            }
        });
        let bound = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let sleep = Sleep {
            agent: String::new(),
            access: access(""),
            port: bound.local_addr().unwrap().port(),
            net: dir.join("net"),
            after_ms: 60_000,
            run: dir.join("run"),
            conversations: dir.join("chats"),
            job: Job::Terminal(control),
            handoff: false,
            shared: None,
        };
        let key = format!("idle-opening-{asleep}-{}", std::process::id());
        let door = Door::open_on(
            (&key, "main"),
            sleep,
            |_| Ok(None),
            Some(bound),
            Arc::new(Carrying::none()),
            None,
        );
        assert_eq!(*door.state.asleep.lock().unwrap(), asleep, "{says}");
        door.close();
        set_mark(&key, false);
    }
}

/// A message that comes while its job is being stopped waits, wakes
/// it, and is answered once.
#[test]
fn a_message_while_its_job_stops_wakes_it_and_is_answered() {
    message_while("sleep", &["sleep", "wake"]);
}

/// One that comes as it's about to sleep, while what it left running
/// is looked for, keeps it awake, and isn't cut.
#[test]
fn a_message_while_it_looks_keeps_it_awake() {
    message_while("pid", &[]);
}

/// A message sent while an agent's start answers its door's `during`:
/// answered once, its start told only `expected` by then.
fn message_while(during: &'static str, expected: &[&str]) {
    const ANSWER: &[u8] = b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n";
    let dir = link_test_kit::TempDir::short(&format!("idle-falling-{during}"));
    let net = dir.join("net");
    std::fs::create_dir_all(&net).unwrap();
    let _proxy = std::os::unix::net::UnixListener::bind(net.join("out.sock")).unwrap();
    // The harness answers every request, and counts the messages.
    let harness = std::os::unix::net::UnixListener::bind(net.join("in.sock")).unwrap();
    let (message, messages) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for mut inside in harness.incoming().flatten() {
            inside.read_exact(&mut [0u8; 2]).unwrap();
            let mut head = Vec::new();
            let mut byte = [0u8; 1];
            while !head.ends_with(b"\r\n\r\n") && inside.read(&mut byte).unwrap_or(0) == 1 {
                head.push(byte[0]);
            }
            if head.starts_with(b"GET") {
                message.send(()).unwrap();
            }
            inside.write_all(ANSWER).unwrap();
        }
    });
    // Its start says what it's told, and answers `during` once let.
    let control = dir.join("control");
    let listener = std::os::unix::net::UnixListener::bind(&control).unwrap();
    let (tells, told) = std::sync::mpsc::channel();
    let (asks, asked) = std::sync::mpsc::channel();
    let (lets, letting) = std::sync::mpsc::channel::<()>();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut line = String::new();
            std::io::BufReader::new(&stream)
                .read_line(&mut line)
                .unwrap();
            let what = line.trim().to_string();
            let held = what == during;
            if what != "pid" && tells.send(what).is_err() {
                return;
            }
            if held && (asks.send(()).is_err() || letting.recv().is_err()) {
                return;
            }
            (&stream).write_all(b"ok\n").unwrap();
        }
    });
    let bound = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = bound.local_addr().unwrap().port();
    let key = format!("idle-falling-{during}-{}", std::process::id());
    let sleep = Sleep {
        agent: String::new(),
        access: access(""),
        port,
        net,
        after_ms: 300,
        run: dir.join("run"),
        conversations: dir.join("chats"),
        job: Job::Terminal(control),
        handoff: false,
        shared: None,
    };
    let door = Door::open_on(
        (&key, "main"),
        sleep,
        |_| Ok(None),
        Some(bound),
        Arc::new(Carrying::none()),
        None,
    );
    let soon = Duration::from_secs(20);
    asked.recv_timeout(soon).unwrap();
    let mut client = TcpStream::connect(("127.0.0.1", port)).unwrap();
    client.set_read_timeout(Some(soon)).unwrap();
    client
        .write_all(b"GET / HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n")
        .unwrap();
    // Taken by the door before its start answers.
    link_test_kit::eventually("the door takes it", soon, || {
        door.state.lock_open().len() == 1
    });
    lets.send(()).unwrap();
    let mut answer = vec![0u8; ANSWER.len()];
    client.read_exact(&mut answer).unwrap();
    assert_eq!(answer, ANSWER);
    assert_eq!(told.try_iter().collect::<Vec<_>>(), expected);
    messages.recv_timeout(soon).unwrap();
    assert!(messages.try_recv().is_err(), "sent to its harness twice");
    // Let it stop again, if it's idle again by now.
    drop(lets);
    door.close();
    forget(&key);
}

/// A harness still working on a message whose caller has gone keeps its
/// agent awake past `idle_after`, and the agent stops once it's done.
#[test]
fn a_turn_whose_caller_is_gone_keeps_it_awake() {
    let dir = link_test_kit::TempDir::short("idle-turning");
    let net = dir.join("net");
    std::fs::create_dir_all(&net).unwrap();
    let _proxy = std::os::unix::net::UnixListener::bind(net.join("out.sock")).unwrap();
    let harness = std::os::unix::net::UnixListener::bind(net.join("in.sock")).unwrap();
    let open = Arc::new(AtomicUsize::new(1));
    let (says, said) = std::sync::mpsc::channel();
    let working = open.clone();
    std::thread::spawn(move || {
        for mut inside in harness.incoming().flatten() {
            inside.read_exact(&mut [0u8; 2]).unwrap();
            let mut head = Vec::new();
            let mut byte = [0u8; 1];
            while !head.ends_with(b"\r\n\r\n") && inside.read(&mut byte).unwrap_or(0) == 1 {
                head.push(byte[0]);
            }
            let open = working.load(Ordering::SeqCst);
            let turns = head.starts_with(b"HEAD /_link/turns ");
            let answer = format!("HTTP/1.1 200 OK\r\nLink-Turns: {open}\r\n\r\n");
            inside.write_all(answer.as_bytes()).unwrap();
            if turns && says.send(()).is_err() {
                return;
            }
        }
    });
    // Its start in a terminal, which hears each `sleep`.
    let control = dir.join("control");
    let listener = std::os::unix::net::UnixListener::bind(&control).unwrap();
    let (tells, told) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut line = String::new();
            std::io::BufReader::new(&stream)
                .read_line(&mut line)
                .unwrap();
            (&stream).write_all(b"ok\n").unwrap();
            if line.trim() != "pid" && tells.send(line.trim().to_string()).is_err() {
                return;
            }
        }
    });
    let bound = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let sleep = Sleep {
        agent: String::new(),
        access: access(""),
        port: bound.local_addr().unwrap().port(),
        net,
        after_ms: 300,
        run: dir.join("run"),
        conversations: dir.join("chats"),
        job: Job::Terminal(control),
        handoff: false,
        shared: None,
    };
    let key = format!("idle-turning-{}", std::process::id());
    let door = Door::open_on(
        (&key, "main"),
        sleep,
        |_| Ok(None),
        Some(bound),
        Arc::new(Carrying::none()),
        None,
    );
    let soon = Duration::from_secs(20);
    // Each look is a second apart, past `idle_after`.
    for _ in 0..3 {
        said.recv_timeout(soon)
            .unwrap_or_else(|_| panic!("not asked; its start told {:?}", told.try_recv()));
    }
    assert!(told.try_recv().is_err(), "stopped in the middle of a turn");
    open.store(0, Ordering::SeqCst);
    assert_eq!(told.recv_timeout(soon).unwrap(), "sleep");
    door.close();
    forget(&key);
}

/// An agent whose harness keeps a helper in a session of its own, as
/// it starts, still sleeps once idle: one started before the harness
/// listens, or, where a gateway starts behind it, before that opens.
/// What it starts once open is work.
#[cfg(target_os = "linux")]
#[test]
fn an_agent_whose_harness_keeps_a_helper_sleeps() {
    for gateway in [false, true] {
        helped(gateway);
    }
}

/// A harness that starts its helper before it listens, or, with a
/// `gateway`, once it listens and says that the gateway is starting.
#[cfg(target_os = "linux")]
fn helped(gateway: bool) {
    let dir = link_test_kit::TempDir::short(&format!("idle-helped-{gateway}"));
    let net = dir.join("net");
    std::fs::create_dir_all(&net).unwrap();
    // It starts a program for each line it's told, which ends with it:
    // it alone holds open the pipe they read.
    let starts = "mkfifo held; exec 3<>held; echo; \
                  while read -r flag; do setsid cat $flag held 3>&- & echo; done; wait";
    let mut harness = link_test_kit::ChildGroup::spawn_session(
        link_test_kit::env::command("sh", dir.path())
            .current_dir(dir.path())
            .args(["-c", starts])
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped()),
    )
    .unwrap();
    let mut tells_it = harness.take_stdin().unwrap();
    let mut says = std::io::BufReader::new(harness.take_stdout().unwrap());
    says.read_line(&mut String::new()).unwrap();
    let mut start = |flag: &str| {
        writeln!(tells_it, "{flag}").unwrap();
        says.read_line(&mut String::new()).unwrap();
    };
    let pid = harness.id();
    // Its start in a terminal: which process it runs as, and its end.
    let control = dir.join("control");
    let listener = std::os::unix::net::UnixListener::bind(&control).unwrap();
    let (tells, told) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut line = String::new();
            std::io::BufReader::new(&stream)
                .read_line(&mut line)
                .unwrap();
            (&stream)
                .write_all(format!("ok {pid}\n").as_bytes())
                .unwrap();
            if line.trim() != "pid" && tells.send(line.trim().to_string()).is_err() {
                return;
            }
        }
    });
    // Listens, and says whether its gateway has opened.
    let opened = Arc::new(AtomicBool::new(!gateway));
    let listens = |opened: Arc<AtomicBool>| {
        let proxy = std::os::unix::net::UnixListener::bind(net.join("out.sock")).unwrap();
        let inside = std::os::unix::net::UnixListener::bind(net.join("in.sock")).unwrap();
        std::thread::spawn(move || {
            for mut asked in inside.incoming().flatten() {
                let starting = match opened.load(Ordering::SeqCst) {
                    true => String::new(),
                    false => {
                        format!("{}: 1\r\n", link_harness_contract::harness::STARTING_HEADER)
                    }
                };
                let answer =
                    format!("HTTP/1.1 404 Not Found\r\n{starting}Content-Length: 0\r\n\r\n");
                // A probe may end before it's all asked.
                let mut head = Vec::new();
                let mut byte = [0u8; 1];
                while !head.ends_with(b"\r\n\r\n") && asked.read(&mut byte).unwrap_or(0) == 1 {
                    head.push(byte[0]);
                }
                if head.ends_with(b"\r\n\r\n") {
                    link_format::Reported::reported(
                        asked.write_all(answer.as_bytes()),
                        "answer a probe",
                    );
                }
            }
        });
        proxy
    };
    let first = gateway.then(|| listens(opened.clone()));
    let bound = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let sleep = Sleep {
        agent: String::new(),
        access: access(""),
        port: bound.local_addr().unwrap().port(),
        net: net.clone(),
        after_ms: 300,
        run: dir.join("run"),
        conversations: dir.join("chats"),
        job: Job::Terminal(control),
        handoff: false,
        shared: None,
    };
    let key = format!("idle-helped-{gateway}-{}", std::process::id());
    let door = Door::open_on(
        (&key, "main"),
        sleep,
        |_| Ok(None),
        Some(bound),
        Arc::new(Carrying::none()),
        None,
    );
    start("-u");
    // Its helper stood before it opened, and was seen.
    let soon = Duration::from_secs(20);
    let left = || {
        let known = door.state.helpers.lock().unwrap();
        commands::left(Some(pid), &known).unwrap()
    };
    link_test_kit::eventually("its helper to be known", soon, || {
        !door.state.helpers.lock().unwrap().is_empty() && left().is_none()
    });
    let _proxy = first.unwrap_or_else(|| listens(opened.clone()));
    opened.store(true, Ordering::SeqCst);
    assert_eq!(told.recv_timeout(soon).as_deref(), Ok("sleep"));
    // Work it starts now is never taken for a helper.
    start("-n");
    link_test_kit::eventually("its work to stand", soon, || left().is_some());
    // Seen to answer, and never put to sleep again with its work there.
    link_test_kit::eventually("it to be awake", soon, || {
        !*door.state.asleep.lock().unwrap()
    });
    door.state.clone().learn_helpers();
    assert_eq!(left().as_deref(), Some("cat"));
    door.close();
    forget(&key);
}

/// While the map of Link's folders can't be read, an agent asleep stays
/// so and its message waits; once it's mended the agent wakes for it, and
/// sleeps again. One that waited its time is refused with why.
#[test]
#[expect(clippy::disallowed_methods, reason = "outlasts the watch's own looks")]
fn a_damaged_map_only_puts_off_waking_and_sleeping() {
    let dir = link_test_kit::TempDir::short("idle-map");
    let net = dir.join("net");
    std::fs::create_dir_all(&net).unwrap();
    let _proxy = std::os::unix::net::UnixListener::bind(net.join("out.sock")).unwrap();
    let harness = std::os::unix::net::UnixListener::bind(net.join("in.sock")).unwrap();
    // Asleep, its harness is stopped, so nothing answers.
    let runs = Arc::new(AtomicBool::new(true));
    let running = runs.clone();
    std::thread::spawn(move || {
        for mut inside in harness.incoming().flatten() {
            if !running.load(Ordering::SeqCst) {
                continue;
            }
            let mut head = Vec::new();
            let mut byte = [0u8; 1];
            while !head.ends_with(b"\r\n\r\n") && inside.read(&mut byte).unwrap_or(0) == 1 {
                head.push(byte[0]);
            }
            inside
                .write_all(b"HTTP/1.1 200 OK\r\nLink-Turns: 0\r\nContent-Length: 0\r\n\r\n")
                .unwrap();
        }
    });
    let control = dir.join("control");
    let listener = std::os::unix::net::UnixListener::bind(&control).unwrap();
    let (tells, told) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut line = String::new();
            std::io::BufReader::new(&stream)
                .read_line(&mut line)
                .unwrap();
            match line.trim() {
                "sleep" => runs.store(false, Ordering::SeqCst),
                "wake" => runs.store(true, Ordering::SeqCst),
                _ => {}
            }
            (&stream).write_all(b"ok\n").unwrap();
            if line.trim() != "pid" && tells.send(line.trim().to_string()).is_err() {
                return;
            }
        }
    });
    let bound = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let sleep = Sleep {
        agent: "main".into(),
        access: access("main"),
        port: bound.local_addr().unwrap().port(),
        net,
        after_ms: 300,
        run: dir.join("run"),
        conversations: dir.join("chats"),
        job: Job::Terminal(control),
        handoff: false,
        shared: None,
    };
    let key = format!("idle-map-{}", std::process::id());
    let door = Door::open_on(
        (&key, "main"),
        sleep,
        |_| Ok(None),
        Some(bound),
        Arc::new(Carrying::none()),
        None,
    );
    let soon = Duration::from_secs(20);
    assert_eq!(told.recv_timeout(soon).unwrap(), "sleep");
    let map = link_files::layout::Hidden::Map.path();
    let good = std::fs::read(&map).ok();
    link_files::write_private(&map, b"{{{").unwrap();
    std::thread::sleep(LOOK * 3);
    let why = format!("{:#}", door.state.until_told(LOOK).unwrap_err());
    assert!(why.contains("map.toml"), "{why}");
    let state = door.state.clone();
    let message = std::thread::spawn(move || state.wake());
    std::thread::sleep(LOOK * 2);
    assert!(!message.is_finished(), "its message was refused at once");
    match good {
        Some(good) => link_files::write_private(&map, &good).unwrap(),
        None => std::fs::remove_file(&map).unwrap(),
    }
    assert_eq!(told.recv_timeout(soon).unwrap(), "wake");
    message.join().unwrap().unwrap();
    assert_eq!(told.recv_timeout(soon).unwrap(), "sleep");
    door.close();
    forget(&key);
}
