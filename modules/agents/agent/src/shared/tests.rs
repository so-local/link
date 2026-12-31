//! What members' records and their sandbox together come to, and what a
//! harness left in its folder can't change.

use super::*;

fn member(name: &str, port: u16, proxy: u16) -> Member {
    Member {
        agent: SharedAgent {
            name: name.into(),
            id: format!("{name}0000000000")[..12].to_string(),
            owner: "me@here".into(),
            home: PathBuf::from(format!("/agents/{name}/home")),
            files: PathBuf::from(format!("/agents/{name}/files")),
            agent: None,
            data: None,
            port,
            env: Default::default(),
        },
        confinement: Confinement {
            name: format!("{name}-link"),
            write: vec![PathBuf::from(format!("/agents/{name}/home"))],
            write_dot_files: Vec::new(),
            keep: Vec::new(),
            read: vec![
                PathBuf::from("/bin/lnk-harness"),
                PathBuf::from(format!("/agents/{name}/files")),
            ],
            read_home: false,
            hide: vec![PathBuf::from("/agents")],
            tmp_prefix: None,
            terminal: false,
            commands: link_sandbox_client::Programs::Only(vec![PathBuf::from("/bin/lnk-harness")]),
            developer_tools: false,
            builds: Vec::new(),
            variables: Default::default(),
            values: Default::default(),
            net: Net::Closed,
        },
        reached: Reached {
            dir: PathBuf::from(format!("/net/{name}")),
            port: proxy,
        },
        argv: vec!["/bin/lnk-harness".into(), "serve".into()],
    }
}

/// A harness every agent of is asleep is asked to end, as for any
/// change of its agents: it sweeps what it made first.
#[test]
fn a_harness_nobody_needs_ends_by_itself() {
    let dir = link_test_kit::TempDir::new("shared-asleep");
    let agents = SharedAgents { agents: Vec::new() };
    let file = serve_agents(&dir, "g1", &agents).unwrap();
    let mut child = link_test_kit::env::command("/bin/sh", &dir)
        .args([
            "-c",
            "while [ -e \"$0\" ]; do sleep 0.05; done; echo > \"$1\"",
        ])
        .args([&file, &dir.join("swept")])
        .spawn()
        .unwrap();
    stop(&mut child, &file);
    assert!(dir.join("swept").exists());
}

/// One agent's folder replaced with a link after it started is left out
/// of the shared sandbox alone: its other folders and the other
/// agents' stay.
#[test]
fn one_folder_replaced_with_a_link_is_left_out_alone() {
    let dir = link_test_kit::TempDir::new("shared-linked");
    let agents = dir.join("agents");
    let of = |name: &str| {
        let mut member = member(name, 4100, 4200);
        let home = agents.join(name);
        for folder in ["work", "notes"] {
            std::fs::create_dir_all(home.join(folder)).unwrap();
        }
        member.confinement.write = vec![home.join("work"), home.join("notes")];
        member.confinement.read = vec![home.join("work/new")];
        member.confinement.hide = vec![agents.clone()];
        member.confinement.builds = member.confinement.write.clone();
        member
    };
    let members = BTreeMap::from([("a".into(), of("ada")), ("b".into(), of("bea"))]);
    std::fs::remove_dir(agents.join("ada/work")).unwrap();
    std::os::unix::fs::symlink(&*dir, agents.join("ada/work")).unwrap();
    let confinement = together(&dir, &members, "0123456789abcdef").unwrap();
    for gone in ["ada/work", "ada/work/new"] {
        let gone = agents.join(gone);
        assert!(!confinement.write.contains(&gone) && !confinement.read.contains(&gone));
    }
    for kept in ["ada/notes", "bea/work", "bea/notes"] {
        assert!(confinement.write.contains(&agents.join(kept)), "{kept}");
    }
    assert_eq!(confinement.builds, confinement.write[1..]);
    assert!(confinement.read.contains(&agents.join("bea/work/new")));
}

