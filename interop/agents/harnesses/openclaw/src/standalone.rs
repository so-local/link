//! `lnk-openclaw native <home>`: OpenClaw set up to run a home outside
//! Link, as `lnk agent migrate --to openclaw` writes it. The home Link
//! copied was set up for its sandbox: providers behind Link's proxy, its
//! own cron off and its cron tool denied, and Link's tools as MCP
//! servers. Each is put back as OpenClaw runs on its own, the model's key
//! in its `.env`. Then its own program is installed unless one that
//! reads the home is there, its doctor run once on the home, and its
//! gateway service turned on.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use link_format::{Done, Out, Report, WithinExt, sentence};
use link_harness_contract::harness::home_files::Kept;
use link_harness_contract::harness::{self, traces::Kind, traces::NativeInstall};
use serde_json::{Value, json};

use super::configuring::{TOOLS_RECORD, write_mcp_servers};
use super::providers::{MODEL_URL, PROVIDERS_SET};
use super::{INSTALLER, TRACES, VERSION};

/// What of a harness home under Link stays Link's: its own hidden state,
/// where Link's tools answer,
/// and what OpenClaw wrote while Link ran it, its logs and its scratch
/// files, which name Link's copy of its program. The original install
/// keeps its own.
pub(super) const LEAVE: &[&str] = &[
    ".openclaw/.lnk",
    ".openclaw/link-served.json",
    ".openclaw/logs",
    ".openclaw/tmp",
];

/// OpenClaw's own tool that sets a schedule on its cron, which Link
/// denies while its scheduler fires the agent's schedules.
const NATIVE_CRON_TOOL: &str = "cron";

/// `native <home> [--profile <name>] [--check]`.
pub(super) fn native(
    out: &mut Out,
    home: &Path,
    profile: Option<&str>,
    check: bool,
) -> Result<Done, Report> {
    let folder = link_files::home_dir();
    let program = program_in(&folder);
    let reused = program.is_file();
    // Its agents share one settings file, which Link doesn't merge an
    // agent into.
    let refused = profile.map(|_| {
        format!(
            "OpenClaw is installed already at {}: Link writes OpenClaw's own install only where \
             there's none",
            place(Kind::Home, &folder).unwrap_or_default().display()
        )
    });
    // Its gateway's service where the user has a manager to run it; else
    // the gateway run by hand.
    let manager = link_service::user_manager();
    if check {
        let answer = NativeInstall {
            program: program.display().to_string(),
            reused,
            service: place(Kind::Service, &folder)
                // One on disk runs again once a manager does.
                .filter(|at| manager || at.is_file())
                .map(|s| s.display().to_string()),
            refused,
            start: (!manager)
                .then(|| format!("{} gateway run", link_settings::folders::tilde(&program))),
        };
        let line = serde_json::to_string(&answer).within("writing its answer")?;
        out.data(format!("{line}\n").as_bytes());
        return Ok(Done::shown());
    }
    if let Some(why) = &refused {
        return Err(Report::error(sentence!(
            "OpenClaw can't run {} yet.",
            home.display().to_string()
        ))
        .why(link_format::Sentence::adopt(why)));
    }
    let mut input = String::new();
    std::io::Read::read_to_string(&mut std::io::stdin(), &mut input)
        .within("reading the model on stdin")?;
    let model: Option<harness::Model> =
        serde_json::from_str(&input).within("reading the model on stdin")?;
    set_up(home, model.as_ref())?;
    if !reused {
        let staging = link_files::private_temp_dir("openclaw-native")
            .within("making a folder for its installer")?;
        harness::run_installer_in(
            &staging,
            &INSTALLER,
            &["--version".as_ref(), VERSION.as_ref()],
            &[],
        )
        .within("installing OpenClaw's own program")?;
    }
    settle(out, &program);
    if manager {
        harness::run_quiet(its_own(&program).args(["gateway", "install"]))
            .within("turning OpenClaw's gateway service on")?;
    }
    Ok(Done::shown())
}

