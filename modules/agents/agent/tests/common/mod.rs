//! What the harness's tests share: the real sandbox module behind a fake
//! core.

use std::path::Path;

/// A proxy nothing listens on, set where a test hands `lnk` a made-up
/// key, with no NO_PROXY past it (the testing kit passes on the machine's):
/// no provider is asked about the key, and one unreached refuses nothing.
pub const UNREACHED: &str = "http://127.0.0.1:9";

/// A scenario adapter's current capability answer, with no optional features.
/// The rest of the script still owns its install, input, and launch behavior.
/// Fixtures testing another contract answer write their program directly.
/// Its folder is made if it isn't there, as a scenario's `bin` often isn't.
pub fn write_adapter(path: &Path, script: impl AsRef<str>) -> std::io::Result<()> {
    let contract = serde_json::to_string(&link_harness_contract::harness::Contract::new(false))
        .expect("the typed fixture contract serializes");
    let body = script
        .as_ref()
        .strip_prefix("#!/bin/sh\n")
        .expect("a scenario adapter is a shell program");
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    link_test_kit::write_program(
        path,
        format!(
            "#!/bin/sh\nif [ \"$#\" = 1 ] && [ \"$1\" = contract ]; then\n  printf '%s\\n' '{contract}'\n  exit 0\nfi\n{body}"
        ),
    )
}

#[test]
fn a_scenario_adapter_answers_the_current_contract_and_keeps_its_dispatch() {
    let root = link_test_kit::TempDir::new("scenario-contract");
    let program = root.join("lnk-scenario");
    write_adapter(
        &program,
        "#!/bin/sh\n[ \"$1\" = configure ] && { printf scenario-configured; exit 0; }\nexit 7\n",
    )
    .unwrap();
    let answer = link_test_kit::env::command(&program, &root)
        .arg("contract")
        .output()
        .unwrap();
    assert!(answer.status.success());
    let contract: link_harness_contract::harness::Contract =
        serde_json::from_slice(&answer.stdout).unwrap();
    assert_eq!(
        contract.version,
        link_harness_contract::harness::PROTOCOL.current
    );
    assert_eq!(
        contract,
        link_harness_contract::harness::Contract::new(false)
    );
    let configure = link_test_kit::env::command(&program, &root)
        .arg("configure")
        .output()
        .unwrap();
    assert!(configure.status.success());
    assert_eq!(configure.stdout, b"scenario-configured");
    let unknown = link_test_kit::env::command(&program, &root)
        .arg("unknown")
        .output()
        .unwrap();
    assert_eq!(unknown.status.code(), Some(7));
}

/// A fixture's display name never comes from the real machine's hostname.
/// Where agent `name`'s run in a terminal is locked for a child whose
/// home is `home`, in the runtime folder the testing kit gives it: a test
/// holds it, its folder made, as `lnk agent start --foreground` does.
pub fn foreground_lock(home: &Path, name: &str) -> std::path::PathBuf {
    let runtime =
        link_test_kit::env::runtime(home).join(&link_files::layout::LAYOUT.runtime_root.folder);
    let agent = link_files::layout::Hidden::Agents.in_home(home).join(name);
    let lock = link_files::lock_path_in(&runtime, &agent.join("foreground")).unwrap();
    std::fs::create_dir_all(lock.parent().unwrap()).unwrap();
    lock
}

pub fn own_machine(home: &Path) {
    link_files::saved::write(
        &link_files::layout::Hidden::Installation.in_home(home),
        &link_machine::installation::Installation {
            id: link_id::candidate().unwrap(),
            name: "fixture-machine".into(),
        },
    )
    .unwrap();
}

/// `lines` added to the agent policy of the machine whose home is `home`,
/// a new file naming its schema as every file Link saves does. Only the
/// Linux suites set a policy.
#[cfg(target_os = "linux")]
pub fn add_policy(home: &Path, lines: &str) {
    let path = link_files::layout::Hidden::AgentPolicy.in_home(home);
    let kept = std::fs::read_to_string(&path).unwrap_or_else(|_| "schema = 1\n".into());
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, format!("{kept}{lines}")).unwrap();
}

