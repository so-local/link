use super::*;

#[test]
fn preferences_and_bootstrap_refuse_links_into_data() {
    let home = home("settings-links");
    let hidden = home.join(".lnk");
    let link = home.join("Link");
    let bootstrap = Hidden::Settings.at(&hidden);
    let preferences = Home::Settings.at(&link);
    link_files::create_private_dir(bootstrap.parent().unwrap()).unwrap();
    link_files::create_private_dir(preferences.parent().unwrap()).unwrap();
    if !link_test_kit::gate::settings(&bootstrap) {
        return;
    }
    let data = home.join("untrusted.toml");
    link_files::write_private(&data, b"").unwrap();
    std::os::unix::fs::symlink(&data, &preferences).unwrap();
    assert!(Settings::load_at(&hidden, &link).is_err());
    std::fs::remove_file(&preferences).unwrap();
    std::os::unix::fs::symlink(&data, &bootstrap).unwrap();
    assert!(Settings::load_at(&hidden, &link).is_err());
}

#[test]
fn a_folder_can_be_created_after_startup_prepares_its_safe() {
    let fixture = link_test_kit::TempDir::new("prepared-home");
    let user = fixture.canonicalize().unwrap();
    let hidden = user.join(".lnk");
    let home = Folder::Home.default_in(&user);
    link_files::layout::prepare_at(&hidden, &home).unwrap();
    assert_eq!(make_new_in(&user, &hidden).unwrap(), home);
    assert!(Home::Marker.at(&home).is_file());
    assert!(make_new_in(&user, &hidden).is_err());
}

#[test]
fn preparing_a_safe_never_adopts_existing_user_data() {
    let fixture = link_test_kit::TempDir::new("existing-home");
    let user = fixture.canonicalize().unwrap();
    let hidden = user.join(".lnk");
    let home = Folder::Home.default_in(&user);
    std::fs::create_dir(&home).unwrap();
    link_files::layout::prepare_at(&hidden, &home).unwrap();
    std::fs::write(home.join("notes"), "mine").unwrap();
    assert!(make_new_in(&user, &hidden).is_err());
    assert!(!Home::Marker.at(&home).exists());
    assert_eq!(std::fs::read_to_string(home.join("notes")).unwrap(), "mine");
}

/// The ID in folder `dir`'s marker, if it has one.
fn marker_id(dir: &Path) -> Option<String> {
    link_files::layout::read_marker(dir)
        .unwrap()
        .map(|marker| marker.id)
}

fn home(name: &str) -> link_test_kit::TempDir {
    link_test_kit::TempDir::new(name)
}

#[test]
fn a_fresh_machine_uses_link_in_the_home_folder_and_marks_it_once_made() {
    let home = home("fresh");
    assert_eq!(
        find_in(&home, &home.join(".lnk")).unwrap(),
        Found::Here(home.join("Link"))
    );
    assert_eq!(
        Settings::load_in(&home, &home.join(".lnk")).unwrap(),
        Settings::default()
    );
    std::fs::create_dir(home.join("Link")).unwrap();
    assert_eq!(
        find_in(&home, &home.join(".lnk")).unwrap(),
        Found::Here(home.join("Link"))
    );
    let id = marker_id(&home.join("Link")).unwrap();
    assert_eq!(
        Settings::load_in(&home, &home.join(".lnk")).unwrap().id,
        Some(id)
    );
}

#[test]
fn many_commands_finding_a_fresh_folder_at_once_agree_on_its_marker() {
    let home = home("at-once");
    std::fs::create_dir(home.join("Link")).unwrap();
    let found: Vec<Found> = std::thread::scope(|scope| {
        let finds: Vec<_> = (0..16)
            .map(|_| scope.spawn(|| find_in(&home, &home.join(".lnk")).unwrap()))
            .collect();
        finds.into_iter().map(|find| find.join().unwrap()).collect()
    });
    assert!(found.iter().all(|f| *f == Found::Here(home.join("Link"))));
    let id = marker_id(&home.join("Link")).unwrap();
    assert_eq!(
        Settings::load_in(&home, &home.join(".lnk")).unwrap().id,
        Some(id)
    );
    assert_eq!(
        find_in(&home, &home.join(".lnk")).unwrap(),
        Found::Here(home.join("Link"))
    );
    let names: Vec<_> = std::fs::read_dir(home.join("Link")).unwrap().collect();
    assert_eq!(names.len(), 1, "only the marker: {names:?}");
}

