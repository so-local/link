//! Each command that shows, refuses or mends a map Link can't read
//! (`~/.lnk/safe/link/map.toml`): it answers, names the map where it needs
//! it, and never goes on as though nothing had been moved.

use std::os::unix::fs::PermissionsExt;

use super::*;

/// What no `lnk` reads as a map.
const TORN: &str = "{{{\n";

/// A home whose map can't be read, with a `lnk` of its own, so an
/// uninstall there removes no other.
struct Machine {
    home: link_test_kit::TempDir,
}

impl Machine {
    /// One whose map holds `text`.
    fn new(name: &str, text: &str) -> Machine {
        let home = link_test_kit::TempDir::new(name);
        let machine = Machine { home };
        std::fs::create_dir_all(machine.home.join("bin")).unwrap();
        link_files::copy_program(&lnk(&[]), &machine.program()).unwrap();
        link_files::write_private(&machine.map(), text.as_bytes()).unwrap();
        machine
    }

    fn program(&self) -> PathBuf {
        self.home.join("bin/lnk")
    }

    fn map(&self) -> PathBuf {
        link_files::layout::Hidden::Map.at_default(&self.home.join(".lnk"))
    }

    fn run(&self, args: &[&str]) -> Output {
        link_test_kit::env::command(self.program(), &self.home)
            .args(args)
            .stdin(Stdio::null())
            .output()
            .unwrap()
    }

    /// `args` is refused, not stopped, naming the map, with nothing made
    /// at the default place.
    fn refuses(&self, args: &[&str]) -> String {
        let output = self.run(args);
        let told = said(&output);
        let code = output.status.code();
        assert!(matches!(code, Some(1..=4)), "{args:?} {code:?}: {told}");
        assert!(told.contains("map.toml"), "{args:?}: {told}");
        assert!(!told.contains("panicked"), "{args:?}: {told}");
        assert!(!self.home.join("Link").exists(), "{args:?}: {told}");
        told
    }

    /// `args` works, and says nothing of the map it has no need of.
    fn answers(&self, args: &[&str]) {
        let output = self.run(args);
        let told = said(&output);
        assert!(output.status.success(), "{args:?}: {told}");
        assert!(!told.contains("map.toml"), "{args:?}: {told}");
    }
}

#[test]
fn commands_that_need_no_folder_answer() {
    let machine = Machine::new("bad-map-answers", TORN);
    for args in [
        &["--version"][..],
        &["help"],
        &["variable", "list"],
        &["uninstall", "--parts", "--json"],
    ] {
        machine.answers(args);
    }
}

#[test]
fn an_issue_can_be_reported() {
    let machine = Machine::new("bad-map-issue", TORN);
    let told = said(&machine.run(&["issue", "create"]));
    assert!(told.contains("No failure is recorded"), "{told}");
}

#[test]
fn location_list_names_it() {
    Machine::new("bad-map-list", TORN).refuses(&["location", "list"]);
}

#[test]
fn location_set_names_it_and_leaves_it() {
    let machine = Machine::new("bad-map-set", TORN);
    let to = machine.home.join("Other");
    std::fs::create_dir(&to).unwrap();
    machine.refuses(&["location", "set", "link", to.to_str().unwrap()]);
    assert_eq!(std::fs::read_to_string(machine.map()).unwrap(), TORN);
}

#[test]
fn location_create_makes_no_second_folder() {
    Machine::new("bad-map-create", TORN).refuses(&["location", "create"]);
}

#[test]
fn commands_that_need_the_link_folder_name_it() {
    let machine = Machine::new("bad-map-needs", TORN);
    for args in [
        &["up"][..],
        &["module", "list"],
        &["upgrade", "--check"],
        &["output", "list"],
        &["output", "set", "color", "never"],
    ] {
        machine.refuses(args);
    }
}

/// A module's own command is refused by core before the module runs.
#[test]
fn a_modules_command_names_it() {
    let home = link_test_kit::TempDir::new("bad-map-module");
    let map = link_files::layout::Hidden::Map.at_default(&home.join(".lnk"));
    link_files::write_private(&map, TORN.as_bytes()).unwrap();
    let output = run_with(&home, &["sandbox"], &["sandbox", "list"]);
    let told = said(&output);
    assert_eq!(output.status.code(), Some(1), "{told}");
    assert!(told.contains("map.toml"), "{told}");
}

/// An uninstall that can't tell where the Link folder is removes nothing,
/// and says it's the map, not the home folder, it couldn't read.
#[test]
fn uninstall_removes_nothing_and_says_why() {
    for text in [TORN, "schema = 99\n"] {
        let machine = Machine::new("bad-map-uninstall", text);
        let told = machine.refuses(&["uninstall", "--yes"]);
        assert!(told.contains("Nothing was"), "{told}");
        assert!(!told.contains("HOME isn't set"), "{told}");
        assert!(machine.program().is_file(), "{told}");
        assert_eq!(std::fs::read_to_string(machine.map()).unwrap(), text);
    }
}

