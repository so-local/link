use super::*;

struct Machine {
    _dir: link_test_kit::TempDir,
    user: PathBuf,
    hidden: PathBuf,
}

fn machine() -> Machine {
    let dir = link_test_kit::TempDir::new("map");
    let user = dir.join("home");
    let hidden = user.join(".lnk");
    std::fs::create_dir_all(&hidden).unwrap();
    Machine {
        user,
        hidden,
        _dir: dir,
    }
}

fn roots(at: &Machine) -> Roots {
    Roots {
        user_home: at.user.clone(),
        hidden: at.hidden.clone(),
    }
}

/// Each location is found by its own name, and by no name beside it.
#[test]
fn a_location_is_found_by_its_name_alone() {
    for entry in Entry::all() {
        let name = entry.name();
        assert_eq!(Entry::parse(&name).unwrap(), entry);
        for not in [
            format!("{name}."),
            format!("x{name}"),
            name.replace('.', ""),
        ] {
            assert!(Entry::parse(&not).is_err() || not == name, "{not}");
        }
    }
}

/// A map changed by hand, its size and times put back, is read again by a
/// program that runs on.
#[test]
fn a_map_edited_with_its_times_put_back_is_read_again() {
    let at = machine();
    let path = Hidden::Map.at_default(&at.hidden);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    pin(&at.user, &at.hidden).unwrap();
    let map = load_cached(&at.user, &at.hidden).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    let (link, moved) = ("link = \"Link\"", "link = \"Lynk\"");
    assert!(text.contains(link), "{text}");
    link_test_kit::rewrite_unseen(&path, &text.replace(link, moved));
    assert!(load_cached(&at.user, &at.hidden).unwrap() != map);
}

#[test]
fn every_location_is_pinned_once_and_kept_when_a_default_changes() {
    let at = machine();
    pin(&at.user, &at.hidden).unwrap();
    let text = std::fs::read_to_string(Hidden::Map.at(&at.hidden)).unwrap();
    assert!(text.starts_with("schema = 1\nlink = \"Link\"\n"), "{text}");
    assert!(text.contains("\"link.drive\" = \"Drive\""), "{text}");
    assert!(
        text.contains("\"lnk.agent-data\" = \"data/agents\""),
        "{text}"
    );
    assert!(!text.contains("lnk.map"), "{text}");
    // A machine pinned under an older default keeps it.
    let older = text.replace(
        "\"link.drive\" = \"Drive\"",
        "\"link.drive\" = \"Personal\"",
    );
    crate::write_private(&Hidden::Map.at(&at.hidden), older.as_bytes()).unwrap();
    pin(&at.user, &at.hidden).unwrap();
    let map = load(&at.user, &at.hidden).unwrap();
    assert_eq!(
        map.path(Entry::Home(Home::Drive), &roots(&at)),
        at.user.join("Link/Personal")
    );
    assert_eq!(map.relative(Entry::Hidden(Hidden::Agents)), "safe/agents");
}

#[test]
fn set_moves_a_location_its_files_and_what_is_inside_it() {
    let at = machine();
    pin(&at.user, &at.hidden).unwrap();
    let link = at.user.join("Link");
    std::fs::create_dir_all(link.join("Safe/Agents/old")).unwrap();
    let was = set(
        &at.user,
        &at.hidden,
        Entry::Home(Home::Safe),
        &at.user.join("Kept"),
    )
    .unwrap();
    assert_eq!(was, link.join("Safe"));
    assert!(at.user.join("Kept/Agents/old").is_dir());
    assert!(!link.join("Safe").exists());
    let map = load(&at.user, &at.hidden).unwrap();
    assert_eq!(
        map.path(Entry::Home(Home::AgentSettings), &roots(&at)),
        at.user.join("Kept/Agents")
    );
    // The Link folder moves with its locations, which stay relative to it.
    std::fs::create_dir_all(link.join("Drive")).unwrap();
    set(
        &at.user,
        &at.hidden,
        Entry::Link,
        &at.user.join("Documents/Link"),
    )
    .unwrap();
    let map = load(&at.user, &at.hidden).unwrap();
    assert_eq!(map.link.as_deref(), Some("Documents/Link"));
    assert_eq!(
        map.path(Entry::Home(Home::Drive), &roots(&at)),
        at.user.join("Documents/Link/Drive")
    );
    assert_eq!(
        crate::layout::link_in(&at.user, &at.hidden).unwrap(),
        at.user.join("Documents/Link")
    );
}

