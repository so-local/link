//! What a deleted agent leaves: nothing of its harnesses' installs.

use super::*;

/// `lnk agent delete` takes the agent's harnesses' installs, every
/// harness's, every version, by its ID, and no other agent's.
#[test]
fn a_deleted_agent_s_harness_installs_go_and_only_its_own() {
    let world = World::new("delete-installs");
    ok(&world.start_on_owned_port("keep", &["create", "keep", "--harness", "fake"]));
    ok(&world.start_on_owned_port("work", &["create", "work", "--harness", "fake"]));
    let installs = link_files::layout::Hidden::OpenclawPrograms
        .in_home(&world.home)
        .parent()
        .unwrap()
        .to_path_buf();
    let install = |harness: &str, agent: &str| installs.join(harness).join(id_of(&world, agent));
    // openclaw's beside the fake's, as a harness it ran before.
    let work = [install("openclaw", "work"), install("fake", "work")];
    let keep = install("openclaw", "keep");
    for at in work.iter().chain([&keep]) {
        let version = at.join("0123abcd");
        std::fs::create_dir_all(version.join("bin")).unwrap();
        std::fs::write(version.join("bin/node"), "a program").unwrap();
    }
    ok(&world.lnk(&["delete", "work", "--yes", "--delete-files"]));
    for gone in &work {
        assert!(!gone.exists(), "{}", gone.display());
    }
    assert!(keep.is_dir());
    ok(&world.lnk(&["delete", "keep", "--yes", "--delete-files"]));
    assert!(!keep.exists());
}

/// The one archive a deletion kept, and what's in it.
fn kept_archive(world: &World) -> (PathBuf, String) {
    let mut kept: Vec<PathBuf> = std::fs::read_dir(world.home.join("Link/Archive"))
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|path| path.is_file())
        .collect();
    assert_eq!(kept.len(), 1, "{kept:?}");
    let kept = kept.remove(0);
    let mut inside = Vec::new();
    std::io::Read::read_to_end(
        &mut flate2::read::GzDecoder::new(std::fs::File::open(&kept).unwrap()),
        &mut inside,
    )
    .unwrap();
    (kept, String::from_utf8_lossy(&inside).into_owned())
}

/// Agent `name`'s data, `~/.lnk/data/agents/<name>`.
fn data_of(world: &World, name: &str) -> PathBuf {
    link_files::layout::Hidden::AgentData
        .in_home(&world.home)
        .join(name)
}

/// What a delete says is gone isn't in what it keeps: its harnesses'
/// homes, every one it ran, with their keys and sign-ins, its browser's,
/// and its log. Its files and its data's state are.
#[test]
fn a_delete_keeps_nothing_it_says_is_gone() {
    let world = World::new("delete-secrets");
    ok(&world.start_on_owned_port("work", &["create", "work", "--harness", "fake"]));
    std::fs::write(world.agent("work").join("home/notes.md"), "WORK'S").unwrap();
    let data = data_of(&world, "work");
    for gone in [
        "harnesses/fake/.env",
        "harnesses/openclaw/auth",
        "browser/cookies",
        "logs/x",
    ] {
        let gone = data.join(gone);
        std::fs::create_dir_all(gone.parent().unwrap()).unwrap();
        std::fs::write(gone, "MADE-UP-KEY").unwrap();
    }
    let chat = data.join("chats/link-main/events.jsonl");
    std::fs::create_dir_all(chat.parent().unwrap()).unwrap();
    std::fs::write(
        chat,
        "{\"seq\":1,\"role\":\"user\",\"text\":\"KEPT CHAT\"}\n",
    )
    .unwrap();
    ok(&world.lnk(&["delete", "work", "--yes"]));
    let (_, inside) = kept_archive(&world);
    assert!(inside.contains("WORK'S") && inside.contains("KEPT CHAT"));
    assert!(!inside.contains("MADE-UP-KEY"), "a key is in the archive");
    assert!(!inside.contains("harnesses/"), "a harness's home is in it");
    assert!(!data.exists());
}

