//! A shared tool belongs to no run: the one that started its server is
//! stopped or killed, and another's open session on it goes on.

use super::*;
use std::io::BufRead;

/// A run in a session of its own, which calls the shared tool on one
/// session of the tool's, over and over, and says each answer.
struct Calls {
    run: link_test_kit::ChildGroup,
    said: std::sync::mpsc::Receiver<String>,
}

impl Calls {
    fn start(root: &Path) -> Self {
        let client = r#"
u=$LNK_TOOL_FAKE
post() { curl -s --noproxy '*' -D - -H 'Content-Type: application/json' "$@" "$u"; }
id=$(post -d '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"t","version":"1"}}}' | tr -d '\r' | grep -i '^Mcp-Session-Id: ' | cut -d' ' -f2-)
while echo "ECHO $(post -H "Mcp-Session-Id: $id" -d '{"jsonrpc":"2.0","id":8,"method":"tools/call","params":{"name":"echo","arguments":{}}}' | tail -n 1)"; do sleep 0.1; done
"#;
        let mut run = lnk(
            root,
            &[
                "run",
                "--commands.toolchains",
                "shell",
                "--internet.hosts",
                "*",
                "--tools.names",
                "fake",
                "--",
                "sh",
                "-c",
                client,
            ],
        );
        run.stdin(Stdio::null()).stdout(Stdio::piped());
        let mut run = link_test_kit::ChildGroup::spawn_session(&mut run).unwrap();
        let output = std::io::BufReader::new(run.take_stdout().unwrap());
        let (says, said) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            for line in output.lines().map_while(Result::ok) {
                if says.send(line).is_err() {
                    return;
                }
            }
        });
        Self { run, said }
    }

    /// Its next answers, asked for from now on, are the tool's.
    fn answered(&self, when: &str) {
        self.said.try_iter().for_each(drop);
        // The first may have been asked before.
        for _ in 0..3 {
            let line = self.said.recv_timeout(Duration::from_secs(30));
            let line = line.unwrap_or_else(|why| panic!("no answer {when}: {why}"));
            assert!(line.contains("home="), "{when}: {line}");
        }
    }

    /// Sends its group `signal`, and waits until no process is in its
    /// session.
    fn ended_by(&self, signal: i32, root: &Path) {
        let session = self.run.id();
        // SAFETY: the group this test started, held unreaped.
        unsafe { libc::kill(-(session as i32), signal) };
        link_test_kit::eventually("its session to empty", Duration::from_secs(20), || {
            let left = link_test_kit::env::command("pgrep", root)
                .args(["-a", "-r", "R,S,D,T", "-s", &session.to_string()])
                .output()
                .unwrap();
            let left = String::from_utf8(left.stdout).unwrap();
            left.is_empty().then_some(()).ok_or(left)
        });
    }
}

/// The run that started the shared server, stopped or killed outright,
/// leaves nothing of its own, and the other's session goes on.
#[test]
fn the_end_of_the_run_that_started_a_shared_tool_is_not_its_end() {
    if !link_test_kit::gate::sandbox_with_landlock()
        || !link_test_kit::gate::program("curl", &["--version"])
        || !link_test_kit::gate::program("pgrep", &["--version"])
    {
        return;
    }
    for signal in [libc::SIGTERM, libc::SIGKILL] {
        let root = TempDir::new("tools-apart-runs");
        std::fs::create_dir_all(root.join(".lnk/safe/sandboxes")).unwrap();
        std::fs::write(
            root.join(".lnk/safe/sandboxes/settings.toml"),
            "schema = 1\nshared_idle = \"3s\"\ntool_idle = \"1s\"\n",
        )
        .unwrap();
        let server = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/mcp-server.sh");
        let (ok, text) = ran(&mut lnk(
            &root,
            &[
                "tool", "add", "fake", "--shared", "--add", "echo", "--", "sh", server,
            ],
        ));
        assert!(ok, "{text}");
        let first = Calls::start(&root);
        first.answered("at first");
        let second = Calls::start(&root);
        second.answered("beside the first");
        first.ended_by(signal, &root);
        second.answered(&format!("once the first had signal {signal}"));
        second.ended_by(libc::SIGTERM, &root);
    }
}

/// Kills each program Link started under `root` to outlive its run, by
/// Link's own records of them.
struct Sweep<'a>(&'a Path);
impl Drop for Sweep<'_> {
    fn drop(&mut self) {
        let kept = link_files::layout::Hidden::Apart.at(&self.0.join(".lnk"));
        for entry in std::fs::read_dir(kept).into_iter().flatten().flatten() {
            let name = entry.file_name().into_string().unwrap_or_default();
            if let Some(Ok(pid)) = name.strip_suffix(".json").map(str::parse::<i32>) {
                // SAFETY: a signal to the group a program of this test leads.
                unsafe { libc::kill(-pid, libc::SIGKILL) };
            }
        }
    }
}

/// What a run's tool started in a session of its own ends with that run,
/// and never with another's, though the other's first call started the
/// program both runs' tools are kept by.
#[test]
fn what_a_tool_detached_ends_with_its_own_run_alone() {
    if !link_test_kit::gate::sandbox_with_landlock()
        || !link_test_kit::gate::program("curl", &["--version"])
        || !link_test_kit::gate::program("pgrep", &["--version"])
        || !link_test_kit::gate::program("setsid", &["--version"])
    {
        return;
    }
    let root = TempDir::new("tools-detached");
    let _sweep = Sweep(root.path());
    let left = root.join("left");
    std::fs::create_dir_all(&left).unwrap();
    let detaches = format!(
        "setsid -f sh -c 'echo > {0}/$$; exec sleep 300'; exec sh {1}",
        left.display(),
        concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/mcp-server.sh")
    );
    let (ok, text) = ran(&mut lnk(
        &root,
        &[
            "tool", "add", "fake", "--add", "echo", "--", "sh", "-c", &detaches,
        ],
    ));
    assert!(ok, "{text}");
    let started = |but: Option<i32>| {
        link_test_kit::eventually("what its tool detached", Duration::from_secs(10), || {
            let entries = std::fs::read_dir(&left).unwrap();
            entries
                .map(|entry| {
                    entry
                        .unwrap()
                        .file_name()
                        .to_str()
                        .unwrap()
                        .parse()
                        .unwrap()
                })
                .find(|pid: &i32| Some(*pid) != but)
        })
    };
    // SAFETY: signal 0 only asks whether the process is there.
    let runs = |pid: i32| unsafe { libc::kill(pid, 0) == 0 };
    // With what the system says of it while it's there.
    let ended = |pid: i32| match std::fs::read_to_string(format!("/proc/{pid}/stat")) {
        Err(_) if !runs(pid) => Ok(()),
        stat => Err(stat),
    };
    let first = Calls::start(&root);
    first.answered("at first");
    let firsts = started(None);
    let second = Calls::start(&root);
    second.answered("beside the first");
    let seconds = started(Some(firsts));
    first.ended_by(libc::SIGTERM, &root);
    link_test_kit::eventually("the first's to end", Duration::from_secs(30), || {
        ended(firsts)
    });
    assert!(runs(seconds), "the second's ended with the first");
    second.answered("once the first ended");
    second.ended_by(libc::SIGTERM, &root);
    link_test_kit::eventually("the second's to end", Duration::from_secs(30), || {
        ended(seconds)
    });
}
