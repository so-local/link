//! The tool server's own tests: its calls, its folders, its variables
//! and its answers.

use super::*;
use std::path::Path;

/// A run of `commands`, its background commands kept where
/// `background` says.
fn declaring(commands: &[&str], background: bool) -> Run {
    Run {
        context: None,
        files: "/tmp".into(),
        path: "/usr/bin".into(),
        commands: commands.iter().map(|c| c.to_string()).collect(),
        sealed: Vec::new(),
        no_path: false,
        sandbox: Vec::new(),
        env: Vec::new(),
        timeout: Duration::from_secs(108),
        output: 4096,
        background: background.then(|| Background {
            program: "lnk-run-tool".into(),
            state: "/srv/state".into(),
            way_in: "/srv/way-in".into(),
            caller: background::Caller {
                agent: "main".into(),
                keyring: None,
            },
            at_once: 2,
            timeout: Duration::from_secs(7200),
            output: 1 << 20,
            keep: Duration::from_secs(3600),
            per_day: 100,
            hops: 4,
        }),
        conversations: None,
    }
}

/// The declared calls as serve offers them: a command only where the
/// shell is among its programs, which its description names, and the
/// background calls, and its `run_in_background`, only where it keeps
/// them.
#[test]
fn the_declared_tools_are_filled_as_serve_says() {
    let names = |tools: &Value| -> Vec<String> {
        tools
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["name"].as_str().unwrap().to_string())
            .collect()
    };
    let properties = |tool: &Value| -> Vec<String> {
        let mut names: Vec<String> = tool["inputSchema"]["properties"]
            .as_object()
            .unwrap()
            .keys()
            .cloned()
            .collect();
        names.sort();
        names
    };
    for shell_less in [false, true] {
        let none = offered(&declaring(&["git", "cargo"], shell_less)).unwrap();
        assert_eq!(names(&none), Vec::<String>::new());
    }
    let some = offered(&declaring(&["sh", "git"], false)).unwrap();
    assert_eq!(names(&some), ["command"]);
    assert_eq!(properties(&some[0]), ["command", "description", "timeout"]);
    assert_eq!(some[0]["inputSchema"]["required"], json!(["command"]));
    let said = some[0]["description"].as_str().unwrap();
    assert!(said.contains("sh, git") && said.contains("108s"), "{said}");
    let kept = offered(&declaring(&["/bin/sh"], true)).unwrap();
    assert_eq!(names(&kept), ["command", "list", "read", "stop"]);
    assert_eq!(
        properties(&kept[0]),
        ["command", "description", "run_in_background", "timeout"]
    );
    let background = &kept[0]["inputSchema"]["properties"]["run_in_background"];
    assert!(
        background["description"]
            .as_str()
            .unwrap()
            .contains("at most 2h"),
        "{background}"
    );
    assert_eq!(
        kept[0]["_meta"]["link.local/summary"],
        json!(["command", "description"])
    );
}

/// A command says what a server needs to know before it starts one: what
/// a call starts ends with it, its ports are its own sandbox's, and a
/// port its sandbox file names is this machine's, which it can't take.
/// In the background, a server goes with what reaches it, a browser on
/// its desktop among them, in one command.
#[test]
fn a_command_says_a_server_and_what_reaches_it_run_in_one_background_command() {
    let some = offered(&declaring(&["sh"], false)).unwrap();
    let said = some[0]["description"].as_str().unwrap();
    for words in ["ends with it", "its own sandbox's", "[localhost] ports"] {
        assert!(said.contains(words), "{words:?} isn't in {said}");
    }
    let kept = offered(&declaring(&["sh"], true)).unwrap();
    let kept = kept[0]["description"].as_str().unwrap();
    assert!(
        kept.contains("outlives it only in the background"),
        "{kept}"
    );
}