/// A link in a harness's home, as its programs make, is no reason to keep
/// a folder in place of an archive: the home isn't kept.
#[test]
fn a_link_in_a_harness_s_home_leaves_the_archive_whole() {
    let world = World::new("delete-linked");
    ok(&world.start_on_owned_port("work", &["create", "work", "--harness", "fake"]));
    std::fs::write(world.agent("work").join("home/notes.md"), "WORK'S").unwrap();
    let harness = data_of(&world, "work").join("harnesses/fake");
    std::fs::create_dir_all(&harness).unwrap();
    std::os::unix::fs::symlink("/nowhere", harness.join("linked")).unwrap();
    ok(&world.lnk(&["delete", "work", "--yes"]));
    let (_, inside) = kept_archive(&world);
    assert!(inside.contains("WORK'S"));
}

/// A delete promises an import only of an agent import takes: one on
/// another harness is told how its files come out instead.
#[test]
fn a_delete_promises_only_the_import_that_works() {
    let world = World::new("delete-import");
    ok(&world.start_on_owned_port("work", &["create", "work", "--harness", "fake"]));
    std::fs::write(world.agent("work").join("home/notes.md"), "WORK'S").unwrap();
    let said = ok(&world.lnk(&["delete", "work", "--yes"]));
    let (kept, _) = kept_archive(&world);
    let name = kept.file_name().unwrap().to_str().unwrap();
    let said = said.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(
        said.contains(&format!("tar -xzf ~/Link/Archive/{name}")),
        "{said}"
    );
    assert!(said.contains("lnk archive import doesn't take"), "{said}");
}

/// A member given a folder to write whose harness writes only through a
/// tool, and has none that writes, is told which command adds it: a lead
/// was told it writes the shared folder and had no tool that could.
#[test]
fn a_member_that_cant_write_its_folder_is_told_the_tool() {
    let world = World::new("team-no-file-tool");
    let settings = "harness = 'link'\nid = 'a1b2c3d4e5f6'\n";
    crate::common::write_agent(&world.home, "scout", settings);
    let said = ok(&world.lnk(&[
        "team", "create", "research", "--with", "scout", "--write", ".",
    ]));
    assert!(
        said.contains("lnk agent tool add file --agent scout"),
        "{said}"
    );
}

/// A delete stopped after its files went finishes when it's run again,
/// off its teams too, naming the archive the first one made.
#[test]
fn a_delete_that_stopped_partway_finishes_when_run_again() {
    let world = World::new("delete-partway");
    ok(&world.start_on_owned_port("work", &["create", "work", "--harness", "fake"]));
    std::fs::write(world.agent("work").join("home/notes.md"), "WORK'S").unwrap();
    ok(&world.lnk(&["team", "create", "research", "--with", "work"]));
    let team = world.home.join("Link/Safe/Teams/research.toml");
    let id = id_of(&world, "work");
    assert!(read(&team).contains(&id), "{}", read(&team));
    let ledger = link_files::layout::Hidden::AgentIds.in_home(&world.home);
    let saved = std::fs::read(&ledger).unwrap();
    std::fs::write(&ledger, b"{").unwrap();
    let stopped = failed(&world.lnk(&["delete", "work", "--yes"]));
    let (kept, _) = kept_archive(&world);
    let kept = kept.file_name().unwrap().to_str().unwrap().to_string();
    assert!(stopped.contains(&kept), "{stopped}");
    assert!(stopped.contains("lnk agent delete work"), "{stopped}");
    std::fs::write(&ledger, saved).unwrap();
    let said = ok(&world.lnk(&["delete", "work", "--yes"]));
    assert!(said.contains(&kept), "{said}");
    assert!(!said.contains("as a folder instead"), "{said}");
    assert!(!read(&team).contains(&id), "{}", read(&team));
    assert!(read(&ledger).contains(&id), "its ID isn't retired");
    assert!(!world.home.join("Link/Safe/Agents/work").exists());
    // The archive it already made is the only one.
    kept_archive(&world);
}

