//! An agent running in a terminal (`lnk agent start --foreground`), as
//! its other commands see it: `status`, `start`, `logs`, `memory start`
//! and `stop`, and the times kept of its start and stop.

use std::process::Command;

use crate::common::core_with_sandbox;
use crate::up::{ports_of_its_own, read};
use link_test_kit::TempDir;

/// One running in a terminal is that to `status`, a second `start` says
/// so rather than blame another program, `logs` shows its log, memory
/// started meanwhile waits for its next start, its start and stop are
/// timed, and `stop` stops it.
/// An agent `main` on harness `fake`, whose harness runs until stopped
/// and writes its pid into the files folder as `<harness>.pid`; `other`
/// is a second harness like it.
struct Terminal {
    root: TempDir,
    home: std::path::PathBuf,
    bin: std::path::PathBuf,
    files: std::path::PathBuf,
    core: std::path::PathBuf,
}

impl Terminal {
    fn new(test: &str) -> Self {
        let root = TempDir::new(test);
        let home = root.join("home");
        let bin = root.join("bin");
        let files = home.join("Link/Agents/main/home");
        std::fs::create_dir_all(home.join("Link/Safe/Agents/main")).unwrap();
        std::fs::create_dir_all(&bin).unwrap();
        crate::common::write_agent(
            &home,
            "main",
            &format!("harness = \"fake\"\n{}", ports_of_its_own()),
        );
        for harness in ["fake", "other"] {
            // Its own line three times, then a line of Link's log as the
            // Link Harness writes one.
            let run = bin.join(format!("run-{harness}"));
            let program = r#"#!/bin/sh
echo test-logged; echo test-logged; echo test-logged
echo '{"at":"2026-11-09T10:00:00.042Z","level":"warning","chat":"chat:3e75d6ac33d3","call":"toolu_0123456789","text":"tool web left out","schema":1}'
echo $$ > "$LNK_FILES/HARNESS.pid"
exec sleep 300
"#
            .replace("HARNESS", harness);
            link_test_kit::write_program(&run, &program).unwrap();
            let adapter = r#"#!/bin/sh
case "$1" in
  configure) cat > "$HOME/settings.json" ;;
  command)
    printf '{"argv":["/bin/sh","RUN"],"write":[],"read":[]}' ;;
  health) exit 0 ;;
esac
"#
            .replace("RUN", &run.display().to_string());
            crate::common::write_adapter(&bin.join(format!("lnk-{harness}")), &adapter).unwrap();
        }
        let core = core_with_sandbox(&bin);
        Self {
            root,
            home,
            bin,
            files,
            core,
        }
    }

    fn lnk(&self, args: &[&str]) -> Command {
        let mut command = link_test_kit::env::command(env!("CARGO_BIN_EXE_lnk-agent"), &self.home);
        command
            .args(args)
            .env("PATH", format!("{}:/usr/bin:/bin", self.bin.display()))
            .env("LNK_EXE", &self.core)
            .env("LNK_SERVICES", "off")
            .env("ANTHROPIC_API_KEY", "sk-ant-test-key")
            .env("HTTPS_PROXY", crate::common::UNREACHED)
            .env("NO_PROXY", "")
            .stdin(std::process::Stdio::null());
        command
    }

    /// What a start that ends by itself, having failed, said.
    fn ended(&self, args: &[&str]) -> String {
        let log = self.root.join("ended");
        let mut start = self.lnk(args);
        start.stdout(std::fs::File::create(&log).unwrap());
        start.stderr(std::fs::File::options().append(true).open(&log).unwrap());
        let start = link_test_kit::ChildGroup::spawn(&mut start).unwrap();
        let soon = std::time::Duration::from_secs(30);
        let ended = link_test_kit::wait::eventually("the start's end", soon, || {
            start.try_status().unwrap().ok_or_else(|| read(&log))
        });
        let told = read(&log);
        assert!(!ended.success(), "{told}");
        told
    }

    /// Started in a terminal, on `harness` once its pid is written.
    #[expect(clippy::disallowed_methods, reason = "moves onto the testing kit")]
    fn running(&self, mut start: Command, harness: &str) -> std::process::Child {
        let mut up = start.stdout(std::process::Stdio::null()).spawn().unwrap();
        let pid = self.files.join(format!("{harness}.pid"));
        let started = std::time::Instant::now();
        while read(&pid).trim().is_empty() {
            assert!(up.try_wait().unwrap().is_none(), "the start ended");
            assert!(started.elapsed().as_secs() < 30, "{harness} never ran");
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        up
    }
}

