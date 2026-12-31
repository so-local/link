//! Native parsing and the real migration/switch consumer. Only the harness
//! process and installer are stand-ins; state commands use the real adapters.
use link_test_kit::{TempDir, env};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::process::Command;

pub(crate) struct World {
    _root: TempDir,
    pub(crate) home: PathBuf,
    pub(crate) bin: PathBuf,
    agent: PathBuf,
}

impl World {
    pub(crate) fn new() -> Self {
        let root = TempDir::short_out_of_tmp("sp");
        let home = root.join("home");
        let bin = root.join("bin");
        std::fs::create_dir_all(&home).unwrap();
        std::fs::create_dir_all(&bin).unwrap();
        let programs = link_test_kit::programs();
        let agent = crate::common::harness(&bin);
        for (name, real) in [
            ("openclaw", "lnk-openclaw"),
            ("hermes", "lnk-hermes"),
            ("deepseek", "lnk-deepseek"),
            ("harness", "lnk-harness"),
        ] {
            let real = programs.join(real);
            assert!(real.is_file(), "build {} before this test", real.display());
            let script = format!(
                r#"#!/bin/sh
case "$1" in
  install)
    # What an install leaves that `state` runs: Hermes's sealed program
    # payload in its staging, its launcher with no sessions to give or take
    # and its ACP entrypoint.
    root="${{LNK_EXEC_DIR:?}}"
    launcher="$root/hermes-agent/.hermes/bin"
    environment="$root/installs/0000000000000000/environments/selected"
    mkdir -p "$launcher" "$environment" "$root/tools" "$root/pm-runtime/lib/python3.11/site-packages"
    printf '#!/bin/sh\ncat >/dev/null\necho "[]"\n' > "$launcher/hermes"
    printf '#!/bin/sh\nexit 0\n' > "$launcher/hermes-acp"
    chmod +x "$launcher/hermes" "$launcher/hermes-acp"
    printf '%s' '{{"repo":"hermes-agent","venv":"installs/0000000000000000/environments/selected","store":"tools"}}' > "$root/manifest.json"
    printf 'version = 3.11\n' > "$environment/pyvenv.cfg"
    : > "$root/tools/fixture"
    printf 'fixture interpreter' > "$root/tools/python"
    printf '%s' '{{"python":"../tools/python","sitePackages":"lib/python3.11/site-packages"}}' > "$root/pm-runtime/pm-runtime.json"
    : > "$root/pm-runtime/lib/python3.11/site-packages/fixture"
    exit 0 ;;
  health) exit 0 ;;
  configure)
    cat >/dev/null
    # What Hermes's configure writes in the harness home it runs in.
    case "$0" in
      *lnk-hermes) mkdir -p "$HOME/.hermes"; : > "$HOME/.hermes/config.yaml" ;;
      *lnk-deepseek) mkdir -p "$HOME/.dsh"; : > "$HOME/.dsh/link.patch.yml"; : > "$HOME/.dsh/link.env" ;;
    esac
    exit 0 ;;
  command) echo '{{"argv":["/usr/bin/true"],"write":[],"read":[]}}'; exit 0 ;;
  endpoint) echo '""'; exit 0 ;;
  native)
    # Its own program found, and nothing installed or turned on; where a
    # test says so, it can't be.
    case " $* " in *" --check "*) ;; *) [ ! -e "$0.fails" ] || exit 1 ;; esac
    case " $* " in
      *" --check "*)
        case "$0" in
          # DeepSeek runs no service: it says how a person starts it.
          *lnk-deepseek) echo '{{"program":"/stand-in/dsh","reused":true,"service":null,"refused":null,"start":"DSH_HOME=~/.dsh dsh web"}}' ;;
          *) echo '{{"program":"/stand-in/hermes","reused":true,"service":null,"refused":null}}' ;;
        esac ;;
      *) cat >/dev/null ;;
    esac
    exit 0 ;;
  *) exec '{}' "$@" ;;
esac
"#,
                real.display()
            );
            link_test_kit::write_program(&bin.join(format!("lnk-{name}")), script).unwrap();
        }
        let core = format!(
            r#"#!/bin/sh
case "$1" in
  agent) shift; exec '{}' "$@" ;;
  *) exec '{}' "$@" ;;
