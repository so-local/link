//! Startup and failure reporting must not recreate a moved Link folder.

use std::path::{Path, PathBuf};
use std::process::{Output, Stdio};

mod bad_map;

/// `lnk`, built with every module `modules` run and what each needs.
/// One missing would be installed from this checkout as the test runs,
/// a build inside the test racing the other tests in the shared build
/// folder: a missing program fails the test here instead, naming the
/// build that makes it.
fn lnk(modules: &[&str]) -> PathBuf {
    use link_test_kit::programs::{BUILD, require};
    let programs = link_test_kit::programs();
    let registry = &crate::registry::REGISTRY;
    for module in link_component::required_programs(registry, modules).unwrap() {
        require(&programs.join(&registry[module].component.program), BUILD);
    }
    require(&programs.join("lnk"), BUILD).to_path_buf()
}

fn run(home: &Path, args: &[&str]) -> Output {
    run_with(home, &[], args)
}

/// [`run`], with `modules` built ([`lnk`]).
fn run_with(home: &Path, modules: &[&str], args: &[&str]) -> Output {
    link_test_kit::env::command(lnk(modules), home)
        .args(args)
        .stdin(Stdio::null())
        .output()
        .unwrap()
}

fn said(output: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

#[test]
fn a_refused_command_keeps_a_moved_folder_absent_until_it_is_selected() {
    let home = link_test_kit::TempDir::new("folder-relocation");
    let created = run(&home, &["location", "create"]);
    assert!(created.status.success(), "{}", said(&created));
    let original = home.join("Link");
    let settings = original.join("Safe/Agents/work");
    std::fs::create_dir_all(&settings).unwrap();
    std::fs::write(settings.join("agent.toml"), "harness = 'mini'\n").unwrap();
    let moved = home.join("moved");
    std::fs::rename(&original, &moved).unwrap();
    let refused = run(&home, &["up"]);
    assert!(!refused.status.success());
    assert!(
        said(&refused).contains("lnk location set link"),
        "{}",
        said(&refused)
    );
    assert!(
        !original.exists(),
        "failure reporting recreated the lost folder"
    );
    let machine = link_files::layout::Hidden::Settings.at_default(&home.join(".lnk"));
    let saved = std::fs::read(&machine).unwrap();
    std::fs::write(&machine, "not = [valid TOML").unwrap();
    let failed = run(&home, &["up"]);
    assert!(!failed.status.success());
    assert!(!original.exists(), "a bug record recreated the lost folder");
    std::fs::write(&machine, &saved).unwrap();
    let selected = run(&home, &["location", "set", "link", moved.to_str().unwrap()]);
    assert!(selected.status.success(), "{}", said(&selected));
    assert!(!original.exists());
    assert_eq!(
        std::fs::read_to_string(moved.join("Safe/Agents/work/agent.toml")).unwrap(),
        "harness = 'mini'\n"
    );
    std::fs::write(&machine, "not = [valid TOML").unwrap();
    let refused = run(&home, &["up"]);
    assert!(!refused.status.success());
    assert!(
        std::fs::read_dir(link_files::layout::Hidden::Logs.in_home(&home))
            .unwrap()
            .any(|entry| {
                entry
                    .unwrap()
                    .path()
                    .extension()
                    .is_some_and(|ext| ext == "json")
            }),
        "failure records are kept in the machine's folder, whatever the Link folder"
    );
}

#[test]
fn a_migration_with_no_install_preserves_the_home_and_creates_no_agent() {
    let home = link_test_kit::TempDir::new("migration-no-install");
    let document = home.join("kept.txt");
    std::fs::write(&document, "original bytes").unwrap();
    // `lnk agent migrate` looks for an install of each harness it
    // migrates, all of them among the harnesses Link lists.
    let harnesses = crate::registry::REGISTRY
        .values()
        .filter(|d| d.component.kind == link_component::Kind::Harness)
        .map(|d| d.component.id.as_str());
    let modules: Vec<&str> = std::iter::once("agent").chain(harnesses).collect();
    let refused = run_with(&home, &modules, &["agent", "migrate", "--yes"]);
    assert!(!refused.status.success());
    assert!(
        said(&refused).contains("Found no install"),
        "{}",
        said(&refused)
    );
    assert_eq!(std::fs::read(document).unwrap(), b"original bytes");
    assert!(!home.join("Link").exists(), "refusal created a Link folder");
    assert!(
        !home.join(".lnk/safe/agents/journal").exists(),
        "refusal began a migration journal"
    );
}

#[test]
fn inspecting_a_spec_creates_neither_control_state_nor_a_link_folder() {
    for existing in [false, true] {
        let home = link_test_kit::TempDir::new("spec-first-need");
        if existing {
            std::fs::create_dir(home.join("Link")).unwrap();
            std::fs::write(home.join("Link/kept.txt"), "user bytes").unwrap();
        }
        for args in [
            &["sandbox", "spec", "show"][..],
            &[
                "sandbox",
                "spec",
                "show",
                "--spec.name",
                "first-need",
                "--spec.version",
                "1",
            ][..],
        ] {
            let output = run_with(&home, &["sandbox"], args);
            assert!(output.status.success(), "{}", said(&output));
            assert!(
                !home.join(".lnk").exists(),
                "inspection created machine state"
            );
            assert!(
                !home.join("Link/Safe").exists(),
                "inspection created control state"
            );
            if !existing {
                assert!(!home.join("Link").exists());
            } else {
                assert_eq!(
                    std::fs::read(home.join("Link/kept.txt")).unwrap(),
                    b"user bytes"
                );
            }
        }
    }
}

/// `lnk location set link ~/Link` once said "link is ~/Link" and the next
/// command said the folder was lost. Setting the
/// Link folder to a folder of the person's, marked or not, leaves Link
/// working there, and every Next the refusal names gets there.
#[test]
fn setting_the_link_folder_where_it_already_is_leaves_link_working() {
    let home = link_test_kit::TempDir::new("set-where-it-is");
    let created = run(&home, &["location", "create"]);
    assert!(created.status.success(), "{}", said(&created));
    let link = home.join("Link");
    std::fs::remove_dir_all(&link).unwrap();
    std::fs::create_dir_all(link.join("Projects")).unwrap();
    let lost = run(&home, &["module", "list"]);
    assert!(!lost.status.success(), "{}", said(&lost));
    for next in ["lnk location create", "lnk location set link"] {
        assert!(said(&lost).contains(next), "no {next} in {}", said(&lost));
    }
    let set = run(&home, &["location", "set", "link", link.to_str().unwrap()]);
    assert!(set.status.success(), "{}", said(&set));
    let after = run(&home, &["module", "list"]);
    assert!(after.status.success(), "{}", said(&after));
    assert!(link.join("Projects").is_dir());
}

/// One agent's folder never decides the others': a move points every file
/// it can reach at the new place, names what it can't, and fails; the
/// same command again finishes the work once that can be reached, and
/// says it's done only then.
#[test]
fn a_move_goes_on_past_an_agents_folder_it_cannot_reach_and_can_be_finished() {
    let home = link_test_kit::TempDir::new("location-past");
    let created = run(&home, &["location", "create"]);
    assert!(created.status.success(), "{}", said(&created));
    let (was, now) = (home.join("Link"), home.join("Moved"));
    let agents = was.join(link_files::layout::Home::Agents.relative());
    let names = format!("{}/Drive", was.display());
    // As deep as a dependency's folder gets, and deeper than any does.
    let (deep, deepest) = (["d"; 40].join("/"), ["d"; 300].join("/"));
    let agent = |name: &str| agents.join(name);
    for (name, below) in [("a", "x"), ("b", deep.as_str()), ("c", "x")] {
        std::fs::create_dir_all(agent(name).join(below)).unwrap();
        std::fs::write(agent(name).join(below).join("state.json"), &names).unwrap();
    }
    std::fs::create_dir_all(agent("b").join("deeper").join(&deepest)).unwrap();
    std::fs::write(
        agent("b").join("deeper").join(&deepest).join("late.json"),
        &names,
    )
    .unwrap();
    // A path typed with a slash at its end is the same place.
    let slashed = format!("{}/", now.display());
    let moved = run(&home, &["location", "set", "link", &slashed]);
    let agents = now.join(link_files::layout::Home::Agents.relative());
    let read = |path: &str| std::fs::read_to_string(agents.join(path)).unwrap();
    let there = format!("{}/Drive", now.display());
    for path in ["a/x", &format!("b/{deep}"), "c/x"] {
        assert_eq!(
            read(&format!("{path}/state.json")),
            there,
            "{path}: {}",
            said(&moved)
        );
    }
    let told = said(&moved);
    assert!(!moved.status.success(), "{told}");
    assert!(told.contains("Agents/b/deeper/d/d"), "{told}");
    let args = ["location", "set", "link", now.to_str().unwrap()];
    assert!(told.contains("lnk location set link"), "{told}");
    let still = run(&home, &args);
    assert!(!still.status.success(), "{}", said(&still));
    // Moved to where it can be reached, the same command finishes.
    std::fs::rename(
        agents.join("b/deeper").join(&deepest),
        agents.join("b/shallow"),
    )
    .unwrap();
    std::fs::remove_dir_all(agents.join("b/deeper")).unwrap();
    let finished = run(&home, &args);
    assert!(finished.status.success(), "{}", said(&finished));
    assert_eq!(read("b/shallow/late.json"), there);
    // Any other location's move points the same files at it.
    std::fs::write(agents.join("a/own"), agents.join("a").to_str().unwrap()).unwrap();
    let people = now.join("People");
    let key = link_files::layout::map::Entry::Home(link_files::layout::Home::Agents).name();
    let moved = run(&home, &["location", "set", &key, people.to_str().unwrap()]);
    assert!(moved.status.success(), "{}", said(&moved));
    assert_eq!(
        std::fs::read_to_string(people.join("a/own")).unwrap(),
        people.join("a").to_str().unwrap()
    );
}

/// A file one move left and the next one too is pointed through both, in
/// the order they were made, whichever location was set first and whichever
/// finishes them. A path another file was given since stays, though a
/// location used to be there.
#[test]
fn moves_left_unfinished_are_made_in_order_and_only_where_they_were_left() {
    use link_files::layout::{Home, map::Entry};
    let agents_key = Entry::Home(Home::Agents).name();
    for link_first in [false, true] {
        let home = link_test_kit::TempDir::new("location-two-moves");
        let created = run(&home, &["location", "create"]);
        assert!(created.status.success(), "{}", said(&created));
        let (was, now) = (home.join("Link"), home.join("B"));
        let agents = was.join(Home::Agents.relative());
        let deepest = agents.join("b/deeper").join(["d"; 300].join("/"));
        std::fs::create_dir_all(&deepest).unwrap();
        std::fs::create_dir_all(agents.join("a")).unwrap();
        std::fs::write(deepest.join("late"), agents.join("a/x").to_str().unwrap()).unwrap();
        let set =
            |key: &str, to: &Path| run(&home, &["location", "set", key, to.to_str().unwrap()]);
        let (first, second) = match link_first {
            true => (set("link", &now), set(&agents_key, &now.join("People"))),
            false => (set(&agents_key, &was.join("People")), set("link", &now)),
        };
        assert!(!first.status.success(), "{}", said(&first));
        assert!(!second.status.success(), "{}", said(&second));
        // The old place is used again, and an agent told of it.
        let project = was.join("project");
        std::fs::create_dir_all(&project).unwrap();
        let people = now.join("People");
        std::fs::write(people.join("a/own"), project.to_str().unwrap()).unwrap();
        let deeper = people.join("b/deeper");
        std::fs::rename(deeper.join(["d"; 300].join("/")), people.join("b/shallow")).unwrap();
        std::fs::remove_dir_all(&deeper).unwrap();
        let finished = match link_first {
            true => set("link", &now),
            false => set(&agents_key, &people),
        };
        assert!(finished.status.success(), "{}", said(&finished));
        let read = |path: &str| std::fs::read_to_string(people.join(path)).unwrap();
        assert_eq!(
            read("b/shallow/late"),
            people.join("a/x").to_str().unwrap(),
            "link first: {link_first}"
        );
        assert_eq!(read("a/own"), project.to_str().unwrap());
        // Nothing is left to do to a file made from now on.
        std::fs::write(people.join("b/new"), project.to_str().unwrap()).unwrap();
        let again = set(&agents_key, &now.join("Folk"));
        assert!(again.status.success(), "{}", said(&again));
        assert_eq!(
            std::fs::read_to_string(now.join("Folk/b/new")).unwrap(),
            project.to_str().unwrap()
        );
    }
}

/// A Link folder moved by hand is found at its new place though another
/// folder stands where it was, which stays.
#[test]
fn a_folder_moved_by_hand_is_set_though_its_old_place_is_in_use() {
    let home = link_test_kit::TempDir::new("location-in-use");
    let created = run(&home, &["location", "create"]);
    assert!(created.status.success(), "{}", said(&created));
    let (was, now) = (home.join("Link"), home.join("Moved"));
    std::fs::rename(&was, &now).unwrap();
    std::fs::create_dir(&was).unwrap();
    std::fs::write(was.join("notes"), "mine").unwrap();
    let set = run(&home, &["location", "set", "link", now.to_str().unwrap()]);
    assert!(set.status.success(), "{}", said(&set));
    assert_eq!(std::fs::read_to_string(was.join("notes")).unwrap(), "mine");
}

/// A refused move leaves what an earlier one still has to do as it was:
/// the file it couldn't reach is finished once it can be.
#[test]
fn a_refused_move_keeps_what_an_earlier_one_left() {
    use link_files::layout::{Home, map::Entry};
    let home = link_test_kit::TempDir::new("location-refused");
    let created = run(&home, &["location", "create"]);
    assert!(created.status.success(), "{}", said(&created));
    let (was, now) = (home.join("Link"), home.join("Moved"));
    let deep = Path::new("b/deeper").join(["d"; 300].join("/"));
    let agents = was.join(Home::Agents.relative());
    std::fs::create_dir_all(agents.join(&deep)).unwrap();
    std::fs::create_dir_all(was.join(Home::Drive.relative())).unwrap();
    std::fs::write(
        agents.join(&deep).join("late"),
        was.join("x").to_str().unwrap(),
    )
    .unwrap();
    let set = |key: &str, to: &Path| run(&home, &["location", "set", key, to.to_str().unwrap()]);
    let left = set("link", &now);
    assert!(!left.status.success(), "{}", said(&left));
    let agents = now.join(Home::Agents.relative());
    let refused = set(&Entry::Home(Home::Drive).name(), &agents.join("b"));
    assert!(!refused.status.success(), "{}", said(&refused));
    std::fs::rename(agents.join(&deep), agents.join("b/shallow")).unwrap();
    std::fs::remove_dir_all(agents.join("b/deeper")).unwrap();
    let finished = set("link", &now);
    assert!(finished.status.success(), "{}", said(&finished));
    assert_eq!(
        std::fs::read_to_string(agents.join("b/shallow/late")).unwrap(),
        now.join("x").to_str().unwrap()
    );
}

/// However many files an agent left that no one can open, what's noted of
/// them never reaches outside the folders agents' files are in, wherever
/// those are: the next move changes no other file.
#[test]
fn what_a_move_left_never_reaches_outside_the_agents_folders() {
    use link_files::layout::{Hidden, Home, map::Entry};
    use std::os::unix::fs::PermissionsExt;
    if !link_test_kit::gate::ordinary() {
        return;
    }
    let home = link_test_kit::TempDir::new("location-floor");
    let created = run(&home, &["location", "create"]);
    assert!(created.status.success(), "{}", said(&created));
    let set = |key: &str, to: &Path| run(&home, &["location", "set", key, to.to_str().unwrap()]);
    let agents = home.join("agents");
    let shallow = set(&Entry::Home(Home::Agents).name(), &agents);
    assert!(shallow.status.success(), "{}", said(&shallow));
    let data = Hidden::AgentData.in_home(&home);
    let names = home.join("Link/x").display().to_string();
    let closed = |path: PathBuf| {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, &names).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o000)).unwrap();
    };
    for n in 0..400 {
        closed(agents.join("a").join(format!("{n}{}", "x".repeat(200))));
    }
    closed(data.join("a/late"));
    let first = set("link", &home.join("B"));
    assert!(!first.status.success(), "{}", said(&first));
    let other = data.with_file_name("other");
    std::fs::write(&other, &names).unwrap();
    let second = set("link", &home.join("C"));
    assert!(!second.status.success(), "{}", said(&second));
    assert_eq!(std::fs::read_to_string(&other).unwrap(), names);
    // What was left still follows, once it can be opened.
    let late = data.join("a/late");
    std::fs::set_permissions(&late, std::fs::Permissions::from_mode(0o600)).unwrap();
    let third = set("link", &home.join("C"));
    assert!(!third.status.success(), "{}", said(&third));
    assert_eq!(
        std::fs::read_to_string(&late).unwrap(),
        home.join("C/x").to_str().unwrap()
    );
}