#[test]
fn a_stream_keeps_its_start_and_its_end() {
    let mut kept = Kept::new(8);
    kept.push(b"abc");
    assert_eq!(kept.text(), "abc");
    kept.push(b"defghijklmnop");
    assert_eq!(kept.total, 16);
    assert_eq!(kept.text(), "abcd\n[... 8 bytes cut ...]\nmnop");
    kept.push(b"q");
    assert_eq!(kept.text(), "abcd\n[... 9 bytes cut ...]\nnopq");
}

/// A run of `commands` in `files` without a sandbox, keeping
/// `output` bytes of each stream.
fn running(files: &Path, commands: &[&str], output: usize) -> Run {
    Run {
        files: files.to_path_buf(),
        path: "/usr/bin:/bin".into(),
        output,
        ..declaring(commands, false)
    }
}

/// `*` alone lets a command start any program on its PATH, its
/// description says so, and the shell runs it; programs without the shell
/// offer no command, and a call is refused naming it.
#[test]
fn a_command_runs_in_the_shell_it_may_start() {
    let any = offered(&declaring(&["*"], false)).unwrap();
    let said = any[0]["description"].as_str().unwrap();
    assert!(said.contains(ANY_PROGRAM), "{said}");
    let files = link_test_kit::TempDir::new("run-any");
    let run = running(&files, &["*"], 4096);
    let prepared = prepare(
        &run,
        &json!({"command": "echo hi"}),
        &Value::Null,
        run.timeout,
    )
    .unwrap();
    let sh = link_harness_contract::harness::find_program("sh", &run.path).unwrap();
    assert_eq!(prepared.argv, [&sh.display().to_string(), "-c", "echo hi"]);
    assert_eq!(prepared.command, "echo hi");
    let named = running(&files, &["ls"], 4096);
    let refused = prepare(
        &named,
        &json!({"command": "ls"}),
        &Value::Null,
        named.timeout,
    )
    .err()
    .unwrap();
    assert!(
        refused.to_string().contains("needs the shell (sh)"),
        "{refused}"
    );
    let missing = Run {
        commands: vec!["/no/such/sh".into()],
        sealed: Vec::new(),
        no_path: false,
        ..running(&files, &[], 4096)
    };
    let refused = prepare(
        &missing,
        &json!({"command": ":"}),
        &Value::Null,
        missing.timeout,
    )
    .err()
    .unwrap();
    assert!(
        refused.to_string().contains("isn't on this machine"),
        "{refused}"
    );
}

/// A call's timeout, in milliseconds, is how long its command runs, and
/// one past the most, or none, is the most.
#[test]
fn a_calls_timeout_is_held_to_the_most() {
    let files = link_test_kit::TempDir::new("run-timeout");
    let run = running(&files, &["sh"], 4096);
    let timeout = |arguments: Value| {
        prepare(&run, &arguments, &Value::Null, run.timeout)
            .unwrap()
            .timeout
    };
    assert_eq!(timeout(json!({"command": ":"})), run.timeout);
    assert_eq!(
        timeout(json!({"command": ":", "timeout": 1500})),
        Duration::from_millis(1500)
    );
    assert_eq!(
        timeout(json!({"command": ":", "timeout": 600000})),
        run.timeout
    );
    let ran = command(
        &run,
        &json!({"command": "sleep 3105", "timeout": 100}),
        &Value::Null,
    )
    .unwrap();
    assert!(ran.stopped, "not stopped at its own timeout");
    // Stopped at its own 100 ms, by the time it says it took, not the most.
    assert!(ran.took < run.timeout, "took {:?}", ran.took);
}

/// Without background commands, a call asking for one is refused before
/// anything runs, naming how to run it.
#[test]
fn a_background_call_without_background_commands_is_refused() {
    let files = link_test_kit::TempDir::new("run-no-background");
    let run = running(&files, &["sh"], 4096);
    let message = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
        "params": {"name": "command", "arguments":
            {"command": ": > ran", "run_in_background": true}}});
    let answered = answer(&run, &message.to_string()).unwrap();
    assert_eq!(answered["result"]["isError"], true, "{answered}");
    let text = answered["result"]["content"][0]["text"].as_str().unwrap();
    assert!(text.contains("without run_in_background"), "{text}");
    assert!(!files.join("ran").exists());
}

