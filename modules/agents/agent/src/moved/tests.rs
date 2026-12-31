use super::*;

/// A note a newer release wrote is refused, naming the upgrade, never
/// read as no note: an agent that moved away isn't forgotten after a
/// rollback. One this release wrote reads back.
#[test]
fn notes_refuse_a_newer_schema() {
    let fixture = link_test_kit::TempDir::new("moved-newer");
    let dir = fixture.canonicalize().unwrap();
    assert!(notes_in(&dir.join("absent")).unwrap().is_empty());
    let note = Note::new(None, "main", Place::of_account("acme", None));
    std::fs::write(
        dir.join("main.toml"),
        link_files::saved::print(&note).unwrap(),
    )
    .unwrap();
    let read = notes_in(&dir).unwrap();
    assert_eq!(read.len(), 1);
    assert_eq!(read[0].name, "main");
    let newer = link_files::saved::print(&note)
        .unwrap()
        .replace("schema = 1", "schema = 2");
    assert!(newer.contains("schema = 2"));
    std::fs::write(dir.join("main.toml"), newer).unwrap();
    let refused = format!("{:#}", notes_in(&dir).unwrap_err());
    assert!(refused.contains("lnk upgrade"), "{refused}");
    assert!(refused.contains("main.toml"), "{refused}");
}

/// What its sandbox file granted when it left reads back from its
/// note whole, its `[commands]` of `*` among it, so this
/// machine vouches for it again when it comes back, as the machine
/// running the move vouches for an agent leaving it.
#[test]
fn a_note_keeps_what_the_agent_was_granted_here() {
    let fixture = link_test_kit::TempDir::new("moved-granted");
    let dir = fixture.canonicalize().unwrap();
    let granted =
        crate::sandbox_file::Sandbox::parse("schema = 1\n\n[commands]\nallow = [\"*\"]\n").unwrap();
    let note = Note {
        sandbox: Some(granted.clone()),
        ..Note::new(None, "main", Place::of_account("acme", None))
    };
    std::fs::write(
        dir.join("main.toml"),
        link_files::saved::print(&note).unwrap(),
    )
    .unwrap();
    let read = notes_in(&dir).unwrap();
    assert_eq!(read[0].sandbox.as_ref(), Some(&granted));
    let (kept, left_out) = crate::transfer::settle_sandbox(
        read[0].sandbox.as_ref(),
        None,
        Some(&crate::sandbox_file::Sandbox::none()),
        &|_, _, _| None,
    );
    assert_eq!(kept.as_ref(), Some(&granted));
    assert!(left_out.is_empty(), "{left_out:?}");
}

#[test]
fn removing_control_revokes_grants_without_removing_other_data() {
    let fixture = link_test_kit::TempDir::new("revoke-agent");
    let root = fixture.canonicalize().unwrap();
    let settings = root.join("safe");
    let other = root.join("safe/other");
    let data = root.join("homes/main");
    for dir in [&settings, &other, &data] {
        std::fs::create_dir_all(dir).unwrap();
    }
    let grants = settings.join("sandbox.toml");
    let agent = settings.join("agent.toml");
    let others_grants = other.join("sandbox.toml");
    std::fs::write(&grants, "broad old grants").unwrap();
    std::fs::write(&agent, "old agent identity").unwrap();
    std::fs::write(&others_grants, "another agent's grants").unwrap();
    std::fs::write(data.join("conversation"), "kept data").unwrap();
    let controls = [grants.clone(), agent.clone()];
    remove_control_files(&controls).unwrap();
    remove_control_files(&controls).unwrap();
    assert!(!grants.exists() && !agent.exists());
    assert_eq!(
        std::fs::read_to_string(&others_grants).unwrap(),
        "another agent's grants"
    );
    assert_eq!(
        std::fs::read_to_string(data.join("conversation")).unwrap(),
        "kept data"
    );
}