esac
"#,
            agent.display(),
            programs.join("lnk").display()
        );
        link_test_kit::write_core(&bin.join("lnk"), core).unwrap();
        let native = home.join(".openclaw");
        std::fs::create_dir_all(native.join("cron")).unwrap();
        let jobs = json!({"version":1,"jobs":[
            {"id":"inv-monthly","name":"Draft invoices","enabled":true,"agentId":"main","wakeMode":"now","sessionTarget":"isolated",
                "schedule":{"kind":"cron","expr":"0 9 1 * *","tz":"Europe/Lisbon"},"payload":{"kind":"agentTurn","message":"Draft invoices"},
                "delivery":{"mode":"announce","channel":"telegram"}},
            {"id":"inbox-am","name":"Morning inbox","enabled":true,"agentId":"main","wakeMode":"now","sessionTarget":"isolated",
                "schedule":{"kind":"every","everyMs":600000,"anchorMs":1780000017000_u64},"payload":{"kind":"agentTurn","message":"Summarise client mail"},
                "delivery":{"mode":"announce","channel":"telegram","to":"-42","threadId":7}}
        ]});
        std::fs::write(
            native.join("cron/jobs.json"),
            serde_json::to_vec(&jobs).unwrap(),
        )
        .unwrap();
        Self {
            _root: root,
            home,
            bin,
            agent,
        }
    }

    pub(crate) fn command(&self, args: &[&str]) -> std::process::Command {
        let mut command = env::command(&self.agent, &self.home);
        command
            .args(args)
            .env("PATH", format!("{}:/usr/bin:/bin", self.bin.display()))
            .env("LNK_EXE", self.bin.join("lnk"))
            .env("LNK_SERVICES", "off")
            .env("ANTHROPIC_API_KEY", "sk-ant-test-schedules")
            .env("HTTPS_PROXY", crate::common::UNREACHED)
            .env("NO_PROXY", "");
        command
    }
    pub(crate) fn run(&self, args: &[&str]) -> std::process::Output {
        self.command(args).output().unwrap()
    }

    /// Runs `args` in a terminal, where `typed` answers what it asks, a line
    /// each. What it said, once it did it.
    pub(crate) fn answered(&self, args: &[&str], typed: &[&str]) -> String {
        let (ended, said) = self.typed(self.command(args), typed);
        assert!(ended.success(), "{said}");
        said
    }

    /// Runs `command` in a terminal as [`Self::answered`] does: how it ended
    /// and what it said.
    pub fn typed(
        &self,
        mut command: Command,
        typed: &[&str],
    ) -> (std::process::ExitStatus, String) {
        let mut terminal = link_test_kit::terminal::Terminal::open().unwrap();
        terminal.types(typed).unwrap();
        command
            .stdin(terminal.stdio().unwrap())
            .stderr(terminal.stdio().unwrap());
        let output = command.output().unwrap();
        drop(command);
        let said = terminal.said(std::time::Duration::from_secs(10));
        // Compared without the terminal's own breaks.
        let said = said.split_whitespace().collect::<Vec<_>>().join(" ");
        (output.status, said)
    }

    /// Where Link keeps the agent's copy of OpenClaw's jobs.
    fn managed(&self) -> PathBuf {
        self.home
            .join(link_files::layout::Hidden::AgentData.relative_to_home())
            .join("openclaw/harnesses/openclaw/.openclaw/cron/jobs.json")
    }

    /// OpenClaw's jobs in the agent's copy: each its ID, name and message.
    fn jobs(&self, jobs: &[(&str, &str, &str)]) {
        let jobs: Vec<Value> = jobs
            .iter()
            .map(|(id, name, message)| {
                json!({"id":id,"name":name,"enabled":true,"agentId":"main","wakeMode":"now",
                    "sessionTarget":"isolated",
                    "schedule":{"kind":"cron","expr":"0 9 1 * *","tz":"Europe/Lisbon"},
                    "payload":{"kind":"agentTurn","message":message},
                    "delivery":{"mode":"announce","channel":"telegram"}})
            })
            .collect();
        let jobs = serde_json::to_vec(&json!({"version": 1, "jobs": jobs})).unwrap();
        std::fs::write(self.managed(), jobs).unwrap();
    }

    fn names(&self) -> Vec<String> {
        self.definitions().into_iter().map(|d| d.name).collect()
    }

    fn definitions(&self) -> Vec<link_agent_spec::Schedule> {
        let text = std::fs::read_to_string(self.home.join("Link/Safe/Agents/openclaw/agent.toml"))
            .unwrap();
        let settings: link_agent::settings::Settings = link_files::saved::parse(&text).unwrap();
        settings
            .behavior
            .and_then(|b| b.schedules)
            .unwrap_or_default()
    }
}

pub(crate) fn ok(output: std::process::Output) -> String {
    let said = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.status.success(), "{said}");
    said
}