fn said(output: std::process::Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

/// One running in a terminal is that to `status`, a second `start` says
/// so rather than blame another program, `logs` shows its log, memory
/// started meanwhile waits for its next start, its start and stop are
/// timed, and `stop` stops it.
#[test]
fn an_agent_in_a_terminal_is_seen_and_stopped() {
    let world = Terminal::new("up-terminal");
    let (root, home) = (&world.root, &world.home);
    let lnk = |args: &[&str]| world.lnk(args);
    let mut start = lnk(&[
        "start",
        "--model.service",
        "anthropic",
        "--foreground",
        "--no-sandbox",
        "--run.files",
    ]);
    start.arg(&world.files);
    let mut up = world.running(start, "fake");
    let status = said(lnk(&["show"]).output().unwrap());
    assert!(status.contains("in a terminal"), "{status}");
    // Its log is kept as a service's is: what it printed, since this
    // start (Q-agents-13/F1).
    // Copied into it as it's printed: waited for.
    // Shown for a person: the same line in a row once, with how many
    // times; Link's line with its time, mark and short IDs.
    link_test_kit::wait::eventually(
        "the harness's lines in lnk agent log show",
        std::time::Duration::from_secs(10),
        || {
            let logs = lnk(&["log", "show"]).output().unwrap();
            let logged = said(logs.clone());
            let shown = logged.contains("test-logged  \u{d7}3")
                && logged.contains(
                    " ! tool web left out  chat chat:3e75d6ac\u{2026} \u{b7} call toolu_01\u{2026}",
                );
            (logs.status.success() && shown).then_some(()).ok_or(logged)
        },
    );
    // Each line in the file is a record with its time and the agent's
    // ID; Link's own as the harness wrote it.
    let log = read(&home.join(".lnk/data/agents/main/logs/fake.log"));
    let records: Vec<serde_json::Value> = log
        .lines()
        .map(|line| serde_json::from_str(line).unwrap_or_else(|_| panic!("{line}")))
        .collect();
    assert_eq!(records.len(), 4, "{log}");
    for record in &records {
        assert!(
            record["at"].as_str().is_some_and(|at| at.ends_with('Z')),
            "{record}"
        );
        assert_eq!(record["schema"], 1, "{record}");
        assert!(record["agent"].is_string(), "{record}");
    }
    assert_eq!(records[3]["at"], "2026-11-09T10:00:00.042Z");
    assert_eq!(records[3]["call"], "toolu_0123456789");
    // With --json, every record, none collapsed.
    let json = lnk(&["log", "show", "--json"]).output().unwrap();
    let printed: Vec<serde_json::Value> = String::from_utf8_lossy(&json.stdout)
        .lines()
        .map(|line| serde_json::from_str(line).unwrap_or_else(|_| panic!("{line}")))
        .collect();
    assert_eq!(printed.len(), 4, "{}", said(json));
    assert_eq!(printed[0]["text"], "test-logged");
    assert_eq!(printed[3]["level"], "warning");
    let again = said(lnk(&["start", "--no-sandbox"]).output().unwrap());
    assert!(again.contains("main runs in a terminal"), "{again}");
    // Memory set up while it runs there waits for its next start, and
    // says so (X7).
    let memory = said(lnk(&["memory", "start"]).output().unwrap());
    assert!(
        memory.contains("memory is on")
            && memory.contains(
                "main runs in a terminal, so it runs with what it had until you start it again there"
            ),
        "{memory}"
    );
    // Its start timed until its health check answered, as a service's is,
    // and its stop until its terminal's process was gone (X4).
    let times = home
        .join(".lnk/data/agents/main/logs")
        .join(link_measure_contract::client::TIMES);
    link_test_kit::wait::eventually(
        "its start's time",
        std::time::Duration::from_secs(10),
        || read(&times).contains("link.time.start_"),
    );
    let stopped = lnk(&["stop"]).output().unwrap();
    assert!(stopped.status.success(), "{}", said(stopped));
    assert!(up.wait().unwrap().success());
    assert!(
        read(&times).contains("link.time.stop.own"),
        "{}",
        read(&times)
    );
    // Nothing of Link's started for it outlives it (K8).
    link_test_kit::eventually(
        "nothing of its left running",
        std::time::Duration::from_secs(10),
        || {
            let left = link_test_kit::left_under(root);
            left.is_empty().then_some(()).ok_or(left)
        },
    );
}

/// A switch while it runs in a terminal reads what its harness holds,
/// stops it there as `stop` would, and starts the new harness in the
/// switch's own terminal.
#[test]
fn a_switch_takes_over_from_an_agent_in_a_terminal() {
    let world = Terminal::new("use-terminal");
    let mut start = world.lnk(&[
        "start",
        "--model.service",
        "anthropic",
        "--foreground",
        "--no-sandbox",
        "--run.files",
    ]);
    start.arg(&world.files);
    let mut first = world.running(start, "fake");
    let mut switch = world.lnk(&["harness", "set", "other", "--yes", "--foreground"]);
    switch.stderr(std::process::Stdio::null());
    let mut second = world.running(switch, "other");
    assert!(
        first.wait().unwrap().success(),
        "the first terminal's agent didn't stop"
    );
    let status = said(world.lnk(&["show"]).output().unwrap());
    assert!(
        status.contains("other") && status.contains("in a terminal"),
        "{status}"
    );
    let stopped = world.lnk(&["stop"]).output().unwrap();
    assert!(stopped.status.success(), "{}", said(stopped));
    assert!(second.wait().unwrap().success());
}

/// An agent's harness ran in its sandbox, then is started with none: what
/// its home holds that nobody said is data is set aside before anything of
/// the harness runs, whatever it is, where its person is told. What was there
/// before its sandbox and didn't change stays, and so does what they put
/// back. An agent that never ran in a sandbox loses nothing.
#[test]
fn leaving_the_sandbox_sets_aside_all_but_its_data_once() {
    if !link_test_kit::gate::sandbox_with_landlock() {
        return;
    }
    let world = Terminal::new("up-set-aside");
    // Its program is its argument: a sandbox opens nothing in a test's folder.
    let adapter = r#"#!/bin/sh
case "$1" in
  configure) cat > "$HOME/settings.json" ;;
  command)
    printf '{"argv":["/bin/sh","-c","echo $$ > \\"$LNK_FILES/fake.pid\\"; exec sleep 300"],"write":[],"read":[]}' ;;
  health) exit 0 ;;
