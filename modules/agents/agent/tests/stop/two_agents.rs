//! Two agents of one person, one started by what the other runs: a stop,
//! a sleep or a crash of the first ends all of its own, and never what
//! the second is.

use super::*;
use std::io::{Read, Write};

/// A harness's program that answers `/` on its port, runs `start.sh`
/// beside it on `/start`, and on `/detach` starts a program in a session
/// of its own with no word to Link, whose number it answers. `/child`
/// starts it in the harness's own. `/asks` runs `asks.sh` in a session of
/// its own and never waits for it.
const ASKED: &str = r#"import http.server, os, pathlib, subprocess, sys, time
here = pathlib.Path(__file__).parent
class Asked(http.server.BaseHTTPRequestHandler):
    # The messages it says it works on, as a harness with no turn.json does.
    def do_HEAD(self):
        open_ = here / "open-turns"
        with open(here / "looked", "a") as looked:
            looked.write(".")
        self.send_response(200)
        self.send_header("Link-Turns", open_.read_text() if open_.exists() else "0")
        self.end_headers()
    def do_GET(self):
        said = "here"
        if self.path == "/start":
            ran = subprocess.run(["/bin/sh", here / "start.sh"], capture_output=True, text=True)
            said = f"{ran.returncode} {ran.stdout}{ran.stderr}"
        if self.path in ("/detach", "/child"):
            own = subprocess.Popen(["/bin/sleep", "300"], start_new_session=self.path == "/detach")
            said = str(own.pid)
        if self.path == "/asks":
            subprocess.Popen(["/bin/sh", here / "asks.sh"], start_new_session=True)
        self.send_response(200)
        self.end_headers()
        self.wfile.write(said.encode())
(here / f"given.{os.getpid()}").write_text("\n".join(f"{k}={v}" for k, v in os.environ.items()))
(here / f"serves.{sys.argv[1]}").write_text(str(os.getpid()))
http.server.ThreadingHTTPServer(("127.0.0.1", int(sys.argv[1])), Asked).serve_forever()
"#;

/// What the harness on `port` answers `path`; an error where nothing does.
fn ask(port: u16, path: &str) -> std::io::Result<String> {
    let mut stream = std::net::TcpStream::connect(("127.0.0.1", port))?;
    stream.set_read_timeout(Some(Duration::from_secs(90)))?;
    write!(stream, "GET {path} HTTP/1.0\r\n\r\n")?;
    let mut answer = String::new();
    stream.read_to_string(&mut answer)?;
    let body = answer
        .split_once("\r\n\r\n")
        .map(|(_, body)| body.to_string());
    body.ok_or_else(|| std::io::ErrorKind::UnexpectedEof.into())
}

/// `command` as a shell runs it, with its variables alone.
fn shell(command: &Command) -> String {
    let word = |word: &std::ffi::OsStr| format!("'{}'", word.to_str().unwrap());
    let given = command
        .get_envs()
        .filter_map(|(name, value)| Some(format!("{}={}", name.to_str().unwrap(), word(value?))));
    let argv = std::iter::once(command.get_program()).chain(command.get_args());
    let words: Vec<String> = given.chain(argv.map(word)).collect();
    format!("env -i {}", words.join(" "))
}

/// Each port a harness here has served on.
fn ports(world: &World) -> Vec<u16> {
    let entries = std::fs::read_dir(&world.bin).unwrap();
    entries
        .filter_map(|entry| {
            let name = entry.unwrap().file_name().into_string().unwrap();
            name.strip_prefix("serves.")?.parse().ok()
        })
        .collect()
}

/// The port of the harness here that isn't `but`, once it answers there: a
/// start may be done a moment before.
fn serving(world: &World, but: Option<u16>) -> u16 {
    link_test_kit::eventually("a harness to answer", Duration::from_secs(30), || {
        let port = ports(world).into_iter().find(|port| Some(*port) != but);
        port.filter(|port| ask(*port, "/").is_ok())
            .ok_or_else(|| logs(world))
    })
}

/// The log of each service here, for a wait that fails.
fn logs(world: &World) -> String {
    let services = link_files::layout::Hidden::Services.at(&world.home.join(".lnk"));
    let entries = std::fs::read_dir(services).into_iter().flatten();
    let log = |entry: std::io::Result<std::fs::DirEntry>| {
        let kept = std::fs::read(entry.ok()?.path().join("detached.json")).ok()?;
        let kept: serde_json::Value = serde_json::from_slice(&kept).ok()?;
        std::fs::read_to_string(kept["job"]["log"].as_str()?).ok()
    };
    entries.filter_map(log).collect()
}