#[test]
fn removing_control_refuses_a_linked_agent_folder() {
    let fixture = link_test_kit::TempDir::new("revoke-linked");
    let root = fixture.canonicalize().unwrap();
    let elsewhere = root.join("other");
    std::fs::create_dir(&elsewhere).unwrap();
    let grants = elsewhere.join("sandbox.toml");
    std::fs::write(&grants, "never removed").unwrap();
    let linked = root.join("agent");
    std::os::unix::fs::symlink(&elsewhere, &linked).unwrap();
    assert!(remove_control_files(&[linked.join("sandbox.toml")]).is_err());
    assert_eq!(std::fs::read_to_string(grants).unwrap(), "never removed");
}

/// A deleted agent's managed folders go, in each root, while another
/// agent's, the roots' shared entries and its work files stay.
#[test]
fn removing_owned_folders_keeps_other_agents_and_work_files() {
    let fixture = link_test_kit::TempDir::new("remove-owned");
    let root = fixture.canonicalize().unwrap();
    let homes = root.join("data/agents");
    let control = root.join("Safe/Agents");
    let work = root.join("Agents/main/home");
    for dir in [
        homes.join("main/harnesses/hermes/.hermes"),
        homes.join("work/harnesses/hermes"),
        control.join("main"),
        control.join("work"),
        control.join("Teams"),
        work.clone(),
    ] {
        std::fs::create_dir_all(dir).unwrap();
    }
    std::fs::write(homes.join("main/harnesses/hermes/.env"), "KEY=1").unwrap();
    std::fs::write(homes.join("main/harnesses/hermes/.hermes/state.db"), "x").unwrap();
    std::fs::write(control.join("main/notes.toml"), "x").unwrap();
    std::fs::write(homes.join("work/harnesses/hermes/.env"), "kept").unwrap();
    std::fs::write(control.join("work/agent.toml"), "kept").unwrap();
    std::fs::write(control.join("Teams/research.toml"), "kept").unwrap();
    std::fs::write(control.join("defaults.toml"), "kept").unwrap();
    std::fs::write(work.join("draft.md"), "kept").unwrap();
    // A link in the agent's folder is removed, never its target.
    std::os::unix::fs::symlink(&work, homes.join("main/harnesses/files")).unwrap();
    let roots = [homes.clone(), control.clone()];
    remove_owned(&roots, "main").unwrap();
    remove_owned(&roots, "main").unwrap();
    assert!(!homes.join("main").exists() && !control.join("main").exists());
    for kept in [
        homes.join("work/harnesses/hermes/.env"),
        control.join("work/agent.toml"),
        control.join("Teams/research.toml"),
        control.join("defaults.toml"),
        work.join("draft.md"),
    ] {
        assert_eq!(
            std::fs::read_to_string(&kept).unwrap(),
            "kept",
            "{}",
            kept.display()
        );
    }
    // No agent's name reaches a root's shared entries.
    for name in ["Teams", "defaults.toml", "..", "main/../work", ""] {
        assert!(remove_owned(&roots, name).is_err(), "{name}");
    }
    assert!(control.join("Teams/research.toml").exists());
}

/// A part of an agent's folder that can't go (here, deeper than a
/// removal walks) is left and named by its path; the rest of it, and
/// its folder in every other root, still go.
#[test]
fn removing_owned_folders_carries_on_past_what_it_leaves() {
    let fixture = link_test_kit::TempDir::new("remove-owned-left");
    let root = fixture.canonicalize().unwrap();
    let homes = root.join("data/agents");
    let control = root.join("Safe/Agents");
    std::fs::create_dir_all(homes.join("main/harnesses")).unwrap();
    // Past what one removal goes to, and what one path may name.
    let deepest = link_files::nofollow::DEEPEST;
    let harnesses = link_files::nofollow::Dir::open(&homes.join("main/harnesses")).unwrap();
    (0..deepest * (deepest + 1)).fold(harnesses, |dir, _| {
        dir.create_folder("d".as_ref(), 0o755).unwrap()
    });
    std::fs::create_dir_all(control.join("main")).unwrap();
    std::fs::write(homes.join("main/harnesses/.env"), "KEY=1").unwrap();
    std::fs::write(control.join("main/agent.toml"), "x").unwrap();
    let left = remove_owned(&[homes.clone(), control.clone()], "main").unwrap();
    assert_eq!(left.len(), 1, "{left:?}");
    let named = left[0].split(": ").next().unwrap();
    assert!(
        Path::new(named).starts_with(homes.join("main")) && Path::new(named).is_dir(),
        "{left:?}"
    );
    assert!(!homes.join("main/harnesses/.env").exists());
    assert!(!control.join("main").exists());
}