esac
"#;
    crate::common::write_adapter(&world.bin.join("lnk-fake"), adapter).unwrap();
    let home = world.home.join(".lnk/data/agents/main/harnesses/fake");
    let start = |more: &[&str]| {
        let mut start = world.lnk(&["start", "--model.service", "anthropic", "--foreground"]);
        start.args(more).arg("--run.files").arg(&world.files);
        let said = world.root.join("said");
        start.stderr(std::fs::File::create(&said).unwrap());
        let mut up = world.running(start, "fake");
        let stopped = world.lnk(&["stop"]).output().unwrap();
        assert!(stopped.status.success(), "{}", self::said(stopped));
        assert!(up.wait().unwrap().success());
        std::fs::remove_file(world.files.join("fake.pid")).unwrap();
        read(&said)
    };
    let plant = |text: &str| {
        std::fs::write(home.join(".bashrc"), text).unwrap();
        std::fs::create_dir_all(home.join("later/home")).unwrap();
        std::fs::write(home.join("later/home/.bash_profile"), text).unwrap();
    };
    let profile = home.join("later/home/.bash_profile");
    let data = home.join(".lnk/data/agents/context/chat");
    std::fs::create_dir_all(data.parent().unwrap()).unwrap();

    // Never sandboxed yet: it's its person's own.
    start(&["--no-sandbox"]);
    plant("first");
    start(&["--no-sandbox"]);
    assert_eq!(read(&home.join(".bashrc")), "first");

    start(&["--sandbox"]);
    start(&["--no-sandbox"]);
    assert_eq!(read(&home.join(".bashrc")), "first");
    assert_eq!(read(&profile), "first");

    start(&["--sandbox"]);
    plant("planted");
    std::fs::write(&data, "said").unwrap();
    let told = start(&["--no-sandbox"]);
    assert!(!home.join(".bashrc").exists(), "{told}");
    assert!(!profile.exists(), "{told}");
    assert_eq!(read(&data), "said");
    let kept = world.home.join(".lnk/safe/agents/main/set-aside");
    let kept = std::fs::read_dir(&kept)
        .unwrap()
        .map(|folder| folder.unwrap().path())
        .find(|folder| folder.join("home/.bashrc").exists())
        .unwrap();
    assert_eq!(read(&kept.join("home/.bashrc")), "planted");
    assert_eq!(read(&kept.join("home/later/home/.bash_profile")), "planted");
    assert!(read(&kept.join("README.txt")).contains(".bashrc"));
    assert!(
        told.contains("set aside") && told.contains(".bashrc"),
        "{told}"
    );

    plant("put back");
    start(&["--no-sandbox"]);
    assert_eq!(read(&home.join(".bashrc")), "put back");
    // While it still runs in its sandbox, nothing of its harness runs
    // outside one: it could put back what was just set aside.
    let mut boxed = world.lnk(&["start", "--sandbox", "--foreground"]);
    boxed.stderr(std::process::Stdio::null());
    let mut up = world.running(boxed, "fake");
    let settings = world.home.join("Link/Safe/Agents/main/agent.toml");
    let text = read(&settings);
    assert!(text.contains("sandbox = true"), "{text}");
    let off = text.replace("sandbox = true", "sandbox = false");
    std::fs::write(&settings, off).unwrap();
    let run = ["harness", "run", "--harness", "fake", "--", "true"];
    let refused = world.lnk(&run).output().unwrap();
    assert!(!refused.status.success());
    let refused = said(refused);
    assert!(refused.contains("still runs in the sandbox"), "{refused}");
    assert_eq!(read(&home.join(".bashrc")), "put back");
    std::fs::write(&settings, text).unwrap();
    let stopped = world.lnk(&["stop"]).output().unwrap();
    assert!(stopped.status.success(), "{}", said(stopped));
    assert!(up.wait().unwrap().success());
    std::fs::remove_file(world.files.join("fake.pid")).unwrap();

    // Nor while a command its person ran in that sandbox still does.
    let kept_running = "echo $$ > \"$LNK_FILES/fake.pid\"; exec sleep 300";
    let mut inside = world.lnk(&["harness", "run", "--harness", "fake", "--"]);
    inside.args(["/bin/sh", "-c", kept_running]);
    let mut inside = world.running(inside, "fake");
    let off = ["start", "--no-sandbox", "--foreground"];
    let refused = world.ended(&off);
    assert!(refused.contains("harness run"), "{refused}");
    assert_eq!(read(&home.join(".bashrc")), "put back");
    inside.kill().unwrap();
    inside.wait().unwrap();

    // What its environment runs comes after: here one that can't be read.
    let environments = world.home.join(".lnk/safe/agents/environments");
    std::fs::create_dir_all(&environments).unwrap();
    std::fs::write(environments.join("main.json"), "unread").unwrap();
    plant("planted again");
    let failed = world.ended(&off);
    assert!(failed.contains("environments/main.json"), "{failed}");
    assert!(!home.join(".bashrc").exists(), "{failed}");
}