/// Kills each program Link started here to outlive what started it, by
/// Link's own records of them, whatever happened.
struct Sweep<'a>(&'a World);
impl Drop for Sweep<'_> {
    fn drop(&mut self) {
        let kept = link_files::layout::Hidden::Apart.at(&self.0.home.join(".lnk"));
        for entry in std::fs::read_dir(kept).into_iter().flatten().flatten() {
            let name = entry.file_name().into_string().unwrap_or_default();
            if let Some(Ok(pid)) = name.strip_suffix(".json").map(str::parse::<i32>) {
                // SAFETY: a signal to the group a program of this test leads.
                unsafe { libc::kill(-pid, libc::SIGKILL) };
            }
        }
    }
}

/// `main` running in the background, which has started `other` itself:
/// each one's port. `spec` is added to `main`'s.
fn main_and_other(world: &World, spec: &str) -> (u16, u16, link_test_kit::ChildGroup) {
    std::fs::write(world.bin.join("harness.py"), ASKED).unwrap();
    let reaper = made_with(world, OWN, spec);
    let main = serving(world, None);
    let files = world.home.join("Link/Agents/other/home");
    let mut start = world.command(&["create", "other", "--harness", "lasting"]);
    start
        .env_remove("LNK_SERVICES")
        .args(["--model.service", "anthropic", "--no-sandbox"])
        .arg("--run.files")
        .arg(&files);
    let line = format!("exec {}", shell(&start));
    std::fs::write(world.bin.join("start.sh"), line).unwrap();
    let said = ask(main, "/start").unwrap();
    assert!(said.starts_with("0 "), "{said}");
    let other = serving(world, Some(main));
    assert_eq!(ask(other, "/").unwrap(), "here");
    (main, other, reaper)
}

/// Stopping an agent ends what its harness started in a session of its
/// own, and leaves another agent its harness started as it is.
#[test]
fn a_stop_leaves_an_agent_that_the_stopped_one_started() {
    if !link_test_kit::gate::program("/usr/bin/python3", &["-Ic", "import http.server"]) {
        return;
    }
    let world = World::new("two-agents");
    let _sweep = Sweep(&world);
    let (main, other, _reaper) = main_and_other(&world, "");
    let own: i32 = ask(main, "/detach").unwrap().parse().unwrap();
    // What an uninstall says it stops: those that run.
    let stops = || {
        let asked = background(&world, &["uninstall", "--parts", "--json"]);
        let kept: serde_json::Value = serde_json::from_slice(&asked.stdout).unwrap();
        kept["stops"].as_str().unwrap().to_string()
    };
    assert_eq!(stops(), "Your agents stop: main, other.");
    let stopped = background(&world, &["stop", "--agent", "main"]);
    assert_eq!(stops(), "Your agents stop: other.");
    assert!(stopped.status.success(), "{}", said(&stopped));
    assert!(ask(main, "/").is_err(), "its harness runs on");
    assert!(!alive(own), "what its harness detached runs on");
    let answer = ask(other, "/").expect("the other agent was ended too");
    assert_eq!(answer, "here");
    let stopped = background(&world, &["stop", "--agent", "other"]);
    assert!(stopped.status.success(), "{}", said(&stopped));
    assert!(ask(other, "/").is_err(), "the other runs on once stopped");
}

/// An agent whose own process and its group are killed outright takes
/// its harness with it, and neither ends nor names the one it started: it
/// starts and stops again beside it.
#[test]
fn a_crash_leaves_an_agent_that_the_crashed_one_started() {
    if !link_test_kit::gate::program("/usr/bin/python3", &["-Ic", "import http.server"]) {
        return;
    }
    let world = World::new("two-agents-crash");
    let _sweep = Sweep(&world);
    let (main, other, _reaper) = main_and_other(&world, "");
    let pid = std::fs::read_to_string(world.bin.join(format!("serves.{main}"))).unwrap();
    let harness: i32 = pid.parse().unwrap();
    // SAFETY: the group of the service this test's start made, whose
    // harness is in its session.
    unsafe { libc::kill(-libc::getsid(harness), libc::SIGKILL) };
    link_test_kit::eventually("its harness to end", Duration::from_secs(10), || {
        (!alive(harness)).then_some(())
    });
    assert_eq!(ask(other, "/").expect("the other ended too"), "here");
    for verb in ["start", "stop"] {
        let ran = background(&world, &[verb, "--agent", "main"]);
        assert!(ran.status.success(), "{verb}: {}", said(&ran));
        assert_eq!(ask(other, "/").expect("the other ended too"), "here");
    }
}