/// A command starts in the files folder opened, by its descriptor: one
/// swapped for a link between the check and the start is never
/// followed.
#[test]
fn a_command_starts_in_the_folder_checked_not_one_swapped_in() {
    let place = link_test_kit::TempDir::new("run-swapped");
    let outside = link_test_kit::TempDir::new("run-outside");
    std::fs::create_dir_all(place.join("files")).unwrap();
    let run = running(&place.join("files"), &["sh"], 4096);
    let prepared = prepare(
        &run,
        &json!({"command": "pwd -P"}),
        &Value::Null,
        run.timeout,
    )
    .unwrap();
    std::fs::rename(place.join("files"), place.join("moved")).unwrap();
    std::os::unix::fs::symlink(outside.path(), place.join("files")).unwrap();
    let ran = spawn(&run, prepared, None).unwrap();
    let moved = std::fs::canonicalize(place.join("moved")).unwrap();
    assert_eq!(ran.stdout.text().trim_end(), moved.display().to_string());
}

/// The variables a command gets reach the sandbox on its descriptor,
/// which checks them as a caller's, never on its command line through
/// a program of their own (`env`); one the sandbox refuses is refused
/// here first.
#[test]
fn variables_reach_the_sandbox_checked_not_through_env() {
    let files = link_test_kit::TempDir::new("run-variables");
    let run = Run {
        sandbox: vec!["sandbox".into(), "run".into()],
        env: vec![("DISPLAY".into(), ":1".into())],
        ..running(&files, &["sh"], 4096)
    };
    let prepared = prepare(&run, &json!({"command": ":"}), &Value::Null, run.timeout).unwrap();
    let sh = link_harness_contract::harness::find_program("sh", &run.path).unwrap();
    let sh = sh.display().to_string();
    assert_eq!(
        prepared.argv,
        ["sandbox", "run", "--with-fd", "4", "--", &sh, "-c", ":"]
    );
    let with = prepared.with.unwrap();
    assert_eq!(with.env.get("DISPLAY").map(String::as_str), Some(":1"));
    for refused in ["LD_PRELOAD=evil.so", "PATH=/tmp", "HTTPS_PROXY=x", "A=b\0c"] {
        assert!(variable(refused).is_err(), "{refused}");
    }
}

/// A call's sandbox, which hides every conversation's folder, reads its
/// own conversation's, as its harness names it, when its message is the
/// owner's or a member's; a stranger's call, one with no standing, and
/// one naming no conversation read none.
#[test]
fn a_call_reads_only_its_own_conversation() {
    let files = link_test_kit::TempDir::new("run-conversations");
    let chats = files.join("chats");
    let own = link_harness_contract::store::folder::folder_of("telegram:42");
    std::fs::create_dir_all(chats.join(&own)).unwrap();
    let run = Run {
        sandbox: vec!["sandbox".into(), "run".into()],
        conversations: Some(chats.clone()),
        ..running(&files, &["sh"], 4096)
    };
    let read = |meta: Value| {
        let argv = prepare(&run, &json!({"command": ":"}), &meta, run.timeout)
            .unwrap()
            .argv;
        argv.windows(2)
            .find(|pair| pair[0] == "--files.read")
            .map(|pair| pair[1].clone())
    };
    let thread = link_harness_contract::connection::access::THREAD_META;
    let standing = link_harness_contract::connection::access::STANDING_META;
    let expected = Some(chats.join(&own).display().to_string());
    assert_eq!(
        read(json!({thread: "telegram:42", standing: "owner"})),
        expected
    );
    assert_eq!(
        read(json!({thread: "telegram:42", standing: "member"})),
        expected
    );
    assert_eq!(
        read(json!({thread: "telegram:42", standing: "stranger"})),
        None
    );
    assert_eq!(read(json!({thread: "telegram:42"})), None);
    assert_eq!(read(json!({standing: "owner"})), None);
    assert_eq!(read(json!({thread: "telegram:7", standing: "owner"})), None);
}

