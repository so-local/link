//! `lnk agent stop` of an agent running in a terminal (`lnk agent start
//! --foreground`) ends everything started for it: its harness, and its
//! scheduler's runner (`lnk-scheduler-tool run`), which its bridge
//! started beside it; and one killed outright leaves its harness to end
//! with it.

mod environment;
mod failing;
mod meanwhile;
mod two_agents;
mod unnamed;

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::time::Duration;

use link_test_kit::TempDir;

use crate::common;

/// A harness that takes messages from others (`from`) at its endpoint,
/// so it has a scheduler and a bridge, and runs until it's stopped. Its
/// one port, the first of its agent's block, it never serves.
const LASTING: &str = r#"#!/bin/sh
case "$1" in
  contract) printf '{"version":1,"proxy":false,"folders":true,"from":true,"ports":1}' ;;
  command) printf '{"argv":["/bin/sleep","300"],"ports":[%s]}' "$LNK_PORT" ;;
  endpoint) printf '"http://127.0.0.1:%s"' "$LNK_PORT" ;;
  *) exit 0 ;;
esac
"#;

/// Link scheduler standing in: its runner keeps its flags in
/// `runner.args` and its process's ID in `runner.pid` beside it, and
/// runs until it's ended; the calendar's
/// entry put in place or taken away (`cron install`, `cron uninstall`)
/// is a line of `calendar.log` beside it; anything else (its tool's
/// definition) does nothing.
const SCHEDULER: &str = r#"#!/bin/sh
if [ "$1" = run ]; then
  echo "$@" > "$(dirname "$0")/runner.args"
  echo $$ > "$(dirname "$0")/runner.pid"
  exec /bin/sleep 300
fi
[ "$1" != cron ] || echo "cron $2" >> "$(dirname "$0")/calendar.log"
exit 0
"#;

/// Link run and Link file, standing in: only defined, never called.
const TOOL: &str = "#!/bin/sh\nexit 0\n";

struct World {
    _root: TempDir,
    home: PathBuf,
    bin: PathBuf,
    core: PathBuf,
}

impl World {
    fn new(test: &str) -> Self {
        let root = TempDir::new(&format!("stop-{test}"));
        let (home, bin) = (root.join("home"), root.join("bin"));
        std::fs::create_dir_all(home.join("Link/Agents/main")).unwrap();
        std::fs::create_dir_all(&bin).unwrap();
        for (name, script) in [
            ("lnk-lasting", LASTING),
            ("lnk-scheduler-tool", SCHEDULER),
            ("lnk-run-tool", TOOL),
            ("lnk-file-tool", TOOL),
        ] {
            link_test_kit::write_program(&bin.join(name), script).unwrap();
        }
        let core = common::core_with_sandbox(&bin);
        World {
            _root: root,
            home,
            bin,
            core,
        }
    }

    #[expect(clippy::disallowed_methods, reason = "moves onto the testing kit")]
    fn command(&self, args: &[&str]) -> Command {
        let mut command = Command::new(crate::common::harness(&self.bin));
        let runtime = link_test_kit::env::made_runtime(&self.home);
        command
            .args(args)
            .env_clear()
            .env("HOME", &self.home)
            .env("XDG_RUNTIME_DIR", &runtime)
            // Never the systemd this machine may run for its user.
            .env("LNK_TEST_USER_RUNTIME", &runtime)
            .env("PATH", format!("{}:/usr/bin:/bin", self.bin.display()))
            .env("LNK_EXE", &self.core)
            .env("LNK_SERVICES", "off")
            .env("ANTHROPIC_API_KEY", "sk-ant-test-key")
            .env("HTTPS_PROXY", crate::common::UNREACHED)
            .env("NO_PROXY", "")
            .stdin(Stdio::null());
        command
    }

    fn lnk(&self, args: &[&str]) -> Output {
        self.command(args).output().unwrap()
    }

    /// `lnk agent create <name>` in a terminal, running until it's
    /// stopped.
    fn start(&self, name: &str) -> Child {
        self.start_with(name, "")
    }

    /// [`World::start`], `scheduler` more of its spec's
    /// `[tool.scheduler]`.
    fn start_with(&self, name: &str, scheduler: &str) -> Child {
        let spec = self.home.join("scheduler-on.toml");
        std::fs::write(
            &spec,
            format!("schema = 1\n[tool.scheduler]\nenabled = true\n{scheduler}"),
        )
        .unwrap();
        let spec = spec.to_str().unwrap();
        let files = self.home.join("Link/Agents").join(name).join("home");
        let files = files.display().to_string();
        let mut args = vec![
            "create",
            name,
            "--harness",
            "lasting",
            "--model.service",
            "anthropic",
            "--spec",
            spec,
            "--foreground",
            "--run.files",
            &files,
        ];
        if !link_test_kit::gate::sandbox_with_landlock() {
            args.push("--no-sandbox");
        }
        self.command(&args)
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap()
    }
}