/// An agent that restarts itself, or that a program of its own restarts,
/// comes back: the stop it asks for ends that program, and not the
/// restart, whose words are kept.
#[test]
fn an_agent_that_restarts_itself_comes_back() {
    restarts_itself("restarts-itself", "", &["restart"]);
}

/// So does one that changes itself by a command that restarts it, as where
/// its model's key is kept does.
#[test]
fn an_agent_that_changes_itself_comes_back() {
    restarts_itself("changes-itself", "", &["secret", "wire"]);
}

/// So does one whose run was never told the network around it: its own
/// service's job says it.
#[test]
fn an_agent_told_of_no_network_restarts_itself_with_its_services() {
    let untold = "unset LNK_NETWORK_AROUND\n";
    restarts_itself("restarts-untold", untold, &["restart"]);
}

/// So does one that starts itself in the foreground, which the end of the
/// tool that asked would end: it runs in the background, and that's said.
#[test]
fn an_agent_that_starts_itself_in_the_foreground_comes_back() {
    let said = restarts_itself("starts-itself", "", &["start", "--foreground"]);
    assert!(said.contains("in the background"), "{said}");
}

/// An agent that gives itself things while it answers finishes that answer
/// first, however its harness says it works: what it was given is saved and
/// said, and it restarts with all of it, once, when the turn is over.
#[test]
fn an_agent_given_more_by_itself_restarts_once_its_turn_ends() {
    if !link_test_kit::gate::program("/usr/bin/python3", &["-Ic", "import http.server"]) {
        return;
    }
    let world = World::new("grants-itself");
    let _sweep = Sweep(&world);
    std::fs::write(world.bin.join("harness.py"), ASKED).unwrap();
    let _reaper = made_from(&world, OWN, "", &[]);
    let port = serving(&world, None);
    let pid = || std::fs::read_to_string(world.bin.join(format!("serves.{port}"))).unwrap();
    let starts = || {
        let names = std::fs::read_dir(&world.bin).unwrap();
        names
            .filter(|e| {
                let name = e.as_ref().unwrap().file_name();
                name.to_string_lossy().starts_with("given.")
            })
            .count()
    };
    let (before, started) = (pid(), starts());
    // A turn under way, as Link Harness keeps it, and as another says it.
    let turn = world.home.join(".lnk/data/agents/main/chats/chat-one");
    std::fs::create_dir_all(&turn).unwrap();
    let now = std::time::SystemTime::UNIX_EPOCH
        .elapsed()
        .unwrap()
        .as_millis();
    let lease = format!(
        r#"{{"holder":"one","thread":"chat:one","started":1,"renewed":{},"renewed_ms":{now}}}"#,
        now / 1000
    );
    std::fs::write(turn.join("turn.json"), lease).unwrap();
    std::fs::write(world.bin.join("open-turns"), "1").unwrap();
    let ended = world.bin.join("ended");
    let grant = |folder: &str| {
        let folder = world.home.join(folder);
        std::fs::create_dir_all(&folder).unwrap();
        let mut grant = world.command(&["permission", "add", "--files.read"]);
        grant.arg(&folder).args(["--agent", "main"]);
        grant.env_remove("LNK_SERVICES");
        shell(&grant)
    };
    let writing = ended.with_extension("writing");
    let line = format!(
        "export HOME='{}' PATH='{}':\"$PATH\"\n{{ {}; {}; }} > {} 2>&1\nmv {} {}\n",
        world.home.display(),
        world.bin.display(),
        grant("Recipes"),
        grant("Music"),
        writing.display(),
        writing.display(),
        ended.display()
    );
    std::fs::write(world.bin.join("asks.sh"), line).unwrap();
    ask(port, "/asks").unwrap();
    // The commands end, so the answer that ran them can go on.
    link_test_kit::eventually("the grants' own end", Duration::from_secs(60), || {
        ended.exists().then_some(()).ok_or_else(|| logs(&world))
    });
    let told = std::fs::read_to_string(&ended).unwrap();
    assert_eq!(told.matches("once this answer ends").count(), 2, "{told}");
    assert!(told.contains("lnk-agent-after-turn.log"), "{told}");
    assert_eq!(pid(), before, "it restarted in the middle of its answer");
    // Its lease gone, its harness still says it works on a message.
    std::fs::remove_file(turn.join("turn.json")).unwrap();
    let looked = || std::fs::read_to_string(world.bin.join("looked")).map_or(0, |l| l.len());
    let so_far = looked();
    link_test_kit::eventually(
        "its turns looked at twice more",
        Duration::from_secs(30),
        || {
            (looked() >= so_far + 2)
                .then_some(())
                .ok_or_else(|| logs(&world))
        },
    );
    assert_eq!(
        pid(),
        before,
        "it restarted while its harness still answered"
    );
    std::fs::write(world.bin.join("open-turns"), "0").unwrap();
    link_test_kit::eventually(
        "another harness to answer",
        Duration::from_secs(60),
        || match pid() != before && ask(port, "/").is_ok() {
            true => Ok(()),
            false => Err(logs(&world)),
        },
    );
    link_test_kit::eventually("its restarts to end", Duration::from_secs(60), || {
        (!restarting(&world)).then_some(()).ok_or("one still runs")
    });
    assert_eq!(starts(), started + 1, "{}", logs(&world));
    let stopped = background(&world, &["stop", "--agent", "main"]);
    assert!(stopped.status.success(), "{}", said(&stopped));
}

