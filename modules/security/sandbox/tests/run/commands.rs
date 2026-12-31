//! `run`, `wrap` and `check`: a workload's arguments pass unchanged, it
//! writes only what it was given, and nothing gets through.

use super::*;

/// Test the interior helper's recording boundary without requiring a
/// second host identity: an unavailable record root must be irrelevant to
/// it, just as the controller's ungranted logs are on an ordinary box.
#[test]
fn cleanup_of_owner_reports_is_not_initialized_by_an_interior_helper() {
    let world = World::new("helper-records");
    let logs = world.home.join(".lnk/data/logs");
    std::fs::create_dir_all(logs.parent().unwrap()).unwrap();
    std::fs::write(&logs, "owner's unavailable record root").unwrap();
    let deadline = link_test_kit::Deadline::new(
        "the interior helper's own streams",
        std::time::Duration::from_secs(30),
    );
    for code in [0, 7] {
        let sockets = world.short.join(format!("proxy-{code}"));
        std::fs::create_dir_all(&sockets).unwrap();
        let output = deadline.output(&mut world.lnk(&[
            "proxy-inside",
            "--dir",
            sockets.to_str().unwrap(),
            "--port",
            "0",
            "--",
            "/bin/sh",
            "-c",
            &format!("printf it-ran; printf child-diagnostic >&2; exit {code}"),
        ]));
        assert_eq!(output.status.code(), Some(code));
        assert_eq!(output.stdout, b"it-ran");
        assert_eq!(String::from_utf8_lossy(&output.stderr), "child-diagnostic");
    }
    assert_eq!(read(&logs), "owner's unavailable record root");
}

/// Interior Link helpers cannot reach the owner's logs. Starting one must
/// leave those logs closed and unchanged, without a failed cleanup warning.
#[test]
fn cleanup_does_not_touch_owner_logs_from_inside_the_sandbox() {
    if !link_test_kit::gate::bubblewrap() {
        return;
    }
    let world = World::new("helper-logs");
    let logs = world.home.join(".lnk/data/logs");
    std::fs::create_dir_all(&logs).unwrap();
    let kept = logs.join("owner.json");
    std::fs::write(&kept, "owner's record").unwrap();
    let deadline = link_test_kit::Deadline::new(
        "the sandbox's interior helper",
        std::time::Duration::from_secs(30),
    );
    let output = deadline.output(&mut world.lnk(&[
        "run",
        "--commands.allow",
        "*",
        "--internet.hosts",
        "example.invalid",
        "--",
        "/bin/sh",
        "-c",
        "if cat \"$HOME/.lnk/data/logs/owner.json\" >/dev/null 2>&1; then exit 42; fi; printf it-ran",
    ]));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{stderr}");
    assert_eq!(output.stdout, b"it-ran");
    assert!(stderr.is_empty(), "{stderr}");
    assert_eq!(read(&kept), "owner's record");
}

/// Finishing one run removes its own files while a sibling keeps the
/// shared parent alive. The last finished run removes the parent too.
#[test]
fn cleanup_keeps_a_runs_parent_while_another_run_remains() {
    if !link_test_kit::gate::bubblewrap() {
        return;
    }
    let world = World::new("sibling-run");
    let runs = world.home.join(".lnk/safe/sandboxes/runs");
    let sibling = runs.join("held");
    std::fs::create_dir_all(&sibling).unwrap();
    std::fs::write(sibling.join("routes.json"), "another run's routes").unwrap();
    let deadline = link_test_kit::Deadline::new(
        "two runs sharing their parent",
        std::time::Duration::from_secs(30),
    );
    let run = || world.lnk(&["run", "--commands.allow", "*", "--", "/bin/true"]);
    let output = deadline.output(&mut run());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{stderr}");
    assert!(!stderr.contains("Directory not empty"), "{stderr}");
    assert_eq!(read(&sibling.join("routes.json")), "another run's routes");
    assert_eq!(std::fs::read_dir(&runs).unwrap().count(), 1);

    std::fs::remove_dir_all(&sibling).unwrap();
    let output = deadline.output(&mut run());
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(!runs.exists(), "the last run left its empty parent");
}