/// Whether process `pid` runs: one ended but not yet reaped (a zombie,
/// whose parent left it to whoever reaps here) doesn't.
#[expect(clippy::disallowed_methods, reason = "moves onto the testing kit")]
fn alive(pid: i32) -> bool {
    let output = Command::new("ps")
        .args(["-o", "stat=", "-p", &pid.to_string()])
        .output()
        .unwrap();
    let stat = String::from_utf8_lossy(&output.stdout);
    !stat.trim().is_empty() && !stat.trim().starts_with('Z')
}

/// Waits until the start in a terminal `started` runs its harness, each
/// sandbox set up: stopped sooner, bubblewrap's own first process can
/// outlive the stop ([`common::sandboxes_set_up`]), and with no sandbox
/// begun yet every sandbox of none is set up, so the harness and its
/// proxy, inside it, are waited for too.
fn harness_running(started: &Child) {
    let start = i32::try_from(started.id()).unwrap();
    link_test_kit::eventually(
        "its harness to run, set up",
        Duration::from_secs(30),
        || {
            let found = descendants(start);
            let runs = |what: &str| found.iter().any(|(_, cmdline)| cmdline.contains(what));
            let inside = !link_test_kit::gate::sandbox_with_landlock()
                || (runs("proxy-inside") && runs("/bin/sleep\x00300"));
            (inside && common::sandboxes_set_up(found.into_iter().map(|(pid, _)| pid)))
                .then_some(())
        },
    );
}

fn runner(bin: &Path) -> Option<i32> {
    std::fs::read_to_string(bin.join("runner.pid"))
        .ok()
        .and_then(|pid| pid.trim().parse().ok())
}

#[test]
fn a_stop_ends_the_scheduler_runner_of_an_agent_in_a_terminal() {
    let world = World::new("terminal");
    let mut started = world.start("main");
    let found = link_test_kit::within("its runner to start", Duration::from_secs(60), || {
        runner(&world.bin)
    });
    if let Err(timed_out) = found {
        let _ = started.kill();
        let output = started.wait_with_output().unwrap();
        panic!("{timed_out}: {}", String::from_utf8_lossy(&output.stderr));
    }
    let pid = runner(&world.bin).unwrap();
    assert!(alive(pid));
    harness_running(&started);

    let stopped = world.lnk(&["-a", "main", "stop"]);
    assert!(
        stopped.status.success(),
        "{}",
        String::from_utf8_lossy(&stopped.stderr)
    );
    // Its runner ends with it, not before the stop returns.
    let ended = link_test_kit::within(
        "its scheduler's runner to end",
        Duration::from_secs(10),
        || !alive(pid),
    )
    .is_err();
    // Its terminal's process has ended too.
    link_test_kit::eventually(
        "its terminal's process to end",
        Duration::from_secs(10),
        || matches!(started.try_wait(), Ok(Some(_))),
    );
    if ended {
        // SAFETY: the stand-in runner this test started, left behind.
        unsafe { libc::kill(pid, libc::SIGKILL) };
    }
    assert!(!ended, "its scheduler's runner ({pid}) outlived its stop");
    // Nor anything else of Link's started for it (K8).
    link_test_kit::eventually(
        "nothing of its left running",
        Duration::from_secs(10),
        || {
            let left = link_test_kit::left_under(&world._root);
            left.is_empty().then_some(()).ok_or(left)
        },
    );
}

/// The last agent's stop returns once the bridges every agent here
/// shared have ended, so nothing started for it is running when it says
/// it's stopped. The sandbox's bridge is started as the agent's proxy
/// starts it at its first call.
#[test]
fn the_last_agents_stop_returns_once_its_bridges_have_ended() {
    let world = World::new("bridges");
    let mut started = world.start("main");
    let found = link_test_kit::within("its runner to start", Duration::from_secs(60), || {
        runner(&world.bin)
    });
    if let Err(timed_out) = found {
        let _ = started.kill();
        let output = started.wait_with_output().unwrap();
        panic!("{timed_out}: {}", String::from_utf8_lossy(&output.stderr));
    }
    harness_running(&started);
    let runtime = link_files::layout::Root::Runtime
        .default_in(&link_test_kit::env::made_runtime(&world.home));
    let socket = link_files::layout::Runtime::Bridges
        .at(&runtime)
        .join("sandbox.sock");
    let lnk = world.home.join(".lnk");
    let mut bridge = link_test_kit::env::command(common::sandbox_module(), &world.home);
    bridge
        .arg("bridge")
        .arg("--socket")
        .arg(&socket)
        .arg("--keys")
        .arg(link_files::layout::Hidden::AgentCredentials.at(&lnk))
        .arg("--settings")
        .arg(&lnk)
        .arg("--runtime")
        .arg(&runtime)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let _bridge = link_test_kit::ChildGroup::spawn(&mut bridge).unwrap();
    let serving = || std::os::unix::net::UnixStream::connect(&socket).is_ok();
    link_test_kit::eventually("its bridge to serve", Duration::from_secs(30), || {
        serving().then_some(())
    });

    let stopped = world.lnk(&["-a", "main", "stop"]);
    assert!(
        stopped.status.success(),
        "{}",
        String::from_utf8_lossy(&stopped.stderr)
    );
    let left = serving();
    link_test_kit::eventually(
        "its terminal's process to end",
        Duration::from_secs(10),
        || matches!(started.try_wait(), Ok(Some(_))),
    );
    assert!(!left, "its bridge served on once it said it stopped");
}

