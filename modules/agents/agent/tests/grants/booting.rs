//! What a boot starts an agent with: all its owner's start did, and
//! nothing its harness asks for that nobody answered.

use super::*;

/// Agent `main` on harness `harness`, started in the background by its
/// owner.
fn started(world: &World, harness: &str) {
    link_test_kit::write_program(&world.bin.join("systemctl"), SYSTEMCTL).unwrap();
    link_test_kit::write_program(&world.bin.join("loginctl"), "#!/bin/sh\necho yes\n").unwrap();
    let files = world.home.join("Link/Agents/main/home");
    let files = files.display().to_string();
    let args = ["create", "main", "--harness", harness, "--no-sandbox"];
    let more = ["--model.service", "anthropic", "--run.files", &files];
    ok(&world.lnk(&[&args[..], &more].concat()));
}

/// What systemd runs at a boot: its unit's own words after `lnk agent`.
fn booted(world: &World) -> Output {
    let units = world.home.join(".config/systemd/user");
    let unit = std::fs::read_dir(units)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .find(|path| path.to_string_lossy().contains("lnk-boot-"))
        .expect("no unit starts it at a boot");
    let unit = read(&unit);
    let run = unit
        .lines()
        .find_map(|line| line.strip_prefix("ExecStart="))
        .unwrap();
    let words: Vec<&str> = run.split('"').skip(1).step_by(2).collect();
    let agent = words.iter().position(|word| *word == "agent").unwrap();
    std::fs::write(world.bin.join("systemctl.log"), "").unwrap();
    world.lnk(&words[agent + 1..])
}

/// Whether systemd was told to start its service.
fn served(world: &World) -> bool {
    read(&world.bin.join("systemctl.log"))
        .lines()
        .any(|call| call.starts_with("--user restart lnk-agent-"))
}

/// An agent whose needs are answered comes back at a boot, where nobody
/// can be asked.
#[test]
fn an_agent_comes_back_at_a_boot() {
    let world = World::new("boot-back");
    world.needs(r#"{"needs": []}"#);
    started(&world, "needy");
    let back = ok(&booted(&world));
    assert!(served(&world), "{back}");
}

/// A harness that asks for more than it was given, as one upgraded does,
/// gets none of it at a boot: the start is refused, its grants are as they
/// were, and `lnk agent show` says what it asks for and what answers it.
#[test]
fn a_boot_never_answers_what_a_harness_asks_for() {
    let world = World::new("boot-asked");
    world.needs(r#"{"needs": []}"#);
    started(&world, "needy");
    let grants = read(&world.grants("needy"));
    world.needs(
        r#"{"needs": [{"spec": {"localhost": {"ports": [8080]}}, "why": "its own reasons"}]}"#,
    );
    let refused = failed(&booted(&world));
    assert!(refused.contains("--localhost.ports 8080"), "{refused}");
    assert!(!served(&world), "{refused}");
    assert_eq!(read(&world.grants("needy")), grants, "{refused}");
    let shown = text(&world.lnk(&["show"]));
    assert!(shown.contains("--localhost.ports 8080"), "{shown}");
    assert!(shown.contains("lnk agent start --agent main"), "{shown}");
    // What it says to do, answered.
    ok(&world.lnk(&["start", "--agent", "main", "--yes"]));
    ok(&booted(&world));
    assert!(served(&world));
}

/// What an upgrade asks after what runs: each agent's words, and the
/// command that starts it on the new programs.
fn upgraded(world: &World) -> String {
    std::fs::write(world.bin.join("active"), "").unwrap();
    let said = world.lnk(&["uninstall", "--parts", "--json"]);
    std::fs::remove_file(world.bin.join("active")).unwrap();
    let kept: serde_json::Value = serde_json::from_slice(&said.stdout).unwrap();
    kept["running"].to_string()
}

/// An agent whose upgraded harness asks for more doesn't come back at the
/// next boot: the upgrade says so while it still runs, and so does `lnk
/// agent list`, each with the command that answers it.
#[test]
fn an_upgrade_and_the_list_say_an_agent_waits_for_an_answer() {
    let world = World::new("boot-waits");
    world.needs(r#"{"needs": []}"#);
    started(&world, "needy");
    let quiet = text(&world.lnk(&["list"]));
    assert!(!quiet.contains("waits"), "{quiet}");
    let restart = r#"["agent","restart","--agent","main"]"#;
    assert!(upgraded(&world).contains(restart));
    world.needs(
        r#"{"needs": [{"spec": {"localhost": {"ports": [8080]}}, "why": "its own reasons"}]}"#,
    );
    let said = upgraded(&world);
    assert!(said.contains("--localhost.ports 8080"), "{said}");
    let start = r#"["agent","start","--agent","main"]"#;
    assert!(said.contains(start), "{said}");
    let listed = text(&world.lnk(&["list"]));
    assert!(listed.contains("--localhost.ports 8080"), "{listed}");
    assert!(listed.contains("lnk agent start --agent main"), "{listed}");
}

/// A harness upgraded over a home that was emptied asks before it
/// downloads its programs again, and nobody can answer at a boot: `show`,
/// `list` and the upgrade say so, until it's answered.
#[test]
fn an_agent_whose_harness_must_be_downloaded_again_says_so() {
    let world = World::new("boot-emptied");
    let hermes = world.bin.join("lnk-hermes");
    // What it installs, one program.
    let installs = r#"[ "$1" = install ] && echo x > "$LNK_EXEC_DIR/hermes""#;
    let script = format!("#!/bin/sh\n{installs}\n{PLAIN}");
    link_test_kit::write_program(&hermes, &script).unwrap();
    // Its own programs beside it: this stand-in, never the real one.
    common::harness(&world.bin);
    link_test_kit::write_program(&world.bin.join("systemctl"), SYSTEMCTL).unwrap();
    link_test_kit::write_program(&world.bin.join("loginctl"), "#!/bin/sh\necho yes\n").unwrap();
    let args = ["create", "main", "--harness", "hermes", "--no-sandbox"];
    let more = ["--model.service", "anthropic", "--yes"];
    ok(&world.lnk(&[&args[..], &more].concat()));
    // The upgrade's program, over a home with nothing in it.
    link_test_kit::write_program(&hermes, format!("{script}# Newer.\n")).unwrap();
    let home = world.home.join(".lnk/data/agents/main/harnesses/hermes");
    std::fs::remove_dir_all(&home).unwrap();
    failed(&booted(&world));
    for said in [
        text(&world.lnk(&["show"])),
        text(&world.lnk(&["list"])),
        upgraded(&world),
    ] {
        let said = said.split_whitespace().collect::<Vec<_>>().join(" ");
        assert!(said.contains("download Python and Hermes's"), "{said}");
    }
    ok(&world.lnk(&["start", "--agent", "main", "--yes"]));
    let answered = text(&world.lnk(&["list"]));
    assert!(!answered.contains("download"), "{answered}");
}
