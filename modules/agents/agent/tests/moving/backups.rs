//! Backups and restores: what goes to a bucket, its layout, and an agent
//! coming back from one.

use super::*;

#[test]
fn a_backup_pushes_the_harness_state_with_the_files() {
    let world = World::new("backup");
    let here = &world.here;
    crate::common::write_agent(
        here,
        "main",
        &format!(
            "id = \"agent:{ID}\"\nharness = \"fake\"\nfiles = \"{}\"\n\n[model]\nprovider = \"anthropic\"\napi_key = \"sk-ant-test\"\n",
            world.files(here).display()
        ),
    );
    write(&world.agent(here).join("memory/first"), "remembered");
    write(&world.agent(here).join("bin/fake"), "a Mac program");
    write(&world.agent(here).join(".env"), "KEY=here");
    write(&world.files(here).join("notes.txt"), "mine");
    let own = here.join("Link/Agents/main/agent");
    write(&own.join("instructions/instruction.md"), "Be brief.");
    write(
        &own.join("chats/chat-mainmainmain/conversation.md"),
        "# chat:mainmainmain\n",
    );
    let data = here.join(".lnk/data/agents/main");
    write(&data.join("chats/chat-mainmainmain/events.jsonl"), "{}\n");

    let said = ok(&world.lnk_agent(&["backup"]));
    assert!(said.contains("Backed up main."), "{said}");
    assert!(!said.contains("schedules"), "{said}");
    let archive = world.files(here).join("Backups/fake.tar");
    let own_archive = world.files(here).join("Backups/Agent.tar");
    let data_archive = world.files(here).join("Backups/Data.tar");
    let pushed = std::fs::read_to_string(world.root.join("pushed")).unwrap();
    assert_eq!(
        pushed,
        format!(
            "storage push --replace {} {} {}\nstorage push --replace {}\n",
            archive.display(),
            own_archive.display(),
            data_archive.display(),
            world.files(here).display()
        )
    );
    // A bucket a first push makes is billed by its cloud, so `lnk storage
    // push` asks; `--yes` answers it ahead, for each push.
    std::fs::remove_file(world.root.join("pushed")).unwrap();
    ok(&world.lnk_agent(&["backup", "--yes"]));
    let pushed = std::fs::read_to_string(world.root.join("pushed")).unwrap();
    assert_eq!(
        pushed,
        format!(
            "storage push --replace --yes {} {} {}\nstorage push --replace --yes {}\n",
            archive.display(),
            own_archive.display(),
            data_archive.display(),
            world.files(here).display()
        )
    );
    // Its own folder, beside Home, carried whole, and its data's
    // conversations beside it.
    let names_in = |archive: &std::path::Path| -> Vec<String> {
        tar::Archive::new(std::fs::File::open(archive).unwrap())
            .entries()
            .unwrap()
            .map(|e| e.unwrap().path().unwrap().display().to_string())
            .collect()
    };
    let own_names = names_in(&own_archive);
    for name in [
        "instructions/instruction.md",
        "chats/chat-mainmainmain/conversation.md",
    ] {
        assert!(
            own_names.iter().any(|n| n == name),
            "{name} in {own_names:?}"
        );
    }
    let data_names = names_in(&data_archive);
    assert!(
        data_names
            .iter()
            .any(|n| n == "chats/chat-mainmainmain/events.jsonl"),
        "{data_names:?}"
    );
    let mut names: Vec<String> = tar::Archive::new(std::fs::File::open(&archive).unwrap())
        .entries()
        .unwrap()
        .map(|e| e.unwrap().path().unwrap().display().to_string())
        .collect();
    names.sort();
    assert_eq!(names, [".fake", ".fake/memory", ".fake/memory/first"]);
    let mode = std::os::unix::fs::PermissionsExt::mode(&archive.metadata().unwrap().permissions());
    assert_eq!(mode & 0o777, 0o600);
}