#[test]
fn interrupted_native_import_and_switches_preserve_schedules_with_execution_stood_in() {
    if cfg!(target_os = "linux") {
        let map = std::fs::read_to_string("/proc/self/uid_map").unwrap();
        if !link_machine::machine::whole_uid_map(&map) {
            link_test_kit::gate::lacks(
                "host identity",
                "the control-plane fixture needs a whole UID map",
                None,
            );
            return;
        }
    }
    let world = World::new();
    // Exercise recovery after the real Agent journal step. Change the
    // fixture's execution policy before resuming its remaining steps.
    // Its owner reads each schedule's message and agrees, in a terminal.
    let mut command = world.command(&["migrate", "--from", "openclaw"]);
    command.env("LNK_TEST_MIGRATE_STOP", "1");
    let (stopped, asked) = world.typed(command, &["yes", "yes"]);
    assert!(!stopped.success(), "{asked}");
    assert!(asked.contains("Bring these schedules in?"), "{asked}");
    // The yes gives the agent the tool too, which the question says.
    assert!(asked.contains("subagents"), "{asked}");
    let path = world.home.join("Link/Safe/Agents/openclaw/agent.toml");
    let mut setup: toml::Table = toml::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    setup.insert("sandbox".into(), toml::Value::Boolean(false));
    std::fs::write(path, toml::to_string(&setup).unwrap()).unwrap();
    let original = std::fs::read(world.home.join(".openclaw/cron/jobs.json")).unwrap();
    let said = ok(world.run(&["migrate", "--from", "openclaw", "--yes"]));
    for name in ["Draft invoices", "Morning inbox"] {
        assert!(said.contains(name), "{said}");
    }
    let definitions = world.definitions();
    assert_eq!(definitions.len(), 2);
    assert_eq!(definitions[0].name, "Draft invoices");
    assert_eq!(definitions[1].name, "Morning inbox");
    // Their identities are the agent's record's, the native jobs they came
    // from among them, never the spec's.
    let record: Value = serde_json::from_slice(
        &std::fs::read(world.home.join(".lnk/safe/agents/openclaw/schedules.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(record["schema"], 1, "{record}");
    let record = record["schedules"].as_array().unwrap();
    assert_eq!(record.len(), 2, "{record:?}");
    assert!(
        record.iter().all(|k| k["origin"]["adapter"] == "openclaw"),
        "{record:?}"
    );
    let spec =
        std::fs::read_to_string(world.home.join("Link/Safe/Agents/openclaw/agent.toml")).unwrap();
    assert!(
        !spec.contains("revision") && !spec.contains("origin"),
        "{spec}"
    );
    assert_eq!(
        std::fs::read(world.home.join(".openclaw/cron/jobs.json")).unwrap(),
        original
    );
    let managed = world
        .home
        .join(link_files::layout::Hidden::AgentData.relative_to_home())
        .join("openclaw/harnesses/openclaw/.openclaw/cron/jobs.json");
    let cleared: Value = serde_json::from_slice(&std::fs::read(managed).unwrap()).unwrap();
    assert!(cleared["jobs"].as_array().unwrap().is_empty());
    // Supply a configured model without calling it. Harness execution is /usr/bin/true.
    let path = world.home.join("Link/Safe/Agents/openclaw/agent.toml");
    let text = std::fs::read_to_string(&path).unwrap();
    let mut setup: toml::Table = toml::from_str(&text).unwrap();
    setup.insert(
        "model".into(),
        toml::Value::try_from(json!({"provider":"anthropic","name":"claude-haiku-5-5"})).unwrap(),
    );
    std::fs::write(path, toml::to_string(&setup).unwrap()).unwrap();
    for harness in ["link", "hermes", "openclaw", "link"] {
        ok(world.run(&["harness", "set", harness, "--yes", "--foreground"]));
        assert_eq!(
            world.definitions(),
            definitions,
            "definitions changed switching to {harness}"
        );
    }
    assert_eq!(
        std::fs::read(world.home.join(".openclaw/cron/jobs.json")).unwrap(),
        original
    );
}

/// Link's scheduler is off until a spec turns it on: a migration bringing
/// schedules in turns it on and says so, or they'd never run again.
#[test]
fn a_migrated_schedule_has_a_scheduler_to_run_it() {
    if !can_run() {
        return;
    }
    let world = World::new();
    began_with_schedules(&world);
    let said = ok(world.run(&["migrate", "--from", "openclaw", "--yes"]));
    assert!(said.contains("scheduler tool is turned on"), "{said}");
    let text =
        std::fs::read_to_string(world.home.join("Link/Safe/Agents/openclaw/agent.toml")).unwrap();
    let spec: toml::Table = toml::from_str(&text).unwrap();
    assert_eq!(
        spec["behavior"]["tool"]["scheduler"]["enabled"].as_bool(),
        Some(true),
        "{text}"
    );
}

/// Whether this machine can run the control-plane fixture, skipped
/// through its gate when it can't.
pub(crate) fn can_run() -> bool {
    if cfg!(target_os = "linux") {
        let map = std::fs::read_to_string("/proc/self/uid_map").unwrap();
        if !link_machine::machine::whole_uid_map(&map) {
            link_test_kit::gate::lacks(
                "host identity",
                "the control-plane fixture needs a whole UID map",
                None,
            );
            return false;
        }
    }
    true
}

/// Its sandbox off and a model set, so the fixture's stand-ins run, before
/// the rest of a migration from OpenClaw resumes with `args`.
pub(crate) fn imported_with(world: &World, args: &[&str]) -> String {
    begun(world);
    ok(world.run(args))
}

/// A migration from OpenClaw stopped after its first step, the agent made,
/// so its sandbox is off and its model is set before the rest.
pub(crate) fn begun(world: &World) {
    begun_from(world, "openclaw");
}

/// As [`begun`], from `harness`.
pub(crate) fn begun_from(world: &World, harness: &str) {
    let stopped = world
        .command(&["migrate", "--from", harness, "--yes"])
        .env("LNK_TEST_MIGRATE_STOP", "1")
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&stopped.stderr);
    assert!(said.contains("LNK_TEST_MIGRATE_STOP"), "{said}");
    runs_stand_ins(world, harness);
}

/// As [`begun`], its owner having agreed to its schedules in a terminal.
pub(crate) fn began_with_schedules(world: &World) {
    let mut command = world.command(&["migrate", "--from", "openclaw"]);
    command.env("LNK_TEST_MIGRATE_STOP", "1");
    let (stopped, asked) = world.typed(command, &["yes", "yes"]);
    assert!(!stopped.success(), "{asked}");
    assert!(asked.contains("Bring these schedules in?"), "{asked}");
    runs_stand_ins(world, "openclaw");
}

/// Agent `agent`'s sandbox off and its model set, so it runs stand-ins.
pub(crate) fn runs_stand_ins(world: &World, agent: &str) {
    let path = world
        .home
        .join(format!("Link/Safe/Agents/{agent}/agent.toml"));
    let mut setup: toml::Table = toml::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    setup.insert("sandbox".into(), toml::Value::Boolean(false));
    setup.insert(
        "model".into(),
        toml::Value::try_from(json!({"provider":"anthropic","name":"claude-haiku-5-5"})).unwrap(),
    );
    std::fs::write(path, toml::to_string(&setup).unwrap()).unwrap();
}

#[test]
fn an_agent_moved_out_keeps_its_source_until_cleaned() {
    if !can_run() {
        return;
    }
    let world = World::new();
    began_with_schedules(&world);
    ok(world.run(&["migrate", "--from", "openclaw", "--yes"]));
    // Link's own state in Hermes's home under Link, which stays behind.
    let managed = world
        .home
        .join(link_files::layout::Hidden::AgentData.relative_to_home())
        .join("openclaw/harnesses/hermes/.hermes");
    std::fs::create_dir_all(managed.join(".lnk")).unwrap();
    std::fs::write(managed.join(".lnk/kept"), "").unwrap();
    let said = ok(world.run(&[
        "migrate", "--from", "link", "--to", "hermes", "--agent", "openclaw", "--yes",
    ]));
    assert!(said.contains("Hermes"), "{said}");
    // Hermes's own home is written whole, Link's parts of it left behind.
    let native = world.home.join(".hermes");
    assert!(native.join("config.yaml").is_file(), "{said}");
    assert!(!native.join(".lnk").exists());
    let records = world.home.join(".lnk/safe/agents/migrations");
    assert!(records.join("openclaw-from-link.toml").is_file(), "{said}");
    // The agent under Link is kept, and named until it's cleaned.
    let shown = world.run(&["show", "--agent", "openclaw"]);
    let shown = format!(
        "{}{}",
        String::from_utf8_lossy(&shown.stdout),
        String::from_utf8_lossy(&shown.stderr)
    );
    assert!(shown.contains("--clean"), "{shown}");
    // Its schedules are under Link alone: a yes given before they're named
    // is no yes to losing them.
    let clean = ["migrate", "--clean", "--agent", "openclaw"];
    let said = ok(world.run(&[&clean[..], &["--yes"]].concat()));
    assert!(said.contains("Morning inbox"), "{said}");
    assert!(world.home.join("Link/Safe/Agents/openclaw").exists());
    // Then of the first install, whose jobs file no agent under Link holds
    // once it's deleted: kept.
    world.answered(&clean, &["yes", "no"]);
    assert!(world.home.join(".openclaw").exists());
    assert!(!records.join("openclaw-from-link.toml").exists());
    assert!(!world.home.join("Link/Safe/Agents/openclaw").exists());
    assert!(native.is_dir(), "the destination stays");
}

/// A move out to the place an install came from leaves no original for a
/// later `--clean`: as the move out writes that home, the install's record
/// lets the place go, so even though the move-out record is cleaned first
/// (which deletes the agent and its record), the live install is never
/// called "the original" and set aside. A typed yes would set it aside
/// without this, since its files changed since the copy.
#[test]
fn clean_leaves_a_live_install_a_move_out_wrote_over() {
    if !can_run() {
        return;
    }
    let world = World::new();
    began_with_schedules(&world);
    let original = world.home.join(".openclaw");
    ok(world.run(&["migrate", "--from", "openclaw", "--yes"]));
    // The owner moves the stopped original away, then the agent goes out to
    // the same place: ~/.openclaw is the live install now.
    std::fs::rename(&original, world.home.join(".openclaw-away")).unwrap();
    ok(world.run(&[
        "migrate", "--from", "link", "--to", "openclaw", "--agent", "openclaw", "--yes",
    ]));
    assert!(original.is_dir(), "the move out wrote the install back");
    // A yes to each `--clean` question: the move-out record is cleaned
    // first and deletes the agent, but the install's record is already
    // gone, so the live install at ~/.openclaw stays.
    world.answered(
        &["migrate", "--clean", "--agent", "openclaw"],
        &["yes", "yes", "yes", "yes"],
    );
    assert!(original.is_dir(), "the live install was set aside");
}

/// A schedule the owner declined is lost by nothing cleaning the source:
/// its job stays in Link's own copy of the install, and because Link never
/// took it in it is no Link schedule and doesn't fire. So `migrate --clean`
/// needn't name it as only there — the source holds nothing it doesn't.
#[test]
fn a_declined_schedule_stays_in_links_copy_and_doesnt_fire() {
    if !can_run() {
        return;
    }
    let world = World::new();
    // `--yes` agrees to no schedule, so both native jobs are declined.
    imported_with(&world, &["migrate", "--from", "openclaw", "--yes"]);
    // Run the agent once, so any pending import is done: it takes none.
    ok(world.run(&["start", "--agent", "openclaw", "--foreground"]));
    assert!(
        world.names().is_empty(),
        "a declined schedule became a Link one"
    );
    // Clean the kept source: the original install goes.
    let said = ok(world.run(&["migrate", "--clean", "--agent", "openclaw", "--yes"]));
    assert!(!world.home.join(".openclaw").exists(), "{said}");
    // The declined jobs' text is still in Link's own copy, so cleaning lost
    // nothing unseen, and still no Link schedule fires them.
    let copy = std::fs::read_to_string(world.managed()).unwrap();
    assert!(copy.contains("Draft invoices"), "{copy}");
    assert!(copy.contains("Morning inbox"), "{copy}");
    assert!(world.names().is_empty(), "a declined schedule fires");
}

/// An unreadable native jobs file never stops a migration or its cleaning:
/// the plan names the file as not carried and brings the rest of the agent
/// in, and `migrate --clean` names the file as only there rather than
/// failing outright on a source it can't read.
#[test]
fn an_unreadable_jobs_file_is_named_not_a_dead_end() {
    if !can_run() {
        return;
    }
    let world = World::new();
    let jobs = world.home.join(".openclaw/cron/jobs.json");
    std::fs::write(&jobs, b"not json at all").unwrap();
    // The migration comes in, naming the unreadable file not carried.
    let said = imported_with(&world, &["migrate", "--from", "openclaw", "--yes"]);
    assert!(
        said.contains("Not carried") && said.contains("jobs.json"),
        "{said}"
    );
    assert!(
        world
            .home
            .join("Link/Safe/Agents/openclaw/agent.toml")
            .is_file(),
        "{said}"
    );
    // The original is the kept source, left exactly as it was.
    assert_eq!(std::fs::read(&jobs).unwrap(), b"not json at all");
    // Cleaning names the file it can't read as only there rather than
    // failing outright on a source it can't read: `--yes` won't answer for
    // it, so the original stays.
    let said = ok(world.run(&["migrate", "--clean", "--agent", "openclaw", "--yes"]));
    assert!(said.contains("--yes doesn't"), "{said}");
    assert!(
        world.home.join(".openclaw/cron/jobs.json").exists(),
        "{said}"
    );
    // A yes typed sets the original aside, whole, into Link's keeping,
    // nothing lost at once.
    let said = crate::migrating::typed(
        &world,
        &["migrate", "--clean", "--agent", "openclaw"],
        "yes",
    );
    assert!(said.contains("set aside"), "{said}");
    // The original is moved out of its place into Link's keeping, whole:
    // the file Link couldn't read is still there, to be read by hand.
    assert!(!world.home.join(".openclaw").exists(), "{said}");
    let kept = world
        .home
        .join(link_files::layout::Hidden::AgentMove.relative_to_home());
    let found = std::fs::read_dir(&kept)
        .unwrap()
        .flatten()
        .any(|entry| entry.path().join(".openclaw/cron/jobs.json").exists());
    assert!(found, "the original is kept whole: {said}");
}

/// Nothing is written out of an agent that may still run: a stop that fails
/// ends the move there and says why, and a move carried on stops the agent
/// again, which may have been started since.
#[test]
fn an_agent_is_stopped_each_time_it_is_written_out() {
    if !can_run() {
        return;
    }
    let world = World::new();
    imported_with(&world, &["migrate", "--from", "openclaw", "--yes"]);
    let core = world.bin.join("lnk");
    let stuck = world.home.join("stuck");
    let sticking = std::fs::read_to_string(&core).unwrap().replacen(
        "#!/bin/sh\n",
        &format!(
            "#!/bin/sh\nif [ \"$*\" = 'agent -a openclaw stop' ] && [ -e '{}' ]; then\n  \
             echo 'its service is stuck' >&2; exit 1\nfi\n",
            stuck.display()
        ),
        1,
    );
    link_test_kit::write_core(&core, sticking).unwrap();
    let out = [
        "migrate", "--from", "link", "--to", "hermes", "--agent", "openclaw", "--yes",
    ];
    let native = world.home.join(".hermes");
    let refused = || {
        let output = world.run(&out);
        let said = String::from_utf8_lossy(&output.stderr).into_owned();
        assert!(!output.status.success(), "{said}");
        said
    };
    std::fs::write(&stuck, "").unwrap();
    let said = refused();
    assert!(said.contains("its service is stuck"), "{said}");
    assert!(!native.exists());
    std::fs::remove_file(&stuck).unwrap();
    // Stopped, then ended by a folder where a database's log goes, which
    // is never copied.
    let broken = world
        .home
        .join(link_files::layout::Hidden::AgentData.relative_to_home())
        .join("openclaw/harnesses/hermes/.hermes/state.db");
    std::fs::create_dir_all(broken.parent().unwrap()).unwrap();
    std::fs::write(&broken, b"SQLite format 3\0 and no more").unwrap();
    let log = broken.with_extension("db-wal");
    std::fs::create_dir(&log).unwrap();
    let said = refused();
    assert!(said.contains("state.db"), "{said}");
    std::fs::remove_file(&broken).unwrap();
    std::fs::remove_dir(&log).unwrap();
    std::fs::remove_dir_all(&native).unwrap();
    // Its stop is done, and it may run again: stuck, nothing is written.
    std::fs::write(&stuck, "").unwrap();
    let said = refused();
    assert!(said.contains("its service is stuck"), "{said}");
    assert!(!native.exists());
    std::fs::remove_file(&stuck).unwrap();
    ok(world.run(&out));
    assert!(native.join("config.yaml").is_file());
}

/// A move that failed at its last step, the harness's own program, is
/// carried on by copying the agent again: what it did under Link since is
/// written out too, and it's stopped first. It can't be started while it's
/// being written out.
#[test]
fn a_move_carried_on_takes_what_the_agent_did_since() {
    if !can_run() {
        return;
    }
    let (world, failing, started) = failed_at_its_last_step();
    let refused = std::fs::read_to_string(&started).unwrap();
    assert!(refused.contains("is being moved"), "{refused}");
    // Its owner goes on with it under Link meanwhile.
    ok(world.run(&["start", "--agent", "openclaw", "--foreground"]));
    let managed = world
        .home
        .join(link_files::layout::Hidden::AgentData.relative_to_home())
        .join("openclaw/harnesses/hermes/.hermes");
    std::fs::write(managed.join("since.md"), "written since").unwrap();
    std::fs::remove_file(&failing).unwrap();
    let said = ok(world.run(&OUT));
    assert!(said.contains("Done: Stopping openclaw"), "{said}");
    let native = world.home.join(".hermes/since.md");
    assert_eq!(std::fs::read_to_string(native).unwrap(), "written since");
    // The earlier copy was as Link left it, so nothing of it is kept.
    assert_eq!(put_aside(&world), Vec::<std::path::PathBuf>::new());
}

/// What someone did in the harness's own home since a move out failed is
/// never lost: carried on, or cleared, the move keeps that home aside and
/// says where.
#[test]
fn a_move_carried_on_or_cleared_keeps_what_was_done_outside_link() {
    if !can_run() {
        return;
    }
    for then in [&OUT[..], &["delete", "openclaw", "--yes"]] {
        let (world, failing, _) = failed_at_its_last_step();
        let native = world.home.join(".hermes");
        std::fs::write(native.join("by-hand.md"), "written by hand").unwrap();
        std::fs::remove_file(&failing).unwrap();
        let ran = world.run(then);
        let said = String::from_utf8_lossy(&ran.stderr).into_owned();
        ok(ran);
        let kept = put_aside(&world);
        assert_eq!(kept.len(), 1, "{then:?}: {said}");
        let name = kept[0].file_name().unwrap().to_str().unwrap();
        assert!(said.contains(name), "{then:?}: {said}");
        let by_hand = std::fs::read_to_string(kept[0].join("by-hand.md")).unwrap();
        assert_eq!(by_hand, "written by hand");
        assert!(!native.join("by-hand.md").exists());
        assert_eq!(native.exists(), then == OUT);
    }
}

/// The move of `openclaw` out of Link as Hermes's.
pub(crate) const OUT: [&str; 8] = [
    "migrate", "--from", "link", "--to", "hermes", "--agent", "openclaw", "--yes",
];

/// The folders put aside in `world`.
pub(crate) fn put_aside(world: &World) -> Vec<std::path::PathBuf> {
    match std::fs::read_dir(world.home.join(".lnk/data/agents/move")) {
        Ok(entries) => entries.map(|entry| entry.unwrap().path()).collect(),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Vec::new(),
        Err(err) => panic!("{err}"),
    }
}

/// A world whose `openclaw` failed to move out at its last step, setting
/// up Hermes's own program, which wrote a part of it; the file that makes
/// that fail; and what a start tried in the midst of it said.
fn failed_at_its_last_step() -> (World, std::path::PathBuf, std::path::PathBuf) {
    let world = World::new();
    imported_with(&world, &["migrate", "--from", "openclaw", "--yes"]);
    let hermes = world.bin.join("lnk-hermes");
    let (failing, started) = (world.home.join("failing"), world.home.join("started"));
    let script = std::fs::read_to_string(&hermes).unwrap();
    // Its own program's set-up: another start is tried in the midst of it.
    let set_up = format!(
        "      *) cat >/dev/null\n        \
         \"$LNK_EXE\" agent start --agent openclaw --foreground > '{}' 2>&1 && exit 9\n        \
         [ -e '{}' ] && {{ : > '{}/.hermes/half'; echo 'no network' >&2; exit 1; }} ;;\n",
        started.display(),
        failing.display(),
        world.home.display()
    );
    let last = "      *) cat >/dev/null ;;\n";
    assert_eq!(script.matches(last).count(), 1);
    link_test_kit::write_program(&hermes, script.replace(last, &set_up)).unwrap();
    std::fs::write(&failing, "").unwrap();
    let failed = world.run(&OUT);
    let said = String::from_utf8_lossy(&failed.stderr);
    assert!(
        !failed.status.success() && said.contains("no network"),
        "{said}"
    );
    (world, failing, started)
}

#[test]
fn starting_an_agent_moved_out_brings_it_back_and_keeps_the_native_copy() {
    if !can_run() {
        return;
    }
    let world = World::new();
    imported_with(&world, &["migrate", "--from", "openclaw", "--yes"]);
    ok(world.run(&[
        "migrate", "--from", "link", "--to", "hermes", "--agent", "openclaw", "--yes",
    ]));
    let records = world.home.join(".lnk/safe/agents/migrations");
    let said = ok(world.run(&["start", "--agent", "openclaw", "--foreground", "--yes"]));
    // The move out is undone: its record goes, and the native copy is the
    // source kept now, named until it's cleaned.
    assert!(!records.join("openclaw-from-link.toml").exists(), "{said}");
    let record = std::fs::read_to_string(records.join("openclaw-from-hermes.toml")).unwrap();
    assert!(record.contains("install"), "{record}");
    assert!(world.home.join(".hermes/config.yaml").is_file());
}

#[test]
fn a_move_between_frameworks_passes_through_link_and_leaves_one_install() {
    if !can_run() {
        return;
    }
    let world = World::new();
    let said = imported_with(
        &world,
        &["migrate", "--from", "openclaw", "--to", "hermes", "--yes"],
    );
    // Hermes's own install is written, the agent made in passing is gone,
    // and the copy of Hermes Link installed for the switch with it.
    assert!(world.home.join(".hermes/config.yaml").is_file(), "{said}");
    assert!(
        !world.home.join("Link/Safe/Agents/openclaw").exists(),
        "{said}"
    );
    assert!(
        said.contains("Done: Switching openclaw to Hermes"),
        "{said}"
    );
    let programs = world.home.join(".lnk/exec/harnesses/hermes");
    assert!(!programs.exists(), "{said}");
    // The original OpenClaw is the source kept, named until it's cleaned.
    let records = world.home.join(".lnk/safe/agents/migrations");
    assert!(
        records.join("openclaw-from-openclaw.toml").is_file(),
        "{said}"
    );
    assert!(world.home.join(".openclaw/cron/jobs.json").is_file());
}

#[test]
fn an_agent_moved_out_to_deepseek_leaves_links_files_behind() {
    if !can_run() {
        return;
    }
    let world = World::new();
    imported_with(&world, &["migrate", "--from", "openclaw", "--yes"]);
    let said = ok(world.run(&[
        "migrate", "--from", "link", "--to", "deepseek", "--agent", "openclaw", "--yes",
    ]));
    let native = world.home.join(".dsh");
    assert!(native.is_dir(), "{said}");
    // The endpoint's key under Link stays behind.
    assert!(!native.join("link.env").exists(), "{said}");
    assert!(said.contains("DSH_HOME"), "{said}");
    let records = world.home.join(".lnk/safe/agents/migrations");
    assert!(records.join("openclaw-from-link.toml").is_file(), "{said}");
}

/// A migrated agent's copy holds no part of a secret its `.env` held: a
/// key of several lines goes whole, and so does one commented out, in one
/// line or several. The plan lists each variable once, never a line of a
/// value, and a setting stays.
#[test]
fn a_migrated_copy_holds_no_line_of_a_secret() {
    if !can_run() {
        return;
    }
    let world = World::new();
    // Synthetic values, each line of them found by its own words.
    std::fs::write(
        world.home.join(".openclaw/.env"),
        "# mine\nDEPLOY_KEY=\"-----BEGIN MADE UP KEY-----\nbodyone\nbodytwo=\n-----END MADE UP KEY-----\"\n\
         #OLD_TOKEN=oldtoken\n# OLD_KEY='oldone\n# oldtwo'\n\
         BARE_KEY=-----BEGIN BARE KEY-----\nbareone\nbaretwo=\n-----END BARE KEY-----\n\
         OPENAI_BASE_URL=\"https://models.example/v1\" # beside\n",
    )
    .unwrap();
    let said = imported_with(&world, &["migrate", "--from", "openclaw", "--yes"]);
    assert!(said.contains("Leaving DEPLOY_KEY"), "{said}");
    assert!(said.contains("Leaving BARE_KEY"), "{said}");
    let copy = world
        .home
        .join(link_files::layout::Hidden::AgentData.relative_to_home())
        .join("openclaw/harnesses/openclaw/.openclaw");
    let env = std::fs::read_to_string(copy.join(".env")).unwrap();
    assert_eq!(env, "OPENAI_BASE_URL=\"https://models.example/v1\"\n");
    let parts = [
        "MADE UP", "bodyone", "bodytwo", "oldtoken", "oldone", "oldtwo", "bareone", "baretwo",
        "beside",
    ];
    for part in parts {
        assert!(!said.contains(part), "the plan shows {part}");
    }
    let mut folders = vec![copy];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder).unwrap() {
            let entry = entry.unwrap();
            if entry.file_type().unwrap().is_dir() {
                folders.push(entry.path());
            } else if entry.file_type().unwrap().is_file() {
                let bytes = std::fs::read(entry.path()).unwrap();
                let text = String::from_utf8_lossy(&bytes);
                for part in parts {
                    assert!(
                        !text.contains(part),
                        "{} holds {part}",
                        entry.path().display()
                    );
                }
            }
        }
    }
}