/// `lnk uninstall`, keeping every part, stops each agent as `lnk agent
/// stop` does: once its module says so, the bridges every agent here
/// shared have ended, so nothing started for it runs while lnk is
/// removed. The sandbox's bridge is started as the agent's proxy starts
/// it at its first call.
#[test]
fn an_uninstall_stops_its_agents_bridges_too() {
    let world = World::new("uninstall");
    let mut started = world.start("main");
    let found = link_test_kit::within("its runner to start", Duration::from_secs(60), || {
        runner(&world.bin)
    });
    if let Err(timed_out) = found {
        let _ = started.kill();
        let output = started.wait_with_output().unwrap();
        panic!("{timed_out}: {}", String::from_utf8_lossy(&output.stderr));
    }
    harness_running(&started);
    let runtime = link_files::layout::Root::Runtime
        .default_in(&link_test_kit::env::made_runtime(&world.home));
    let socket = link_files::layout::Runtime::Bridges
        .at(&runtime)
        .join("sandbox.sock");
    let lnk = world.home.join(".lnk");
    let mut bridge = link_test_kit::env::command(common::sandbox_module(), &world.home);
    bridge
        .arg("bridge")
        .arg("--socket")
        .arg(&socket)
        .arg("--keys")
        .arg(link_files::layout::Hidden::AgentCredentials.at(&lnk))
        .arg("--settings")
        .arg(&lnk)
        .arg("--runtime")
        .arg(&runtime)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let _bridge = link_test_kit::ChildGroup::spawn(&mut bridge).unwrap();
    let serving = || std::os::unix::net::UnixStream::connect(&socket).is_ok();
    link_test_kit::eventually("its bridge to serve", Duration::from_secs(30), || {
        serving().then_some(())
    });

    // What `lnk uninstall` asks of each module, before removing it.
    let uninstalled = world.lnk(&["uninstall"]);
    assert!(
        uninstalled.status.success(),
        "{}",
        String::from_utf8_lossy(&uninstalled.stderr)
    );
    let left = serving();
    link_test_kit::eventually(
        "its terminal's process to end",
        Duration::from_secs(10),
        || matches!(started.try_wait(), Ok(Some(_))),
    );
    assert!(!left, "its bridge served on once the uninstall stopped it");
}

/// An agent whose settings don't parse is stopped by its name, as `lnk
/// upgrade` and `lnk uninstall` ask.
#[test]
fn an_agent_whose_settings_do_not_parse_is_stopped_too() {
    let world = World::new("torn");
    std::fs::create_dir_all(world.home.join("Link/Agents/main/home")).unwrap();
    let mut started = world.start("main");
    link_test_kit::eventually("its runner to start", Duration::from_secs(60), || {
        runner(&world.bin)
    });
    harness_running(&started);
    let settings = link_files::layout::Home::AgentSettings
        .at(&world.home.join("Link"))
        .join("main/agent.toml");
    std::fs::write(&settings, "schema = 1\n[[[torn").unwrap();
    let told = world.lnk(&["uninstall"]);
    let ended = link_test_kit::within(
        "its terminal's process to end",
        Duration::from_secs(10),
        || matches!(started.try_wait(), Ok(Some(_))),
    );
    if ended.is_err() {
        started.kill().unwrap();
        started.wait().unwrap();
    }
    assert!(
        told.status.success(),
        "{}",
        String::from_utf8_lossy(&told.stderr)
    );
    assert!(ended.is_ok(), "it ran on");
}