/// A move whose note wouldn't fit beside the files earlier ones left says
/// that, with the command that finishes those, and moves nothing.
#[test]
fn a_move_with_no_room_to_note_it_names_the_one_to_finish() {
    use link_files::layout::{Hidden, Home, map::Entry};
    let home = link_test_kit::TempDir::new("location-no-room");
    let created = run(&home, &["location", "create"]);
    assert!(created.status.success(), "{}", said(&created));
    let link = home.join("Link");
    std::fs::create_dir_all(link.join(Home::Drive.relative())).unwrap();
    let settings = Hidden::Settings.at_default(&home.join(".lnk"));
    let mut text = std::fs::read_to_string(&settings).unwrap();
    text += &format!(
        "\n[[moving]]\nlocation = \"link\"\nfrom = \"{}\"\nto = \"{}\"\nleft = [\"{}/\"]\n",
        home.join("Before").display(),
        link.display(),
        link.join(Home::Agents.relative()).join("a").display(),
    );
    let room = link_spec::MAX_BYTES as usize - text.len() - 100;
    let at = text.rfind("/\"]").unwrap() + 1;
    text.insert_str(at, &"x".repeat(room));
    link_files::write_private(&settings, text.as_bytes()).unwrap();
    let key = Entry::Home(Home::Drive).name();
    let to = home.join("Disk");
    let refused = run(&home, &["location", "set", &key, to.to_str().unwrap()]);
    let told = said(&refused);
    assert!(!refused.status.success(), "{told}");
    assert!(!to.exists(), "{told}");
    let told = told.split_whitespace().collect::<Vec<_>>().join(" ");
    let finish = format!("lnk location set link {}", link.display());
    assert!(told.contains(&finish), "{told}");
}