/// At most so many calls run at once on a session: one past them waits
/// until one ends, one cancelled while it waits leaves without running,
/// and one with a held call's id is refused at once.
#[test]
fn calls_at_once_are_capped() {
    let calls = Calls::default();
    let most = link_run_tool_contract::limits().calls_at_once;
    let mut entered: Vec<_> = (0..most).map(|n| calls.enter(&json!(n)).unwrap()).collect();
    assert_eq!(
        calls.enter(&json!(0)).err(),
        Some(calls::Refused::Duplicate)
    );
    std::thread::scope(|scope| {
        let past = scope.spawn(|| calls.enter(&json!(most)).map(drop));
        let cancelled = scope.spawn(|| calls.enter(&json!(most + 1)).map(drop));
        link_test_kit::eventually(
            "both past the most waiting",
            Duration::from_secs(10),
            || calls.waiting(&json!(most)) && calls.waiting(&json!(most + 1)),
        );
        calls.cancel(&json!(most + 1));
        assert_eq!(cancelled.join().unwrap(), Err(calls::Refused::Cancelled));
        assert!(calls.waiting(&json!(most)), "entered with no room");
        entered.pop();
        assert_eq!(past.join().unwrap(), Ok(()));
    });
}

/// A call past the most running at once, as a harness keeping one
/// session for its agent's every conversation sends it, waits for room
/// and gets its own command's output, never a refusal another
/// conversation's calls caused.
#[test]
fn a_call_past_the_most_waits_and_gets_its_own_output() {
    let files = link_test_kit::TempDir::new("run-past-most");
    let run = running(&files, &["sh"], 4096);
    let calls = Calls::default();
    let most = link_run_tool_contract::limits().calls_at_once;
    let call = |id: usize, command: String| {
        json!({"jsonrpc": "2.0", "id": id, "method": "tools/call",
            "params": {"name": "command", "arguments": {"command": command}}})
        .to_string()
    };
    std::thread::scope(|scope| {
        // The most, each held running until the gate is made.
        let holding: Vec<_> = (0..most)
            .map(|n| {
                let message = call(
                    n,
                    format!("until [ -e gate ]; do sleep 0.01; done; echo held-{n}"),
                );
                let (run, calls) = (&run, &calls);
                scope.spawn(move || answer_in(run, calls, &message).unwrap())
            })
            .collect();
        link_test_kit::eventually("the most calls running", Duration::from_secs(30), || {
            let running = calls.running();
            running.len() == most && running.values().all(|call| call.group.is_some())
        });
        let past =
            scope.spawn(|| answer_in(&run, &calls, &call(most, "echo test-past".into())).unwrap());
        link_test_kit::eventually(
            "the call past the most answered or held",
            Duration::from_secs(30),
            || past.is_finished() || calls.running().contains_key(&json!(most).to_string()),
        );
        std::fs::write(files.join("gate"), b"").unwrap();
        for held in holding {
            let answered = held.join().unwrap();
            assert_ne!(answered["result"]["isError"], true, "{answered}");
        }
        let answered = past.join().unwrap();
        assert_ne!(answered["result"]["isError"], true, "{answered}");
        let text = answered["result"]["content"][0]["text"]
            .as_str()
            .unwrap_or_default();
        assert!(text.contains("test-past"), "{answered}");
    });
}