/// An agent in a terminal whose spec says the calendar wakes its
/// scheduler (`driver = "cron"`) has the calendar's entry put in place
/// as its start in the background does, and runs no runner beside it;
/// its stop takes the entry away.
#[test]
fn an_agent_in_a_terminal_has_the_calendar_wake_its_scheduler() {
    let world = World::new("calendar");
    let calendar = world.bin.join("calendar.log");
    let mut started = world.start_with("main", "driver = \"cron\"\n");
    let installed = link_test_kit::within(
        "the calendar's entry to be put in place",
        Duration::from_secs(60),
        || std::fs::read_to_string(&calendar).is_ok_and(|log| log.contains("cron install")),
    );
    if let Err(timed_out) = installed {
        let _ = started.kill();
        let output = started.wait_with_output().unwrap();
        panic!("{timed_out}: {}", String::from_utf8_lossy(&output.stderr));
    }
    assert_eq!(runner(&world.bin), None, "a runner ran beside it");
    harness_running(&started);
    let stopped = world.lnk(&["-a", "main", "stop"]);
    assert!(
        stopped.status.success(),
        "{}",
        String::from_utf8_lossy(&stopped.stderr)
    );
    link_test_kit::eventually(
        "its terminal's process to end",
        Duration::from_secs(10),
        || matches!(started.try_wait(), Ok(Some(_))),
    );
    assert_eq!(
        std::fs::read_to_string(&calendar).unwrap(),
        "cron install\ncron uninstall\n"
    );
}

/// A start in a terminal killed outright (SIGKILL, which it can't pass
/// on) leaves nothing it started running to hold the agent's ports: its
/// sandbox, the sandbox's proxy (`lnk-sandbox proxy-inside`) and its
/// harness end with it, not only the start's own child.
#[test]
fn a_start_killed_outright_leaves_nothing_running() {
    if !link_test_kit::gate::sandbox_with_landlock() {
        return;
    }
    let world = World::new("killed");
    let mut started = world.start("main");
    let start = i32::try_from(started.id()).unwrap();
    // Everything it started, once its harness (`sleep 300`) and its
    // sandbox's proxy run and each sandbox is set up: killed sooner,
    // bubblewrap's own first process can outlive it
    // ([`common::sandboxes_set_up`]).
    let found = link_test_kit::within("its harness to run", Duration::from_secs(60), || {
        let started = descendants(start);
        let runs = |what: &str| started.iter().any(|(_, cmdline)| cmdline.contains(what));
        (runs("/bin/sleep\x00300")
            && runs("proxy-inside")
            && common::sandboxes_set_up(started.iter().map(|(pid, _)| *pid)))
        .then_some(started)
    });
    let running = match found {
        Ok(running) => running,
        Err(timed_out) => {
            let _ = started.kill();
            let output = started.wait_with_output().unwrap();
            panic!("{timed_out}: {}", String::from_utf8_lossy(&output.stderr));
        }
    };
    started.kill().unwrap();
    started.wait().unwrap();
    let left = || -> Vec<&(i32, String)> {
        running
            .iter()
            .filter(|(pid, cmdline)| {
                alive(*pid)
                    && std::fs::read(format!("/proc/{pid}/cmdline"))
                        .is_ok_and(|now| String::from_utf8_lossy(&now) == *cmdline)
            })
            .collect()
    };
    let ended = link_test_kit::within("what it started to end", Duration::from_secs(10), || {
        left().is_empty().then_some(())
    });
    if ended.is_err() {
        let left: Vec<(i32, String)> = left().into_iter().cloned().collect();
        for (pid, _) in &left {
            // SAFETY: a plain kill, of what this test started, left behind.
            unsafe { libc::kill(*pid, libc::SIGKILL) };
        }
        panic!("these outlived the start: {left:?}");
    }
}

/// Every process descended from `pid`, each with its command line (its
/// arguments joined by NUL).
fn descendants(pid: i32) -> Vec<(i32, String)> {
    let parents: Vec<(i32, i32)> = std::fs::read_dir("/proc")
        .unwrap()
        .flatten()
        .filter_map(|entry| {
            let child: i32 = entry.file_name().to_str()?.parse().ok()?;
            let stat = std::fs::read_to_string(entry.path().join("stat")).ok()?;
            let parent = stat
                .rsplit_once(')')?
                .1
                .split_whitespace()
                .nth(1)?
                .parse()
                .ok()?;
            Some((child, parent))
        })
        .collect();
    let mut found = vec![pid];
    let mut at = 0;
    while at < found.len() {
        let of = found[at];
        found.extend(parents.iter().filter(|(_, p)| *p == of).map(|(c, _)| *c));
        at += 1;
    }
    found
        .into_iter()
        .skip(1)
        .filter_map(|pid| {
            let cmdline = std::fs::read(format!("/proc/{pid}/cmdline")).ok()?;
            Some((pid, String::from_utf8_lossy(&cmdline).into_owned()))
        })
        .collect()
}