/// A Link folder moved under a folder others may write is refused for
/// that folder, as untrusted, never said to have no marker, which is
/// there: the cause the next command would say anyway.
#[test]
fn pointing_through_a_folder_others_write_says_so_not_that_no_marker_is_there() {
    use std::os::unix::fs::PermissionsExt;
    let home = home("shared-parent");
    std::fs::create_dir(home.join("Link")).unwrap();
    find_in(&home, &home.join(".lnk")).unwrap();
    if !link_test_kit::gate::settings(&Home::Marker.at(&home.join("Link"))) {
        return;
    }
    let shared = home.join("Roomier");
    std::fs::create_dir(&shared).unwrap();
    // Group-writable: a folder others write.
    let mode = std::fs::metadata(&shared).unwrap().permissions().mode();
    std::fs::set_permissions(&shared, std::fs::Permissions::from_mode(mode | 0o020)).unwrap();
    std::fs::rename(home.join("Link"), shared.join("Link")).unwrap();
    let refused = point_in(&home, &home.join(".lnk"), &shared.join("Link")).unwrap_err();
    let said = format!("{refused:#}");
    assert!(!said.contains("isn't a Link folder"), "{said}");
    assert!(
        refused
            .chain()
            .any(|e| e.downcast_ref::<link_files::fs::Untrusted>().is_some()),
        "{said}"
    );
    std::fs::set_permissions(&shared, std::fs::Permissions::from_mode(mode & !0o022)).unwrap();
    point_in(&home, &home.join(".lnk"), &shared.join("Link")).unwrap();
}

/// A move whose folder can't be used where it went is undone: the folder
/// and the map are as they were.
#[test]
fn a_move_that_fails_once_the_folder_moved_puts_it_back() {
    use std::os::unix::fs::PermissionsExt;
    let home = home("move-back");
    let machine = home.join(".lnk");
    std::fs::create_dir(home.join("Link")).unwrap();
    need_in(&home, &machine).unwrap();
    std::fs::write(home.join("Link/note"), "mine").unwrap();
    if !link_test_kit::gate::settings(&Home::Marker.at(&home.join("Link"))) {
        return;
    }
    let shared = home.join("Roomier");
    std::fs::create_dir(&shared).unwrap();
    // Group-writable: a folder others write.
    let mode = std::fs::metadata(&shared).unwrap().permissions().mode();
    std::fs::set_permissions(&shared, std::fs::Permissions::from_mode(mode | 0o020)).unwrap();
    let map = std::fs::read(machine.join("safe/link/map.toml")).unwrap();
    move_in(&home, &machine, &shared.join("Link")).unwrap_err();
    assert!(home.join("Link/note").is_file());
    assert!(!shared.join("Link").exists());
    assert_eq!(
        std::fs::read(machine.join("safe/link/map.toml")).unwrap(),
        map
    );
    move_in(&home, &machine, &home.join("Documents/Link")).unwrap();
    assert!(home.join("Documents/Link/note").is_file());
}