/// A cancelled call's command is killed with its group, its answer
/// coming at once rather than at its timeout.
#[test]
fn a_cancelled_call_is_killed() {
    let files = link_test_kit::TempDir::new("run-cancelled");
    let run = running(&files, &["sh"], 4096);
    let calls = Calls::default();
    std::thread::scope(|scope| {
        let call = scope.spawn(|| {
            let message = json!({"jsonrpc": "2.0", "id": 7, "method": "tools/call",
                "params": {"name": "command", "arguments":
                    {"command": "sleep 3105 & sleep 3105"}}});
            answer_in(&run, &calls, &message.to_string()).unwrap()
        });
        link_test_kit::eventually("the call's group started", Duration::from_secs(10), || {
            calls
                .running()
                .get(&json!(7).to_string())
                .is_some_and(|call| call.group.is_some())
        });
        let cancel = json!({"jsonrpc": "2.0", "method": "notifications/cancelled",
            "params": {"requestId": 7}});
        assert!(answer_in(&run, &calls, &cancel.to_string()).is_none());
        let answered = call.join().unwrap();
        let value = &answered["result"]["structuredContent"];
        assert_eq!(value["stopped"], false, "{answered}");
        assert_eq!(value["exit"], Value::Null, "{answered}");
    });
}

/// `exited` leaves a child that ended unreaped, so its ID, its
/// group's, is never another's before its group is killed.
#[test]
fn an_exited_child_is_left_to_be_reaped() {
    let mut child = link_secretive::process::command("true").spawn().unwrap();
    let pid = child.id() as i32;
    link_test_kit::eventually("the child to exit", Duration::from_secs(10), || exited(pid));
    // SAFETY: signal 0 to our own child, unreaped: it's only looked for.
    assert_eq!(unsafe { libc::kill(pid, 0) }, 0, "reaped by exited");
    assert!(child.wait().unwrap().success());
}

/// Both streams, past what's kept, and the room around them fit the
/// answer cap the output was clamped to: the errors' end survives
/// the harness's cut, and both fit the tools bridge's message cap.
#[test]
fn an_answer_kept_to_its_clamp_fits_with_the_errors_end() {
    // The longest name a fence shows, in characters of four bytes.
    let name = "\u{1F600}".repeat(400);
    for answer in [4096, 32 << 10, 1 << 20, 16 << 20] {
        let most = link_run_tool_contract::output_within(16 << 20, answer) as usize;
        let mut stdout = Kept::new(most);
        let mut stderr = Kept::new(most);
        stdout.push(&vec![b'"'; most * 3]);
        // Text below the answer cap; at the message cap, invalid bytes,
        // each shown as three (U+FFFD).
        let byte = if answer < 1 << 20 { b'e' } else { 0xff };
        stderr.push(&vec![byte; most * 3]);
        stderr.push(b"the end");
        let ran = Ran {
            exit: None,
            stopped: true,
            stdout,
            stderr,
            took: Duration::from_secs(108),
        };
        let text = ran.text(&name).unwrap();
        if answer < 1 << 20 {
            assert!(text.len() as u64 <= answer, "{} > {answer}", text.len());
        }
        let fenced = text.split_once("\n\nerrors:\n").unwrap().1;
        let errors = link_untrusted::fenced(fenced).unwrap().text;
        assert!(errors.ends_with("the end"), "{answer}");
        let reply = result(
            json!(1),
            json!({"content": [{"type": "text", "text": text}],
                "structuredContent": ran.value()}),
        );
        assert!(
            reply.to_string().len() < link_sandbox_client::routes::TOOL_MESSAGE_MAX,
            "{answer}"
        );
    }
}

/// Background commands are each conversation's own: a list naming none
/// is refused, while the owner's command line, which names none but says
/// `link.local/all`, lists every conversation's.
#[test]
fn the_owners_list_names_no_conversation() {
    let state = link_test_kit::TempDir::new("run-list-all");
    let mut run = declaring(&["sh"], true);
    if let Some(background) = run.background.as_mut() {
        background.state = state.path().to_path_buf();
    }
    let list = |meta: Value| {
        let message = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
            "params": {"name": "list", "arguments": {}, "_meta": meta}});
        answer(&run, &message.to_string()).unwrap()["result"].clone()
    };
    let refused = list(json!({}));
    assert_eq!(refused["isError"], true, "{refused}");
    let listed = list(json!({"link.local/all": true}));
    assert_ne!(listed["isError"], true, "{listed}");
    assert_eq!(
        listed["structuredContent"]["commands"],
        json!([]),
        "{listed}"
    );
}