/// An agent here on a team starts its runner with the flags the
/// scheduler takes: its team, by its ID.
#[test]
fn a_member_of_a_team_starts_its_runner_with_its_team() {
    const ID: &str = "a1b2c3d4e5f6";
    const TEAM: &str = "d3e4s5g6n7a8";
    let world = World::new("team-member");
    common::write_agent(
        &world.home,
        "main",
        &format!(
            "id = \"agent:{ID}\"\nharness = \"lasting\"\n[behavior.tool.scheduler]\nenabled = true\n"
        ),
    );
    let file = format!(
        "schema = 1\nid = \"{TEAM}\"\nname = \"design\"\n[member.main]\nid = \"{ID}\"\n\
         [member.ada]\nid = \"b1b2c3d4e5f6\"\n"
    );
    let teams = link_files::layout::Home::TeamSpecs.at(&world.home.join("Link"));
    std::fs::create_dir_all(&teams).unwrap();
    std::fs::write(teams.join("design.toml"), file).unwrap();
    let files = world.home.join("Link/Agents/main/home");
    let files = files.display().to_string();
    let mut args = vec![
        "-a",
        "main",
        "start",
        "--model.service",
        "anthropic",
        "--foreground",
        "--run.files",
        &files,
    ];
    if !link_test_kit::gate::sandbox_with_landlock() {
        args.push("--no-sandbox");
    }
    let mut started = world
        .command(&args)
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // Its runner starts, or its start ends first, saying why.
    let found =
        link_test_kit::within(
            "its runner to start",
            Duration::from_secs(60),
            || match started.try_wait() {
                Ok(None) => runner(&world.bin).map(Some),
                _ => Some(None),
            },
        );
    if !matches!(found, Ok(Some(_))) {
        let _ = started.kill();
        let output = started.wait_with_output().unwrap();
        panic!("{found:?}: {}", String::from_utf8_lossy(&output.stderr));
    }
    let flags = std::fs::read_to_string(world.bin.join("runner.args")).unwrap();
    harness_running(&started);
    let stopped = world.lnk(&["-a", "main", "stop"]);
    assert!(
        stopped.status.success(),
        "{}",
        String::from_utf8_lossy(&stopped.stderr)
    );
    link_test_kit::eventually(
        "its terminal's process to end",
        Duration::from_secs(10),
        || matches!(started.try_wait(), Ok(Some(_))),
    );
    assert!(
        flags.contains(&format!("--team-id design={TEAM}")),
        "{flags}"
    );
}

/// Deleted with a damaged record of its calendar entry, an agent leaves no
/// entry behind: it's taken away by its label.
#[test]
fn a_damaged_calendar_record_leaves_no_entry() {
    let world = World::new("torn-calendar");
    common::write_agent(&world.home, "main", "harness = \"lasting\"\n");
    let record = world.home.join(".lnk/safe/agents/main/scheduler-cron.json");
    std::fs::write(&record, "{broken").unwrap();
    let deleted = world
        .command(&["delete", "main", "--yes"])
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&deleted.stderr);
    assert!(deleted.status.success(), "{said}");
    let calendar = std::fs::read_to_string(world.bin.join("calendar.log")).unwrap_or_default();
    assert_eq!(calendar, "cron uninstall\n", "{said}");
}

/// A note of a moved agent that can't be read keeps no uninstall from
/// finishing: every agent here is still said, and all of them go, with the
/// note named, since where that agent went isn't known.
#[test]
fn an_uninstall_goes_on_past_a_torn_note_of_a_moved_agent() {
    let world = World::new("torn");
    std::fs::create_dir_all(world.home.join("Link/Agents/main/home")).unwrap();
    let notes = link_files::layout::Hidden::Moved.in_home(&world.home);
    std::fs::create_dir_all(&notes).unwrap();
    std::fs::write(notes.join("1-work.toml"), "schema = ").unwrap();
    let asked = world.lnk(&["uninstall", "--parts", "--json"]);
    let said = String::from_utf8_lossy(&asked.stderr);
    assert!(asked.status.success(), "{said}");
    let kept: serde_json::Value = serde_json::from_slice(&asked.stdout).unwrap();
    let about = kept["parts"][0]["about"].as_str().unwrap();
    assert!(about.ends_with("(main)"), "{kept}");
    // It doesn't run, so it isn't said to stop.
    assert_eq!(kept.get("stops"), None, "{kept}");
    let stays = kept["stays"].as_str().unwrap();
    assert!(stays.contains("1-work.toml"), "{kept}");
    for args in [&["uninstall"][..], &["uninstall", "--delete", "agents"]] {
        let told = world.lnk(args);
        let said = String::from_utf8_lossy(&told.stderr);
        assert!(told.status.success(), "{args:?}: {said}");
    }
    assert!(!notes.exists() && !world.home.join("Link/Agents").exists());
}