/// Every refusal of a torn map says to restore it, or to move it away,
/// and each works from there: the moved folder is found again, or the
/// usual places are used and a moved folder's one command away.
#[test]
fn a_torn_map_is_restored_or_moved_away() {
    for args in [
        &["location", "list"][..],
        &["location", "create"],
        &["location", "set", "link", "Other"],
        &["module", "list"],
        &["output", "list"],
        &["output", "set", "color", "never"],
        &["uninstall", "--yes"],
    ] {
        let told = Machine::new("bad-map-next", TORN).refuses(args);
        let told = told.split_whitespace().collect::<Vec<_>>().join(" ");
        assert!(told.contains("Restore"), "{args:?}: {told}");
        assert!(
            told.contains("mv ~/.lnk/safe/link/map.toml"),
            "{args:?}: {told}"
        );
        // Refused as this was.
        assert!(!told.contains("set link ~/Link"), "{args:?}: {told}");
    }
    let machine = Machine::new("bad-map-mended", "schema = 1\n");
    let moved = machine.home.join("Documents/Link");
    std::fs::create_dir(machine.home.join("Documents")).unwrap();
    let to = moved.to_str().unwrap();
    for args in [
        &["location", "create"][..],
        &["location", "set", "link", to],
    ] {
        let output = machine.run(args);
        assert!(output.status.success(), "{args:?}: {}", said(&output));
    }
    let good = std::fs::read(machine.map()).unwrap();
    std::fs::write(machine.map(), TORN).unwrap();
    machine.refuses(&["module", "list"]);
    std::fs::write(machine.map(), &good).unwrap();
    assert!(machine.run(&["module", "list"]).status.success());
    // Two folders moved: Link's, and agents' settings inside it.
    let settings = moved.join("Safe/Elsewhere");
    let at = settings.to_str().unwrap();
    std::fs::create_dir_all(moved.join("Safe/Agents/main")).unwrap();
    std::fs::write(moved.join("Safe/Agents/main/agent.toml"), "").unwrap();
    let set = machine.run(&["location", "set", "link.agent-settings", at]);
    assert!(set.status.success(), "{}", said(&set));
    // Moved away, as the refusal says: nothing runs on the usual places,
    // and the next refusal gives the two steps left, which work.
    std::fs::write(machine.map(), TORN).unwrap();
    let aside = link_files::layout::map::aside(&machine.map());
    std::fs::rename(machine.map(), &aside).unwrap();
    let waits = |after: &str| {
        for args in [
            &["module", "list"][..],
            &["uninstall", "--yes"],
            &["output", "list"],
        ] {
            let told = machine.run(args);
            assert!(!told.status.success(), "{after}: {args:?}");
            let told = said(&told).split_whitespace().collect::<Vec<_>>().join(" ");
            assert!(told.contains("lnk location set"), "{after}: {told}");
            assert!(
                told.contains("rm ~/.lnk/safe/link/map.toml.damaged"),
                "{after}: {told}"
            );
        }
        assert!(!machine.home.join("Link").exists(), "{after}");
    };
    waits("moved away");
    let listed = machine.run(&["location", "list"]);
    assert!(listed.status.success(), "{}", said(&listed));
    let early = machine.run(&["location", "set", "link.agent-settings", at]);
    assert!(!early.status.success());
    let early = said(&early)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    assert!(early.contains("set the Link folder first"), "{early}");
    for args in [["link", to], ["link.agent-settings", at]] {
        let set = machine.run(&["location", "set", args[0], args[1]]);
        assert!(set.status.success(), "{}", said(&set));
        waits(args[0]);
    }
    std::fs::remove_file(&aside).unwrap();
    let listed = machine.run(&["module", "list"]);
    assert!(listed.status.success(), "{}", said(&listed));
    assert!(settings.join("main/agent.toml").is_file());
    assert!(!moved.join("Safe/Agents").exists());
    assert!(moved.is_dir());
}

/// A map in a folder others may write, or gone from one, is refused with
/// the command that mends the folder, and an uninstall works after it.
#[test]
fn uninstall_works_once_its_folder_is_mended() {
    for gone in [false, true] {
        let machine = Machine::new("bad-map-written", "schema = 1\n");
        let map = machine.map();
        let folder = map.parent().unwrap();
        if gone {
            std::fs::remove_file(&map).unwrap();
        }
        std::fs::set_permissions(folder, PermissionsExt::from_mode(0o777)).unwrap();
        for args in [&["location", "list"][..], &["uninstall", "--yes"]] {
            let told = machine.refuses(args);
            assert!(told.contains("chmod -R go-w"), "{args:?}: {told}");
        }
        assert!(machine.program().is_file());
        std::fs::set_permissions(folder, PermissionsExt::from_mode(0o755)).unwrap();
        let output = machine.run(&["uninstall", "--yes"]);
        assert!(output.status.success(), "{}", said(&output));
        assert!(!machine.program().exists(), "{}", said(&output));
    }
}