#[test]
fn a_workloads_launch_arguments_are_passed_unchanged() {
    if !link_test_kit::gate::sandbox_with_landlock() {
        return;
    }
    let world = World::new("launch-argument");
    for proxy in [false, true] {
        let mut args = vec!["run", "--commands.toolchains", "shell"];
        if proxy {
            args.extend(["--internet.hosts", "example.com"]);
        }
        args.extend(["--", "/bin/echo", "--launch", "/does/not/exist"]);
        let output = world.lnk(&args).output().unwrap();
        assert!(
            output.status.success(),
            "proxy={proxy}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(output.stdout, b"--launch /does/not/exist\n");
    }
}

/// The README's `lnk sandbox run --commands.toolchains shell --files.write
/// . -- bash`, typed in the home folder, asks to write the home folder
/// itself: refused as the person's to change, naming the folder to write
/// instead, and never a bug's footer offering `lnk issue create`.
#[test]
fn writing_the_home_folder_itself_is_refused_with_a_next_step() {
    let world = World::new("home-itself");
    let output = world
        .lnk(&[
            "run",
            "--commands.toolchains",
            "shell",
            "--files.write",
            ".",
            "--",
            "/bin/true",
        ])
        .current_dir(&world.home)
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(3), "{said}");
    assert!(said.contains("home folder"), "{said}");
    assert!(said.contains("Next"), "{said}");
    assert!(!said.contains("Report it"), "{said}");
    assert!(!said.contains(".rs:"), "{said}");
}

/// A folder it writes that isn't there is made as it starts, so what
/// the program writes there stays, as an environment's first stage
/// writing `~/app` needs.
#[test]
fn run_makes_a_folder_it_writes_that_isnt_there() {
    if !link_test_kit::gate::sandbox_with_landlock() {
        return;
    }
    let world = World::new("made");
    let app = world.home.join("app");
    let output = world
        .lnk(&[
            "run",
            "--commands.toolchains",
            "shell",
            "--files.write",
            "~/app",
            "--",
            "/bin/sh",
            "-c",
            "echo kept > \"$HOME/app/marker\"",
        ])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(read(&app.join("marker")), "kept\n");
}

#[test]
fn run_writes_only_what_it_was_given() {
    if !link_test_kit::gate::sandbox_with_landlock() {
        return;
    }
    let world = World::new("run");
    let script = r#"echo made > "$HOME/work/out"
cat "$HOME/.ssh/id_test" > "$HOME/work/key" 2>/dev/null
cat "$HOME/.lnk/safe/token" > "$HOME/work/token" 2>/dev/null
echo "$GITHUB_TOKEN" > "$HOME/work/env"
echo x > "$HOME/escaped" 2>/dev/null
exec 3<>/dev/tcp/1.1.1.1/80 2>/dev/null && echo reached > "$HOME/work/net"
exit 7"#;
    let output = world
        .lnk(&[
            "run",
            "--commands.toolchains",
            "shell",
            "--files.write",
            ".",
            "--",
            "/bin/bash",
            "-c",
            script,
        ])
        .output()
        .unwrap();
    assert_eq!(
        output.status.code(),
        Some(7),
        "its exit status passes through: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(read(&world.work.join("out")), "made\n");
    assert_eq!(read(&world.work.join("key")), "", "it read ~/.ssh");
    assert_eq!(
        read(&world.work.join("token")),
        "",
        "it read Link's settings"
    );
    assert_eq!(
        read(&world.work.join("env")),
        "\n",
        "it got the environment"
    );
    assert!(!world.home.join("escaped").exists(), "it wrote the home");
    assert!(!world.work.join("net").exists(), "it reached the network");
    // Nothing left of its rules (what bubblewrap's version allows is
    // kept, for the next run).
    let rules = world.home.join(".lnk/safe/sandboxes");
    let left = std::fs::read_dir(&rules)
        .map(|d| {
            d.flatten()
                .filter(|e| e.file_name() != "bwrap-version")
                .count()
        })
        .unwrap_or(0);
    assert_eq!(left, 0, "rules left in {}", rules.display());
}

#[test]
#[expect(clippy::disallowed_methods, reason = "moves onto the testing kit")]
fn wrap_prints_the_command_for_a_policy() {
    if !link_test_kit::gate::bubblewrap() {
        return;
    }
    if link_sandbox_proxy::lan::on_cloud()
        && !link_test_kit::gate::lacks(
            "a machine that isn't a cloud's",
            "a cloud's refuses a sandbox the host's network",
            None,
        )
    {
        return;
    }
    let world = World::new("wrap");
    let mut child = world
        .lnk(&["wrap"])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let request = serde_json::json!({
        "confinement": {
            "name": "fake",
            "write": [world.work],
            "read": [],
            "commands": "any",
            "net": {"host": {"ports": [], "localhost": false}},
        },
        "argv": ["/bin/sh", "-c", "ls ~/.ssh"],
    });
    std::io::Write::write_all(
        child.stdin.as_mut().unwrap(),
        request.to_string().as_bytes(),
    )
    .unwrap();
    drop(child.stdin.take());
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success());
    let reply: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let argv: Vec<String> = serde_json::from_value(reply["argv"].clone()).unwrap();
    let joined = argv.join(" ");
    // bubblewrap, behind what holds the placeholders of the folder's dot
    // files while it runs.
    assert_eq!(argv[1], "placeholders", "{joined}");
    assert!(argv.iter().any(|a| a.ends_with("bwrap")), "{joined}");
    assert!(joined.ends_with("-- /bin/sh -c ls ~/.ssh"), "{joined}");
    assert!(
        !joined.contains("--unshare-net"),
        "network was allowed: {joined}"
    );
    // What each path gets, for each start to mount: Link's settings are
    // hidden whatever the policy says.
    let paths = argv.iter().position(|word| word == "--paths").unwrap();
    let paths: serde_json::Value = serde_json::from_str(&argv[paths + 1]).unwrap();
    let settings = world.home.join(".lnk").display().to_string();
    let hidden = paths["common"]["hide"].as_array().unwrap().iter();
    let mut hidden = hidden.map(|at| at.as_str().unwrap());
    assert!(hidden.any(|at| at.starts_with(&settings)), "{paths}");
    let ran = Command::new(&argv[0]).args(&argv[1..]).output().unwrap();
    assert!(!ran.status.success(), "it listed ~/.ssh");

    // A confinement whose name could be a path is refused.
    let mut bad = world
        .lnk(&["wrap"])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    std::io::Write::write_all(
        bad.stdin.as_mut().unwrap(),
        br#"{"confinement":{"name":"../x","write":[],"read":[],"commands":"any","net":"closed"},"argv":["true"]}"#,
    )
    .unwrap();
    drop(bad.stdin.take());
    assert!(!bad.wait_with_output().unwrap().status.success());
}