/// An agent whose terminal closed without a word is carried no more, and
/// is no longer asleep: nothing here wakes it, or starts it for a change.
#[test]
fn an_agent_whose_terminal_closed_is_not_asleep() {
    let world = World::new("closed");
    let bridges = link_files::layout::Hidden::SharedBridges.at(&world.home.join(".lnk"));
    let record = bridges.join("agents/abcdefghijk1.json");
    let asleep = bridges.join("asleep/abcdefghijk1");
    for path in [&record, &asleep] {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, "").unwrap();
    }
    let closed = link_agent::bridges::Record {
        name: "main".into(),
        runner: None,
        foreground: true,
        sleep: None,
    };
    std::fs::write(&record, link_files::saved::print_json(&closed).unwrap()).unwrap();
    let mut serving = link_test_kit::env::command(env!("CARGO_BIN_EXE_lnk-agent"), &world.home);
    serving
        .arg("bridges")
        .arg(&bridges)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let _serving = link_test_kit::ChildGroup::spawn(&mut serving).unwrap();
    link_test_kit::eventually("its record to go", Duration::from_secs(30), || {
        !record.exists()
    });
    link_test_kit::eventually("its mark to go", Duration::from_secs(5), || {
        !asleep.exists()
    });
}

/// What `systemctl` says to a user with no manager of their own.
const NO_SYSTEMD: &str =
    "#!/bin/sh\necho 'Failed to connect to bus: No medium found' >&2\nexit 1\n";

/// A harness as [`LASTING`], serving its port once it runs, so its start
/// in the background is over once it does.
const SERVING: &str = r#"#!/bin/sh
case "$1" in
  contract) printf '{"version":1,"proxy":false,"folders":true,"from":true,"ports":1}' ;;
  command) printf '{"argv":["/usr/bin/python3","-Im","http.server","--bind","127.0.0.1","%s"],"ports":[%s]}' "$LNK_PORT" "$LNK_PORT" ;;
  endpoint) printf '"http://127.0.0.1:%s"' "$LNK_PORT" ;;
  *) exit 0 ;;
esac
"#;

/// A harness as [`SERVING`], of a program of the test's own beside it
/// ([`own_harness`]).
const OWN: &str = r#"#!/bin/sh
case "$1" in
  contract) printf '{"version":1,"proxy":false,"folders":true,"from":true,"ports":1}' ;;
  command) printf '{"argv":["/usr/bin/python3","-I","%s/harness.py","%s"],"ports":[%s]}' "$(dirname "$0")" "$LNK_PORT" "$LNK_PORT" ;;
  endpoint) printf '"http://127.0.0.1:%s"' "$LNK_PORT" ;;
  *) exit 0 ;;
esac
"#;

/// Makes [`OWN`]'s program in `world`: it serves its port, says its
/// process's number in `harness.pid` beside it, and does `asked`, a Python
/// handler, when it's asked to stop.
fn own_harness(world: &World, asked: &str) {
    let program = format!(
        r#"import http.server, os, pathlib, signal, sys, time
signal.signal(signal.SIGTERM, {asked})
said = pathlib.Path(__file__).with_name("harness.pid")
part = said.with_suffix(".part")
part.write_text(str(os.getpid()))
part.rename(said)
http.server.test(http.server.SimpleHTTPRequestHandler, bind="127.0.0.1", port=int(sys.argv[1]))
"#
    );
    std::fs::write(world.bin.join("harness.py"), program).unwrap();
}

/// What reaps each process left without its parent, as a machine's first
/// process does and a container's may not: it runs the command after its
/// first argument, writes how that ended there, and goes on reaping.
const REAPER: &str = r#"import ctypes, os, pathlib, subprocess, sys
assert ctypes.CDLL(None).prctl(36, 1, 0, 0, 0) == 0  # PR_SET_CHILD_SUBREAPER
ran = subprocess.run(sys.argv[2:], stdin=subprocess.DEVNULL, capture_output=True, text=True)
said = pathlib.Path(sys.argv[1] + ".writing")
said.write_text(f"{ran.returncode}\n{ran.stdout}{ran.stderr}")
said.rename(sys.argv[1])
while True:
    os.wait()
"#;

/// What Link kept of agent `main`'s detached service named `kind`: its
/// main process, none once it's forgotten.
fn detached(world: &World, kind: &str) -> Option<i32> {
    let services = link_files::layout::Hidden::Services.at(&world.home.join(".lnk"));
    std::fs::read_dir(services)
        .into_iter()
        .flatten()
        .map(|entry| entry.unwrap().path())
        .filter(|path| {
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            name.starts_with(&format!("lnk-{kind}-"))
        })
        .find_map(|path| {
            let kept = std::fs::read(path.join("detached.json")).ok()?;
            let kept: serde_json::Value = serde_json::from_slice(&kept).unwrap();
            kept["main"]["pid"].as_i64().map(|pid| pid as i32)
        })
}

/// `args`, with this user's services on.
fn background(world: &World, args: &[&str]) -> Output {
    let mut command = world.command(args);
    command.env_remove("LNK_SERVICES");
    command.output().unwrap()
}

