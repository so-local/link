//! Startup and failure reporting must not recreate a moved Link folder.

use std::path::{Path, PathBuf};
use std::process::{Output, Stdio};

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