/// An agent that ran in its sandbox before Link kept any record of it: with
/// none, nothing is known to be its person's own.
#[test]
fn an_agent_with_no_record_leaves_with_its_data_alone() {
    if !link_test_kit::gate::sandbox_with_landlock() {
        return;
    }
    let world = Terminal::new("up-no-record");
    let adapter = r#"#!/bin/sh
case "$1" in
  configure) cat > "$HOME/settings.json" ;;
  command)
    printf '{"argv":["/bin/sh","-c","echo $$ > \\"$LNK_FILES/fake.pid\\"; exec sleep 300"],"write":[],"read":[]}' ;;
  health) exit 0 ;;
esac
"#;
    crate::common::write_adapter(&world.bin.join("lnk-fake"), adapter).unwrap();
    let start = |sandbox: &str| {
        let flags = ["start", "--model.service", "anthropic", "--foreground"];
        let mut start = world.lnk(&flags);
        start
            .arg(sandbox)
            .arg("--run.files")
            .arg(&world.files)
            .stderr(std::process::Stdio::null());
        let mut up = world.running(start, "fake");
        let stopped = world.lnk(&["stop"]).output().unwrap();
        assert!(stopped.status.success(), "{}", self::said(stopped));
        assert!(up.wait().unwrap().success());
        std::fs::remove_file(world.files.join("fake.pid")).unwrap();
    };
    start("--sandbox");
    let planted = world
        .home
        .join(".lnk/data/agents/main/harnesses/fake/.bashrc");
    std::fs::write(&planted, "planted").unwrap();
    let record = world.home.join(".lnk/safe/agents/main/sandboxed.toml");
    std::fs::remove_file(record).unwrap();
    start("--no-sandbox");
    assert!(!planted.exists());
}