#[test]
fn set_points_at_files_already_moved_and_refuses_two_copies() {
    let at = machine();
    std::fs::create_dir_all(at.user.join("Link/Drive")).unwrap();
    std::fs::create_dir_all(at.user.join("Elsewhere")).unwrap();
    let to = at.user.join("Elsewhere");
    let refused = set(&at.user, &at.hidden, Entry::Home(Home::Drive), &to).unwrap_err();
    assert!(
        refused.to_string().contains("is there already"),
        "{refused:#}"
    );
    std::fs::remove_dir(at.user.join("Link/Drive")).unwrap();
    set(&at.user, &at.hidden, Entry::Home(Home::Drive), &to).unwrap();
    let map = load(&at.user, &at.hidden).unwrap();
    assert_eq!(map.path(Entry::Home(Home::Drive), &roots(&at)), to);
}

/// Files moved whose new place can't be recorded go back, and where they
/// can't, the error says where they are.
#[test]
fn files_go_back_when_the_map_cannot_say_where_they_went() {
    let at = machine();
    let (was, to) = (at.user.join("Drive"), at.user.join("Moved"));
    std::fs::create_dir(&was).unwrap();
    let failed = moving(&was, &to, || bail!("no room")).unwrap_err();
    assert!(format!("{failed:#}").contains("no room"), "{failed:#}");
    assert!(was.is_dir() && !to.exists());
    let stuck = moving(&was, &to, || {
        std::fs::write(&was, "in the way").unwrap();
        bail!("no room")
    });
    let told = format!("{:#}", stuck.unwrap_err());
    let place = format!("is at {} now", to.display());
    assert!(told.contains(&place) && told.contains("no room"), "{told}");
    assert!(to.is_dir());
}

#[test]
fn reading_refuses_control_outside_a_safe_and_data_inside_one() {
    let at = machine();
    let roots = roots(&at);
    let refused = |entries: &[(&str, &str)]| {
        let mut map = Map::default();
        for (key, value) in entries {
            map.locations.insert(key.to_string(), value.to_string());
        }
        map.check(&roots).unwrap_err().to_string()
    };
    // Control into data, into exec, or anywhere a run reaches.
    assert!(refused(&[("lnk.secrets", "data/secrets.toml")]).contains("control"));
    assert!(refused(&[("lnk.agents", "exec/agents")]).contains("control"));
    assert!(refused(&[("link.agent-settings", "Agents/Settings")]).contains("control"));
    assert!(refused(&[("lnk.agents", "/srv/agents")]).contains("control"));
    // Data into a Safe or exec, and programs out of exec.
    assert!(refused(&[("link.drive", "Safe/Drive")]).contains("data"));
    assert!(refused(&[("lnk.agent-data", "exec/agents/homes")]).contains("data"));
    assert!(refused(&[("lnk.claude-programs", "data/claude")]).contains("programs"));
    // Overlap the defaults don't have.
    assert!(refused(&[("link.drive", "Agents")]).contains("overlap"));
    assert!(refused(&[("link.drive", "Teams/Drive")]).contains("overlap"));
    // Traversal, the map itself and unknown keys.
    assert!(refused(&[("link.drive", "../Drive")]).contains("plain path"));
    assert!(refused(&[("lnk.map", "safe/other.toml")]).contains("never mapped"));
    assert!(refused(&[("link.personal", "Personal")]).contains("isn't a location"));
    let hidden_link = Map {
        link: Some(".lnk/Link".into()),
        ..Map::default()
    };
    assert!(hidden_link.check(&roots).is_err());
    // Data moved elsewhere whole is fine, and so are the defaults.
    let mut map = Map::default();
    map.locations
        .insert("link.drive".into(), "/mnt/disk/Drive".into());
    map.check(&roots).unwrap();
    let mut pinned = Map::default();
    pinned.pin();
    pinned.check(&roots).unwrap();
}

#[test]
fn a_map_newer_than_this_release_is_refused_naming_the_upgrade() {
    let at = machine();
    crate::write_private(&Hidden::Map.at(&at.hidden), b"schema = 2\n").unwrap();
    let refused = load(&at.user, &at.hidden).unwrap_err();
    assert!(
        format!("{refused:#}").contains("lnk upgrade"),
        "{refused:#}"
    );
}

#[test]
fn a_location_reads_its_mapped_path() {
    let at = machine();
    let mut map = Map::default();
    map.pin();
    map.locations
        .insert("lnk.harness-measure-log".into(), "/mnt/measures".into());
    let lock = crate::settings::lock(&Hidden::Map.at_default(&at.hidden)).unwrap();
    write(&lock, &at.user, &at.hidden, &map).unwrap();
    drop(lock);
    assert_eq!(
        Hidden::HarnessMeasureLog.at(&at.hidden),
        PathBuf::from("/mnt/measures")
    );
    assert_eq!(
        Hidden::HarnessMeasureLog.at_default(&at.hidden),
        at.hidden.join("data/measures/measures.jsonl")
    );
    assert_eq!(
        Hidden::Map.at(&at.hidden),
        at.hidden.join("safe/link/map.toml")
    );
}

