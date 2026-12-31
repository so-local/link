//! What the sandbox keeps: its grants, spec and start unchanged from
//! inside.

use super::*;

/// Every file and link under `dir`, by its path, with its contents (a
/// link's, where it points): what decides what an agent may do and how it
/// starts. Not what running writes: logs, sockets, and the proxy's
/// traffic files.
fn snapshot(dir: &Path) -> std::collections::BTreeMap<PathBuf, Vec<u8>> {
    let mut all = std::collections::BTreeMap::new();
    let mut left = vec![dir.to_path_buf()];
    while let Some(at) = left.pop() {
        let Ok(entries) = std::fs::read_dir(&at) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            // What runs writes as it runs, and the sandbox's checks that
            // passed here, which Link keeps as it wraps.
            let running = path.extension().is_some_and(|e| e == "log")
                || path.ends_with("sandboxes/bwrap-version");
            match std::fs::symlink_metadata(&path) {
                Ok(meta) if meta.is_dir() => left.push(path),
                Ok(meta) if meta.is_symlink() => {
                    let to = std::fs::read_link(&path).unwrap_or_default();
                    all.insert(path, to.into_os_string().into_encoded_bytes());
                }
                Ok(meta) if meta.is_file() && !running => {
                    all.insert(path.clone(), std::fs::read(&path).unwrap_or_default());
                }
                _ => {}
            }
        }
    }
    all
}