/// A service that crashed and waits to start again runs nothing just now,
/// and comes back by itself: a backup and a restore stop it all the same
/// before they read or replace a file, and start it again after.
#[test]
#[cfg(target_os = "linux")]
fn a_service_between_two_runs_never_comes_back_mid_copy() {
    let world = World::new("backup-crashed");
    an_agent_here(&world);
    write(&world.agent(&world.here).join("memory/first"), "remembered");
    let unit = format!("lnk-agent-{ID}.service");
    let file = world.here.join(".config/systemd/user").join(&unit);
    let (stopped, touched) = (world.root.join("unit-stopped"), world.root.join("pushed"));
    link_test_kit::write_program(
        &world.bin.join("systemctl"),
        format!(
            "#!/bin/sh\ncase \"$*\" in\n\
             *is-active*) echo activating; exit 3 ;;\n\
             *'disable --no-reload --now {unit}') [ -e '{}' ] || : > '{}' ;;\n\
             esac\n",
            touched.display(),
            stopped.display()
        ),
    )
    .unwrap();
    let run = |args: &[&str]| {
        write(&file, "[Service]\n");
        for path in [&stopped, &touched] {
            if path.exists() {
                std::fs::remove_file(path).unwrap();
            }
        }
        let mut command = world.lnk_agent_command(args);
        command.env("LNK_SERVICES", "1").output().unwrap()
    };
    let said = ok(&run(&["backup", "--yes"]));
    assert!(touched.exists(), "nothing was pushed: {said}");
    assert!(stopped.exists(), "copied with its service left on: {said}");
    std::fs::copy(
        world.files(&world.here).join("Backups/fake.tar"),
        world.root.join("backup.tar"),
    )
    .unwrap();
    let said = text(&run(&["restore", "--yes", "--no-start"]));
    assert!(
        stopped.exists(),
        "replaced with its service left on: {said}"
    );
}

/// Backing up and restoring need the storage module: without it, each
/// installs it, saying so (no terminal to ask in), and goes on.
#[test]
fn a_backup_and_a_restore_install_the_bucket_module() {
    let world = World::new("backup-alone");
    an_agent_here(&world);
    write(&world.agent(&world.here).join("memory/first"), "remembered");
    let said = ok(&world.lnk_agent_alone(&["backup"]));
    assert!(
        said.contains("lnk agent backup needs the storage module (lnk-storage): installing it"),
        "{said}"
    );
    assert!(!said.contains("lnk module add storage`"), "{said}");
    assert_eq!(world.added(), "module add storage\n");
    assert!(world.root.join("pushed").exists());

    let archive = world.files(&world.here).join("Backups/fake.tar");
    std::fs::copy(&archive, world.root.join("backup.tar")).unwrap();
    std::fs::remove_file(world.alone.join("lnk-storage")).unwrap();
    let said = ok(&world.lnk_agent_alone(&["restore", "--yes", "--no-start"]));
    assert!(
        said.contains("lnk agent restore needs the storage module"),
        "{said}"
    );
    assert_eq!(world.added(), "module add storage\nmodule add storage\n");
    assert!(world.root.join("pulled").exists());
    // What came back may be the agent's doing, in its sandbox or not.
    let record = world.here.join(".lnk/safe/agents/main/sandboxed.toml");
    let record = std::fs::read_to_string(record).unwrap();
    assert!(record.contains("ran = true"), "{record}");

    // An agent that isn't here yet, the same.
    std::fs::remove_file(world.alone.join("lnk-storage")).unwrap();
    let said = world.lnk_agent_alone(&["restore", "other", "--yes", "--no-start"]);
    let said = String::from_utf8_lossy(&said.stderr);
    assert!(
        said.contains("lnk agent restore needs the storage module"),
        "{said}"
    );
    assert_eq!(world.added().lines().count(), 3);
}

/// A backup with no cloud to go to says what makes one, without a
/// terminal to ask which in, and pushes nothing.
#[test]
fn a_backup_with_no_cloud_says_what_makes_one() {
    let world = World::new("backup-no-cloud");
    an_agent_here(&world);
    std::fs::write(world.root.join("no-clouds"), "").unwrap();
    let out = world.lnk_agent(&["backup"]);
    assert!(!out.status.success());
    let said = String::from_utf8_lossy(&out.stderr);
    assert!(
        said.contains("Backing up goes to a bucket in your clouds, and you have none yet.")
            && said.contains("lnk storage create <type>"),
        "{said}"
    );
    assert!(!world.root.join("pushed").exists());
}