#[test]
fn a_moved_folder_is_lost_until_pointed_at_then_found_by_its_relative_place() {
    let home = home("moved");
    std::fs::create_dir(home.join("Link")).unwrap();
    find_in(&home, &home.join(".lnk")).unwrap();
    std::fs::create_dir(home.join("Documents")).unwrap();
    std::fs::rename(home.join("Link"), home.join("Documents/Link")).unwrap();
    assert_eq!(
        find_in(&home, &home.join(".lnk")).unwrap(),
        Found::Lost(home.join("Link"))
    );
    point_in(&home, &home.join(".lnk"), &home.join("Documents/Link")).unwrap();
    let map = std::fs::read_to_string(home.join(".lnk/safe/link/map.toml")).unwrap();
    assert!(map.contains("link = \"Documents/Link\""), "{map}");
    assert!(!map.contains(home.to_str().unwrap()), "{map}");
    assert_eq!(
        find_in(&home, &home.join(".lnk")).unwrap(),
        Found::Here(home.join("Documents/Link"))
    );
}

#[test]
fn a_new_folder_replaces_a_lost_one_but_never_what_is_there() {
    let home = home("new");
    std::fs::create_dir(home.join("Link")).unwrap();
    find_in(&home, &home.join(".lnk")).unwrap();
    assert!(make_new_in(&home, &home.join(".lnk")).is_err());
    std::fs::rename(home.join("Link"), home.join("Gone")).unwrap();
    assert!(matches!(
        find_in(&home, &home.join(".lnk")).unwrap(),
        Found::Lost(_)
    ));
    // An empty folder at the default place is nothing of anyone's.
    std::fs::create_dir(home.join("Link")).unwrap();
    make_new_in(&home, &home.join(".lnk")).unwrap();
    assert_eq!(
        find_in(&home, &home.join(".lnk")).unwrap(),
        Found::Here(home.join("Link"))
    );
}

/// After an uninstall kept `~/.lnk` and `~/Link` was emptied, every
/// command said the folder had moved. An
/// emptied Link folder where the machine expects it is marked again,
/// with no question, and the machine remembers the new mark.
#[test]
fn an_emptied_link_folder_is_marked_again_without_asking() {
    let home = home("emptied");
    let hidden = home.join(".lnk");
    std::fs::create_dir(home.join("Link")).unwrap();
    need_in(&home, &hidden).unwrap();
    std::fs::remove_dir_all(home.join("Link/Safe")).unwrap();
    assert_eq!(
        inspect_in(&home, &hidden).unwrap(),
        Found::Here(home.join("Link"))
    );
    assert_eq!(need_in(&home, &hidden).unwrap(), home.join("Link"));
    assert_eq!(
        Settings::load_in(&home, &hidden).unwrap().id,
        marker_id(&home.join("Link"))
    );
}

/// A person who answers where their folder went names it: Link takes
/// the folder they name, marked or not, and is found there after.
#[test]
fn pointing_at_an_unmarked_folder_makes_it_the_link_folder() {
    let home = home("adopt");
    let hidden = home.join(".lnk");
    std::fs::create_dir(home.join("Link")).unwrap();
    need_in(&home, &hidden).unwrap();
    std::fs::remove_dir_all(home.join("Link")).unwrap();
    std::fs::create_dir_all(home.join("Work/Link")).unwrap();
    std::fs::write(home.join("Work/Link/notes.txt"), "mine").unwrap();
    point_in(&home, &hidden, &home.join("Work/Link")).unwrap();
    assert_eq!(
        find_in(&home, &hidden).unwrap(),
        Found::Here(home.join("Work/Link"))
    );
    assert_eq!(
        std::fs::read_to_string(home.join("Work/Link/notes.txt")).unwrap(),
        "mine"
    );
}

/// A marker Link can't read is that reason, never a folder that moved.
#[test]
fn an_unreadable_marker_says_why_rather_than_that_the_folder_moved() {
    let home = home("garbled");
    let hidden = home.join(".lnk");
    std::fs::create_dir(home.join("Link")).unwrap();
    need_in(&home, &hidden).unwrap();
    let marker = Home::Marker.at(&home.join("Link"));
    link_files::write_private(&marker, b"not a marker").unwrap();
    let err = inspect_in(&home, &hidden).unwrap_err();
    assert!(
        format!("{err:#}").contains("folder.toml"),
        "the error doesn't name the marker: {err:#}"
    );
}