/// An agent's self-grant and what a stop of it then does: what it was
/// given stays saved, and the restart it left waiting starts nothing.
#[test]
fn a_stop_ends_the_restart_an_agent_left_waiting() {
    if !link_test_kit::gate::program("/usr/bin/python3", &["-Ic", "import http.server"]) {
        return;
    }
    let world = World::new("grants-itself");
    let _sweep = Sweep(&world);
    std::fs::write(world.bin.join("harness.py"), ASKED).unwrap();
    let _reaper = made_from(&world, OWN, "", &[]);
    let port = serving(&world, None);
    let starts = || {
        let names = std::fs::read_dir(&world.bin).unwrap();
        names
            .filter(|e| {
                let name = e.as_ref().unwrap().file_name();
                name.to_string_lossy().starts_with("given.")
            })
            .count()
    };
    let started = starts();
    // A turn under way, as Link Harness keeps it, and as another says it.
    let turn = world.home.join(".lnk/data/agents/main/chats/chat-one");
    std::fs::create_dir_all(&turn).unwrap();
    let now = std::time::SystemTime::UNIX_EPOCH
        .elapsed()
        .unwrap()
        .as_millis();
    let lease = format!(
        r#"{{"holder":"one","thread":"chat:one","started":1,"renewed":{},"renewed_ms":{now}}}"#,
        now / 1000
    );
    std::fs::write(turn.join("turn.json"), lease).unwrap();
    std::fs::write(world.bin.join("open-turns"), "1").unwrap();
    let ended = world.bin.join("ended");
    let grant = |folder: &str| {
        let folder = world.home.join(folder);
        std::fs::create_dir_all(&folder).unwrap();
        let mut grant = world.command(&["permission", "add", "--files.read"]);
        grant.arg(&folder).args(["--agent", "main"]);
        grant.env_remove("LNK_SERVICES");
        shell(&grant)
    };
    let writing = ended.with_extension("writing");
    let line = format!(
        "export HOME='{}' PATH='{}':\"$PATH\"\n{{ {}; {}; }} > {} 2>&1\nmv {} {}\n",
        world.home.display(),
        world.bin.display(),
        grant("Recipes"),
        grant("Music"),
        writing.display(),
        writing.display(),
        ended.display()
    );
    std::fs::write(world.bin.join("asks.sh"), line).unwrap();
    ask(port, "/asks").unwrap();
    link_test_kit::eventually("the grants' own end", Duration::from_secs(60), || {
        ended.exists().then_some(()).ok_or_else(|| logs(&world))
    });
    let stopped = background(&world, &["stop", "--agent", "main"]);
    assert!(stopped.status.success(), "{}", said(&stopped));
    // The waiting restart ends with the stop, the turn still leased.
    link_test_kit::eventually("the restart to end", Duration::from_secs(60), || {
        (!restarting(&world))
            .then_some(())
            .ok_or_else(|| logs(&world))
    });
    assert_eq!(
        starts(),
        started,
        "it started itself again: {}",
        logs(&world)
    );
    assert!(ask(port, "/").is_err(), "{}", logs(&world));
    // The owner's own start is then the one start, with the grant.
    let again = background(&world, &["start", "--agent", "main"]);
    assert!(again.status.success(), "{}", said(&again));
    std::fs::remove_file(turn.join("turn.json")).unwrap();
    std::fs::write(world.bin.join("open-turns"), "0").unwrap();
    assert!(!restarting(&world), "{}", logs(&world));
    assert_eq!(starts(), started + 1, "{}", logs(&world));
    let stopped = background(&world, &["stop", "--agent", "main"]);
    assert!(stopped.status.success(), "{}", said(&stopped));
}