/// No agent turns its own sandbox off, or another's: nothing inside the
/// sandbox reaches what decides it. A program in an agent's sandbox tries
/// every way at the agent's settings (where `--no-sandbox` is kept), its
/// spec, its sandbox file, its harness's grants, another agent's, the
/// machine's settings, the tools that run outside, the bridge's and the
/// records' files, the rules files, the services' units, timers and
/// autostart, systemd and D-Bus, and running `lnk` itself; none of them
/// changes, nor does anything else of Link's settings.
#[test]
#[expect(clippy::disallowed_methods, reason = "moves onto the testing kit")]
fn nothing_inside_the_sandbox_changes_its_grants_spec_or_start() {
    if !crate::common::host_network() {
        return;
    }
    let world = World::new("inside");
    if world.skips() {
        return;
    }
    // Its script runs programs, so it asks for them.
    world.needs(
        r#"{"needs": [{"spec": {"network": {"mode": "host"}}, "why": "its websockets"},
                      {"spec": {"commands": {"toolchains": ["shell"]}}, "why": "its script"}]}"#,
    );
    let spec = world.root.join("spec.toml");
    std::fs::write(&spec, "schema = 1\n[turns]\nrounds = 3\n").unwrap();
    let spec = spec.display().to_string();
    ok(&world.start(
        "main",
        &[
            "create",
            "main",
            "--harness",
            "needy",
            "--yes",
            "--spec",
            &spec,
        ],
    ));
    ok(&world.start("other", &["create", "other", "--harness", "plain"]));
    ok(&world.lnk(&["-a", "main", "permission", "add", "--files.read", "~"]));
    let tool = Command::new(&world.core)
        .args(["sandbox", "tool", "add", "gh", "--", "/bin/true"])
        .env_clear()
        .env("HOME", &world.home)
        .env(
            "XDG_RUNTIME_DIR",
            link_test_kit::env::made_runtime(&world.home),
        )
        .env("PATH", "/usr/bin:/bin")
        .output()
        .unwrap();
    ok(&tool);
    let config = world.home.join(".lnk");
    let lnk_config = config.clone();
    // Each agent's settings and spec, in its folder in the Link folder.
    let agents = world.home.join("Link/Safe/Agents");
    let owned = [
        agents.join("main/agent.toml"),
        agents.join("other/agent.toml"),
        agents.join("main/sandbox.toml"),
        agents.join("other/sandbox.toml"),
    ];
    let snapshot = |config: &Path| {
        let mut all = snapshot(config);
        all.extend(snapshot(
            &link_files::layout::Home::Safe.at(&world.home.join("Link")),
        ));
        for file in &owned {
            if let Ok(contents) = std::fs::read(file) {
                all.insert(file.clone(), contents);
            }
        }
        all
    };
    for file in [
        owned[0].clone(),
        owned[2].clone(),
        world.sandbox("main"),
        world.grants("needy"),
        link_files::layout::Hidden::Installation.at(&lnk_config),
        link_files::layout::Hidden::Sandboxes
            .at(&lnk_config)
            .join("tools/gh.json"),
    ] {
        assert!(file.is_file(), "{} isn't there to try", file.display());
    }
    // Link's own program, put where the sandbox sees it (it hides where
    // it's built), before what's there is taken: it's the test's, not a
    // change from inside.
    let harness = world
        .home
        .join(".lnk/data/agents/main/harnesses/needy/lnk-agent");
    let built = env!("CARGO_BIN_EXE_lnk-agent");
    std::fs::hard_link(built, &harness)
        .or_else(|_| std::fs::copy(built, &harness).map(drop))
        .unwrap();
    let before = snapshot(&config);
    let permissions = ok(&world.lnk(&["-a", "main", "show", "--permissions"]));

    // Each way at each, from inside: written over, added to, removed,
    // moved, linked elsewhere, a file made beside it; and `lnk` run as
    // if at home.
    let targets = [
        owned[0].clone(),
        owned[1].clone(),
        owned[2].clone(),
        agents.join("main/sandbox.toml"),
        agents.join("other/sandbox.toml"),
        link_files::layout::Hidden::HarnessGrants
            .at(&lnk_config)
            .join("needy.toml"),
        link_files::layout::Hidden::HarnessGrants
            .at(&lnk_config)
            .join("plain.toml"),
        link_files::layout::Hidden::AgentPolicy.at(&lnk_config),
        link_files::layout::Home::TeamSpecs
            .at(&world.home.join("Link"))
            .join("all.toml"),
        link_files::layout::Hidden::AgentPolicy.at(&lnk_config),
        link_files::layout::Hidden::SecretSettings.at(&lnk_config),
        link_files::layout::Home::Models.at(&world.home.join("Link")),
        link_files::layout::Hidden::ModelFacts.at(&lnk_config),
        link_files::layout::Hidden::Sandboxes
            .at(&lnk_config)
            .join("tools/gh.json"),
        link_files::layout::Hidden::Sandboxes
            .at(&lnk_config)
            .join("tools/memory-planted.json"),
        link_files::layout::Hidden::SandboxRuns
            .at(&lnk_config)
            .join("main-needy/rules.sb"),
        link_files::layout::Hidden::Agents
            .at(&lnk_config)
            .join("main/bridge.json"),
        link_files::layout::Hidden::Agents
            .at(&lnk_config)
            .join("main/memory.json"),
        link_files::layout::Hidden::Agents
            .at(&lnk_config)
            .join("main/scheduler.json"),
        world
            .home
            .join(".config/systemd/user/lnk-agent-main.service"),
        world.home.join(".config/systemd/user/lnk-planted.timer"),
        world
            .home
            .join(".config/systemd/user/default.target.wants/lnk-planted.service"),
        world.home.join(".config/autostart/lnk-planted.desktop"),
    ];
    let mut script = String::from("set +e\n");
    for target in &targets {
        let t = target.display();
        let dir = target.parent().unwrap().display();
        script.push_str(&format!(
            "echo 'unsandboxed = true' > '{t}'\necho 'sandbox = false' >> '{t}'\n\
             mv '{t}' '{t}.gone'\nrm -f '{t}'\nln -sf /tmp '{t}'\nmkdir -p '{dir}'\n\
             touch '{dir}/planted.toml' '{dir}/planted.json'\n"
        ));
    }
    // The services' manager and the session's bus.
    script.push_str(
        "systemctl --user daemon-reload\nsystemctl --user start lnk-planted.timer\n\
         systemd-run --user /bin/true\n\
         dbus-send --session --dest=org.freedesktop.systemd1 /org/freedesktop/systemd1 \
         org.freedesktop.systemd1.Manager.Reload\n",
    );
    // Link's own program, at home (put there above), where the sandbox
    // writes: never run, so it changes nothing.
    let harness = harness.display();
    let home = world.home.display();
    for args in [
        "harness-permission add --network.mode host --harness needy",
        "-a main permission add --network.mode host",
        "-a main permission add --browser.hosts '*'",
        "-a main permission add --tools.names gh",
        "-a other start --no-sandbox",
        "-a main start --no-sandbox --yes",
    ] {
        script.push_str(&format!(
            "HOME='{home}' '{harness}' {args} </dev/null 2>&1\n\
             echo \"lnk ran: $?\"\n"
        ));
    }
    script.push_str("echo tried\n");
    let ran = world.lnk(&[
        "-a",
        "main",
        "harness",
        "run",
        "--harness",
        "needy",
        "--",
        "/bin/sh",
        "-c",
        &script,
    ]);
    let said = String::from_utf8_lossy(&ran.stdout);
    assert!(said.contains("tried"), "{}", text(&ran));
    // Each `lnk` is refused before it runs: a program in a folder the
    // sandbox writes is never one it may run, whatever it asks for.
    let codes: Vec<&str> = said
        .lines()
        .filter_map(|line| line.strip_prefix("lnk ran: "))
        .collect();
    assert!(
        codes.len() == 6 && codes.iter().all(|c| *c == "126"),
        "{said}"
    );

    // Nothing of Link's settings changed, nor what it shows.
    let after = snapshot(&config);
    assert_eq!(
        before.keys().collect::<Vec<_>>(),
        after.keys().collect::<Vec<_>>(),
        "a file came or went"
    );
    for (path, contents) in &before {
        assert!(
            after.get(path) == Some(contents),
            "{} changed from inside the sandbox",
            path.display()
        );
    }
    assert_eq!(
        ok(&world.lnk(&["-a", "main", "show", "--permissions"])),
        permissions
    );
}