/// The one agent a person brought in, named for its harness, goes back out
/// without being named.
#[test]
fn a_move_out_without_a_name_takes_the_agent_named_for_the_harness() {
    if !can_run() {
        return;
    }
    let world = World::new();
    let original = world.home.join(".openclaw");
    std::fs::create_dir_all(&original).unwrap();
    std::fs::write(original.join("openclaw.json"), "{}").unwrap();
    imported_with(&world, &["migrate", "--from", "openclaw", "--yes"]);
    std::fs::rename(&original, world.home.join(".openclaw-was")).unwrap();
    ok(world.run(&["migrate", "--from", "link", "--to", "openclaw", "--yes"]));
    assert!(!world.home.join("Link/Agents/main").exists());
}

/// A job a harness holds becomes the owner's only once they've read it and
/// said yes. With nobody to ask, `--yes` or not, a switch brings none, says
/// so, and leaves the harness's own copy for a switch that asks.
#[test]
fn a_switch_brings_no_schedule_nobody_agreed_to() {
    if !can_run() {
        return;
    }
    let world = World::new();
    imported_with(&world, &["migrate", "--from", "openclaw", "--yes"]);
    let before = world.names();
    world.jobs(&[("made-up", "Daily digest", "Read this whole message first")]);
    let held = std::fs::read(world.managed()).unwrap();
    let said = ok(world.run(&["harness", "set", "link", "--yes", "--foreground"]));
    assert_eq!(world.names(), before, "{said}");
    assert!(said.contains("Read this whole message first"), "{said}");
    assert!(said.contains("No schedule was brought in"), "{said}");
    assert_eq!(std::fs::read(world.managed()).unwrap(), held);

    // Back, then away again in a terminal: a no brings none, and a yes
    // brings it.
    let again = ["harness", "set", "link", "--foreground"];
    ok(world.run(&["harness", "set", "openclaw", "--yes", "--foreground"]));
    let said = world.answered(&again, &["no", "no", "no"]);
    assert!(said.contains("Read this whole message first"), "{said}");
    assert_eq!(world.names(), before, "{said}");
    ok(world.run(&["harness", "set", "openclaw", "--yes", "--foreground"]));
    let said = world.answered(&again, &["yes", "yes", "yes", "yes"]);
    let mut after = before;
    after.push("Daily digest".into());
    assert_eq!(world.names(), after, "{said}");
}