/// Whether a restart of `world`'s agent still runs.
fn restarting(world: &World) -> bool {
    std::fs::read_dir("/proc").unwrap().any(|process| {
        let words = process.unwrap().path().join("cmdline");
        std::fs::read(words).is_ok_and(|words| {
            let words = String::from_utf8_lossy(&words).replace('\0', " ");
            words.contains(world.bin.to_str().unwrap()) && words.contains("restart --agent")
        })
    })
}

/// An agent restarted by a program its harness started, in `test`'s
/// world, which runs `first` and then `asked` of the agent: the logs of
/// its services.
fn restarts_itself(test: &str, first: &str, asked: &[&str]) -> String {
    if !link_test_kit::gate::program("/usr/bin/python3", &["-Ic", "import http.server"]) {
        return String::new();
    }
    let world = World::new(test);
    let _sweep = Sweep(&world);
    std::fs::write(world.bin.join("harness.py"), ASKED).unwrap();
    // The owner's proxy, which nothing here goes out by.
    let owner = "http://127.0.0.1:9";
    let _reaper = made_from(&world, OWN, "", &[("HTTPS_PROXY", owner)]);
    let port = serving(&world, None);
    let pid = || std::fs::read_to_string(world.bin.join(format!("serves.{port}"))).unwrap();
    let before = pid();
    let mut restart = world.command(asked);
    restart.args(["--agent", "main"]).env_remove("LNK_SERVICES");
    let ended = world.bin.join("ended");
    // With all the harness has, its home but the person's, and one more:
    // the test's user has no systemd there either.
    let words: Vec<_> = std::iter::once(restart.get_program())
        .chain(restart.get_args())
        .map(|word| format!("'{}'", word.to_str().unwrap()))
        .collect();
    let line = format!(
        "{first}export MADE_UP=1 LNK_TEST_USER_RUNTIME='{}' HOME='{}' PATH='{}':\"$PATH\"\n{}; echo > {}",
        link_test_kit::env::runtime(&world.home).display(),
        world.home.display(),
        world.bin.display(),
        words.join(" "),
        ended.display()
    );
    std::fs::write(world.bin.join("asks.sh"), line).unwrap();
    ask(port, "/asks").unwrap();
    link_test_kit::eventually(
        "another harness to answer",
        Duration::from_secs(60),
        || match pid() != before && ask(port, "/").is_ok() {
            true => Ok(()),
            false => Err(logs(&world)),
        },
    );
    assert!(!ended.exists(), "the program that asked outlived the stop");
    let logs = link_files::layout::Hidden::Logs.at(&world.home.join(".lnk"));
    link_test_kit::eventually("the restart's words", Duration::from_secs(30), || {
        let kept = |end| std::fs::read_to_string(logs.join(format!("lnk-agent-apart.{end}")));
        let said = kept("out").unwrap() + &kept("err").unwrap();
        said.contains("main").then_some(()).ok_or(said)
    });
    // It's started as from the owner's terminal: by their network, and with
    // nothing of the run that asked.
    let given = std::fs::read_to_string(world.bin.join(format!("given.{}", pid()))).unwrap();
    let around = given
        .lines()
        .find_map(|line| line.strip_prefix("LNK_NETWORK_AROUND="));
    assert!(around.is_some_and(|said| said.contains(owner)), "{given}");
    assert!(!given.contains("MADE_UP"), "{given}");
    let services = link_files::layout::Hidden::Services.at(&world.home.join(".lnk"));
    for service in std::fs::read_dir(services).unwrap() {
        let kept = std::fs::read(service.unwrap().path().join("detached.json")).unwrap();
        let kept: serde_json::Value = serde_json::from_slice(&kept).unwrap();
        let network = kept["job"]["env"]["LNK_OWNER_NETWORK"].as_str().unwrap();
        assert!(
            network.contains(owner),
            "{}: {network}",
            kept["job"]["argv"]
        );
    }
    let logs = self::logs(&world);
    let stopped = background(&world, &["stop", "--agent", "main"]);
    assert!(stopped.status.success(), "{}", said(&stopped));
    logs
}