/// What would point OpenClaw at another install than its own in the home
/// folder, the one just written: a person's shell may set them.
const ELSEWHERE: &[&str] = &[
    "OPENCLAW_HOME",
    "OPENCLAW_STATE_DIR",
    "OPENCLAW_CONFIG_PATH",
    "OPENCLAW_PROFILE",
];

/// `program`, OpenClaw's own, for the home just written, whatever this
/// process's variables name.
fn its_own(program: &Path) -> std::process::Command {
    let mut command = link_secretive::process::command(program);
    for name in ELSEWHERE {
        command.env_remove(name);
    }
    command
}

/// The longest OpenClaw's doctor may take on a home just written. It takes
/// seconds; one stuck never holds up the move.
const DOCTOR_LIMIT: Duration = Duration::from_secs(180);

/// Runs `program`'s own repair on the home just written, once: OpenClaw ties
/// its credentials to the files its databases were, and in a copy of them it
/// refuses to run a command until its doctor has looked. One that doesn't
/// finish is said, with how to run it again, and the move goes on.
fn settle(out: &mut Out, program: &Path) {
    let mut doctor = its_own(program);
    doctor.args(["doctor", "--fix", "--non-interactive"]);
    if let Err(err) = run_within(&mut doctor, DOCTOR_LIMIT) {
        out.block(
            Report::warning(sentence!(
                "OpenClaw's own check of what was written didn't finish."
            ))
            .why(sentence!(
                "It said: {}. If OpenClaw asks for its doctor, run {} doctor --fix.",
                link_format::Foreign::new(&format!("{err:#}")),
                link_settings::folders::tilde(program)
            )),
        );
    }
}

/// Runs `command` for at most `limit`, then ends it, on Linux with all it
/// started. It ends with this process, or its terminal's Ctrl-C. An error holds the last it said.
fn run_within(command: &mut std::process::Command, limit: Duration) -> anyhow::Result<()> {
    let folder = link_files::private_temp_dir("openclaw-doctor")
        .within("making a folder for what it says")?;
    let said = folder.join("said");
    let errors = std::fs::File::create(&said).within("keeping what it says")?;
    // A group of its own, as a release may start itself again. Only where it
    // ends with this process: elsewhere the terminal's Ctrl-C has to reach it.
    #[cfg(target_os = "linux")]
    std::os::unix::process::CommandExt::process_group(command, 0);
    let mut child = link_secretive::process::ends_with_parent(command, libc::SIGTERM)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(errors)
        .spawn()
        .within("starting it")?;
    let ends = Instant::now() + limit;
    let status = loop {
        if let Some(status) = child.try_wait().within("waiting for it")? {
            break status;
        }
        if Instant::now() >= ends {
            #[cfg(not(target_os = "linux"))]
            child.kill().within("ending it")?;
            // SAFETY: only a number, the group this child leads, which is its
            // own until it's waited for.
            #[cfg(target_os = "linux")]
            if unsafe { libc::kill(-(child.id() as i32), libc::SIGKILL) } != 0 {
                return Err(std::io::Error::last_os_error()).within("ending it");
            }
            child.wait().within("ending it")?;
            anyhow::bail!("it took longer than {} seconds", limit.as_secs());
        }
        #[expect(
            clippy::disallowed_methods,
            reason = "polls a child until it ends or its time is up"
        )]
        std::thread::sleep(Duration::from_millis(50));
    };
    if status.success() {
        return Ok(());
    }
    let said = std::fs::read(&said).within("reading what it said")?;
    let said = String::from_utf8_lossy(&said);
    let last = said.lines().rev().find(|line| !line.trim().is_empty());
    match last {
        Some(last) => anyhow::bail!("{} ({status})", last.trim()),
        None => anyhow::bail!("nothing ({status})"),
    }
}