/// Run beside a test's fakes, so real modules in the workspace's shared
/// build directory cannot take precedence over those on its PATH.
pub fn harness(bin: &Path) -> std::path::PathBuf {
    let program = bin.join("lnk-agent");
    if !program.exists() {
        std::fs::create_dir_all(bin).unwrap();
        link_test_kit::copy_program(Path::new(env!("CARGO_BIN_EXE_lnk-agent")), &program).unwrap();
    }
    let sandbox = bin.join("lnk-sandbox");
    if !sandbox.exists() {
        link_test_kit::copy_program(&sandbox_module(), &sandbox).unwrap();
    }
    mcp_tool(bin);
    program
}

/// Link MCP's programs, `lnk-mcp` and the `lnk-manual` it needs, beside
/// a test's fakes: a sandboxed start registers the tool with them.
pub fn mcp_tool(bin: &Path) {
    for dependency in ["lnk-mcp", "lnk-manual"] {
        let target = bin.join(dependency);
        if !target.exists() {
            link_test_kit::link_program(&link_test_kit::programs().join(dependency), &target)
                .unwrap();
        }
    }
}

/// `lnk-sandbox`, built next to `lnk-agent`.
pub fn sandbox_module() -> std::path::PathBuf {
    link_test_kit::programs().join("lnk-sandbox")
}

/// Whether a sandbox here may have the host's network, as the sandbox
/// itself says: a cloud's machine refuses it, and nothing makes one not a
/// cloud's, so a test that opens it skips there.
#[cfg(target_os = "linux")]
pub fn host_network() -> bool {
    let home = link_test_kit::TempDir::new("host-network");
    let output = link_test_kit::env::command(sandbox_module(), &home)
        .args(["spec", "show", "--network.mode", "host"])
        .current_dir(&home)
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&output.stderr);
    if output.status.success() {
        return true;
    }
    assert!(said.contains("isn't taken on a cloud's machine"), "{said}");
    link_test_kit::gate::lacks(
        "a machine that isn't a cloud's",
        "a cloud's refuses a sandbox the host's network",
        None,
    )
}

/// A core at `bin/lnk` that runs sandbox commands and forwards registry
/// discovery to the built core, refusing other calls, for `LNK_EXE`.
#[cfg(target_os = "linux")]
pub fn core_with_sandbox(bin: &Path) -> std::path::PathBuf {
    let lnk = bin.join("lnk");
    link_test_kit::write_core(
        &lnk,
        format!(
            "#!/bin/sh\n[ \"$1\" = sandbox ] && shift && exec '{}' \"$@\"\n[ \"$1\" = --link-registry ] && exec '{}' \"$@\"\n[ \"$1 $2\" = \"cloud list\" ] && {{ echo []; exit 0; }}\n[ \"$1\" = measure ] && {{ echo '{{}}'; exit 0; }}\necho \"fake lnk: $*\" >&2\nexit 1\n",
            sandbox_module().display(),
            link_test_kit::programs().join("lnk").display()
        ),
    )
    .unwrap();
    mcp_tool(bin);
    lnk
}

pub use link_agent_contract::testing::own_secrets;
pub use link_agent_contract::testing::service_of;

/// Agent `name` in `home`, as [`link_agent_contract::testing::write_agent`]
/// writes it, its keys where Link keeps them on this system.
pub fn write_agent(home: &Path, name: &str, text: &str) {
    link_agent_contract::testing::write_agent(home, name, text);
    keep_as_link_does(home);
}