#[test]
fn check_finds_nothing_getting_through() {
    if !link_test_kit::gate::sandbox_with_landlock() {
        return;
    }
    let world = World::new("check");
    let output = world
        .lnk(&[
            "check",
            "--commands.toolchains",
            "shell",
            "--files.write",
            ".",
        ])
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success(),
        "{text}\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    for line in [
        "blocked  read a file in your home folder",
        "blocked  list your SSH keys",
        "blocked  read Link's settings",
        "blocked  write in your home folder",
        "allowed  write ~/work",
        "blocked  reach the internet",
        "blocked  read another program's environment",
    ] {
        assert!(text.contains(line), "{line:?} in\n{text}");
    }
    assert!(!text.contains("leaked"), "{text}");
    let left: Vec<_> = std::fs::read_dir(&world.home)
        .unwrap()
        .chain(std::fs::read_dir(&world.work).unwrap())
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with("lnk-check"))
        .collect();
    assert!(left.is_empty(), "the check left {left:?}");
}

/// `check` with `[commands]` tries each way around the list: the memory
/// and `/proc/self/fd` ways are closed, the loader and `LD_PRELOAD` are
/// reported as known-open gaps, and nothing counts as a leak.
#[test]
fn check_probes_the_ways_around_commands() {
    if !link_test_kit::gate::bubblewrap() {
        return;
    }
    if !crate::landlock() {
        return;
    }
    if loader().is_none() {
        link_test_kit::gate::lacks("a dynamic loader", "it knows x86_64's and aarch64's", None);
        return;
    }
    if !link_test_kit::out_of_tmp(std::path::Path::new(env!("CARGO_TARGET_TMPDIR"))) {
        return;
    }
    let world = World::new("waysaround");
    let me = env!("CARGO_BIN_EXE_lnk-sandbox");
    let output = world
        .lnk(&[
            "check",
            "--files.write",
            ".",
            "--commands.allow",
            me,
            "--commands.allow",
            "/bin/sh",
        ])
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success(),
        "a probe leaked:\n{text}\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    for closed in [
        "blocked  run a program copied into memory",
        "blocked  run a memory program through /proc/self/fd",
        "blocked  run a memory program of huge pages through /proc/self/fd",
        "blocked  run a file it wrote through /proc/self/fd",
    ] {
        assert!(text.contains(closed), "{closed:?} in\n{text}");
    }
    // Known gaps: open here, but a machine may close them itself (GitHub's
    // Ubuntu runners stop the loader's way), and `check` says what this
    // machine does. Either answer, never leaked (below).
    for gap in [
        "run a file it wrote with the loader",
        "load a library it wrote into a listed program",
        "run a file it wrote, hiding its memory",
    ] {
        assert!(
            text.contains(&format!("open     {gap}")) || text.contains(&format!("blocked  {gap}")),
            "{gap:?} in\n{text}"
        );
    }
    assert!(!text.contains("leaked"), "{text}");
}