/// Home `home`'s settings put back as OpenClaw runs on its own, reaching
/// `model` at its provider with its key.
pub(super) fn set_up(home: &Path, model: Option<&harness::Model>) -> anyhow::Result<()> {
    let file = Kept::theirs(home.join("openclaw.json"));
    let tools = home.join(TOOLS_RECORD);
    let gone = harness::tools_gone(&Kept::theirs(&tools), &Default::default())?;
    write_mcp_servers(&file, &Default::default(), &gone)?;
    link_format::aside_unless_missing(&tools, std::fs::remove_file(&tools));
    let mut config: Value = file
        .settings(crate::json5::parse)?
        .unwrap_or_else(|| json!({}));
    // The providers Link set reach its proxy: gone, so OpenClaw's own
    // reach each provider with its key.
    let record = home.join(PROVIDERS_SET);
    let set: Vec<String> =
        harness::home_files::settings(&record, |text| serde_json::from_str::<Value>(text))?
            .and_then(|v| v["providers"].as_array().cloned())
            .unwrap_or_default()
            .into_iter()
            .filter_map(|v| v.as_str().map(str::to_owned))
            .collect();
    if let Some(providers) = config
        .pointer_mut("/models/providers")
        .and_then(Value::as_object_mut)
    {
        for name in &set {
            providers.remove(name);
        }
    }
    link_format::aside_unless_missing(&record, std::fs::remove_file(&record));
    // Its own cron is its own again, and the gateway on its own port.
    if let Some(cron) = config.get_mut("cron").and_then(Value::as_object_mut) {
        cron.insert("enabled".into(), true.into());
    }
    crate::searching::leave(&mut config, home)?;
    if let Some(deny) = config
        .pointer_mut("/tools/deny")
        .and_then(Value::as_array_mut)
    {
        deny.retain(|tool| tool != NATIVE_CRON_TOOL);
    }
    if let Some(gateway) = config.get_mut("gateway").and_then(Value::as_object_mut) {
        gateway.remove("port");
    }
    // The agent's skills, which Link kept in a folder of its own: OpenClaw's
    // own, in its workspace.
    own_skills(home, &mut config)?;
    file.write(serde_json::to_string_pretty(&config)?.as_bytes())?;
    // What OpenClaw kept of its settings and plugins while Link ran it.
    forget_runs_under_link(home)?;
    let mut env: Vec<(&str, Option<String>)> = vec![(MODEL_URL, None)];
    if let Some(model) = model
        && let Some(var) = model.key_env()
    {
        env.push((var, Some(model.api_key.expose_owned())));
    }
    let env: Vec<(&str, Option<&str>)> = env.iter().map(|(k, v)| (*k, v.as_deref())).collect();
    harness::merge_env_file(&Kept::theirs(home.join(".env")), &env)?;
    Ok(())
}

/// Each skill folder in a skills folder `config` loads from outside home
/// `home`, Link's, copied into the workspace's own `skills`, where one of
/// its name isn't already, and the folder no longer loaded.
fn own_skills(home: &Path, config: &mut Value) -> anyhow::Result<()> {
    let Some(dirs) = config
        .pointer_mut("/skills/load/extraDirs")
        .and_then(Value::as_array_mut)
    else {
        return Ok(());
    };
    let mut kept = Vec::new();
    for dir in dirs.drain(..) {
        let Some(at) = dir.as_str().map(PathBuf::from) else {
            continue;
        };
        if at.starts_with(home) {
            kept.push(dir);
            continue;
        }
        link_harness_contract::harness::identity::own_skills(&at, &home.join("workspace/skills"))
            .within(format!("copying the skills in {}", at.display()))?;
    }
    *dirs = kept;
    Ok(())
}