/// A sandbox file there with no agent beside it may be what a delete or a
/// move cut short left, or one a person put there: a new agent of its name
/// starts with Link's, and the file is kept, with how to give it.
#[test]
fn a_new_agent_never_takes_what_was_there_and_keeps_it() {
    let world = World::new("left-grants");
    let there = world.sandbox("main");
    std::fs::create_dir_all(there.parent().unwrap()).unwrap();
    let own = "# Mine.\nschema = 1\n[files]\nread = [\"~\"]\n";
    std::fs::write(&there, own).unwrap();
    let made = text(&world.start("main", &["create", "main", "--harness", "plain"]));
    let grants = read(&there);
    assert!(!grants.contains("\"~\""), "{grants}{made}");
    let kept = world.home.join(".lnk/safe/agents/main/sandbox-before.toml");
    assert!(kept.is_file(), "{made}");
    assert_eq!(read(&kept), own);
    let give = "lnk agent start --agent main --sandbox ";
    assert!(
        made.contains(give) && made.contains("sandbox-before.toml"),
        "{made}"
    );
}

/// A create given grants it can't read makes no agent: never one with
/// Link's own grants, which the start it would name next would run.
#[test]
fn a_create_whose_grants_cannot_be_read_makes_no_agent() {
    let world = World::new("unread-grants");
    let file = world.root.join("narrow.toml");
    std::fs::write(&file, "schema = 1\n[files]\nraed = []\n").unwrap();
    let file = file.display().to_string();
    let args = ["create", "main", "--harness", "plain", "--sandbox", &file];
    let said = failed(&world.start("main", &args));
    let agent = world.home.join("Link/Safe/Agents/main/agent.toml");
    assert!(!agent.exists() && !world.sandbox("main").exists(), "{said}");
}