/// A moved folder's text files name where they are now, whole names only,
/// keeping their permissions; a file that isn't text is left.
#[test]
fn a_moved_folders_files_name_its_new_place() {
    use std::os::unix::fs::PermissionsExt;
    let home = home("rewrite");
    let was = home.join("Link");
    let now = home.join("Documents/Link");
    let dir = Hidden::Agents
        .at(&home.join(".lnk"))
        .join("main/harnesses/otter/.otter");
    std::fs::create_dir_all(dir.join("sessions")).unwrap();
    let text = format!(
        "{{\"workspace\":\"{w}/Agents/main/home/workspace\",\"old\":\"{w}-old\"}}",
        w = was.display()
    );
    std::fs::write(dir.join("otter.json"), &text).unwrap();
    std::fs::set_permissions(
        dir.join("otter.json"),
        std::fs::Permissions::from_mode(0o640),
    )
    .unwrap();
    std::fs::write(
        dir.join("sessions/one.jsonl"),
        format!("{}\n", was.display()),
    )
    .unwrap();
    let binary = [0xffu8, 0xfe, 0x00];
    std::fs::write(dir.join("state.bin"), binary).unwrap();
    // A database and its log read as text, the path in them: skipped by
    // the header, not by failing to decode.
    let db = format!("SQLite format 3\0{}", was.display());
    std::fs::write(dir.join("state.db"), &db).unwrap();
    std::fs::write(dir.join("state.db-wal"), was.display().to_string()).unwrap();
    assert!(is_database(&dir.join("state.db-wal")));
    assert!(!is_database(&dir.join("otter.json")));
    assert_eq!(rewrite_tree(&dir, &was, &now).unwrap(), 2);
    let rewritten = std::fs::read_to_string(dir.join("otter.json")).unwrap();
    assert!(
        rewritten.contains(&format!("\"{}/Agents/main", now.display())),
        "{rewritten}"
    );
    assert!(
        rewritten.contains(&format!("\"{}-old\"", was.display())),
        "{rewritten}"
    );
    let mode = std::fs::metadata(dir.join("otter.json"))
        .unwrap()
        .permissions()
        .mode();
    assert_eq!(mode & 0o777, 0o640);
    assert_eq!(std::fs::read(dir.join("state.bin")).unwrap(), binary);
    assert_eq!(std::fs::read_to_string(dir.join("state.db")).unwrap(), db);
    assert_eq!(rewrite_tree(&now, &was, &now).unwrap(), 0);
}

/// A home that came from another machine names where it is here: each
/// absolute path ending in its layout's tail, whatever was before it.
#[test]
fn an_arrived_homes_paths_name_where_it_is() {
    let tail = format!("/{}/main/harnesses/otter", Hidden::AgentData.relative());
    for (text, want) in [
        (
            r#"{"w":"/home/ada/.lnk/data/agents/main/harnesses/otter/.otter/w"}"#,
            r#"{"w":"/N/.otter/w"}"#,
        ),
        (
            "cwd=/Users/b/Documents/.lnk/data/agents/main/harnesses/otter\n",
            "cwd=/N\n",
        ),
        (
            "/x/state/agents/main/harnesses/otter-old",
            "/x/state/agents/main/harnesses/otter-old",
        ),
        (
            "notes Agents/main/Harnesses/otter",
            "notes Agents/main/Harnesses/otter",
        ),
    ] {
        assert_eq!(replace_arrived(text, &tail, "/N"), want, "{text}");
    }
}

#[test]
fn output_is_a_table_of_the_settings_kept_only_when_set() {
    use link_format::look::{Choice, Symbols};
    let s: Settings = toml::from_str("[output]\nsymbols = \"plain\"\ncolor = \"never\"\n").unwrap();
    assert_eq!(
        (s.output.symbols, s.output.color),
        (Symbols::Plain, Choice::Never)
    );
    assert!(
        !toml::to_string(&Settings::default())
            .unwrap()
            .contains("output")
    );
    assert!(toml::from_str::<Settings>("[output]\ncolour = \"never\"\n").is_err());
}