/// A home with a Link folder that holds a note, and that folder's map.
fn noted(home: &Path) -> (PathBuf, Vec<u8>) {
    std::fs::create_dir_all(home).unwrap();
    let created = run(home, &["location", "create"]);
    assert!(created.status.success(), "{}", said(&created));
    let link = home.join("Link");
    std::fs::write(link.join("note"), "mine").unwrap();
    (link, map_of(home))
}

fn map_of(home: &Path) -> Vec<u8> {
    std::fs::read(link_files::layout::Hidden::Map.at_default(&home.join(".lnk"))).unwrap()
}

/// The Link folder stays in the home folder, which is known before
/// anything moves: a refusal leaves the folder and the map as they were,
/// and what it names instead works from there.
#[test]
fn a_link_folder_refused_outside_home_never_moved() {
    let dir = link_test_kit::TempDir::new("location-outside");
    let (home, outside) = (dir.join("home"), dir.join("outside"));
    let (link, map) = noted(&home);
    let to = outside.join("Link");
    let refused = run(&home, &["location", "set", "link", to.to_str().unwrap()]);
    let told = said(&refused);
    assert!(!refused.status.success(), "{told}");
    assert!(link.join("note").is_file(), "{told}");
    assert!(!outside.exists(), "{told}");
    assert_eq!(map_of(&home), map, "{told}");
    assert!(told.contains("stays in your home folder"), "{told}");
    for (key, name) in [
        ("link.drive", "Drive"),
        ("link.agents", "Agents"),
        ("link.archive", "Archive"),
    ] {
        let there = outside.join(name);
        let there = there.to_str().unwrap();
        assert!(
            told.contains(&format!("lnk location set {key} {there}")),
            "{told}"
        );
        let set = run(&home, &["location", "set", key, there]);
        assert!(set.status.success(), "{}", said(&set));
    }
}