/// A delete stopped with some of its files gone finishes with the archive
/// it made, which holds them all: a second would hold only the rest. One
/// changed since is kept again.
#[test]
fn a_delete_run_again_finishes_with_the_archive_it_made() {
    for changed in [false, true] {
        let world = World::new("del-reuse");
        ok(&world.start_on_owned_port("work", &["create", "work", "--harness", "fake"]));
        let own = world.agent("work");
        std::fs::write(own.join("home/notes.md"), "WORK'S").unwrap();
        let soul = |text: &str| {
            std::fs::create_dir_all(own.join("agent")).unwrap();
            std::fs::write(own.join("agent/soul.md"), text).unwrap();
        };
        soul("ITS SOUL");
        let ledger = link_files::layout::Hidden::AgentIds.in_home(&world.home);
        let saved = std::fs::read(&ledger).unwrap();
        std::fs::write(&ledger, b"{").unwrap();
        failed(&world.lnk(&["delete", "work", "--yes"]));
        std::fs::write(&ledger, saved).unwrap();
        let (first, _) = kept_archive(&world);
        // As a stop with its Home gone and this not leaves it.
        soul(if changed { "ANOTHER" } else { "ITS SOUL" });
        let said = ok(&world.lnk(&["delete", "work", "--yes"]));
        let said = said.split_whitespace().collect::<Vec<_>>().join(" ");
        let name = first.file_name().unwrap().to_str().unwrap();
        assert!(said.contains(name), "{said}");
        let archives = std::fs::read_dir(world.home.join("Link/Archive")).unwrap();
        assert_eq!(archives.count(), 1 + usize::from(changed), "{said}");
        assert_eq!(said.contains("What an earlier delete"), changed, "{said}");
        assert!(!own.exists());
    }
}

/// What a delete that stopped had begun to put aside in a folder: agent
/// `name`'s Home, moved there, a link in it that no archive carries.
fn stopped_gathering(world: &World, name: &str) -> PathBuf {
    let gathering = link_files::layout::Hidden::AgentMove
        .in_home(&world.home)
        .join(format!(
            "{name}-{}",
            link_agent::moved::date(link_agent::moved::now())
        ));
    let home = world.agent(name).join("home");
    std::fs::write(home.join("notes.md"), "WORK'S").unwrap();
    std::os::unix::fs::symlink("/nowhere", home.join("linked")).unwrap();
    std::fs::create_dir_all(&gathering).unwrap();
    std::fs::rename(&home, gathering.join("home")).unwrap();
    // Its records name the folder before anything goes there.
    let here = link_files::layout::Hidden::Agents
        .in_home(&world.home)
        .join(name)
        .join("here.toml");
    let folder = gathering.file_name().unwrap().to_str().unwrap();
    let noted = format!("{}put_aside = [\"{folder}\"]\n", read(&here));
    std::fs::write(&here, noted).unwrap();
    gathering
}

/// What's put aside, by name.
fn put_aside(world: &World) -> Vec<PathBuf> {
    match std::fs::read_dir(link_files::layout::Hidden::AgentMove.in_home(&world.home)) {
        Ok(entries) => entries.map(|entry| entry.unwrap().path()).collect(),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Vec::new(),
        Err(err) => panic!("{err}"),
    }
}

/// A delete that stopped while it put an agent's files in a folder goes
/// on into that folder: an archive would lack what's there already.
#[test]
fn a_delete_that_stopped_in_a_folder_finishes_in_it() {
    let world = World::new("del-half");
    ok(&world.start_on_owned_port("work", &["create", "work", "--harness", "fake"]));
    let gathering = stopped_gathering(&world, "work");
    let said = ok(&world.lnk(&["delete", "work", "--yes"]));
    let [kept] = &put_aside(&world)[..] else {
        panic!("{:?} {said}", put_aside(&world));
    };
    assert_eq!(kept, &gathering, "{said}");
    assert_eq!(read(&kept.join("home/notes.md")), "WORK'S");
    assert!(kept.join("agent").is_dir());
    let archives = std::fs::read_dir(world.home.join("Link/Archive"));
    assert_eq!(archives.map_or(0, Iterator::count), 0, "{said}");
    assert!(!said.contains("Link/Archive"), "{said}");
}

/// Files a person asked to delete go from where a stopped delete put
/// them too, and a later agent of the same name finds none of them.
#[test]
fn deleting_the_files_takes_what_a_stopped_delete_put_aside() {
    let world = World::new("del-files");
    ok(&world.start_on_owned_port("work", &["create", "work", "--harness", "fake"]));
    stopped_gathering(&world, "work");
    ok(&world.lnk(&["delete", "work", "--yes", "--delete-files"]));
    assert_eq!(put_aside(&world), Vec::<PathBuf>::new());
}