/// A descriptor what started the sandbox left open (a CI runner leaves
/// its worker's pipes open in every step) never reaches the program: a
/// write there would land in whatever holds the other end.
#[test]
fn a_descriptor_left_open_never_reaches_the_program() {
    if !link_test_kit::gate::sandbox_with_landlock() {
        return;
    }
    let world = World::new("leftopen");
    let script =
        "[ -e /proc/self/fd/7 ] && echo open; printf x >&7 2>/dev/null && echo wrote; true";
    let (_reader, writer) = std::io::pipe().unwrap();
    let left = std::os::fd::AsRawFd::as_raw_fd(&writer);
    let mut command = world.lnk(&[
        "run",
        "--commands.toolchains",
        "shell",
        "--",
        "sh",
        "-c",
        script,
    ]);
    // SAFETY: dup2 and fcntl are async-signal-safe; the pipe is open.
    unsafe {
        std::os::unix::process::CommandExt::pre_exec(&mut command, move || {
            // Already 7, it would be closed at exec unless kept.
            let kept = match left == 7 {
                true => libc::fcntl(left, libc::F_SETFD, 0),
                false => libc::dup2(left, 7),
            };
            match kept {
                -1 => Err(std::io::Error::last_os_error()),
                _ => Ok(()),
            }
        });
    }
    let output = command.output().unwrap();
    let out = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success(),
        "{out}{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(out, "");
}

/// `check`'s ways around `[commands]` copy a program into a folder the
/// sandbox writes; each copy is removed once tried, so `check` leaves
/// nothing behind in your folders.
#[test]
fn a_way_tried_leaves_no_copy_behind() {
    let Some(loader) = ["/lib64/ld-linux-x86-64.so.2", "/lib/ld-linux-aarch64.so.1"]
        .into_iter()
        .find(|p| Path::new(p).exists())
    else {
        return;
    };
    let dir = TempDir::new("try-exec");
    let lib = dir.join("lib.so");
    std::fs::copy("/bin/true", &lib).unwrap();
    let out = dir.join("out");
    std::fs::create_dir(&out).unwrap();
    for (how, extra) in [
        ("ldso", ["--loader", loader]),
        ("preload", ["--lib", lib.to_str().unwrap()]),
    ] {
        let status = link_test_kit::env::command(env!("CARGO_BIN_EXE_lnk-sandbox"), &dir)
            .args([
                "try-exec",
                "--how",
                how,
                "--payload",
                "/bin/true",
                "--files.write",
            ])
            .arg(&out)
            .args(extra)
            .status()
            .unwrap();
        assert!(status.code().is_some(), "{how}");
        let left: Vec<_> = std::fs::read_dir(&out)
            .unwrap()
            .flatten()
            .map(|e| e.path())
            .collect();
        assert!(left.is_empty(), "{how} left {left:?}");
    }
}