/// A program the shell can't find (exit 127) that a toolchain names is
/// said with that toolchain and the command that grants it, after what
/// the command printed, whichever shell said it; one no toolchain names,
/// or another exit, adds nothing.
#[test]
fn a_missing_toolchain_program_names_its_grant() {
    for said in [
        "sh: 1: cargo: not found\n",
        "bash: line 1: cargo: command not found\n",
        "zsh: command not found: cargo\n",
    ] {
        let mut stderr = Kept::new(1024);
        stderr.push(said.as_bytes());
        let ran = Ran {
            exit: Some(127),
            stopped: false,
            stdout: Kept::new(1024),
            stderr,
            took: Duration::from_secs(1),
        };
        let text = ran.text("cargo test").unwrap();
        assert!(
            text.ends_with(
                "What it printed says cargo was refused or not found. Where this sandbox lacks \
                 the rust toolchain, your owner grants it with lnk agent permission add \
                 --commands.toolchains rust"
            ),
            "{said}: {text}"
        );
    }
    let mut stderr = Kept::new(1024);
    stderr.push(b"sh: 1: frobnicate: not found\n");
    let ran = Ran {
        exit: Some(127),
        stopped: false,
        stdout: Kept::new(1024),
        stderr,
        took: Duration::from_secs(1),
    };
    assert!(!ran.text("frobnicate").unwrap().contains("toolchain"));
}

#[test]
fn a_refused_toolchain_program_names_its_grant() {
    // What a cloud box said, where cargo is installed and the sandbox
    // refuses it: exit 126, and the sandbox's own refusal line.
    let mut stderr = Kept::new(4096);
    stderr.push(
        b"/usr/bin/sh: 1: cargo: Permission denied\n  lnk sandbox: refused /usr/local/bin/cargo: \
          grant its toolchain, rust (--commands.toolchains rust), or add it to [commands] allow.\n",
    );
    let ran = Ran {
        exit: Some(126),
        stopped: false,
        stdout: Kept::new(1024),
        stderr,
        took: Duration::from_secs(1),
    };
    let text = ran.text("cargo --version").unwrap();
    assert!(
        text.ends_with(
            "What it printed says cargo was refused or not found. Where this sandbox lacks \
             the rust toolchain, your owner grants it with lnk agent permission add \
             --commands.toolchains rust"
        ),
        "{text}"
    );
}

/// A repository refused at the top of its folder, or put aside after, is
/// answered with where one stays. Nothing else is.
#[test]
fn a_dot_file_that_cant_stay_is_answered_with_where_it_can() {
    let answered = |said: &str| {
        let mut stderr = Kept::new(4096);
        stderr.push(said.as_bytes());
        let ran = Ran {
            exit: Some(1),
            stopped: false,
            stdout: Kept::new(1024),
            stderr,
            took: Duration::from_secs(1),
        };
        ran.text("git init").unwrap()
    };
    for (said, name) in [
        ("/Users/me/work/.git: Operation not permitted\n", ".git"),
        (
            "mkdir: cannot create directory '.idea': Read-only file system\n",
            ".idea",
        ),
        (
            "  /home/me/work/.envrc appeared while a sandbox ran here,\n  so it was put aside.\n",
            ".envrc",
        ),
    ] {
        let text = answered(said);
        assert!(
            text.contains(&format!("says {name} couldn't stay")),
            "{text}"
        );
        assert!(text.ends_with("where it's kept."), "{text}");
    }
    // Inside one that's there, as a commit in a person's project prints.
    let text =
        answered("fatal: Unable to create '/home/me/app/.git/index.lock': Read-only file system\n");
    assert!(text.contains("--files.write_dot_files"), "{text}");
    assert!(
        !text.contains("couldn't stay") && !text.contains("new folder"),
        "{text}"
    );
    let text = answered("rm: cannot remove '.git': Device or resource busy\n");
    assert!(text.contains("says .git can't be removed"), "{text}");
    for said in [
        "/Users/me/work/.github: Operation not permitted\n",
        "fatal: not a git repository: .git\n",
        "/etc/hosts: Read-only file system\n",
    ] {
        assert!(!answered(said).contains("couldn't stay"), "{said}");
    }
}