/// A record that can't be read counts against its own process alone: other
/// agents start and stop, and the stop of the run that process is in never
/// says all is stopped while it runs, however often it's asked.
#[test]
fn a_record_that_cant_be_read_stops_no_other_agent() {
    if !link_test_kit::gate::program("/usr/bin/python3", &["-Ic", "import http.server"]) {
        return;
    }
    let world = World::new("torn-record");
    let _sweep = Sweep(&world);
    let (main, other, _reaper) = main_and_other(&world, "");
    let own: i32 = ask(main, "/detach").unwrap().parse().unwrap();
    let kept = link_files::layout::Hidden::Apart.at(&world.home.join(".lnk"));
    let torn = kept.join(format!("{own}.json"));
    std::fs::write(&torn, "{").unwrap();
    // One of no process there can be is in nobody's way.
    let nobodys = kept.join("4194305.json");
    std::fs::write(&nobodys, "").unwrap();
    let again = background(&world, &["restart", "--agent", "other"]);
    assert!(again.status.success(), "{}", said(&again));
    for _ in 0..2 {
        let stopped = background(&world, &["stop", "--agent", "main"]);
        // SAFETY: no signal: whether the process is there.
        assert_eq!(unsafe { libc::kill(own, 0) }, 0, "it was ended unasked");
        assert!(!stopped.status.success(), "{}", said(&stopped));
        assert!(
            said(&stopped).contains(&format!("{own}.json")),
            "{}",
            said(&stopped)
        );
    }
    assert!(ask(main, "/").is_err(), "its harness runs on");
    assert_eq!(ask(other, "/").unwrap(), "here");
    // SAFETY: the process this test's harness started.
    unsafe { libc::kill(own, libc::SIGKILL) };
    let stopped = background(&world, &["stop", "--agent", "main"]);
    assert!(stopped.status.success(), "{}", said(&stopped));
    let again = background(&world, &["restart", "--agent", "other"]);
    assert!(again.status.success(), "{}", said(&again));
    assert!(!torn.exists(), "the record of no one is left");
    assert!(!nobodys.exists(), "the record of no one is left");
}

/// The runtime folder isn't the same at every login, and may be emptied:
/// a stop that finds nothing there still leaves the other agent.
#[test]
fn a_stop_with_an_emptied_runtime_folder_leaves_the_other_agent() {
    if !link_test_kit::gate::program("/usr/bin/python3", &["-Ic", "import http.server"]) {
        return;
    }
    let world = World::new("two-agents-login");
    let _sweep = Sweep(&world);
    let (main, other, _reaper) = main_and_other(&world, "");
    let runtime = link_test_kit::env::made_runtime(&world.home).join("lnk");
    std::fs::remove_dir_all(&runtime).unwrap();
    let stopped = background(&world, &["stop", "--agent", "main"]);
    assert!(stopped.status.success(), "{}", said(&stopped));
    assert!(ask(main, "/").is_err(), "its harness runs on");
    let answer = ask(other, "/").expect("the other agent was ended too");
    assert_eq!(answer, "here");
}

/// An agent whose own process is killed outright leaves what its harness
/// started without it: a stop ends that, or fails and names it, and never
/// says all is stopped while it runs.
#[test]
fn a_stop_never_passes_over_what_a_crashed_agents_harness_started() {
    if !link_test_kit::gate::program("/usr/bin/python3", &["-Ic", "import http.server"]) {
        return;
    }
    let world = World::new("crash-left");
    let _sweep = Sweep(&world);
    std::fs::write(world.bin.join("harness.py"), ASKED).unwrap();
    let _reaper = made_in_background(&world, OWN);
    let port = serving(&world, None);
    let left: i32 = ask(port, "/child").unwrap().parse().unwrap();
    let pid = std::fs::read_to_string(world.bin.join(format!("serves.{port}"))).unwrap();
    let harness: i32 = pid.parse().unwrap();
    // SAFETY: the one process this test's start made to lead its service.
    unsafe { libc::kill(libc::getsid(harness), libc::SIGKILL) };
    link_test_kit::eventually("its harness to end", Duration::from_secs(10), || {
        (!alive(harness)).then_some(())
    });
    let stopped = background(&world, &["stop", "--agent", "main"]);
    let named = !stopped.status.success() && said(&stopped).contains(&left.to_string());
    let runs = alive(left);
    // SAFETY: a process this test's harness started, if it runs on.
    unsafe { libc::kill(left, libc::SIGKILL) };
    assert!(!runs || named, "{left} runs on: {}", said(&stopped));
}