/// An agent whose machine is gone comes back from its bucket: the same
/// agent, its files and its harness's memory, asking for its key again.
#[test]
#[expect(clippy::disallowed_methods, reason = "moves onto the testing kit")]
fn an_agent_comes_back_from_its_bucket() {
    let world = World::new("restore");
    let here = &world.here;
    // An outside harness's adapter, saying its state as a real one does.
    crate::common::write_adapter(
        &world.bin.join("lnk-heron"),
        r#"#!/bin/sh
case "$1" in
  state) echo '{"include":["~/.heron","~/.signal-cli/data"],"exclude":["~/.heron/heron-agent","~/.heron/bin","~/.heron/logs","~/.heron/cache","~/.heron/.env"]}' ;;
  *) exit 0 ;;
esac
"#,
    )
    .unwrap();
    // Its last backup: the harness's state, and what the harness, which
    // writes the files folder, put beside it: an install, keys, a file
    // out of its state. It lands as `heron.tar` and as `box.tar`, whose
    // name is no harness here (`heron` was added from outside Link).
    let mut archive = Vec::new();
    {
        let mut tar = tar::Builder::new(&mut archive);
        for (path, data) in [
            (".heron/memories/first", "remembered"),
            (".heron/bin/heron", "planted"),
            (".heron/.env", "KEY=planted"),
            (".profile", "planted"),
        ] {
            let mut header = tar::Header::new_gnu();
            header.set_size(data.len() as u64);
            header.set_mode(0o600);
            header.set_cksum();
            tar.append_data(&mut header, path, data.as_bytes()).unwrap();
        }
        tar.finish().unwrap();
    }
    std::fs::write(world.root.join("backup.tar"), archive).unwrap();
    // And its own folder and its data, as a backup made since it's
    // beside Home carries them, each with a file out of its collections
    // the harness put there.
    let tar_of = |entries: &[(&str, &str)]| -> Vec<u8> {
        let mut bytes = Vec::new();
        let mut tar = tar::Builder::new(&mut bytes);
        for (path, data) in entries {
            let mut header = tar::Header::new_gnu();
            header.set_size(data.len() as u64);
            header.set_mode(0o600);
            header.set_cksum();
            tar.append_data(&mut header, path, data.as_bytes()).unwrap();
        }
        tar.finish().unwrap();
        drop(tar);
        bytes
    };
    let own = tar_of(&[
        ("instructions/instruction.md", "Be brief."),
        (
            "chats/chat-mainmainmain/conversation.md",
            "# chat:mainmainmain\n",
        ),
        (".profile", "planted"),
    ]);
    std::fs::write(world.root.join("own.tar"), own).unwrap();
    let data = tar_of(&[
        ("chats/chat-mainmainmain/events.jsonl", "{}\n"),
        (".profile", "planted"),
    ]);
    std::fs::write(world.root.join("data.tar"), data).unwrap();
    // It had moved to a box that's gone, its files a folder of its Home:
    // the rest of that Home waited here.
    let left_at = link_agent::moved::now() - 90 * 86400;
    write(
        &here.join(format!(".lnk/safe/agents/transfers/moved/{ID}.toml")),
        &format!(
            "schema = 1\nid = \"{ID}\"\nname = \"main\"\nat = {left_at}\nfiles = \"{}\"\n\
             kept = [\"main-{}\"]\n\n[to]\nname = \"b1\"\n",
            world.files(here).join("work").display(),
            link_agent::moved::date(left_at)
        ),
    );
    write(
        &here
            .join(".lnk/data/agents/move")
            .join(format!("main-{}", link_agent::moved::date(left_at)))
            .join("home/diary.txt"),
        "mine",
    );
    // Its picture is in no backup: only here.
    write(
        &here
            .join(".lnk/data/agents/move")
            .join(format!("main-{}", link_agent::moved::date(left_at)))
            .join("agent/picture.svg"),
        "<svg/>",
    );
    // A chat begun in its bucket, which no backup holds nor folder names.
    let bucket = link_test_kit::gate::program("python3", &["--version"]).then(|| {
        let bucket = crate::archives::databases::bucket_of(here, ID, "main");
        let whose = link_store_contract::store::Agent {
            id: ID.into(),
            owner: link_agent_contract::identity::local_owner().unwrap(),
        };
        let said = serde_json::json!({
            "schema": 1, "seq": 1, "role": "user", "text": "Kept afar",
            "at": "2026-12-21T00:00:00Z", "message": "m1",
        });
        use link_store_contract::store::Store as _;
        bucket.append(&whose, "chat:afarafarafar", &said).unwrap();
    });

    let mut restore = Command::new(env!("CARGO_BIN_EXE_lnk-agent"))
        .args(["restore", "main", "--no-start"])
        .env_clear()
        .env("LNK_SERVICES", "off")
        .envs(link_test_kit::keychain::isolated(here))
        .env("HOME", here)
        .env("XDG_RUNTIME_DIR", link_test_kit::env::made_runtime(here))
        .env("PATH", format!("{}:/usr/bin:/bin", world.bin.display()))
        .env("LNK_EXE", world.bin.join("lnk"))
        .env("LNK_RCLONE", here.join("rclone"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    std::io::Write::write_all(&mut restore.stdin.take().unwrap(), b"the saved password\n").unwrap();
    let restored = ok(&restore.wait_with_output().unwrap());
    if bucket.is_some() {
        assert!(restored.contains("1 chat is in its bucket"), "{restored}");
        let noted = std::fs::read_to_string(here.join(".lnk/safe/agents/main/here.toml")).unwrap();
        assert!(noted.contains("bucket = 1"), "{noted}");
    }
    let settings = std::fs::read_to_string(here.join("Link/Safe/Agents/main/agent.toml")).unwrap();
    let identity =
        std::fs::read_to_string(here.join(".lnk/safe/agents/main/identity.toml")).unwrap();
    assert!(
        identity.contains(&format!("id = \"{ID}\"")),
        "{settings} {identity}"
    );
    assert!(settings.contains("harness = \"heron\""), "{settings}");
    // What came back may be the agent's doing, in the sandbox it had.
    let record =
        std::fs::read_to_string(here.join(".lnk/safe/agents/main/sandboxed.toml")).unwrap();
    assert!(record.contains("ran = true"), "{record}");
    // No model yet: `start` asks for its key.
    assert!(!settings.contains("[model]"), "{settings}");
    let home = here.join(".lnk/data/agents/main/harnesses");
    assert_eq!(
        std::fs::read_to_string(home.join("heron/.heron/memories/first")).unwrap(),
        "remembered"
    );
    // Only its state: never an install, keys, or anything else.
    for planted in [".heron/bin", ".heron/.env", ".profile"] {
        assert!(!home.join("heron").join(planted).exists(), "{planted}");
    }
    assert!(!home.join("box").exists());
    assert_eq!(
        std::fs::read_to_string(world.files(here).join("notes.txt")).unwrap(),
        "pulled\n"
    );
    let diary = std::fs::read_to_string(world.files(here).join("diary.txt"));
    assert_eq!(diary.ok().as_deref(), Some("mine"));
    // Its own folder back, its collections and its picture alone.
    let own = here.join("Link/Agents/main/agent");
    assert!(own.join("picture.svg").is_file());
    assert_eq!(
        std::fs::read_to_string(own.join("instructions/instruction.md")).unwrap(),
        "Be brief."
    );
    assert!(
        own.join("chats/chat-mainmainmain/conversation.md")
            .is_file()
    );
    assert!(!own.join(".profile").exists());
    // Its data back, its conversations' events alone.
    let data = here.join(".lnk/data/agents/main");
    assert!(data.join("chats/chat-mainmainmain/events.jsonl").is_file());
    assert!(!data.join(".profile").exists());
    // Its buckets' labels named its ID, so it was here by it before its
    // files came; then one bucket command did the bucket's part: finding,
    // asking the password (on the terminal it inherits), adopting, pulling.
    assert_eq!(
        std::fs::read_to_string(world.root.join("restored")).unwrap(),
        format!(
            "storage restore --owner agent:{ID} --folder {}\n",
            world.files(here).display()
        )
    );
    assert_eq!(
        std::fs::read_to_string(world.root.join("restored-with")).unwrap(),
        "the saved password\n"
    );

    // Here now: restoring it again puts back its state, after asking.
    let again = world.lnk_agent(&["restore", "main", "--no-start"]);
    assert!(!again.status.success());
    let asked = crate::moving::text(&again);
    assert!(asked.contains("This replaces what"), "{asked}");
    assert!(asked.contains("--yes"), "{asked}");
    assert!(!world.root.join("pulled").exists());
}

/// An agent whose bucket holds only its files, pushed with `lnk storage
/// push` and never backed up, can't come back whole: the restore says its
/// files came back and where, and that the agent itself comes back only
/// from what `lnk agent backup` saves, never only that it found no backup
/// of its harness (`restore-files-only-names-what-comes-back`).
#[test]
fn a_bucket_of_files_alone_gives_back_its_files_and_says_so() {
    let world = World::new("restore-files");
    world.mark("files-only");
    let mut restore = world
        .lnk_agent_command(&["restore", "main", "--no-start"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    std::io::Write::write_all(&mut restore.stdin.take().unwrap(), b"the saved password\n").unwrap();
    let restored = restore.wait_with_output().unwrap();
    let said = crate::moving::text(&restored);
    assert!(!restored.status.success(), "{said}");
    let files = world.files(&world.here);
    assert!(
        said.contains(&format!("Its files came back to {}", files.display())),
        "{said}"
    );
    assert!(said.contains("lnk agent backup"), "{said}");
    assert!(
        !said.contains("restoring takes the backup of a harness"),
        "{said}"
    );
    assert_eq!(
        std::fs::read_to_string(files.join("notes.txt")).unwrap(),
        "pulled\n"
    );
}

/// An agent here goes back to what its harness knew at its last backup:
/// its state replaced, its install, keys and files as they are.
#[test]
fn an_agent_here_goes_back_to_its_backup() {
    let world = World::new("rollback");
    let here = &world.here;
    crate::common::write_agent(
        here,
        "main",
        &format!(
            "id = \"agent:{ID}\"\nharness = \"fake\"\nfiles = \"{}\"\n\n[model]\nprovider = \"anthropic\"\napi_key = \"sk-ant-test\"\n",
            world.files(here).display()
        ),
    );
    write(&world.agent(here).join("memory/first"), "remembered");
    write(&world.agent(here).join("bin/fake"), "a Mac program");
    write(&world.agent(here).join(".env"), "KEY=here");
    write(&world.files(here).join("notes.txt"), "mine");
    let own = here.join(".lnk/data/agents/main");
    write(
        &own.join("chats/chat-mainmainmain/events.jsonl"),
        "before\n",
    );
    ok(&world.lnk_agent(&["backup"]));
    let archive = world.files(here).join("Backups/fake.tar");
    let own_archive = world.files(here).join("Backups/Agent.tar");
    let data_archive = world.files(here).join("Backups/Data.tar");
    std::fs::copy(&archive, world.root.join("backup.tar")).unwrap();
    std::fs::copy(&own_archive, world.root.join("own.tar")).unwrap();
    std::fs::copy(&data_archive, world.root.join("data.tar")).unwrap();
    // Since then: a memory changed, one learned, a conversation went on
    // and one began, and the backup here lost.
    write(&world.agent(here).join("memory/first"), "garbled");
    write(&world.agent(here).join("memory/second"), "learned since");
    write(
        &own.join("chats/chat-mainmainmain/events.jsonl"),
        "before\nsaid since\n",
    );
    write(
        &own.join("chats/chat-laterlaterla/events.jsonl"),
        "said since\n",
    );
    std::fs::remove_file(&archive).unwrap();
    std::fs::remove_file(&own_archive).unwrap();
    std::fs::remove_file(&data_archive).unwrap();

    // A restore that starts nothing reads no spec, so it's refused one
    // before anything is pulled.
    for flagged in [&["--spec", "given.toml"][..], &["--turns.calls", "3"]] {
        let args = [&["restore", "--yes", "--no-start"][..], flagged].concat();
        let refused = world.lnk_agent(&args);
        assert_eq!(refused.status.code(), Some(2), "{refused:?}");
        assert!(!world.root.join("pulled").exists());
    }
    // One cut short as it put the state back is no different, run again.
    write(&world.journal(), "schema = 1\nrestoring = \"state\"\n");
    let restored = ok(&world.lnk_agent(&["restore", "--yes", "--no-start"]));
    assert!(restored.contains("knows what it knew"), "{restored}");
    assert!(!world.journal().exists(), "{restored}");
    assert_eq!(
        std::fs::read_to_string(world.root.join("pulled")).unwrap(),
        format!(
            "storage pull --replace {} {} {}\n",
            archive.display(),
            own_archive.display(),
            data_archive.display()
        )
    );
    // Its conversations went back too: what was said since is gone.
    assert_eq!(
        std::fs::read_to_string(own.join("chats/chat-mainmainmain/events.jsonl")).unwrap(),
        "before\n"
    );
    assert!(!own.join("chats/chat-laterlaterla").exists());
    let agent = world.agent(here);
    assert_eq!(
        std::fs::read_to_string(agent.join("memory/first")).unwrap(),
        "remembered"
    );
    assert!(!agent.join("memory/second").exists());
    assert_eq!(
        std::fs::read_to_string(agent.join("bin/fake")).unwrap(),
        "a Mac program"
    );
    assert_eq!(
        std::fs::read_to_string(agent.join(".env")).unwrap(),
        "KEY=here"
    );
    assert_eq!(
        std::fs::read_to_string(world.files(here).join("notes.txt")).unwrap(),
        "mine"
    );
    let staged = std::fs::read_dir(link_files::layout::Hidden::Restoring.in_home(here))
        .unwrap()
        .any(|e| {
            e.unwrap()
                .file_name()
                .to_string_lossy()
                .starts_with("restoring-")
        });
    assert!(!staged, "a restore's staging folder is left");

    // --id is for an agent that isn't here.
    let wrong = world.lnk_agent(&["restore", "main", "--id", ID, "--yes"]);
    assert!(!wrong.status.success());
}

/// A restore of an agent running in the background stops it before its
/// backup is pulled, as storage refuses a running owner's folder, then
/// replaces its state.
#[cfg(target_os = "linux")]
#[test]
fn a_running_agent_is_stopped_before_its_backup_is_pulled() {
    let world = World::new("rollback-running");
    let here = &world.here;
    crate::common::write_agent(
        here,
        "main",
        &format!(
            "id = \"agent:{ID}\"\nharness = \"fake\"\nfiles = \"{}\"\n\n[model]\nprovider = \"anthropic\"\napi_key = \"sk-ant-test\"\n",
            world.files(here).display()
        ),
    );
    write(&world.agent(here).join("memory/first"), "remembered");
    ok(&world.lnk_agent(&["backup"]));
    let archive = world.files(here).join("Backups/fake.tar");
    std::fs::copy(&archive, world.root.join("backup.tar")).unwrap();
    write(&world.agent(here).join("memory/first"), "garbled");
    // Its service runs, as systemd says, until it's stopped.
    write(&world.root.join("running"), "");
    executable(
        &world.bin.join("systemctl"),
        &format!(
            "#!/bin/sh\ncase \"$*\" in\n  *is-active*) [ ! -e '{root}/stopped' ] ;;\n  \
             *disable*--now*) : > '{root}/stopped' ;;\n  *) exit 0 ;;\nesac\n",
            root = world.root.display()
        ),
    );
    let mut restore = world.lnk_agent_command(&["restore", "--yes", "--no-start"]);
    restore.env("LNK_SERVICES", "1");
    let restored = ok(&restore.output().unwrap());
    assert!(restored.contains("Stopping your agent"), "{restored}");
    assert!(world.root.join("stopped").exists());
    assert_eq!(
        std::fs::read_to_string(world.agent(here).join("memory/first")).unwrap(),
        "remembered"
    );
}

/// A backup made by one home and restored in another, a different
/// installation, carries the agent's conversation whole: its events in
/// its data and its copy in its own folder come back as they were, so the
/// restored agent goes on with what was said before
/// (`second-home-asks-password-once`).
#[test]
fn a_backup_restored_in_another_home_keeps_its_conversation() {
    bucket_module();
    let first = World::new("chat-first");
    let here = &first.here;
    crate::common::write_agent(
        here,
        "main",
        &format!(
            "id = \"agent:{ID}\"\nharness = \"fake\"\nfiles = \"{}\"\n\n[model]\nprovider = \"anthropic\"\napi_key = \"sk-ant-test\"\n",
            first.files(here).display()
        ),
    );
    let events = "{\"seq\":1,\"role\":\"user\",\"text\":\"Remember this: my sister is called Maya.\"}\n\
                  {\"seq\":2,\"role\":\"assistant\",\"text\":\"Noted.\"}\n";
    let copy = "# link:main\n\nRemember this: my sister is called Maya.\n";
    write(
        &here.join(".lnk/data/agents/main/chats/link-main/events.jsonl"),
        events,
    );
    write(
        &here.join("Link/Agents/main/agent/chats/link-main/conversation.md"),
        copy,
    );
    ok(&first.lnk_agent(&["backup", "--yes"]));

    // The second home's bucket holds what the first pushed.
    let second = World::new("chat-second");
    let pushed = first.files(here).join("Backups");
    let held = second.root.join("backups");
    std::fs::create_dir_all(&held).unwrap();
    for entry in std::fs::read_dir(&pushed).unwrap() {
        let entry = entry.unwrap();
        std::fs::copy(entry.path(), held.join(entry.file_name())).unwrap();
    }
    ok(&second.lnk_agent(&["restore", "main", "--yes", "--no-start"]));
    let there = &second.here;
    assert_eq!(
        std::fs::read_to_string(there.join(".lnk/data/agents/main/chats/link-main/events.jsonl"))
            .unwrap(),
        events
    );
    assert_eq!(
        std::fs::read_to_string(
            there.join("Link/Agents/main/agent/chats/link-main/conversation.md")
        )
        .unwrap(),
        copy
    );
}

/// `lnk agent restore` of main, its buckets' password on stdin.
fn restore_main(world: &World) -> std::process::Output {
    let mut restore = world
        .lnk_agent_command(&["restore", "main", "--no-start"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    std::io::Write::write_all(&mut restore.stdin.take().unwrap(), b"the saved password\n").unwrap();
    restore.wait_with_output().unwrap()
}

/// What a bucket gives back of main, on the fake harness: its state, and
/// its files.
fn in_its_bucket(world: &World) {
    let mut archive = tar::Builder::new(Vec::new());
    let mut header = tar::Header::new_gnu();
    header.set_size(10);
    header.set_mode(0o600);
    header.set_cksum();
    archive
        .append_data(&mut header, ".fake/memory/first", &b"remembered"[..])
        .unwrap();
    let held = world.root.join("backups");
    std::fs::create_dir_all(&held).unwrap();
    std::fs::write(held.join("fake.tar"), archive.into_inner().unwrap()).unwrap();
}

/// A restore killed while its files come is never taken for done: until it
/// is run again nothing starts the agent, moves it, or backs it up over its
/// last backup, each naming the restore, which then brings it back whole.
#[test]
fn a_restore_cut_short_goes_on_when_run_again() {
    let world = World::new("restore-killed");
    in_its_bucket(&world);
    world.mark("kill-at-restore");
    let killed = restore_main(&world);
    assert!(!killed.status.success(), "{}", crate::moving::text(&killed));
    for args in [
        &["start"][..],
        &["restart"],
        &["harness", "set", "fake"],
        &["move", "--on", "b1", "--no-start"],
        &["pause", "--move", "0123456789abcdef0123456789abcdef"],
        &["backup", "--yes"],
    ] {
        let refused = world.lnk_agent(args);
        let said = crate::moving::text(&refused);
        assert!(!refused.status.success(), "{args:?}: {said}");
        assert!(said.contains("restore didn't finish"), "{args:?}: {said}");
        assert!(said.contains("lnk agent restore main"), "{args:?}: {said}");
    }
    assert!(!world.root.join("pushed").exists());
    let said = ok(&restore_main(&world));
    assert!(
        said.contains("its files and fake's memory are back"),
        "{said}"
    );
    let memory = world
        .here
        .join(".lnk/data/agents/main/harnesses/fake/.fake/memory/first");
    assert_eq!(std::fs::read_to_string(memory).unwrap(), "remembered");
    assert!(!world.journal().exists(), "{said}");
}

/// One given up is deleted, half restored as it is, and comes back whole.
#[test]
fn a_restore_cut_short_can_be_deleted() {
    let world = World::new("restore-killed-delete");
    in_its_bucket(&world);
    world.mark("kill-at-restore");
    assert!(!restore_main(&world).status.success());
    let said = ok(&world.lnk_agent(&["delete", "main", "--yes"]));
    assert!(!world.journal().exists(), "{said}");
    ok(&restore_main(&world));
}

/// A box that can't be made ready is given no key to the agent's buckets:
/// making one would replace the key the agent has where it stays.
#[test]
fn a_box_that_isnt_ready_is_given_no_key() {
    let world = World::new("unready-key");
    an_agent_here(&world);
    std::fs::rename(world.bin.join("lnk"), world.bin.join("lnk.world")).unwrap();
    executable(
        &world.bin.join("lnk"),
        &format!(
            "#!/bin/sh\nroot='{}'\necho \"$*\" >> \"$root/asked\"\n\
             case \"$*\" in \"box run b1 -- sandbox check\"*) echo 'no user namespaces' >&2; exit 1 ;; esac\n\
             exec \"$root/bin/lnk.world\" \"$@\"\n",
            world.root.display()
        ),
    );
    let moved = world
        .command_by(
            &world.bin.join("lnk"),
            &[
                "agent",
                "move",
                "--on",
                "b1",
                "--agent",
                "main",
                "--no-start",
                "--yes",
            ],
        )
        .output()
        .unwrap();
    let said = text(&moved);
    assert!(!moved.status.success(), "{said}");
    let asked = std::fs::read_to_string(world.root.join("asked")).unwrap();
    assert!(asked.contains("storage export"), "{asked}");
    assert!(!asked.contains("storage keys"), "{said}\n{asked}");
}

/// An agent that left its files to an install, came back, and was lost with
/// its box is restored to its own folder. Until then a folder that's there
/// again is the install's, and what's told is how to make way for the agent.
#[test]
fn an_agent_an_install_works_beside_is_restored() {
    let world = World::new("restore-beside");
    an_agent_here(&world);
    std::fs::create_dir_all(world.here.join(".hermes")).unwrap();
    let here = world.here.join(".lnk/safe/agents/main/here.toml");
    let was = std::fs::read_to_string(&here).unwrap_or("schema = 1\n".into());
    let lent = "[[lent]]\nharness = \"hermes\"\nfolder = \"home\"\ninstall = [\".hermes\"]\n";
    write(&here, &format!("{was}\n{lent}"));
    ok(&world.lnk_agent(&["move", "b1", "--yes", "--no-start"]));
    let files = world.files(&world.here);
    assert!(!files.exists());
    write(&files.join("since.md"), "theirs");
    let refused = world.lnk_agent(&["move", "--here", "--agent", "main", "--no-start"]);
    let said = crate::moving::text(&refused);
    assert!(!refused.status.success(), "{said}");
    assert!(said.contains("main is away"), "{said}");
    assert!(!said.contains("another name"), "{said}");
    assert!(files.join("since.md").is_file(), "{said}");
    std::fs::remove_dir_all(&files).unwrap();
    world.mark("gone-b1");
    in_its_bucket(&world);
    ok(&restore_main(&world));
    assert!(files.is_dir());
}

/// A backup holds no schedules and no link: it names each, and never ends
/// as a whole one.
#[test]
fn a_backup_says_what_it_leaves_out() {
    let world = World::new("backup-partial");
    let here = &world.here;
    crate::common::write_agent(
        here,
        "main",
        &format!(
            "id = \"agent:{ID}\"\nharness = \"fake\"\nfiles = \"{}\"\n\n[model]\nprovider = \"anthropic\"\napi_key = \"sk-ant-test\"\n\n\
             [[behavior.schedules]]\nname = \"evening\"\nmessage = \"Tidy up.\"\nenabled = false\n\
             when = {{ kind = \"cron\", cron = \"0 18 * * *\", zone = \"Europe/London\" }}\n\
             to = {{ kind = \"owner\", connection = \"cli\" }}\n",
            world.files(here).display()
        ),
    );
    write(&world.files(here).join("notes.txt"), "mine");
    // One made in a chat, which only the scheduler's store holds.
    let schedule = here.join(".lnk/data/agents/main/schedule");
    let scheduler = link_store_contract::store::Agent {
        id: format!("agent:{ID}"),
        owner: "owner@local".into(),
    };
    let job = link_store_contract::store::Job {
        id: "aaaaaaaaaaa1".into(),
        spec: serde_json::json!({
            "kind": "schedule", "text": "Water the plants.", "cron": "0 9 * * *",
        }),
        due: 1_790_000_000,
    };
    std::fs::create_dir_all(&schedule).unwrap();
    use link_store_contract::store::Store;
    link_store_contract::store::file::Folder::at(&schedule, &schedule, &scheduler.id)
        .unwrap()
        .job_put(&scheduler, link_store_contract::store::Place::Waiting, &job)
        .unwrap();
    std::os::unix::fs::symlink("notes.txt", world.files(here).join("shortcut")).unwrap();
    let said = ok(&world.lnk_agent(&["backup", "--yes"]));
    let flat = said.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(flat.contains("evening"), "{said}");
    assert!(flat.contains("Water the plants."), "{said}");
    assert!(flat.contains("lnk agent cron create"), "{said}");
    assert!(flat.contains("shortcut"), "{said}");
    assert!(
        flat.contains("Partial backup of main: 1 file isn't in it"),
        "{said}"
    );
    assert!(!flat.contains("Backed up main."), "{said}");
}