/// On another disk the Link folder is refused for good, so nothing says
/// to copy it there; one copied there all the same is told to come back.
#[test]
fn a_link_folder_is_never_told_to_go_to_another_disk() {
    use std::os::unix::fs::MetadataExt;
    let home = link_test_kit::TempDir::new("location-disk");
    let disk = link_test_kit::TempDir::in_memory("location-disk");
    let (link, map) = noted(&home);
    let device = |path: &Path| std::fs::metadata(path).unwrap().dev();
    if device(&home) == device(&disk) {
        link_test_kit::gate::lacks("a second disk", "a move between two disks", None);
        return;
    }
    let to = disk.join("Link");
    let set = |to: &Path| run(&home, &["location", "set", "link", to.to_str().unwrap()]);
    let refused = set(&to);
    let told = said(&refused);
    assert!(!refused.status.success(), "{told}");
    assert!(told.contains("stays in your home folder"), "{told}");
    assert!(!told.contains("set it again"), "{told}");
    assert!(told.contains("lnk location set link.drive"), "{told}");
    assert!(link.join("note").is_file(), "{told}");
    assert_eq!(map_of(&home), map, "{told}");
    std::fs::create_dir(&to).unwrap();
    std::fs::rename(&link, home.join("aside")).unwrap();
    let told = said(&set(&to));
    assert!(told.contains("back"), "{told}");
    assert!(told.contains("lnk location set link <path>"), "{told}");
    std::fs::rename(home.join("aside"), home.join("Back")).unwrap();
    let back = set(&home.join("Back"));
    assert!(back.status.success(), "{}", said(&back));
}