/// So does one whose harness alone dies: its service ends what the harness
/// left in a session of its own, and leaves another agent it started.
#[test]
fn a_harness_that_dies_leaves_nothing_but_the_other_agent() {
    if !link_test_kit::gate::program("/usr/bin/python3", &["-Ic", "import http.server"]) {
        return;
    }
    let world = World::new("harness-dies");
    let _sweep = Sweep(&world);
    let (main, other, _reaper) = main_and_other(&world, "");
    let left: i32 = ask(main, "/detach").unwrap().parse().unwrap();
    let _end = End(left);
    let pid = std::fs::read_to_string(world.bin.join(format!("serves.{main}"))).unwrap();
    let harness: i32 = pid.parse().unwrap();
    // SAFETY: the harness this test's start made.
    let service = unsafe { libc::getsid(harness) };
    unsafe { libc::kill(harness, libc::SIGKILL) };
    link_test_kit::eventually("its service to end", Duration::from_secs(20), || {
        (!alive(service)).then_some(())
    });
    assert!(!alive(left), "what its harness left runs on");
    assert_eq!(ask(other, "/").expect("the other ended too"), "here");
}

/// An agent asleep for being idle holds no harness, and the one it
/// started goes on.
#[test]
fn a_sleep_leaves_an_agent_that_the_sleeping_one_started() {
    if !link_test_kit::gate::program("/usr/bin/python3", &["-Ic", "import http.server"]) {
        return;
    }
    let world = World::new("two-agents-sleep");
    let settings = link_files::layout::Hidden::AgentPolicy.in_home(&world.home);
    std::fs::create_dir_all(settings.parent().unwrap()).unwrap();
    std::fs::write(settings, "schema = 1\nshared_bridge = true\n").unwrap();
    let _sweep = Sweep(&world);
    let (main, other, _reaper) = main_and_other(&world, "[run]\nidle_after = \"2s\"\n");
    let pid = std::fs::read_to_string(world.bin.join(format!("serves.{main}"))).unwrap();
    let harness: i32 = pid.parse().unwrap();
    link_test_kit::eventually("it to fall asleep", Duration::from_secs(30), || {
        (!alive(harness)).then_some(())
    });
    assert_eq!(ask(other, "/").expect("the other ended too"), "here");
}

/// The memory engine agents share, started by a session of one of them,
/// serves the other's open session once that one is stopped. The engine
/// is a stand-in run with no sandbox: only whose process it is matters.
#[test]
fn a_stop_leaves_the_memory_engine_another_agent_is_on() {
    if !link_test_kit::gate::program("/usr/bin/python3", &["-Ic", "import http.server"]) {
        return;
    }
    let world = World::new("two-agents-memory");
    let _sweep = Sweep(&world);
    std::fs::write(world.bin.join("harness.py"), ASKED).unwrap();
    let agent = common::harness(&world.bin);
    let core = std::fs::read_to_string(&world.core).unwrap();
    let core = core.replacen(
        "#!/bin/sh\n",
        &format!(
            "#!/bin/sh\n[ \"$1\" = agent ] && shift && exec '{}' \"$@\"\n\
             case \"$*\" in *serve-many*) while [ \"$1\" != -- ]; do shift; done; shift; exec \"$@\" ;; esac\n",
            agent.display()
        ),
        1,
    );
    link_test_kit::write_core(&world.core, core).unwrap();
    let _reaper = made_in_background(&world, OWN);
    let main = serving(&world, None);
    // Two agents' records, as their starts write them.
    let engine = world.bin.join("engine");
    link_test_kit::write_program(&engine, ENGINE).unwrap();
    let memory = link_files::layout::Hidden::SharedMemory
        .in_home(&world.home)
        .join("local");
    std::fs::create_dir_all(memory.join("agents")).unwrap();
    for key in ["one", "two"] {
        let state = memory.join("states").join(key);
        std::fs::create_dir_all(&state).unwrap();
        let record = serde_json::json!({
            "schema": 1, "program": engine, "folder": world.home, "state": state,
            "network": false, "model": null, "argv": [engine, "serve"],
        });
        let path = memory.join(format!("agents/{key}.json"));
        std::fs::write(path, record.to_string()).unwrap();
    }
    let connect = |key: &str| {
        let mut connect = world.command(&["memory", "connect"]);
        connect
            .env_remove("LNK_SERVICES")
            .args(["--agent-id", key])
            .arg(&memory);
        connect
    };
    let first = world.bin.join("first");
    let line = format!(
        "{{ (echo one; sleep 300) | {}; }} >{} 2>&1 &",
        shell(&connect("one")),
        first.display()
    );
    std::fs::write(world.bin.join("start.sh"), line).unwrap();
    ask(main, "/start").unwrap();
    link_test_kit::eventually("main's session", Duration::from_secs(30), || {
        let log = std::fs::read_to_string(memory.join("service.log")).unwrap_or_default();
        let said = std::fs::read_to_string(&first).unwrap_or_default() + &log;
        said.contains("heard one").then_some(()).ok_or(said)
    });
    let mut second = connect("two");
    second.stdin(Stdio::piped()).stdout(Stdio::piped());
    let mut second = link_test_kit::ChildGroup::spawn(&mut second).unwrap();
    let mut to = second.take_stdin().unwrap();
    let mut from = std::io::BufReader::new(second.take_stdout().unwrap());
    let mut heard = |word: &str| {
        writeln!(to, "{word}").unwrap();
        let mut line = String::new();
        std::io::BufRead::read_line(&mut from, &mut line).unwrap();
        line
    };
    let before = heard("two");
    let stopped = background(&world, &["stop", "--agent", "main"]);
    assert!(stopped.status.success(), "{}", said(&stopped));
    assert!(before.starts_with("heard two"), "{before}");
    let after = heard("two");
    assert_eq!(after, before, "another engine, or none, answers");
}