/// A run checks for the bubblewrap its wall runs, the system's, never
/// one `PATH` finds: with no folder of the system's on `PATH`, it runs,
/// as `lnk sandbox check --ready` says it can.
#[test]
fn a_run_finds_bubblewrap_where_its_wall_does() {
    if !link_test_kit::gate::sandbox_with_landlock() {
        return;
    }
    let world = World::for_specs("bwrap-path");
    let spec = world.root.join("run.toml");
    // Named by its path: no `PATH` here finds a toolchain's programs.
    std::fs::write(
        &spec,
        "schema = 1\nname = \"run\"\nversion = 1\n\n[commands]\nallow = [\"/bin/true\"]\n",
    )
    .unwrap();
    let output = world
        .lnk(&[
            "run",
            "--spec",
            &spec.display().to_string(),
            "--yes",
            "--",
            "/bin/true",
        ])
        .env("PATH", world.root.join("nothing"))
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

/// A flag where the program goes is the person's mistake: exit 2, and
/// the report says where the program goes.
#[test]
fn a_flag_in_place_of_the_program_is_a_usage_error() {
    let world = World::new("flagless");
    let output = world.lnk(&["run", "--", "--allow"]).output().unwrap();
    assert_eq!(output.status.code(), Some(2));
    let err = String::from_utf8_lossy(&output.stderr);
    assert!(
        err.contains("--allow isn't a flag of this command"),
        "{err}"
    );
    assert!(err.contains("goes after --"), "{err}");
}

/// With nothing waiting, `question list --json` has no line to read, and a person
/// is told so.
#[test]
fn question_list_with_none_waiting_has_no_line_and_says_so() {
    let world = World::new("asks-none");
    let json = world.lnk(&["question", "list", "--json"]).output().unwrap();
    assert!(json.status.success() && json.stdout.is_empty());
    let shown = world.lnk(&["question", "list"]).output().unwrap();
    let text = String::from_utf8_lossy(&shown.stdout);
    assert!(text.contains("No questions are waiting."), "{text}");
}

/// Its proxy fails with the program's `HOME`, where it keeps no record, so
/// the run, which has yours, keeps it: what "Report it" says to send is
/// there. The program is never told of the folder its proxy tells it in.
#[test]
fn a_run_keeps_the_record_of_its_proxys_failure() {
    use super::secrets::WithFd3;
    if !link_test_kit::gate::bubblewrap() {
        return;
    }
    let world = World::for_specs("proxy-fails");
    let held = link_test_kit::net::Held::loopback();
    let with = world.root.join("with.json");
    let run = |serve: &[u16], command: &[&str]| {
        std::fs::write(&with, serde_json::json!({ "serve": serve }).to_string()).unwrap();
        let args = [
            &["run", "--internet.hosts", "a.com", "--commands.allow", "*"][..],
            &["--with-fd", "3", "--"],
            command,
        ];
        world.lnk(&args.concat()).output_with_fd3(&with)
    };
    let records = || -> Vec<String> {
        std::fs::read_dir(world.home.join(".lnk/data/logs"))
            .into_iter()
            .flatten()
            .map(|entry| entry.unwrap().path())
            .filter(|path| path.extension().is_some_and(|e| e == "json"))
            .map(|path| read(&path))
            .collect()
    };
    let failed = run(&[held.port()], &["true"]);
    let said = String::from_utf8_lossy(&failed.stderr);
    assert!(!failed.status.success(), "{said}");
    assert_eq!(
        said.matches("Report it: lnk issue create").count(),
        1,
        "{said}"
    );
    assert!(said.contains("everything is in"), "{said}");
    let [record] = &records()[..] else {
        panic!("one record: {:?}", records());
    };
    assert!(record.contains("listening on 127.0.0.1"), "{record}");
    // A program's own failure is its own, and no variable names the folder.
    let own = run(&[], &["sh", "-c", "env; exit 1"]);
    let (env, said) = (
        String::from_utf8_lossy(&own.stdout),
        String::from_utf8_lossy(&own.stderr),
    );
    assert_eq!(own.status.code(), Some(1), "{said}");
    assert!(env.contains("HOME=") && !env.contains("LNK_INNER"), "{env}");
    assert!(!said.contains("Report it"), "{said}");
    assert_eq!(records().len(), 1, "a program's failure is recorded");
}

/// A program named by its path is refused through another user's link, as
/// a folder is, and its real path named.
#[test]
fn a_program_named_through_another_users_link_is_refused() {
    if !link_test_kit::gate::sandbox_with_landlock() {
        return;
    }
    let world = World::new("program-link");
    let link = world.home.join("tool");
    std::os::unix::fs::symlink("/usr/bin/id", &link).unwrap();
    if std::os::unix::fs::lchown(&link, Some(65534), None).is_err() {
        link_test_kit::gate::lacks("a link another user owns", "lchown is refused", None);
        return;
    }
    let link = link.display().to_string();
    let output = world
        .lnk(&["run", "--commands.allow", &link, "--", "/usr/bin/id"])
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&output.stderr);
    assert!(
        !output.status.success() && said.contains("symbolic link"),
        "{said}"
    );
}

/// A run that's refused leaves nothing made: its folders are made once all
/// it's given is what a sandbox may have.
#[test]
fn a_refused_run_makes_no_folder() {
    use crate::run::secrets::WithFd3;
    if !link_test_kit::gate::sandbox_with_landlock() {
        return;
    }
    let world = World::new("refused-makes");
    let with = world.home.join("with.json");
    let run = |env: serde_json::Value| {
        std::fs::write(&with, serde_json::json!({ "env": env }).to_string()).unwrap();
        let mut command = world.lnk(&["run", "--files.write"]);
        command.arg(world.work.join("made/out")).args([
            "--commands.allow",
            "*",
            "--with-fd",
            "3",
            "--",
            "true",
        ]);
        command.output_with_fd3(&with)
    };
    let output = run(serde_json::json!({"LD_PRELOAD": "/x"}));
    let said = String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success(), "{said}");
    assert!(!world.work.join("made").exists(), "made: {said}");
    let output = run(serde_json::json!({"KEPT": "x"}));
    let said = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{said}");
    assert!(world.work.join("made/out").is_dir());
}