/// A delete that stopped once its files were put aside says so when it's
/// run again, and makes no archive that lacks them.
#[test]
fn a_delete_run_again_makes_no_archive_without_its_files() {
    let world = World::new("del-again");
    ok(&world.start_on_owned_port("work", &["create", "work", "--harness", "fake"]));
    let home = world.agent("work").join("home");
    std::fs::write(home.join("notes.md"), "WORK'S").unwrap();
    std::os::unix::fs::symlink("/nowhere", home.join("linked")).unwrap();
    let ledger = link_files::layout::Hidden::AgentIds.in_home(&world.home);
    let saved = std::fs::read(&ledger).unwrap();
    std::fs::write(&ledger, b"{").unwrap();
    failed(&world.lnk(&["delete", "work", "--yes"]));
    std::fs::write(&ledger, saved).unwrap();
    let said = ok(&world.lnk(&["delete", "work", "--yes"]));
    assert_eq!(put_aside(&world).len(), 1, "{said}");
    let archives = std::fs::read_dir(world.home.join("Link/Archive"));
    assert_eq!(archives.map_or(0, Iterator::count), 0, "{said}");
}

/// A team file that can't be read keeps no agent from going: the delete
/// finishes, off every team it can read, naming the file and its repair.
#[test]
fn an_unreadable_team_file_stops_no_delete() {
    let world = World::new("del-teams");
    ok(&world.start_on_owned_port("ada", &["create", "ada", "--harness", "fake"]));
    ok(&world.start_on_owned_port("work", &["create", "work", "--harness", "fake"]));
    ok(&world.lnk(&["team", "create", "research", "--with", "work"]));
    let id = id_of(&world, "work");
    let teams = world.home.join("Link/Safe/Teams");
    std::fs::write(teams.join("broken.toml"), "{").unwrap();
    let said = ok(&world.lnk(&["delete", "work", "--yes"]));
    assert!(said.contains("broken.toml"), "{said}");
    assert!(
        said.contains("lnk agent team create broken --spec"),
        "{said}"
    );
    let research = read(&teams.join("research.toml"));
    assert!(!research.contains(&id), "{research}");
    assert_eq!(read(&teams.join("broken.toml")), "{");
    assert!(!world.home.join("Link/Safe/Agents/work").exists());
    // What it says to do makes the team again, with nothing done by hand.
    // One it can't use leaves the file where it was.
    let definition = world.home.join("broken.toml");
    let ada = id_of(&world, "ada");
    let text = format!("schema = 1\nname = \"broken\"\n[member.ada]\nid = \"{ada}\"\n");
    let again = [
        "team",
        "create",
        "broken",
        "--spec",
        definition.to_str().unwrap(),
    ];
    link_files::write_private(&definition, b"schema = 1\nname = \"broken\"\nwrong = 1\n").unwrap();
    failed(&world.lnk(&again));
    assert_eq!(read(&teams.join("broken.toml")), "{");
    link_files::write_private(&definition, text.as_bytes()).unwrap();
    let said = ok(&world.lnk(&again));
    assert!(said.contains("broken.toml.unreadable"), "{said}");
    assert!(read(&teams.join("broken.toml")).contains(&ada));
    assert_eq!(read(&teams.join("broken.toml.unreadable")), "{");
    let said = ok(&world.lnk(&again));
    assert!(!said.contains("unreadable"), "{said}");
}

/// Letting go of a deleted agent's buckets is said when it fails, with
/// the command that finishes it.
#[test]
fn a_delete_says_when_its_buckets_password_stays() {
    let world = World::new("delete-buckets");
    ok(&world.start_on_owned_port("work", &["create", "work", "--harness", "fake"]));
    link_test_kit::write_program(&world.bin.join("lnk-storage"), "#!/bin/sh\nexit 0\n").unwrap();
    let id = id_of(&world, "work");
    // The scenario's core refuses `storage`, as a locked store would.
    let said = ok(&world.lnk(&["delete", "work", "--yes"]));
    assert!(
        said.contains(&format!("lnk storage leave --owner agent:{id}")),
        "{said}"
    );
}