/// Memory's engine, standing in: it welcomes each session, answers each
/// line with its own number, and ends a while after the last.
const ENGINE: &str = r#"#!/usr/bin/python3 -I
import os, re, socketserver, sys, threading
class Session(socketserver.StreamRequestHandler):
    def handle(self):
        self.rfile.readline()
        self.wfile.write(b'{"ok":true}\n')
        for line in self.rfile:
            self.wfile.write(b"heard %s %d\n" % (line.strip(), os.getpid()))
class Serve(socketserver.ThreadingMixIn, socketserver.UnixStreamServer):
    daemon_threads = True
at = re.search(r"\S*memory-\w+\.sock", " ".join(sys.argv)).group().split("=")[-1]
threading.Thread(target=Serve(at, Session).serve_forever, daemon=True).start()
sys.stdin.read()
"#;

/// The bridge agents share becomes the program an upgrade put in its place
/// once an agent starts, the same process to its service, and not before:
/// the agents it carries run on as they are.
#[cfg(target_os = "linux")]
#[test]
fn the_shared_bridge_becomes_its_new_program_as_an_agent_starts() {
    let world = World::new("bridge-anew");
    let program = common::harness(&world.bin);
    let dir = world.home.join(".lnk/safe/agents/bridges");
    let records = dir.join("agents");
    std::fs::create_dir_all(&records).unwrap();
    let record = r#"{"schema": 1, "name": "main", "runner": null, "foreground": false}"#;
    std::fs::write(records.join("aaaaaaaaaaaa.json"), record).unwrap();
    let mut serve = world.command(&["bridges", dir.to_str().unwrap()]);
    let log = std::fs::File::create(world.bin.join("bridge.log")).unwrap();
    let bridge = link_test_kit::ChildGroup::spawn(serve.stderr(log)).unwrap();
    let said = || std::fs::read_to_string(world.bin.join("bridge.log")).unwrap();
    let within = Duration::from_secs(20);
    link_test_kit::eventually("the bridge to look at its agent", within, || {
        said()
            .contains("not carrying main")
            .then_some(())
            .ok_or_else(said)
    });
    let (built, ran) = (world.bin.join("built"), world.bin.join("ran"));
    link_test_kit::copy_program(&program, &built).unwrap();
    link_test_kit::programs::put_upgrade(&program, &built, &ran).unwrap();
    assert!(!ran.exists(), "before an agent starts: {}", said());
    let record = record.replace("main", "other");
    std::fs::write(records.join("bbbbbbbbbbbb.json"), record).unwrap();
    link_test_kit::eventually("it to run the new program", within, || {
        ran.exists().then_some(()).ok_or_else(said)
    });
    link_test_kit::eventually("it to carry both again", within, || {
        let both = said().matches("not carrying main").count() == 2;
        (both && said().contains("not carrying other"))
            .then_some(())
            .ok_or_else(said)
    });
    let went_on = std::fs::read_to_string(&ran).unwrap();
    assert_eq!(went_on.trim(), bridge.id().to_string());
}