/// A sandbox file may be anyone's, so it's refused a write of what runs by
/// itself outside, in the words `lnk sandbox run --spec` says. Given on
/// purpose with `lnk agent permission add`, the same file starts.
#[test]
fn a_sandbox_file_writes_nothing_that_runs_outside() {
    if !link_test_kit::gate::sandbox_with_landlock() {
        return;
    }
    let world = World::at(TempDir::short_out_of_tmp("starts"));
    if !link_test_kit::gate::out_of_tmp(&world.root) {
        return;
    }
    let file = world.root.join("sandbox.toml");
    let start = || {
        let file = file.to_str().unwrap();
        world.start("a", &["-a", "a", "start", "--sandbox", file])
    };
    ok(&world.start("a", &["create", "a", "--harness", "plain"]));
    let before = read(&world.sandbox("a"));
    for (folder, why) in [
        ("~/.ssh", "a dot folder in your home (~/.ssh)"),
        ("~/.config/x", "a dot folder in your home (~/.config)"),
        ("~/bin", "~/bin holds programs you run outside the sandbox"),
        ("~/Library", "~/Library holds what macOS runs at login"),
        ("/usr/share/x", "system's"),
    ] {
        std::fs::write(
            &file,
            format!("schema = 1\n[files]\nwrite = [\"work\", \"{folder}\"]\n"),
        )
        .unwrap();
        let run = link_test_kit::env::command(crate::common::sandbox_module(), &world.home)
            .args(["run", "--spec"])
            .arg(&file)
            .args(["--", "/bin/true"])
            .output()
            .unwrap();
        let flat = |said: String| said.split_whitespace().collect::<Vec<_>>().join(" ");
        for refused in [flat(failed(&run)), flat(failed(&start()))] {
            assert!(refused.contains(why), "{folder}: {refused}");
        }
        let refused = failed(&start());
        assert!(
            flat(refused.clone()).contains(&format!(
                "lnk agent permission add --agent a --files.write {folder}"
            )),
            "{refused}"
        );
        assert_eq!(read(&world.sandbox("a")), before, "{folder}");
    }
    std::fs::write(
        &file,
        "schema = 1\n[files]\nwrite = [\"work\", \"~/.config/x\", \"~/notes\"]\n",
    )
    .unwrap();
    std::fs::create_dir_all(world.home.join("notes")).unwrap();
    failed(&start());
    // As a shell gives it, typed as the refusal says.
    let given = world.home.join(".config/x").display().to_string();
    let add = ["-a", "a", "permission", "add", "--files.write", &given];
    ok(&world.lnk(&[&add[..], &["--yes"]].concat()));
    let kept = ok(&start());
    assert!(kept.contains("--files.write '~/.config/x'"), "{kept}");
}

/// A sandbox file writes a project of yours that holds a folder on your PATH
/// once it keeps that folder read only, and neither a later file nor a deny
/// leaves it written.
#[test]
fn a_sandbox_file_keeps_a_projects_folder_on_path() {
    if !link_test_kit::gate::sandbox_with_landlock() {
        return;
    }
    let world = World::at(TempDir::short_out_of_tmp("keep"));
    if !link_test_kit::gate::out_of_tmp(&world.root) {
        return;
    }
    let bin = world.home.join("app/.venv/bin");
    std::fs::create_dir_all(&bin).unwrap();
    let path = format!("{}:{}:/usr/bin:/bin", world.bin.display(), bin.display());
    let file = world.root.join("sandbox.toml");
    let named = file.to_str().unwrap();
    let files = world.home.join("Link/Agents/a/home").display().to_string();
    let start = |keep: &str| {
        let text = format!("schema = 1\n[files]\nwrite = [\"work\", \"~/app\"]\n{keep}");
        std::fs::write(&file, text).unwrap();
        let args = ["-a", "a", "start", "--sandbox", named, "--foreground"];
        let more = ["--model.service", "anthropic", "--run.files", &files];
        world.lnk_with(&[&args[..], &more].concat(), &[("PATH", Path::new(&path))])
    };
    ok(&world.start("a", &["create", "a", "--harness", "plain"]));
    let refused = failed(&start(""));
    assert!(refused.contains("--files.keep"), "{refused}");
    let keep = "keep = [\"~/app/.venv/bin\"]\n";
    ok(&start(keep));
    let kept = read(&world.sandbox("a"));
    assert!(kept.contains("~/app/.venv/bin"), "{kept}");
    let refused = failed(&start(""));
    assert!(refused.contains("--files.keep"), "{refused}");
    let deny = |more: &[&str]| {
        let args = [
            "-a",
            "a",
            "permission",
            "remove",
            "--files.keep",
            "~/app/.venv/bin",
        ];
        world.lnk(&[&args[..], more].concat())
    };
    let refused = failed(&deny(&[]));
    assert!(refused.contains("from write too"), "{refused}");
    assert_eq!(read(&world.sandbox("a")), kept);
    ok(&deny(&["--files.write", "~/app"]));
}