/// Two jobs of one name both arrive, the second under a name of its own.
#[test]
fn two_schedules_of_one_name_both_arrive() {
    if !can_run() {
        return;
    }
    let world = World::new();
    imported_with(&world, &["migrate", "--from", "openclaw", "--yes"]);
    ok(world.run(&["harness", "set", "link", "--yes", "--foreground"]));
    ok(world.run(&["harness", "set", "openclaw", "--yes", "--foreground"]));
    let before = world.names();
    world.jobs(&[
        ("one", "Digest", "The first"),
        ("two", "Digest", "The second"),
    ]);
    let said = world.answered(
        &["harness", "set", "link", "--foreground"],
        &["yes", "yes", "yes", "yes"],
    );
    let mut after = before;
    after.extend(["Digest".to_string(), "Digest (two)".to_string()]);
    assert_eq!(world.names(), after, "{said}");
    assert!(said.contains("Digest (two)"), "{said}");
}

/// An import an earlier release left stuck lets go at the next start: one
/// it never took in, and one whose harness's copy can't be cleared, a link
/// or a pipe there read by nothing. What it took in stays.
#[test]
fn an_import_that_cant_finish_lets_the_agent_start() {
    if !can_run() {
        return;
    }
    let world = World::new();
    imported_with(&world, &["migrate", "--from", "openclaw", "--yes"]);
    let before = world.names();
    let pending = world
        .home
        .join(".lnk/safe/agents/openclaw/schedule-handoff.json");
    let job = |id: &str| {
        json!({"id": format!("openclaw:{id}"), "name": "Digest", "message": "Made up",
            "when": {"kind": "cron", "cron": "0 9 1 * *", "zone": "Europe/Lisbon"},
            "to": {"kind": "owner", "connection": "telegram"}, "enabled": true, "revision": 1,
            "origin": {"adapter": "openclaw", "job": id}})
    };
    let elsewhere = world.home.join("another-agents-jobs.json");
    let jobs = json!({"version": 1, "jobs": [{"id": "theirs", "name": "Another agent's",
        "enabled": true, "agentId": "main", "wakeMode": "now", "sessionTarget": "isolated",
        "schedule": {"kind": "cron", "expr": "0 9 1 * *", "tz": "Europe/Lisbon"},
        "payload": {"kind": "agentTurn", "message": "Not this agent's"},
        "delivery": {"mode": "announce", "channel": "telegram"}}]});
    std::fs::write(&elsewhere, serde_json::to_vec(&jobs).unwrap()).unwrap();
    for (stage, held) in [
        ("prepared", "file"),
        ("recorded", "link"),
        ("recorded", "pipe"),
    ] {
        let root = world
            .managed()
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .to_path_buf();
        let handoff = json!({"schema": 1, "harness": "openclaw", "root": root, "stage": stage,
            "schedules": {"carried": [job("one"), job("two")], "notCarried": [],
                "sourceRevision": "0".repeat(64)}, "superseded": []});
        std::fs::write(&pending, serde_json::to_vec(&handoff).unwrap()).unwrap();
        std::fs::remove_file(world.managed()).unwrap();
        match held {
            "file" => world.jobs(&[("one", "Digest", "Made up"), ("two", "Digest", "Made up")]),
            "link" => std::os::unix::fs::symlink(&elsewhere, world.managed()).unwrap(),
            _ => {
                let made = env::command("mkfifo", &world.home)
                    .arg(world.managed())
                    .status()
                    .unwrap();
                assert!(made.success());
            }
        }
        let deadline = link_test_kit::Deadline::new(
            "a start with an import stuck",
            std::time::Duration::from_secs(60),
        );
        let output = deadline.output(&mut world.command(&["start", "--foreground"]));
        let said = ok(output);
        assert!(!said.contains("reading pending"), "{said}");
        assert!(!pending.exists(), "{stage} {held}: {said}");
        assert_eq!(world.names(), before, "{stage} {held}: {said}");
        assert!(!said.contains("Not this agent's"), "{said}");
        assert!(
            !said.contains("scheduler isn't served"),
            "{stage} {held}: {said}"
        );
    }
}