/// What OpenClaw kept in home `home` of its runs under Link: its copies of
/// the settings Link gave it, and in its state the plugin index it made
/// of Link's copy of its program and its diagnostic events, which it
/// writes again as it runs on its own.
fn forget_runs_under_link(home: &Path) -> anyhow::Result<()> {
    for entry in std::fs::read_dir(home).within(format!("reading {}", home.display()))? {
        let entry = entry.within(format!("reading {}", home.display()))?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with("openclaw.json.bak") || name == "openclaw.json.last-good" {
            std::fs::remove_file(entry.path())
                .within(format!("removing {}", entry.path().display()))?;
        }
    }
    // Behind a link it isn't this home's to change.
    let name = "openclaw.sqlite";
    let state = home.join("state").join(name);
    let reading = || format!("reading {}", state.display());
    let held = harness::home_files::own_folders(home, &["state"])
        .within(reading())?
        .map(|folder| harness::home_files::holds_file(&folder, name.as_ref()))
        .transpose()
        .within(reading())?;
    if held != Some(true) {
        return Ok(());
    }
    // NOFOLLOW refuses a link anywhere in the path: the home's own is known.
    let state = home
        .canonicalize()
        .within(reading())?
        .join("state")
        .join(name);
    let db = rusqlite::Connection::open_with_flags(
        &state,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE | rusqlite::OpenFlags::SQLITE_OPEN_NOFOLLOW,
    )
    .within(format!("opening {}", state.display()))?;
    for (table, rows) in RUNS_UNDER_LINK {
        let held: bool = db.query_row(
            "SELECT count(*) > 0 FROM sqlite_master WHERE type = 'table' AND name = ?1",
            [table],
            |row| row.get(0),
        )?;
        if held {
            db.execute(&format!("DELETE FROM \"{table}\" {rows}"), [])
                .within(format!("clearing {table} in {}", state.display()))?;
        }
    }
    db.execute_batch("VACUUM")?;
    Ok(())
}

/// The tables of OpenClaw's state that its runs write of where they ran,
/// and it writes again as it runs: what a run under Link left there, and
/// which of its rows go. Its sign-ins' store is the person's, and stays.
const RUNS_UNDER_LINK: &[(&str, &str)] = &[
    (
        "config_machine_state",
        "WHERE state_key <> 'authProfiles.store'",
    ),
    ("diagnostic_events", ""),
];

/// Where OpenClaw keeps its trace of kind `kind`, here, in home folder
/// `folder`: the first of its kind for this machine's system.
/// OpenClaw's own program for home folder `folder`: one on this user's
/// `PATH`, used as it is, else where its pinned installer writes it, in
/// its default prefix, `~/.openclaw/bin`.
fn program_in(folder: &Path) -> PathBuf {
    std::env::var_os("PATH")
        .into_iter()
        .flat_map(|paths| std::env::split_paths(&paths).collect::<Vec<_>>())
        .map(|dir| dir.join("openclaw"))
        .find(|p| p.is_file())
        .unwrap_or_else(|| folder.join(".openclaw/bin/openclaw"))
}