/// A host the proxy refused is named with its grant, from the command
/// alone: what a server or a script printed never asks for a host.
#[test]
fn a_refused_host_names_its_grant() {
    let refused = "curl: (56) CONNECT tunnel failed, response 403 https://other.example\n";
    let said = refused::hosts("curl -sS --max-time 20 https://example.com/a", refused);
    assert!(
        said.ends_with("grants it with lnk agent permission add --internet.hosts example.com"),
        "{said}"
    );
    assert!(
        refused::hosts("curl https://example.com https://example.org:443", refused).ends_with(
            "--internet.hosts example.com or lnk agent permission add --internet.hosts example.org"
        )
    );
    assert_eq!(refused::hosts("./fetch.sh", refused), "");
    assert!(
        refused::hosts("curl 'https://me.x:word@example.com:443/a'", refused)
            .ends_with("--internet.hosts example.com")
    );
    assert_eq!(
        refused::hosts(
            "curl https://example.com",
            "curl: (22) The requested URL returned error: 403"
        ),
        ""
    );
}

/// A stream held open past its moment, as a background program holds
/// it, is no failure; a reader gone without a word is one.
#[test]
fn a_stream_held_open_by_a_background_program_is_no_failure() {
    use std::sync::mpsc::RecvTimeoutError;
    assert_eq!(drain_failed(Ok(())), None);
    assert_eq!(drain_failed(Err(RecvTimeoutError::Timeout)), None);
    assert_eq!(
        drain_failed(Err(RecvTimeoutError::Disconnected)),
        Some(RecvTimeoutError::Disconnected)
    );
}

/// A command says where a file for the owner is, and how each
/// sealed secret is called, never its value; with none, neither word of
/// it.
#[test]
fn a_command_says_the_folder_and_each_sealed_secret() {
    let mut run = declaring(&["sh"], false);
    let said = described(&run);
    assert!(
        said.contains(&format!("full path is {}.", run.files.display())),
        "{said}"
    );
    assert!(!said.contains("LNK_SEALED_"), "{said}");
    run.no_path = true;
    let without = described(&run);
    assert!(!without.contains("full path"), "{without}");
    run.no_path = false;
    run.sealed = vec![link_harness_contract::harness::SealedSecret {
        name: "STRIPE_KEY".into(),
        host: "api.stripe.com".into(),
        header: "Authorization".into(),
        value: "Bearer $STRIPE_KEY".into(),
    }];
    let said = described(&run);
    for part in [
        "STRIPE_KEY for api.stripe.com",
        "`$LNK_SEALED_STRIPE_KEY_URL/<path>`",
        "`Authorization: Bearer $STRIPE_KEY`",
    ] {
        assert!(said.contains(part), "{part:?} in {said}");
    }
    assert!(
        said.contains("Straight to the host, it goes without"),
        "{said}"
    );
    // Git is told of only with a secret it sends.
    assert!(!said.contains("Git sends"), "{said}");
    run.sealed[0].value = "Basic <base64 of x-access-token:$STRIPE_KEY>".into();
    let said = described(&run);
    assert!(said.contains("Git sends it by itself"), "{said}");
}

/// What `run`'s command says of itself.
fn described(run: &Run) -> String {
    offered(run).unwrap()[0]["description"]
        .as_str()
        .unwrap()
        .to_string()
}