/// A map that's there and can't be read is never taken for the defaults:
/// a moved location would be looked for, and saved to, where it isn't.
/// Its error is told and not kept, so it's read once it can be. One that
/// isn't there is the defaults.
#[test]
fn a_map_that_cant_be_read_is_never_the_defaults() {
    let at = machine();
    let path = Hidden::Map.at_default(&at.hidden);
    let found = || Hidden::Agents.try_at(&at.hidden);
    let default = Hidden::Agents.at_default(&at.hidden);
    assert_eq!(found().unwrap(), default, "none there");
    // No one can read a folder as a file, root among them.
    std::fs::create_dir_all(&path).unwrap();
    for _ in 0..2 {
        let why = format!("{:#}", found().unwrap_err());
        assert!(why.contains(&path.display().to_string()), "{why}");
    }
    let stopped = std::panic::catch_unwind(|| Hidden::Agents.at(&at.hidden)).unwrap_err();
    let said = stopped.downcast_ref::<String>().expect("why it stopped");
    assert!(said.contains(&path.display().to_string()), "{said}");
    assert_eq!(Hidden::Map.at(&at.hidden), path, "its own place is fixed");
    std::fs::remove_dir(&path).unwrap();
    for bad in ["{{{", "schema = 99\n"] {
        crate::write_private(&path, bad.as_bytes()).unwrap();
        found().unwrap_err();
    }
    crate::write_private(
        &path,
        b"schema = 1\n[locations]\n'lnk.agents' = '/mnt/agents'\n",
    )
    .unwrap();
    assert_eq!(found().unwrap(), PathBuf::from("/mnt/agents"));
    std::fs::remove_file(&path).unwrap();
    assert_eq!(found().unwrap(), default, "gone again");
}

/// A program that keeps running goes on with the last good map, said once
/// with where its Link folder is, and takes up the mended one at once. What
/// answers errors answers them still, and with no good map read it stops.
#[test]
fn a_program_that_keeps_running_goes_on_with_the_last_good_map() {
    static SAID: Mutex<Vec<String>> = Mutex::new(Vec::new());
    go_on(|line| SAID.lock().unwrap().push(line.to_string()));
    let hidden = crate::try_installation_dir().unwrap();
    let home = crate::try_home_dir().unwrap();
    let path = Hidden::Map.at_default(&hidden);
    let write = |agents: &str| {
        let text = format!("schema = 1\nlink = 'Moved'\n[locations]\n'link.agents' = '{agents}'\n");
        crate::write_private(&path, text.as_bytes()).unwrap();
    };
    let warned = || {
        let said = SAID.lock().unwrap();
        let ours = said.iter().filter(|line| line.contains("going on with"));
        ours.cloned().collect::<Vec<_>>()
    };
    write("/mnt/one");
    assert_eq!(Home::Agents.path(), PathBuf::from("/mnt/one"));
    for bad in [
        "{{{",
        "schema = 99\n",
        "schema = 1\n[locations]\n'no.such' = 'x'\n",
    ] {
        crate::write_private(&path, bad.as_bytes()).unwrap();
        for _ in 0..2 {
            assert_eq!(Home::Agents.path(), PathBuf::from("/mnt/one"), "{bad}");
            assert_eq!(
                crate::layout::Root::Home.path(),
                home.join("Moved"),
                "{bad}"
            );
        }
        Home::Agents.try_path().unwrap_err();
    }
    let said = warned();
    assert_eq!(said.len(), 1, "{said:?}");
    let moved = home.join("Moved").display().to_string();
    assert!(
        said[0].contains(&moved) && said[0].contains("map.toml"),
        "{said:?}"
    );
    write("/mnt/two");
    assert_eq!(Home::Agents.path(), PathBuf::from("/mnt/two"));
    crate::write_private(&path, b"{{{").unwrap();
    assert_eq!(Home::Agents.path(), PathBuf::from("/mnt/two"));
    assert_eq!(warned().len(), 2, "said again for another time");
    // Gone after it was there, the usual places aren't what it said.
    std::fs::remove_file(&path).unwrap();
    assert_eq!(Home::Agents.path(), PathBuf::from("/mnt/two"));
    Home::Agents.try_path().unwrap_err();
    write("/mnt/three");
    assert_eq!(Home::Agents.path(), PathBuf::from("/mnt/three"));
    std::fs::remove_file(&path).unwrap();
    // Another machine's folder, whose map it never read well.
    let at = machine();
    crate::write_private(&Hidden::Map.at_default(&at.hidden), b"{{{").unwrap();
    std::panic::catch_unwind(|| Hidden::Agents.at(&at.hidden)).unwrap_err();
}