/// A root that's a link is refused, and nothing it leads to goes.
#[test]
fn removing_owned_folders_refuses_a_linked_root() {
    let fixture = link_test_kit::TempDir::new("remove-owned-linked");
    let root = fixture.canonicalize().unwrap();
    let elsewhere = root.join("elsewhere");
    std::fs::create_dir_all(elsewhere.join("main")).unwrap();
    std::fs::write(elsewhere.join("main/conversation"), "never removed").unwrap();
    let linked = root.join("homes");
    std::os::unix::fs::symlink(&elsewhere, &linked).unwrap();
    let left = remove_owned(std::slice::from_ref(&linked), "main").unwrap();
    assert_eq!(left.len(), 1, "{left:?}");
    assert!(left[0].starts_with(&linked.join("main").display().to_string()));
    assert_eq!(
        std::fs::read_to_string(elsewhere.join("main/conversation")).unwrap(),
        "never removed"
    );
}

#[test]
fn dates_both_ways() {
    assert_eq!(date(0), "1970-01-01");
    assert_eq!(date(1_790_000_000), "2026-09-21");
    assert_eq!(date(951_782_400), "2000-02-29");
    for at in [0, 951_782_400, 1_790_000_000, 4_102_444_800] {
        assert_eq!(days_from_date(&date(at)), Some(at / 86400), "{at}");
    }
    assert_eq!(days_from_date("2026-13-01"), None);
    assert_eq!(days_from_date("26-09-01"), None);
}

#[test]
fn what_was_left_goes_after_its_days() {
    let dir = link_test_kit::TempDir::new("moved");
    for name in ["main-2026-09-01", "main-2026-09-21", "notes"] {
        std::fs::create_dir_all(dir.join(name)).unwrap();
    }
    let today = days_from_date("2026-10-07").unwrap();
    assert_eq!(
        prune_in(&dir, today, 30, &[]),
        [dir.join("main-2026-09-01")]
    );
    assert_eq!(
        prune_in(&dir, today, 10, &[]),
        [dir.join("main-2026-09-21")]
    );
    assert!(dir.join("notes").exists());
}

/// A copy that never switched goes after a week; one newer stays.
#[test]
fn a_copy_never_switched_goes_after_a_week() {
    let dir = link_test_kit::TempDir::new("staging");
    let now = 1_800_000_000;
    for (id, at) in [
        ("a1b2c3d4e5f6", now - 8 * 86400),
        ("b1b2c3d4e5f6", now - 86400),
    ] {
        std::fs::create_dir_all(dir.join(id).join("files")).unwrap();
        let record = crate::transfer::Record {
            move_id: "0123456789abcdef0123456789abcdef".into(),
            at,
            over: false,
        };
        std::fs::write(
            dir.join(id).join(crate::transfer::RECORD),
            link_files::saved::print_json(&record).unwrap(),
        )
        .unwrap();
    }
    assert_eq!(prune_staging(&dir, now), [dir.join("a1b2c3d4e5f6")]);
    assert!(dir.join("b1b2c3d4e5f6/files").exists());
}

#[test]
fn a_left_folder_knows_its_day() {
    let day = days_from_date("2026-09-21");
    assert_eq!(day_of("main-2026-09-21"), day);
    assert_eq!(day_of("moltbot-2-2026-09-21"), day);
    assert_eq!(day_of("moltbot-2-2026-09-21-3"), day);
    assert_eq!(day_of("2026-09-21"), None);
    assert_eq!(day_of("main"), None);
    assert_eq!(day_of("notes"), None);
}