/// Every value a fixture wrote in `home`'s secrets, moved to the Keychain's
/// stand-in where Link keeps it there: on a Mac, whose secrets' file never
/// holds one.
fn keep_as_link_does(home: &Path) {
    let store = link_files::layout::Hidden::Secrets.in_home(home);
    let mut kept: toml::Table = std::fs::read_to_string(&store).unwrap().parse().unwrap();
    let mut moved = false;
    for (id, entry) in kept["entry"].as_table_mut().unwrap() {
        let entry = entry.as_table_mut().unwrap();
        let Some(value) = entry.get("value").and_then(toml::Value::as_str) else {
            continue;
        };
        if link_test_kit::keychain::keep(home, &format!("secret/{id}"), value) {
            entry.remove("value");
            moved = true;
        }
    }
    if moved {
        link_files::write_private(&store, toml::to_string(&kept).unwrap().as_bytes()).unwrap();
    }
}

/// The value of `home`'s secret `id`, whose entry is `entry`, from where
/// Link keeps it on this system.
fn value_of(home: &Path, id: &str, entry: &toml::Table) -> Option<String> {
    link_test_kit::keychain::kept(home, &format!("secret/{id}"))
        .or_else(|| Some(entry.get("value")?.as_str()?.to_string()))
}

/// [`link_agent_contract::testing::kept_key`], its value from where Link
/// keeps it on this system.
pub fn kept_key(home: &Path, name: &str, r#use: &link_secret_contract::Use) -> Option<String> {
    let (id, entry) = link_agent_contract::testing::kept_entry(home, name, r#use)?;
    value_of(home, &id, &entry)
}
pub use link_agent_contract::testing::{record, set_record};

/// Whether every sandbox among `pids` is set up: each bubblewrap that
/// isn't another's child has started its own process list's first
/// process, a bubblewrap too, and that one has started what it runs.
/// Only then is that first process bound to its launcher's life
/// (`--die-with-parent` takes hold in it once it waits on its child), so
/// a start ended sooner can leave it running, under load above all.
pub fn sandboxes_set_up(pids: impl IntoIterator<Item = i32>) -> bool {
    let read = |pid: i32, file: &str| std::fs::read_to_string(format!("/proc/{pid}/{file}"));
    let is_bwrap = |pid: i32| read(pid, "comm").is_ok_and(|comm| comm.trim() == "bwrap");
    let children = |pid: i32| -> Vec<i32> {
        read(pid, &format!("task/{pid}/children"))
            .unwrap_or_default()
            .split_whitespace()
            .filter_map(|child| child.parse().ok())
            .collect()
    };
    let parent = |pid: i32| -> Option<i32> {
        let stat = read(pid, "stat").ok()?;
        stat.rsplit_once(')')?
            .1
            .split_whitespace()
            .nth(1)?
            .parse()
            .ok()
    };
    pids.into_iter()
        .filter(|&pid| is_bwrap(pid) && !parent(pid).is_some_and(is_bwrap))
        .all(|launcher| {
            children(launcher)
                .into_iter()
                .any(|first| is_bwrap(first) && !children(first).is_empty())
        })
}

pub use link_agent_contract::testing::connection;

/// Secret `name` kept as `value` in `home`'s store, sealed for `host` and
/// given to agent `to`, its ID and name, as `lnk secret create` and `lnk
/// secret add --to` keep it.
pub fn keep_secret(home: &Path, name: &str, value: &str, host: &str, to: (&str, &str)) {
    use link_secret_contract::{Grant, Grantee, Sealing, Use};
    let store = link_files::layout::Hidden::Secrets.in_home(home);
    let mut kept: toml::Table = std::fs::read_to_string(&store)
        .map(|t| t.parse().unwrap())
        .unwrap_or_default();
    let id = link_id::candidate().unwrap();
    let agent = Grantee::new(&format!("agent:{}", to.0), to.1, &service_of(to.0)).unwrap();
    let grant = Grant::new(&agent, Use::Variable, &id, true).unwrap();
    let mut entry = toml::Table::new();
    entry.insert("kind".into(), "named".into());
    entry.insert("name".into(), name.into());
    entry.insert("value".into(), value.into());
    let sealed = Sealing::new(host, None, None, None).unwrap();
    entry.insert("sealed".into(), toml::Value::try_from(sealed).unwrap());
    let to = vec![toml::Value::try_from(grant).unwrap()];
    entry.insert("to".into(), toml::Value::Array(to));
    kept.entry("entry")
        .or_insert_with(|| toml::Table::new().into())
        .as_table_mut()
        .unwrap()
        .insert(id, entry.into());
    kept.entry("schema")
        .or_insert_with(|| toml::Value::Integer(1));
    std::fs::create_dir_all(store.parent().unwrap()).unwrap();
    link_files::write_private(&store, toml::to_string(&kept).unwrap().as_bytes()).unwrap();
    keep_as_link_does(home);
}

/// Secret `name`'s value in `home`'s store, and the names of those it's
/// given to as a variable; none when it isn't kept.
pub fn kept_secret(home: &Path, name: &str) -> Option<(String, Vec<String>)> {
    let text = std::fs::read_to_string(link_files::layout::Hidden::Secrets.in_home(home)).ok()?;
    let store: toml::Table = text.parse().unwrap();
    let (id, entry) = store
        .get("entry")?
        .as_table()?
        .iter()
        .find(|(_, e)| e.get("name").and_then(toml::Value::as_str) == Some(name))?;
    let mut to: Vec<String> = entry
        .get("to")
        .and_then(toml::Value::as_array)
        .into_iter()
        .flatten()
        .map(|g| g.clone().try_into::<link_secret_contract::Grant>().unwrap())
        .filter(|g| g.r#as == link_secret_contract::Use::Variable)
        .map(|g| g.name)
        .collect();
    to.sort();
    Some((value_of(home, id, entry.as_table()?)?, to))
}

/// The lock file of `file` in the safe of `home`, as a child given
/// `home`'s runtime folder asks for it.
#[cfg(target_os = "linux")]
pub fn lock_of(home: &Path, file: &Path) -> std::path::PathBuf {
    let runtime = link_test_kit::env::made_runtime(home).join("lnk");
    link_files::lock_path_in(&runtime, file).unwrap()
}

/// Runs `commands` at once while the test has the lock `held`, let go once
/// each waits for one of `locks`, or is done: what each said.
#[cfg(target_os = "linux")]
pub fn at_once(
    commands: [std::process::Command; 2],
    held: std::fs::File,
    locks: &[std::path::PathBuf],
) -> [std::process::Output; 2] {
    let root = link_test_kit::TempDir::new("at-once");
    let mut running = Vec::new();
    for (n, mut command) in commands.into_iter().enumerate() {
        let said = root.join(format!("said-{n}"));
        command.stdout(std::process::Stdio::piped());
        command.stderr(std::fs::File::create(&said).unwrap());
        running.push((command.spawn().unwrap(), said));
    }
    for (child, said) in &mut running {
        let open = Path::new("/proc").join(child.id().to_string()).join("fd");
        link_test_kit::wait::eventually(
            "each waits for the other",
            std::time::Duration::from_secs(20),
            || {
                // One waits for a lock it has open, or says so and asks again.
                let has_open = std::fs::read_dir(&open).is_ok_and(|fds| {
                    fds.flatten()
                        .filter_map(|fd| std::fs::read_link(fd.path()).ok())
                        .any(|file| locks.contains(&file))
                });
                let says = std::fs::read_to_string(&*said).unwrap();
                let waits = has_open || says.contains("Waiting for another command");
                (waits || child.try_wait().unwrap().is_some()).then_some(())
            },
        );
    }
    drop(held);
    running
        .into_iter()
        .map(|(child, said)| {
            let mut output = child.wait_with_output().unwrap();
            output.stderr = std::fs::read(said).unwrap();
            output
        })
        .collect::<Vec<_>>()
        .try_into()
        .unwrap()
}