/// A folder one agent keeps read only that's a link now takes the folder it's
/// in with it, never leaving that one written whole.
#[test]
fn a_kept_folder_replaced_with_a_link_takes_what_holds_it() {
    let dir = link_test_kit::TempDir::new("shared-kept");
    let of = |name: &str| {
        let mut member = member(name, 4100, 4200);
        let app = dir.join(name);
        std::fs::create_dir_all(app.join("bin")).unwrap();
        member.confinement.write = vec![app.clone()];
        member.confinement.keep = vec![app.join("bin")];
        member
    };
    let members = BTreeMap::from([("a".into(), of("ada")), ("b".into(), of("bea"))]);
    std::fs::remove_dir(dir.join("ada/bin")).unwrap();
    std::os::unix::fs::symlink(&*dir, dir.join("ada/bin")).unwrap();
    let confinement = together(&dir, &members, "0123456789abcdef").unwrap();
    assert_eq!(confinement.keep, [dir.join("bea/bin")]);
    assert!(!confinement.write.contains(&dir.join("ada")));
    assert!(confinement.write.contains(&dir.join("bea")));
}

/// A second start configuring waits until the first has joined.
#[test]
fn two_starts_configure_in_turn() {
    let dir = link_test_kit::TempDir::new("shared-configuring");
    let first = configuring(&dir).unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    let waiting = {
        let dir = dir.to_path_buf();
        std::thread::spawn(move || {
            let second = configuring(&dir).unwrap();
            tx.send(()).unwrap();
            drop(second);
        })
    };
    // Still held by the first: the second hasn't got it.
    assert!(rx.recv_timeout(Duration::from_millis(300)).is_err());
    drop(first);
    rx.recv_timeout(Duration::from_secs(30)).unwrap();
    waiting.join().unwrap();
}

/// The shared sandbox holds each member's folders, once, reaches each
/// one's proxy at its own port, and has no network of its own.
#[test]
fn the_sandbox_is_every_members_together() {
    let members = [
        ("ada".to_string(), member("ada", 20000, 20001)),
        ("bea".to_string(), member("bea", 20002, 20003)),
    ]
    .into_iter()
    .collect();
    let shared = together(Path::new("/shared"), &members, "0123456789abcdef").unwrap();
    assert_eq!(shared.name, "shared-0123456789ab");
    for path in ["/shared/home", "/agents/ada/home", "/agents/bea/home"] {
        assert!(shared.write.contains(&PathBuf::from(path)), "{shared:?}");
    }
    let harness = shared
        .read
        .iter()
        .filter(|p| *p == Path::new("/bin/lnk-harness"))
        .count();
    assert_eq!(harness, 1);
    assert_eq!(shared.hide, [PathBuf::from("/agents")]);
    let Net::Reaching { reached, ports } = &shared.net else {
        panic!("{:?}", shared.net)
    };
    assert_eq!(*ports, [20000, 20002].into_iter().collect());
    assert_eq!(
        reached.iter().map(|r| r.port).collect::<Vec<_>>(),
        [20001, 20003]
    );
    assert!(!shared.read_home);
    assert_eq!(
        shared.commands,
        link_sandbox_client::Programs::Only(vec![PathBuf::from("/bin/lnk-harness")]),
        "each member's programs, once"
    );
}

/// What its next sandbox is made from, the locks a start and the
/// owner's harness hold, and its log are out of its reach: it writes
/// a home of its own beside them, and only reads the agents it serves.
#[test]
fn it_never_writes_what_it_is_made_from() {
    let dir = Path::new("/shared");
    let generation = "0123456789abcdef";
    let members = [("ada".to_string(), member("ada", 20000, 20001))]
        .into_iter()
        .collect();
    let shared = together(dir, &members, generation).unwrap();
    let writes = |path: &Path| shared.write.iter().any(|folder| path.starts_with(folder));
    let reads = |path: &Path| shared.read.iter().any(|folder| path.starts_with(folder));
    let record = format!("{}/ada.json", settings::SHARED_RECORDS);
    for kept in [&record, "configure.lock", "serve.lock", "shared.log"] {
        let kept = dir.join(kept);
        assert!(!writes(&kept) && !reads(&kept), "{kept:?}: {shared:?}");
    }
    let served = agents_file(dir, generation);
    assert!(reads(&served) && !writes(&served), "{served:?}: {shared:?}");
    assert!(writes(&dir.join("home/tmp")), "{shared:?}");
}

/// A link the harness left where its temporary folder goes is removed,
/// never followed: the folder it names keeps its mode, and the harness
/// starts.
#[test]
fn a_link_left_in_its_home_is_never_followed() {
    use std::os::unix::fs::PermissionsExt;
    let dir = link_test_kit::TempDir::new("shared-home");
    let mode = |path: &Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(&make_home(&dir).unwrap()), 0o700);
    let owners = dir.join("owners");
    std::fs::create_dir(&owners).unwrap();
    Dir::open_unlinked(&owners)
        .unwrap()
        .set_mode(0o755)
        .unwrap();
    std::fs::remove_dir(dir.join("home/tmp")).unwrap();
    std::os::unix::fs::symlink(&owners, dir.join("home/tmp")).unwrap();
    let tmp = make_home(&dir).unwrap();
    assert!(std::fs::symlink_metadata(&tmp).unwrap().is_dir());
    assert_eq!(mode(&tmp), 0o700);
    assert_eq!(mode(&owners), 0o755);
}