/// An agent's settings and identity go together or the identity stays:
/// a control file that can't go (here, in a linked folder) is an error
/// that leaves the identity whole, and once its control goes, the
/// identity goes after it.
#[test]
fn removing_control_takes_the_identity_last_or_not_at_all() {
    let fixture = link_test_kit::TempDir::new("remove-control");
    let root = fixture.canonicalize().unwrap();
    let settings_root = root.join("Safe/Agents");
    let identity = root.join("safe/agents/main");
    let elsewhere = root.join("elsewhere");
    for dir in [&identity, &elsewhere] {
        std::fs::create_dir_all(dir).unwrap();
    }
    std::fs::create_dir_all(&settings_root).unwrap();
    std::fs::write(identity.join("identity.toml"), "id").unwrap();
    std::fs::write(elsewhere.join("agent.toml"), "settings").unwrap();
    std::os::unix::fs::symlink(&elsewhere, settings_root.join("main")).unwrap();
    let linked = [settings_root.join("main/agent.toml")];
    assert!(remove_control(&linked, &settings_root, &identity, "main").is_err());
    assert!(
        identity.join("identity.toml").exists(),
        "the identity went while its settings stayed"
    );
    std::fs::remove_file(settings_root.join("main")).unwrap();
    std::fs::create_dir_all(settings_root.join("main")).unwrap();
    std::fs::write(settings_root.join("main/agent.toml"), "settings").unwrap();
    let controls = [settings_root.join("main/agent.toml")];
    let left = remove_control(&controls, &settings_root, &identity, "main").unwrap();
    assert!(left.is_empty(), "{left:?}");
    assert!(!settings_root.join("main").exists() && !identity.exists());
}

/// Coming home, the box says a secret given there stays on the box,
/// never "for when it's back": the agent is already back.
#[test]
fn a_secret_left_on_a_box_coming_home_stays_on_the_box() {
    let secret = link_secret_contract::Listed {
        id: "s1".into(),
        kind: link_secret_contract::SecretKind::Named,
        name: Some("STATUS_TOKEN".into()),
        owner: None,
        sealed: None,
        to: Vec::new(),
        copies: Vec::new(),
        kept: true,
    };
    let said = stays_behind(&secret, "vibe-coder", None);
    assert!(!said.contains("when it's back"), "{said}");
    assert!(said.contains("STATUS_TOKEN stays on this box"), "{said}");
}

/// Agent `work`'s folder in memory with `~/Link` there, and its data and
/// what's put aside on the disk, as when `~/Link` is on a disk of its own:
/// none where this machine's folders are on one file system.
struct Apart {
    link: link_test_kit::TempDir,
    here: link_test_kit::TempDir,
}

impl Apart {
    fn new(name: &str) -> Option<Self> {
        let apart = Self {
            link: link_test_kit::TempDir::in_memory(name),
            here: link_test_kit::TempDir::new(name),
        };
        if !link_test_kit::gate::two_disks(apart.link.path(), apart.here.path()) {
            return None;
        }
        for (path, holds) in [
            (apart.folder().home.join("notes.md"), "ITS WORK"),
            (apart.folder().agent.join("instructions/base.md"), "WHO"),
            (apart.folder().data.join("chats/a/events.jsonl"), "CHAT"),
            (apart.folder().data.join("harnesses/fake/.env"), "KEY"),
        ] {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, holds).unwrap();
        }
        Some(apart)
    }

    fn root(&self) -> PathBuf {
        self.here.path().join("move")
    }

    fn folder(&self) -> link_agent_contract::folder::Folder {
        link_agent_contract::folder::Folder::new(
            &self.link.path().join("work"),
            &self.here.path().join("agents/work"),
            None,
        )
    }

    /// Puts its folders aside, `kept` naming those an earlier try used:
    /// where all of them are.
    fn keep(&self, kept: &mut Vec<String>) -> anyhow::Result<Vec<PathBuf>> {
        let data = self.folder().data;
        let dir = self.link.path().join("work");
        keep_folder(&self.root(), "work", (&dir, &data), &[], kept, &mut |_| {
            Ok(())
        })?;
        Ok(kept.iter().map(|kept| self.root().join(kept)).collect())
    }

    /// The one folder kept holds all that was the agent's, the harness's
    /// home left out, and nothing else is beside it.
    fn kept_whole(&self, kept: &[PathBuf]) {
        let [kept] = kept else {
            panic!("{kept:?}");
        };
        for (path, holds) in [
            ("home/notes.md", "ITS WORK"),
            ("agent/instructions/base.md", "WHO"),
            ("data/chats/a/events.jsonl", "CHAT"),
        ] {
            assert_eq!(std::fs::read_to_string(kept.join(path)).unwrap(), holds);
        }
        assert_eq!(names(kept), ["agent", "data", "home"]);
        assert_eq!(names(&kept.join("data")), ["chats"]);
        assert_eq!(names(&self.root()).len(), 1);
        assert!(!self.folder().home.exists() && !self.folder().agent.exists());
        assert_eq!(names(&self.folder().data), ["harnesses"]);
    }
}