/// A program that keeps running with another home than the map's, as a
/// sandbox's proxy has its harness's, finds each location as a command
/// does, though the map checked against that home is refused.
#[test]
fn a_program_with_another_home_finds_each_location() {
    go_on(|_| ());
    let hidden = crate::try_home_dir().unwrap().join("Link/other/.lnk");
    std::fs::create_dir_all(&hidden).unwrap();
    load_cached(&crate::try_home_dir().unwrap(), &hidden).unwrap_err();
    assert_eq!(
        Hidden::Agents.at(&hidden),
        Hidden::Agents.at_default(&hidden)
    );
    let path = Hidden::Map.at_default(&hidden);
    let moved = b"schema = 1\n[locations]\n'machine.agents' = '/mnt/agents'\n";
    crate::write_private(&path, moved).unwrap();
    let found = Hidden::Agents.try_at(&hidden).unwrap();
    assert_eq!(Hidden::Agents.at(&hidden), found);
    crate::write_private(&path, b"{{{").unwrap();
    assert_eq!(Hidden::Agents.at(&hidden), found);
}

/// A map missing from a folder others may write is refused: whoever may
/// write there may have taken it away.
#[test]
fn a_map_missing_from_a_folder_others_write_is_refused() {
    use std::os::unix::fs::PermissionsExt;
    let at = machine();
    let path = Hidden::Map.at_default(&at.hidden);
    let folder = path.parent().unwrap();
    std::fs::create_dir_all(folder).unwrap();
    let mode = |mode| std::fs::set_permissions(folder, PermissionsExt::from_mode(mode)).unwrap();
    mode(0o777);
    let err = Hidden::Agents.try_at(&at.hidden).unwrap_err();
    assert!(
        err.chain().any(|e| e.is::<crate::fs::Untrusted>()),
        "{err:#}"
    );
    mode(0o700);
    assert_eq!(
        Hidden::Agents.try_at(&at.hidden).unwrap(),
        Hidden::Agents.at_default(&at.hidden)
    );
}

/// A folder above the installation folder that others write, or a home of
/// another user's that root looks in, as an agent's on a shared box, says
/// nothing of a map that was never there; one that's there is refused.
/// What another user could have taken it from still is.
#[test]
fn a_map_that_isnt_there_needs_no_trust_above_its_installation() {
    use std::os::unix::fs::PermissionsExt;
    const OTHER: u32 = 3_100_001;
    // Whether it's read, with the home and the map's folder owned and
    // moded so, and a map there or none: on a machine of its own each, as
    // a program keeps what it read.
    let reads = |home: (u32, u32), folder: (u32, u32), there: bool| {
        let at = machine();
        let path = Hidden::Map.at_default(&at.hidden);
        crate::create_private_dir(path.parent().unwrap()).unwrap();
        if there {
            crate::write_private(&path, b"schema = 1\n").unwrap();
        }
        let user = at.hidden.parent().unwrap();
        for (dir, (owner, mode)) in [(path.parent().unwrap(), folder), (user, home)] {
            if owner != 0 {
                std::os::unix::fs::chown(dir, Some(owner), None).unwrap();
            }
            std::fs::set_permissions(dir, PermissionsExt::from_mode(mode)).unwrap();
        }
        match Hidden::Agents.try_at(&at.hidden) {
            Ok(path) => {
                assert_eq!(path, Hidden::Agents.at_default(&at.hidden));
                true
            }
            Err(err) => {
                let untrusted = err.chain().any(|e| e.is::<crate::fs::Untrusted>());
                assert!(untrusted, "{err:#}");
                false
            }
        }
    };
    let own = (0, 0o700);
    assert!(reads((0, 0o770), own, false), "a shared folder, no map");
    assert!(!reads((0, 0o770), own, true), "a shared folder, a map");
    assert!(!reads(own, (0, 0o770), false), "its own folder shared");
    if link_test_kit::gate::root() {
        let theirs = (OTHER, 0o700);
        assert!(reads(theirs, own, false), "another's home, no map");
        assert!(reads(theirs, theirs, false), "another's home and folder");
        assert!(!reads(theirs, own, true), "another's home, a map");
        assert!(
            !reads(theirs, (OTHER + 1, 0o700), false),
            "a third's folder"
        );
        assert!(!reads(own, theirs, false), "another's folder in your home");
    }
}