/// An agent whose migration into Link stopped partway is deleted as any
/// is: asked first, its files kept, and the model key the migration
/// sealed for it taken back. The install it came from stays.
#[test]
fn a_partly_migrated_agent_is_deleted_as_any_is() {
    let world = World::new("delete-migrating");
    link_test_kit::link_program(
        &link_test_kit::programs().join("lnk-openclaw"),
        &world.bin.join("lnk-openclaw"),
    )
    .unwrap();
    let native = world.home.join(".openclaw");
    std::fs::create_dir_all(native.join("workspace")).unwrap();
    std::fs::write(native.join("openclaw.json"), "{}").unwrap();
    // Each secret a step: the last, unknown to Link, is still to do.
    std::fs::write(
        native.join(".env"),
        "TAVILY_API_KEY=tvly-made-up\nANTHROPIC_API_KEY=sk-ant-made-up\nMADE_UP_TOKEN=made-up\n",
    )
    .unwrap();
    let journal = world.home.join(".lnk/safe/agents/journal/openclaw.toml");
    // Up to and past its model step, and not finished.
    let mut stopped = false;
    for _ in 0..8 {
        let one_step =
            link_test_kit::env::command(Path::new(env!("CARGO_BIN_EXE_lnk-agent")), &world.home)
                .args(["migrate", "--from", "openclaw", "--yes"])
                .env("PATH", format!("{}:/usr/bin:/bin", world.bin.display()))
                .env("LNK_EXE", &world.core)
                .env("LNK_SERVICES", "off")
                .env("LNK_TEST_MIGRATE_STOP", "1")
                .output()
                .unwrap();
        failed(&one_step);
        let plan: toml::Table = toml::from_str(&read(&journal)).unwrap();
        stopped = plan["steps"].as_array().unwrap().iter().any(|step| {
            step["step"].as_str() == Some("model") && step["done"].as_bool() == Some(true)
        });
        if stopped {
            break;
        }
    }
    assert!(stopped, "{}", read(&journal));
    let service = service_of(&world, "openclaw");
    let secrets = || read(&link_files::layout::Hidden::Secrets.in_home(&world.home));
    assert!(secrets().contains(&service) && secrets().contains("TAVILY_API_KEY"));
    let notes = world.agent("openclaw").join("home/notes.md");
    std::fs::create_dir_all(notes.parent().unwrap()).unwrap();
    std::fs::write(&notes, "ITS WORK").unwrap();

    let asked = failed(&world.lnk(&["delete", "openclaw"]));
    assert!(asked.contains("--yes"), "{asked}");
    assert_eq!(read(&notes), "ITS WORK");
    assert!(journal.is_file());

    ok(&world.lnk(&["delete", "openclaw", "--yes"]));
    let (_, inside) = kept_archive(&world);
    assert!(inside.contains("ITS WORK"));
    assert!(!inside.contains("sk-ant-made-up"));
    assert!(!secrets().contains(&service) && !secrets().contains("TAVILY_API_KEY"));
    assert!(!journal.exists());
    assert!(!data_of(&world, "openclaw").exists());
    assert!(native.join(".env").is_file());
}

/// Uninstalling with one agent's settings torn takes every agent all the
/// same, that one among them.
#[test]
fn uninstalling_takes_every_agent_past_one_it_cannot_read() {
    let world = World::new("uninstall-torn");
    for name in ["keep", "work"] {
        ok(&world.start_on_owned_port(name, &["create", name, "--harness", "fake"]));
    }
    let torn = world.home.join("Link/Safe/Agents/keep/agent.toml");
    std::fs::write(&torn, "[harness").unwrap();
    ok(&world.lnk(&["uninstall", "--delete", "agents"]));
    for name in ["keep", "work"] {
        assert!(!world.agent(name).exists(), "{name}'s files stay");
        assert!(!data_of(&world, name).exists(), "{name}'s data stays");
    }
}

/// Messages a cloud held for an agent, staged here to forward to where it
/// went, go when the agent is deleted: left behind, this name-keyed file
/// would be handed to a new agent of the same name by the `lnk agent
/// deliver` that a forwarding failure names.
#[test]
fn a_delete_takes_the_messages_held_here_to_forward() {
    let world = World::new("del-held");
    ok(&world.start_on_owned_port("work", &["create", "work", "--harness", "fake"]));
    let held = link_files::layout::Hidden::Held
        .in_home(&world.home)
        .join("work.jsonl");
    std::fs::create_dir_all(held.parent().unwrap()).unwrap();
    std::fs::write(&held, "{\"schema\":1}\n").unwrap();
    ok(&world.lnk(&["delete", "work", "--yes"]));
    assert!(
        !held.exists(),
        "the held-transfer file is left for a new same-named agent: {}",
        held.display()
    );
}