/// A harness that wrote the whole folder may have left a link at any
/// name in it: each is removed, never followed, and the harness's own
/// is made there.
#[test]
fn what_a_harness_left_in_its_folder_is_never_followed() {
    use std::os::unix::fs::PermissionsExt;
    let root = link_test_kit::TempDir::new("shared-left");
    let (dir, owners) = (root.join("shared"), root.join("owners"));
    for folder in [&dir, &owners] {
        std::fs::create_dir(folder).unwrap();
    }
    Dir::open_unlinked(&owners)
        .unwrap()
        .set_mode(0o755)
        .unwrap();
    let ada = member("ada", 20000, 20001);
    let planted = link_files::saved::print_json(&ada).unwrap();
    std::fs::write(owners.join("ada.json"), &planted).unwrap();
    let folders = ["home", "served", settings::SHARED_RECORDS];
    let files = ["configure.lock", "serve.lock", "shared.log"];
    for name in folders {
        std::os::unix::fs::symlink(&owners, dir.join(name)).unwrap();
    }
    for name in files {
        std::os::unix::fs::symlink(owners.join(name), dir.join(name)).unwrap();
    }
    // Nothing is read through one, before anything is made anew.
    assert!(recorded(&dir).map_or(true, |found| found.is_empty()));

    service::leave_shared(&dir, "ada", None);
    drop(configuring(&dir).unwrap());
    record(&dir, "bea", &member("bea", 20002, 20003)).unwrap();
    make_home(&dir).unwrap();
    let agents = SharedAgents { agents: Vec::new() };
    serve_agents(&dir, "0123456789abcdef", &agents).unwrap();
    drop(open_log(&dir).unwrap());
    drop(serving(&dir).unwrap());

    for name in folders {
        assert!(
            std::fs::symlink_metadata(dir.join(name)).unwrap().is_dir(),
            "{name}"
        );
    }
    for name in files {
        assert!(
            std::fs::symlink_metadata(dir.join(name)).unwrap().is_file(),
            "{name}"
        );
    }
    assert_eq!(
        recorded(&dir).unwrap().into_keys().collect::<Vec<_>>(),
        ["bea"]
    );
    let left: Vec<_> = std::fs::read_dir(&owners)
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert_eq!(left, ["ada.json"], "written through a link");
    assert_eq!(
        std::fs::metadata(&owners).unwrap().permissions().mode() & 0o777,
        0o755
    );
}

/// A record a harness left in the folder it once wrote is never one of
/// its members': each is kept where no harness ever wrote.
#[test]
fn a_record_left_where_a_harness_wrote_is_never_read() {
    let dir = link_test_kit::TempDir::new("shared-before");
    let planted = link_files::saved::print_json(&member("ada", 20000, 20001)).unwrap();
    std::fs::create_dir(dir.join("agents")).unwrap();
    std::fs::write(dir.join("agents/ada.json"), planted).unwrap();
    record(&dir, "bea", &member("bea", 20002, 20003)).unwrap();
    assert_eq!(
        recorded(&dir).unwrap().into_keys().collect::<Vec<_>>(),
        ["bea"]
    );
}

/// The same members are the same sandbox; one more, or one served
/// otherwise, is another.
#[test]
fn a_change_of_members_is_a_new_sandbox() {
    let one: BTreeMap<_, _> = [("ada".to_string(), member("ada", 20000, 20001))]
        .into_iter()
        .collect();
    let mut two = one.duplicate();
    assert_eq!(generation(&one), generation(&two));
    two.insert("bea".into(), member("bea", 20002, 20003));
    assert_ne!(generation(&one), generation(&two));
}

/// An owner's `@` never names a systemd template.
#[test]
fn its_service_is_named_by_a_hash_of_the_owner() {
    let (label, unit) = names("me@here");
    assert!(
        !unit.contains('@') && unit.starts_with("lnk-shared-"),
        "{unit}"
    );
    assert!(label.starts_with("link.shared."), "{label}");
}