#[test]
fn preferences_follow_home_while_the_locator_stays_hidden() {
    use link_format::look::Choice;
    let temp = link_test_kit::TempDir::new("home-preferences");
    let user = temp.canonicalize().unwrap();
    let hidden = user.join(".lnk");
    let mut settings = Settings::default();
    settings.output.color = Choice::Never;
    settings.save_in(&user, &hidden).unwrap();
    find_in(&user, &hidden).unwrap();
    let bootstrap = std::fs::read_to_string(Hidden::Settings.at(&hidden)).unwrap();
    assert!(!bootstrap.contains("output"), "{bootstrap}");
    assert!(Home::Settings.at(&user.join("Link")).is_file());
    let destination = user.join("Documents/Link");
    std::fs::create_dir_all(destination.parent().unwrap()).unwrap();
    std::fs::rename(user.join("Link"), &destination).unwrap();
    point_in(&user, &hidden, &destination).unwrap();
    assert_eq!(
        Settings::load_in(&user, &hidden).unwrap().output.color,
        Choice::Never
    );
    assert!(!user.join("Link").exists());
}

#[test]
fn inspection_is_read_only_and_first_need_marks_a_rediscoverable_home() {
    let user = home("first-needed-state");
    let machine = user.join(".lnk");
    if !link_test_kit::gate::settings(&Hidden::Settings.at(&machine)) {
        return;
    }
    let dir = user.join("Link");
    assert_eq!(
        inspect_in(&user, &machine).unwrap(),
        Found::Here(dir.clone())
    );
    assert!(!dir.exists());
    assert!(!machine.exists());
    assert_eq!(need_in(&user, &machine).unwrap(), dir);
    let marker = marker_id(&dir).unwrap();
    assert_eq!(
        Settings::load_in(&user, &machine).unwrap().id,
        Some(marker.clone())
    );
    assert!(Home::Safe.at(&dir).is_dir());
    std::fs::remove_file(Hidden::Settings.at(&machine)).unwrap();
    assert_eq!(
        inspect_in(&user, &machine).unwrap(),
        Found::Here(dir.clone())
    );
    assert!(!Hidden::Settings.at(&machine).exists());
    assert_eq!(need_in(&user, &machine).unwrap(), dir);
    assert_eq!(Settings::load_in(&user, &machine).unwrap().id, Some(marker));
    std::fs::rename(&dir, user.join("Moved")).unwrap();
    assert!(need_in(&user, &machine).is_err());
    assert!(!dir.exists());
}

/// Pointing a text at a folder's new place again changes nothing, though
/// the new place is in the old one.
#[test]
fn a_path_already_moved_stays() {
    let moved = replace_paths("\"/h/Link/Drive\" /h/Linked", "/h/Link", "/h/Link/Old");
    assert_eq!(moved, "\"/h/Link/Old/Drive\" /h/Linked");
    assert_eq!(replace_paths(&moved, "/h/Link", "/h/Link/Old"), moved);
}

#[test]
fn settings_too_long_to_read_never_replace_those_there() {
    let home = home("too-long");
    let hidden = home.join(".lnk");
    let mut settings = Settings::load_in(&home, &hidden).unwrap();
    settings.save_in(&home, &hidden).unwrap();
    let before = std::fs::read(Settings::path_in(&hidden).unwrap()).unwrap();
    settings.moving.push(Moving {
        location: "link".into(),
        from: "/a".into(),
        to: "/b".into(),
        left: vec!["\u{1}".repeat(12_000).into()],
    });
    let said = settings.save_in(&home, &hidden).unwrap_err().to_string();
    assert!(said.contains("so it's as it was"), "{said}");
    assert_eq!(
        std::fs::read(Settings::path_in(&hidden).unwrap()).unwrap(),
        before,
        "the settings there were replaced"
    );
}