/// An undone move leaves no note of itself: what an earlier one left is as
/// it was, and the next move points no file from where it never went.
#[test]
fn an_undone_move_leaves_no_note_of_it() {
    use link_files::layout::{Hidden, Home};
    use std::os::unix::fs::PermissionsExt;
    let home = link_test_kit::TempDir::new("location-undone");
    let (link, _) = noted(&home);
    if !link_test_kit::gate::settings(&Home::Marker.at(&link)) {
        return;
    }
    let set = |to: &Path| run(&home, &["location", "set", "link", to.to_str().unwrap()]);
    // A file no move can reach yet is left by the first.
    let deep = Path::new("b/deeper").join(["d"; 300].join("/"));
    let agents = Home::Agents.relative();
    std::fs::create_dir_all(link.join(agents).join(&deep)).unwrap();
    let late = link.join("x").display().to_string();
    std::fs::write(link.join(agents).join(&deep).join("late"), late).unwrap();
    let now = home.join("Now");
    let left = set(&now);
    assert!(!left.status.success(), "{}", said(&left));
    let notes = || {
        let settings = Hidden::Settings.at_default(&home.join(".lnk"));
        let text = std::fs::read_to_string(settings).unwrap();
        text.parse::<toml::Table>().unwrap().get("moving").cloned()
    };
    let (before, map) = (notes(), map_of(&home));
    assert!(before.is_some());
    // Group-writable: a folder others write, found once it moved there.
    let shared = home.join("Shared");
    std::fs::create_dir(&shared).unwrap();
    std::fs::set_permissions(&shared, std::fs::Permissions::from_mode(0o770)).unwrap();
    let refused = set(&shared.join("Link"));
    assert!(!refused.status.success(), "{}", said(&refused));
    assert!(now.join("note").is_file(), "{}", said(&refused));
    assert_eq!(map_of(&home), map);
    assert_eq!(notes(), before, "{}", said(&refused));
    let agents = now.join(agents);
    let never = shared.join("Link/x").display().to_string();
    std::fs::write(agents.join("never"), &never).unwrap();
    std::fs::rename(agents.join(&deep), agents.join("b/shallow")).unwrap();
    std::fs::remove_dir_all(agents.join("b/deeper")).unwrap();
    let last = home.join("Last");
    let moved = set(&last);
    assert!(moved.status.success(), "{}", said(&moved));
    let read = |path: &str| {
        std::fs::read_to_string(last.join(Home::Agents.relative()).join(path)).unwrap()
    };
    assert_eq!(read("never"), never);
    assert_eq!(read("b/shallow/late"), last.join("x").to_str().unwrap());
    assert_eq!(notes(), None);
}