/// Seatbelt answers a look at a hidden file with EPERM, where Linux's
/// sandbox has no such file: both are a map that isn't there. A folder's
/// or file's own modes answer EACCES, which is a map that can't be read.
#[test]
fn a_map_a_sandbox_hides_is_one_that_isnt_there() {
    for (os, hidden) in [
        (libc::ENOENT, true),
        (libc::EPERM, cfg!(target_os = "macos")),
        (libc::EACCES, false),
        (libc::EMFILE, false),
    ] {
        let why = std::io::Error::from_raw_os_error(os);
        assert_eq!(isnt_there(&why), hidden, "{why}");
    }
}

/// A location renamed by a step of the map's schema: an older map's entry
/// under the old name reads as the current one, its path and comment
/// kept, and the map holds only current names. Without the step, the old
/// name is refused as no location.
#[test]
fn a_renamed_location_follows_by_the_maps_step() {
    let at = machine();
    let older = include_str!("../../../tests/fixtures/map-1.toml");
    let renamed = crate::schema::Format::parse(include_str!(
        "../../../tests/fixtures/map-renamed.schema.toml"
    ))
    .unwrap();
    let read = renamed.read_saved::<Map>(older).unwrap();
    read.spec.check(&roots(&at)).unwrap();
    assert_eq!(
        read.spec.entry(Entry::Home(Home::Drive)),
        Some("/srv/files")
    );
    assert!(!read.spec.locations.contains_key("link.documents"));
    assert!(
        read.text
            .contains("# Kept apart, on the larger disk.\n\"link.drive\" = \"/srv/files\""),
        "{}",
        read.text
    );
    let unrenamed = crate::saved::parse::<Map>(older).unwrap();
    let refused = unrenamed.check(&roots(&at)).unwrap_err().to_string();
    assert!(
        refused.contains("\"link.documents\" isn't a location"),
        "{refused}"
    );
}

thread_local! {
    /// How many times this test's thread read a map file.
    pub(super) static READS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

fn reads() -> usize {
    READS.with(std::cell::Cell::get)
}

/// A command resolves dozens of paths in the Link folder, each through the
/// map: it's read and checked once while its file is unchanged, read again
/// when another file replaces it, and a refused one is read at each asking.
#[test]
fn the_link_folder_reads_the_map_once_while_it_is_unchanged() {
    let at = machine();
    let map_file = Hidden::Map.at_default(&at.hidden);
    crate::write_private(&map_file, b"schema = 1\nlink = 'Documents/Link'\n").unwrap();
    let before = reads();
    for _ in 0..50 {
        assert_eq!(
            crate::layout::link_in(&at.user, &at.hidden).unwrap(),
            at.user.join("Documents/Link")
        );
    }
    assert_eq!(reads() - before, 1);
    crate::write_private(&map_file, b"schema = 1\nlink = 'Elsewhere/Link'\n").unwrap();
    assert_eq!(
        crate::layout::link_in(&at.user, &at.hidden).unwrap(),
        at.user.join("Elsewhere/Link")
    );
    assert_eq!(reads() - before, 2);
    crate::write_private(&map_file, b"schema = 1\nlink = '.private/Link'\n").unwrap();
    assert!(crate::layout::link_in(&at.user, &at.hidden).is_err());
    assert!(crate::layout::link_in(&at.user, &at.hidden).is_err());
    assert_eq!(reads() - before, 4);
}

thread_local! {
    /// What [`Map::check`] did on this thread: IDs made and paths looked at
    /// for an overlap.
    pub(super) static STEPS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Every program Link starts checks the map, so checking one takes a few
/// steps a location, never one for each pair of them.
#[test]
fn a_whole_map_is_checked_in_a_few_steps_a_location() {
    let at = machine();
    let mut map = Map::default();
    map.pin();
    let locations = Entry::all().count();
    STEPS.set(0);
    map.check(&roots(&at)).unwrap();
    let steps = STEPS.get();
    assert!(
        steps <= locations * 16,
        "{steps} steps for {locations} locations"
    );
}

/// A home's own user is believed about its missing map by root alone, or
/// by itself: someone else run with that home doesn't take their word.
#[test]
fn another_users_word_on_a_missing_map_is_roots_to_take() {
    let (me, them) = (501, 502);
    assert!(super::believed(0, them).contains(&them));
    assert!(super::believed(me, me).contains(&me));
    assert!(!super::believed(me, them).contains(&them));
}