/// All that `output` holds.
fn said(output: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

/// Agent `main` made and started in the background with no sandbox, where
/// this user has no systemd, on `harness`, once its scheduler's runner
/// runs; what its start leaves without a parent is reaped until the
/// returned group is dropped.
fn made_in_background(world: &World, harness: &str) -> link_test_kit::ChildGroup {
    made_with(world, harness, "")
}

/// [`made_in_background`], `spec` added to its spec.
fn made_with(world: &World, harness: &str, spec: &str) -> link_test_kit::ChildGroup {
    made_from(world, harness, spec, &[])
}

/// [`made_with`], from a terminal with the variables `own` too.
fn made_from(
    world: &World,
    harness: &str,
    spec: &str,
    own: &[(&str, &str)],
) -> link_test_kit::ChildGroup {
    let added = spec;
    link_test_kit::write_program(&world.bin.join("lnk-lasting"), harness).unwrap();
    link_test_kit::write_program(&world.bin.join("systemctl"), NO_SYSTEMD).unwrap();
    let spec = world.home.join("scheduler-on.toml");
    let text = format!("schema = 1\n[tool.scheduler]\nenabled = true\n{added}");
    std::fs::write(&spec, text).unwrap();
    let files = world.home.join("Link/Agents/main/home");
    let made = world._root.join("made");
    let mut making = world.command(&[]);
    making.env_remove("LNK_SERVICES").envs(own.iter().copied());
    let mut reaper = link_test_kit::env::command("/usr/bin/python3", &world.home);
    reaper
        .envs(
            making
                .get_envs()
                .filter_map(|(name, value)| Some((name, value?))),
        )
        .args(["-Ic", REAPER])
        .arg(&made)
        .arg(making.get_program())
        .args(["create", "main", "--harness", "lasting"])
        .args(["--model.service", "anthropic", "--no-sandbox"])
        .arg("--spec")
        .arg(&spec)
        .arg("--run.files")
        .arg(&files);
    let reaper = link_test_kit::ChildGroup::spawn(&mut reaper).unwrap();
    link_test_kit::eventually("its start to end", Duration::from_secs(60), || {
        made.exists()
    });
    let made = std::fs::read_to_string(&made).unwrap();
    assert!(made.starts_with("0\n"), "{made}");
    link_test_kit::eventually("its runner to start", Duration::from_secs(30), || {
        runner(&world.bin)
    });
    reaper
}

/// The process of a harness that says it in `harness.pid`.
fn harness(world: &World) -> i32 {
    let at = world.bin.join("harness.pid");
    link_test_kit::wait::appears("its harness to run", &at, Duration::from_secs(60));
    std::fs::read_to_string(at).unwrap().parse().unwrap()
}

/// Ends a process of a test's own, whatever happened.
struct End(i32);
impl Drop for End {
    fn drop(&mut self) {
        // SAFETY: a signal to a process the test's own agent ran.
        unsafe { libc::kill(self.0, libc::SIGKILL) };
    }
}

/// An agent's own process killed outright takes its harness with it, one
/// that ignores every stop too: nothing answers beside the next start with
/// what the agent no longer has.
#[test]
fn a_harness_never_outlives_its_agents_own_process() {
    if !link_test_kit::gate::program("/usr/bin/python3", &["-Ic", "import http.server"]) {
        return;
    }
    let world = World::new("agent-killed");
    let _reap = Reap(&world);
    own_harness(&world, "signal.SIG_IGN");
    let _reaper = made_in_background(&world, OWN);
    let harness = harness(&world);
    let _end = End(harness);
    let agent = detached(&world, "agent").expect("its service's process");
    // SAFETY: a signal to the group this test's own agent leads.
    unsafe { libc::kill(-agent, libc::SIGKILL) };
    link_test_kit::eventually("its harness to end", Duration::from_secs(10), || {
        !alive(harness)
    });
    let stopped = background(&world, &["stop", "--agent", "main"]);
    assert!(stopped.status.success(), "{}", said(&stopped));
}

/// A start in a terminal killed outright leaves its harness finishing its
/// turn: `lnk agent stop` ends it before it says the agent is stopped.
#[test]
fn a_stop_ends_what_a_killed_terminal_left_running() {
    if !link_test_kit::gate::program("/usr/bin/python3", &["-Ic", "import http.server"]) {
        return;
    }
    let world = World::new("terminal-killed");
    // Asked to stop, it takes a moment more.
    own_harness(&world, "lambda *_: (time.sleep(2), os._exit(0))");
    link_test_kit::write_program(&world.bin.join("lnk-lasting"), OWN).unwrap();
    let files = world.home.join("Link/Agents/main/home");
    let mut start = world.command(&["create", "main", "--harness", "lasting", "--foreground"]);
    start
        .args(["--model.service", "anthropic", "--no-sandbox"])
        .arg("--run.files")
        .arg(&files)
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let mut start = start.spawn().unwrap();
    let harness = harness(&world);
    let _end = End(harness);
    start.kill().unwrap();
    start.wait().unwrap();
    let stopped = world.lnk(&["stop", "--agent", "main"]);
    assert!(stopped.status.success(), "{}", said(&stopped));
    assert!(!alive(harness), "it's stopped, and its harness runs on");
}

/// With no systemd for this user, a bridge killed outright leaves its
/// scheduler's runner on in its group, which the stop can't take for the
/// bridge's own: the agent itself ends all the same, the stop says what's
/// left and what ends it, and once that's done a start and a stop work.
#[test]
fn what_a_killed_bridge_left_never_keeps_its_agent_running() {
    if !link_test_kit::gate::program("/usr/bin/python3", &["-Ic", "import http.server"]) {
        return;
    }
    let world = World::new("bridge-left");
    // A runner that ends only once killed: its bridge gone, it's told to.
    let lasts = SCHEDULER.replace("  exec /bin/sleep", "  trap '' TERM\n  exec /bin/sleep");
    assert_ne!(lasts, SCHEDULER);
    link_test_kit::write_program(&world.bin.join("lnk-scheduler-tool"), lasts).unwrap();
    let _reap = Reap(&world);
    let _reaper = made_in_background(&world, SERVING);
    let agent = detached(&world, "agent").expect("its service's process");
    let bridge = detached(&world, "bridge").expect("its bridge's process");
    // SAFETY: a signal to the bridge this test's start made.
    unsafe { libc::kill(bridge, libc::SIGKILL) };
    link_test_kit::eventually("its bridge to go", Duration::from_secs(10), || {
        !Path::new(&format!("/proc/{bridge}")).exists()
    });

    let background = |args: &[&str]| background(&world, args);
    let stopped = background(&["stop", "--agent", "main"]);
    let told = said(&stopped);
    assert!(!stopped.status.success(), "{told}");
    assert!(!alive(agent), "its harness ran on: {told}");
    let kill = format!("pkill -KILL -s {bridge}");
    assert!(told.contains(&kill), "{told}");
    let killed = link_test_kit::env::command("/bin/sh", &world.home)
        .args(["-c", &kill])
        .status();
    assert!(killed.unwrap().success());

    let started = background(&["start", "--agent", "main"]);
    assert!(started.status.success(), "{}", said(&started));
    let stopped = background(&["stop", "--agent", "main"]);
    assert!(stopped.status.success(), "{}", said(&stopped));
}

/// A harness given more restarts its agents. One whose start fails, what
/// its killed bridge left still running, was stopped for it: it's never
/// said to run on, and its key for the calls of its last start is no use.
#[test]
fn an_agent_a_failed_restart_stopped_is_never_said_to_run() {
    if !link_test_kit::gate::program("/usr/bin/python3", &["-Ic", "import http.server"]) {
        return;
    }
    let world = World::new("restart-left");
    let lasts = SCHEDULER.replace("  exec /bin/sleep", "  trap '' TERM\n  exec /bin/sleep");
    link_test_kit::write_program(&world.bin.join("lnk-scheduler-tool"), lasts).unwrap();
    let _reap = Reap(&world);
    let _reaper = made_in_background(&world, SERVING);
    let agent = detached(&world, "agent").expect("its service's process");
    let bridge = detached(&world, "bridge").expect("its bridge's process");
    let keys = link_sandbox_binding::Keyring::at(
        &link_files::layout::Hidden::AgentCredentials.at(&world.home.join(".lnk")),
    );
    assert!(!keys.binds_no_one(), "it runs with no key");
    // SAFETY: a signal to the bridge this test's start made.
    unsafe { libc::kill(bridge, libc::SIGKILL) };
    link_test_kit::eventually("its bridge to go", Duration::from_secs(10), || {
        !Path::new(&format!("/proc/{bridge}")).exists()
    });
    // It asks for a risk of its own from now on.
    let asks = SERVING.replace(
        "  *) exit 0",
        "  needs) printf '{\"risks\":[{\"name\":\"bridge\",\"why\":\"to answer\"}]}' ;;\n  *) exit 0",
    );
    link_test_kit::write_program(&world.bin.join("lnk-lasting"), asks).unwrap();
    let given = background(
        &world,
        &[
            "harness-permission",
            "add",
            "bridge",
            "--harness",
            "lasting",
        ],
    );
    let told = said(&given);
    assert!(told.contains("didn't restart"), "{told}");
    assert!(!alive(agent), "{told}");
    assert!(!told.contains("Still running with"), "{told}");
    assert!(told.contains("lnk agent start --agent main"), "{told}");
    assert!(keys.binds_no_one(), "its key is bound still: {told}");
}

/// Ends each detached service of `World`'s agent, whatever happened.
struct Reap<'a>(&'a World);
impl Drop for Reap<'_> {
    fn drop(&mut self) {
        for pid in ["agent", "bridge"]
            .iter()
            .filter_map(|kind| detached(self.0, kind))
        {
            // SAFETY: a signal to the group a service of this test leads.
            unsafe { libc::kill(-pid, libc::SIGKILL) };
        }
    }
}