fn place(kind: Kind, folder: &Path) -> Option<PathBuf> {
    // Its programs and services name no user ID.
    TRACES
        .iter()
        .filter(|t| t.kind == kind)
        .map(|t| t.at(folder, ""))
        .find(|p| {
            let systemd = p.to_string_lossy().contains("systemd");
            !matches!(kind, Kind::Service) || systemd != cfg!(target_os = "macos")
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One stuck is ended, and one that fails says the last it said.
    #[test]
    fn a_stuck_doctor_never_holds_up_a_move() {
        let folder = link_test_kit::TempDir::new("stuck-doctor");
        let pipe = folder.join("held");
        let name = std::ffi::CString::new(pipe.to_str().unwrap()).unwrap();
        // SAFETY: a path that lives through the call.
        assert_eq!(unsafe { libc::mkfifo(name.as_ptr(), 0o600) }, 0);
        let reader = std::thread::spawn({
            let pipe = pipe.clone();
            move || std::fs::read_to_string(pipe).unwrap()
        });
        // What it started holds the pipe until it's ended too.
        let script = match cfg!(target_os = "linux") {
            true => "(echo up; exec sleep 600) > \"$0\"; true",
            false => "exec > \"$0\"; echo up; exec sleep 600",
        };
        let mut stuck = link_secretive::process::command("/bin/sh");
        stuck.args(["-c", script]).arg(&pipe);
        let err = run_within(&mut stuck, Duration::from_secs(1)).unwrap_err();
        assert!(err.to_string().contains("longer than"), "{err:#}");
        assert_eq!(reader.join().unwrap(), "up\n");
        let mut fails = link_secretive::process::command("/bin/sh");
        fails.args(["-c", "echo first >&2; echo the reason >&2; exit 3"]);
        let err = run_within(&mut fails, Duration::from_secs(60)).unwrap_err();
        assert!(err.to_string().starts_with("the reason"), "{err:#}");
    }

    #[test]
    fn a_home_set_up_for_link_runs_on_its_own() {
        let home = link_test_kit::TempDir::new("openclaw-native");
        std::fs::write(
            home.join("openclaw.json"),
            serde_json::to_vec(&json!({
                "gateway": {"mode": "local", "port": 41000},
                "cron": {"enabled": false},
                "tools": {"deny": ["exec", "cron"]},
                "models": {"providers": {"anthropic": {"baseUrl": "${LNK_OPENCLAW_MODEL_URL}"}, "mine": {}}},
                "mcp": {"servers": {"memory": {"url": "http://127.0.0.1:1/x"}, "own": {"command": "own"}}},
            }))
            .unwrap(),
        )
        .unwrap();
        let added: std::collections::BTreeMap<String, String> =
            [("memory".to_string(), "http://127.0.0.1:1/x".to_string())].into();
        harness::tools_gone(&Kept::theirs(home.join(TOOLS_RECORD)), &added).unwrap();
        std::fs::write(
            home.join(PROVIDERS_SET),
            r#"{"schema":1,"providers":["anthropic"]}"#,
        )
        .unwrap();
        let model = harness::Model {
            provider: "anthropic".into(),
            api_key: link_secretive::Secret::new("sk-ant-test".to_string()),
            ..Default::default()
        };
        std::fs::create_dir_all(home.join("state")).unwrap();
        let db = rusqlite::Connection::open(home.join("state/openclaw.sqlite")).unwrap();
        db.execute_batch(
            "CREATE TABLE config_machine_state (state_key TEXT PRIMARY KEY, value_json TEXT);
             INSERT INTO config_machine_state VALUES ('authProfiles.store', '{}');
             INSERT INTO config_machine_state VALUES ('plugins.installedIndex', '{}');",
        )
        .unwrap();
        drop(db);
        set_up(&home, Some(&model)).unwrap();
        let db = rusqlite::Connection::open(home.join("state/openclaw.sqlite")).unwrap();
        let mut keys = db
            .prepare("SELECT state_key FROM config_machine_state")
            .unwrap();
        let keys: Vec<String> = keys
            .query_map([], |row| row.get(0))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        assert_eq!(keys, ["authProfiles.store"], "its sign-ins stay");
        let config: Value =
            serde_json::from_slice(&std::fs::read(home.join("openclaw.json")).unwrap()).unwrap();
        assert_eq!(config["cron"]["enabled"], true);
        assert_eq!(config["tools"]["deny"], json!(["exec"]));
        assert!(config["gateway"].get("port").is_none());
        assert!(config["models"]["providers"].get("anthropic").is_none());
        assert!(config["models"]["providers"].get("mine").is_some());
        assert!(config["mcp"]["servers"].get("memory").is_none(), "{config}");
        assert!(config["mcp"]["servers"].get("own").is_some());
        assert_eq!(
            harness::read_env_file(&home.join(".env"), "ANTHROPIC_API_KEY")
                .unwrap()
                .as_deref(),
            Some("sk-ant-test")
        );
        assert!(!home.join(PROVIDERS_SET).exists() && !home.join(TOOLS_RECORD).exists());
    }

    /// Its state behind a linked folder isn't the home's to change.
    #[test]
    fn a_linked_state_folder_is_left_alone() {
        let root = link_test_kit::TempDir::new("openclaw-native-link");
        let (home, elsewhere) = (root.join("home"), root.join("elsewhere"));
        std::fs::create_dir(&home).unwrap();
        std::fs::create_dir(&elsewhere).unwrap();
        let state = elsewhere.join("openclaw.sqlite");
        rusqlite::Connection::open(&state)
            .unwrap()
            .execute_batch(
                "CREATE TABLE diagnostic_events (v); INSERT INTO diagnostic_events VALUES (1);",
            )
            .unwrap();
        let before = std::fs::read(&state).unwrap();
        std::os::unix::fs::symlink(&elsewhere, home.join("state")).unwrap();
        set_up(&home, None).unwrap();
        assert_eq!(std::fs::read(&state).unwrap(), before);
    }
}