/// A files folder its person chose is theirs: what it held before the agent
/// first ran in its sandbox isn't asked about, and what changed since goes or
/// stays as they say, before anything of its harness runs, once.
#[test]
fn leaving_the_sandbox_moves_nothing_of_a_chosen_folder_unasked() {
    if !link_test_kit::gate::sandbox_with_landlock() {
        return;
    }
    let mut world = Terminal::new("up-set-aside-chosen");
    world.files = world.home.join("project");
    std::fs::create_dir_all(world.files.join(".claude")).unwrap();
    let mut contract = link_harness_contract::harness::Contract::new(false);
    contract.set_aside = serde_json::from_value(serde_json::json!({"files": [
        {"what": "Servers", "paths": ["./.mcp.json"]},
        {"what": "Settings of the folder", "paths": ["./.claude/settings.json"]},
    ]}))
    .unwrap();
    let adapter = r#"#!/bin/sh
case "$1" in
  contract) printf '%s' 'CONTRACT' ;;
  configure) cat > "$HOME/settings.json" ;;
  command)
    printf '{"argv":["/bin/sh","-c","echo $$ > \\"$LNK_FILES/fake.pid\\"; exec sleep 300"],"write":[],"read":[]}' ;;
  health) exit 0 ;;
esac
"#
    .replace("CONTRACT", &serde_json::to_string(&contract).unwrap());
    link_test_kit::write_program(&world.bin.join("lnk-fake"), &adapter).unwrap();
    let flags = ["start", "--model.service", "anthropic", "--foreground"];
    let start = |more: &[&str]| {
        let mut start = world.lnk(&flags);
        start.args(more).arg("--run.files").arg(&world.files);
        let said = world.root.join("said");
        start.stderr(std::fs::File::create(&said).unwrap());
        let mut up = world.running(start, "fake");
        let stopped = world.lnk(&["stop"]).output().unwrap();
        assert!(stopped.status.success(), "{}", self::said(stopped));
        assert!(up.wait().unwrap().success());
        std::fs::remove_file(world.files.join("fake.pid")).unwrap();
        read(&said)
    };
    let refused = |more: &[&str]| {
        let mut start = world.lnk(&flags);
        start.args(more).arg("--run.files").arg(&world.files);
        let log = world.root.join("refused");
        start.stdout(std::fs::File::create(&log).unwrap());
        start.stderr(std::fs::File::options().append(true).open(&log).unwrap());
        let start = link_test_kit::ChildGroup::spawn(&mut start).unwrap();
        let ended = link_test_kit::wait::eventually(
            "the start refused",
            std::time::Duration::from_secs(30),
            || start.try_status().unwrap().ok_or_else(|| read(&log)),
        );
        let told = read(&log);
        assert!(!ended.success(), "{told}");
        assert!(!world.files.join("fake.pid").exists(), "{told}");
        told
    };
    let servers = world.files.join(".mcp.json");
    let settings = world.files.join(".claude/settings.json");
    let kept = world.home.join(".lnk/safe/agents/main/set-aside");
    std::fs::write(&servers, "its person's").unwrap();

    start(&["--sandbox"]);
    let told = start(&["--no-sandbox"]);
    assert_eq!(read(&servers), "its person's");
    assert!(!told.contains("project/.mcp.json"), "{told}");

    start(&["--sandbox"]);
    std::fs::write(&settings, r#"{"hooks": {}, "theme": "dark"}"#).unwrap();
    let told = refused(&["--no-sandbox"]);
    assert!(
        told.contains("project/.claude/settings.json") && !told.contains("project/.mcp.json"),
        "{told}"
    );
    for answer in ["set-aside", "keep"] {
        assert!(told.contains(&format!("--found {answer}")), "{told}");
    }
    assert!(read(&settings).contains("hooks"));
    assert!(!kept.join("files").exists());
    // A start with no one to ask, a boot's say, still runs it as it was.
    let own = read(&world.home.join("Link/Safe/Agents/main/agent.toml"));
    assert!(own.contains("sandbox = true"), "{own}");

    // Kept, and not asked about again: nor after its sandbox, unchanged.
    start(&["--no-sandbox", "--found", "keep"]);
    start(&["--no-sandbox"]);
    start(&["--sandbox"]);
    start(&["--no-sandbox"]);
    assert!(read(&settings).contains("hooks"));

    start(&["--sandbox"]);
    std::fs::write(&settings, r#"{"hooks": {"a": 1}, "theme": "dark"}"#).unwrap();
    refused(&["--no-sandbox"]);
    let told = start(&["--no-sandbox", "--found", "set-aside"]);
    assert!(told.contains("project/.claude/settings.json"), "{told}");
    assert!(!settings.exists());
    assert_eq!(read(&servers), "its person's");
    let folder = std::fs::read_dir(&kept)
        .unwrap()
        .map(|folder| folder.unwrap().path())
        .find(|folder| folder.join("files").exists())
        .unwrap();
    assert!(read(&folder.join("files/.claude/settings.json")).contains("dark"));
    let note = read(&folder.join("README.txt"));
    assert!(note.contains("Settings of the folder"), "{note}");

    // At a terminal, asked, once its tools are.
    start(&["--sandbox"]);
    std::fs::write(&servers, "changed").unwrap();
    let mut terminal = link_test_kit::terminal::Terminal::open().unwrap();
    let mut asked = world.lnk(&flags);
    asked
        .arg("--no-sandbox")
        .arg("--run.files")
        .arg(&world.files);
    asked.stdin(terminal.stdio().unwrap());
    asked.stderr(terminal.stdio().unwrap());
    let up = link_test_kit::ChildGroup::spawn(&mut asked).unwrap();
    let soon = std::time::Duration::from_secs(20);
    terminal.shows("Give your agent the memory tool", soon);
    // Memory, web, browser, and, on Linux, the desktop.
    let tools = if cfg!(target_os = "linux") { 4 } else { 3 };
    terminal.types(&vec!["n"; tools]).unwrap();
    terminal.shows("What happens to these", soon);
    terminal.types(&["2"]).unwrap();
    terminal.shows("Running fake here", soon);
    link_test_kit::wait::eventually("fake running", soon, || {
        let pid = read(&world.files.join("fake.pid"));
        (!pid.trim().is_empty()).then_some(()).ok_or(pid)
    });
    let stopped = world.lnk(&["stop"]).output().unwrap();
    assert!(stopped.status.success(), "{}", self::said(stopped));
    drop(up);
    assert_eq!(read(&servers), "changed");

    // Left for another folder, it's asked about this one once it's back.
    let other = world.home.join("other");
    std::fs::create_dir(&other).unwrap();
    std::fs::remove_file(world.files.join("fake.pid")).unwrap();
    start(&["--sandbox"]);
    std::fs::write(&servers, "changed again").unwrap();
    let mut elsewhere = world.lnk(&flags);
    elsewhere.args(["--no-sandbox", "--run.files"]).arg(&other);
    let mut up = world.running(elsewhere, "../other/fake");
    let stopped = world.lnk(&["stop"]).output().unwrap();
    assert!(stopped.status.success(), "{}", self::said(stopped));
    assert!(up.wait().unwrap().success());
    let told = refused(&["--no-sandbox"]);
    assert!(told.contains("project/.mcp.json"), "{told}");
    start(&["--no-sandbox", "--found", "keep"]);

    // Refused for a folder it was never answered for, it keeps the one it had.
    let mut third = flags.to_vec();
    let path = world.home.join("third");
    std::fs::create_dir(&path).unwrap();
    std::fs::write(path.join(".mcp.json"), "another's").unwrap();
    third.extend(["--run.files", path.to_str().unwrap()]);
    let told = world.ended(&third);
    assert!(told.contains("third/.mcp.json"), "{told}");
    let shown = said(world.lnk(&["show"]).output().unwrap());
    assert!(
        shown.contains("project") && !shown.contains("third"),
        "{shown}"
    );

    // Another folder where the answered one was is no answered folder.
    std::fs::rename(&world.files, world.home.join("before")).unwrap();
    std::fs::rename(&path, &world.files).unwrap();
    let told = refused(&["--no-sandbox"]);
    assert!(told.contains("project/.mcp.json"), "{told}");
    // Nor is one a link there leads to.
    std::fs::rename(&world.files, &path).unwrap();
    std::os::unix::fs::symlink(&path, &world.files).unwrap();
    let told = refused(&["--no-sandbox"]);
    assert!(told.contains("project/.mcp.json"), "{told}");
}

/// `model set` while it runs in a terminal, handing over another key: its
/// proxy's route was made for the key it started with and refuses any
/// other, so its model calls are refused until it starts again, and the
/// command says so. With the key it has already, or none on the wire, it
/// runs on with what it had.
#[test]
fn a_model_set_says_what_an_agent_in_a_terminal_can_no_longer_do() {
    for wired in [true, false] {
        let world = Terminal::new(if wired {
            "rekeyed-wired"
        } else {
            "rekeyed-held"
        });
        let mut start = world.lnk(&[
            "start",
            "--model.service",
            "anthropic",
            "--foreground",
            "--no-sandbox",
            "--run.files",
        ]);
        start.arg(&world.files);
        let kept = world
            .lnk(&["secret", if wired { "wire" } else { "agent" }])
            .output()
            .unwrap();
        assert!(kept.status.success(), "{}", said(kept));
        let mut up = world.running(start, "fake");
        let set = |key: &str| {
            let model = "anthropic/claude-haiku-5-5";
            let mut set = world.lnk(&["model", "set", model]);
            set.env("ANTHROPIC_API_KEY", key);
            let set = set.output().unwrap();
            assert!(set.status.success(), "{}", said(set));
            said(set)
        };
        let (had, refused) = (
            "main runs in a terminal, so it runs with what it had until you start it again there",
            "main runs in a terminal, and its model's key changed, so its model calls are refused \
             until you start it again there",
        );
        let same = set("sk-ant-test-key");
        assert!(same.contains(had), "{same}");
        let another = set("sk-ant-another-key");
        assert_eq!(another.contains(refused), wired, "{another}");
        assert_eq!(another.contains(had), !wired, "{another}");
        assert!(!another.contains("sk-ant-"), "{another}");
        let stopped = world.lnk(&["stop"]).output().unwrap();
        assert!(stopped.status.success(), "{}", said(stopped));
        assert!(up.wait().unwrap().success());
    }
}

/// Installing memory's model asks for a password on Linux, so a person
/// may press Ctrl-C there: that skips the model alone, says how to get it
/// later, and what was turning memory on goes on.
#[test]
fn ctrl_c_at_the_memory_models_install_skips_only_the_model() {
    let world = Terminal::new("memory-model-ctrl-c");
    // Ctrl-C as the terminal sends it: to the whole group, while the
    // install runs.
    let core = world.bin.join("lnk-interrupted");
    let script = format!(
        "#!/bin/sh\n[ \"$1 $2\" = 'model install' ] && {{ kill -INT 0; exec sleep 30; }}\nexec {} \"$@\"\n",
        world.core.display()
    );
    link_test_kit::write_program(&core, &script).unwrap();
    link_test_kit::write_program(&world.bin.join("lnk-model"), "#!/bin/sh\n").unwrap();
    let mut terminal = link_test_kit::terminal::Terminal::open().unwrap();
    let mut start = world.lnk(&["memory", "start"]);
    start
        .env("LNK_EXE", &core)
        .stdin(terminal.stdio().unwrap())
        .stdout(terminal.stdio().unwrap())
        .stderr(terminal.stdio().unwrap());
    let start = link_test_kit::ChildGroup::spawn(&mut start).unwrap();
    let soon = std::time::Duration::from_secs(30);
    // How much it downloads is said before the yes.
    terminal.shows("4.7", soon);
    terminal.shows("for memory?", soon);
    terminal.types(&["y"]).unwrap();
    let ended = link_test_kit::wait::eventually("memory start's end", soon, || {
        start.try_status().unwrap().ok_or("still running")
    });
    // Shown before the end is judged: a start that Ctrl-C ended says so.
    assert!(ended.success(), "{ended}");
    terminal.shows("didn't install", soon);
    terminal.shows("try again", soon);
}