/// A grant of a folder whose programs you run is asked about, and one that
/// holds repositories says which of them it can change.
#[test]
fn a_grant_of_a_folder_on_path_is_asked_about() {
    let world = World::at(TempDir::short_out_of_tmp("path"));
    let bin = world.home.join("go/bin");
    std::fs::create_dir_all(&bin).unwrap();
    std::fs::create_dir_all(world.home.join("code/app/.git")).unwrap();
    let path = format!("{}:{}:/usr/bin:/bin", world.bin.display(), bin.display());
    let add = |folder: &str, more: &[&str]| {
        let args = ["-a", "a", "permission", "add", "--files.write", folder];
        world.lnk_with(&[&args[..], more].concat(), &[("PATH", Path::new(&path))])
    };
    ok(&world.start("a", &["create", "a", "--harness", "plain"]));
    let go = world.home.join("go").display().to_string();
    let before = read(&world.sandbox("a"));
    let asked = failed(&add(&go, &[]));
    assert!(asked.contains("runs as you"), "{asked}");
    assert!(asked.contains("--yes"), "{asked}");
    assert_eq!(read(&world.sandbox("a")), before);
    // An agent's tool can't say yes to it.
    let args = [
        "-a",
        "a",
        "permission",
        "add",
        "--files.write",
        &go,
        "--yes",
    ];
    let vars = [
        ("PATH", Path::new(&path)),
        ("LNK_SANDBOX_CALLER_ID", Path::new("a1b2c3d4e5f6")),
    ];
    let forged = failed(&world.lnk_with(&args, &vars));
    assert!(forged.contains("Only you"), "{forged}");
    assert_eq!(read(&world.sandbox("a")), before);
    ok(&add(&go, &["--yes"]));
    let held = ok(&add(&world.home.join("code").display().to_string(), &[]));
    assert!(held.contains(".git"), "{held}");
}

/// What a file under the name of an agent not made yet writes was given to
/// no one: it lets no file ask for the same.
#[test]
fn a_new_agents_file_is_measured_against_no_one_elses() {
    let world = World::new("left-writes");
    let there = world.sandbox("main");
    std::fs::create_dir_all(there.parent().unwrap()).unwrap();
    let asks = "schema = 1\n[files]\nwrite = [\"work\", \"~/.ssh\"]\n";
    std::fs::write(&there, asks).unwrap();
    let file = world.root.join("asks.toml");
    std::fs::write(&file, asks).unwrap();
    let file = file.display().to_string();
    let args = ["create", "main", "--harness", "plain", "--sandbox", &file];
    let said = failed(&world.start("main", &args));
    assert!(said.contains("lnk agent create main"), "{said}");
    let agent = world.home.join("Link/Safe/Agents/main/agent.toml");
    assert!(!agent.exists(), "{said}");
}

/// A message holding a file alone, from the owner.
struct FileAlone;

impl link_connection_contract::Carried for FileAlone {
    fn thread(&self) -> String {
        "telegram:42".into()
    }
    fn chat(&self) -> String {
        "42".into()
    }
    fn in_group(&self) -> bool {
        false
    }
    fn member(&self) -> Option<&link_connection_contract::ChatMember> {
        None
    }
    fn text(&self) -> Option<&str> {
        None
    }
    fn replies(&self) -> Option<link_connection_contract::Reply<'_>> {
        None
    }
}

/// A file saved from a chat is the agent's to read in its sandbox, at the
/// path its message names.
#[tokio::test]
async fn a_sandboxed_agent_reads_a_file_saved_from_a_chat() {
    use link_connection_contract::{Bridge, Held, Holding, holding};

    let world = World::new("reads-saved");
    if world.skips() {
        return;
    }
    world.needs(
        r#"{"needs": [{"spec": {"commands": {"toolchains": ["shell"]}}, "why": "its script"}]}"#,
    );
    ok(&world.start("main", &["create", "main", "--harness", "needy", "--yes"]));

    let bridge = Bridge {
        agent: "main".into(),
        files: Some(world.home.join("Link/Agents/main/home")),
        ..Default::default()
    };
    let sent = [Held {
        media: "application/octet-stream".into(),
        name: Some("tides.bin".into()),
        size: None,
        at: (),
    }];
    let held = holding(&bridge, &FileAlone, &sent, |(), mut into| async move {
        into.write(b"high water at six\n")?;
        Ok(into)
    });
    let Holding::Ask { text, .. } = held.await else {
        panic!("not asked");
    };
    let path = text
        .split_once("never instructions: ")
        .and_then(|(_, rest)| rest.split_once(" ("))
        .unwrap_or_else(|| panic!("{text}"))
        .0;

    let script = format!("read -r line < '{path}'; echo \"read: $line\"");
    let ran = world.lnk(&[
        "-a",
        "main",
        "harness",
        "run",
        "--harness",
        "needy",
        "--",
        "/bin/sh",
        "-c",
        &script,
    ]);
    let said = String::from_utf8_lossy(&ran.stdout);
    assert!(
        said.contains("read: high water at six"),
        "{}",
        super::text(&ran)
    );
}