fn names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

/// With `~/Link` on a disk of its own, an agent's folders are put aside
/// all the same.
#[test]
fn a_folder_on_another_disk_is_put_aside() {
    let Some(apart) = Apart::new("aside-disks") else {
        return;
    };
    let kept = apart.keep(&mut Vec::new()).unwrap();
    apart.kept_whole(&kept);
}

/// Wherever putting a folder aside stopped, doing it again finishes it:
/// each part whole at one end or both, whatever a copy had begun.
#[test]
fn putting_aside_goes_on_from_wherever_it_stopped() {
    for stopped in 0..4 {
        let Some(apart) = Apart::new("aside-stopped") else {
            return;
        };
        let mut named = vec!["work-2026-01-02".to_string()];
        let gathering = apart.root().join(&named[0]);
        std::fs::create_dir_all(&gathering).unwrap();
        let home = apart.folder().home;
        let part = gathering.join(link_files::layout::temporary_name());
        match stopped {
            // As its Home was copied.
            0 => {
                std::fs::create_dir_all(&part).unwrap();
                std::fs::write(part.join("notes.md"), "ITS").unwrap();
            }
            // Copied, its Home still where it was.
            1 => {
                std::fs::create_dir_all(gathering.join("home")).unwrap();
                std::fs::write(gathering.join("home/notes.md"), "ITS WORK").unwrap();
            }
            // Its Home going, under a name it never had.
            2 => {
                link_files::moving::move_whole(&home, &gathering.join("home")).unwrap();
                let going = apart.link.path().join("work");
                std::fs::create_dir_all(going.join(link_files::layout::temporary_name())).unwrap();
                let data = apart
                    .folder()
                    .data
                    .join(link_files::layout::temporary_name());
                std::fs::write(&data, "part of a chat").unwrap();
            }
            // All there already.
            _ => {
                apart.keep(&mut named).unwrap();
            }
        }
        let kept = apart.keep(&mut named).unwrap();
        // What was going goes with the rest of its data, after this.
        for left in names(&apart.folder().data) {
            if link_files::layout::is_temporary(&left) {
                std::fs::remove_file(apart.folder().data.join(left)).unwrap();
            }
        }
        apart.kept_whole(&kept);
        assert_eq!(apart.keep(&mut named).unwrap(), kept, "nothing is left");
    }
}

/// An agent that ran between two tries has both its folders kept, never
/// one written over the other.
#[test]
fn what_changed_since_a_stop_is_kept_beside_the_first() {
    let Some(apart) = Apart::new("aside-changed") else {
        return;
    };
    let mut named = vec!["work-2026-01-02".to_string()];
    let first = apart.root().join(&named[0]).join("home/notes.md");
    std::fs::create_dir_all(first.parent().unwrap()).unwrap();
    std::fs::write(&first, "ITS FIRST").unwrap();
    let kept = apart.keep(&mut named).unwrap();
    let holds: Vec<String> = kept
        .iter()
        .map(|kept| std::fs::read_to_string(kept.join("home/notes.md")).unwrap())
        .collect();
    assert_eq!(holds, ["ITS FIRST", "ITS WORK"]);
}
