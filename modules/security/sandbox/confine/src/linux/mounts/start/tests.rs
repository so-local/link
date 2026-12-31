//! What a start mounts, for each thing that may be at a path and each thing
//! its policy may say of it.

use std::path::{Path, PathBuf};

use super::super::tests::{GONE, run};
use super::super::{Listed, locked, release};
use super::{Paths, fill};
use crate::Common;
use crate::constants::MOUNTS_HERE;
use crate::linux::pins::Pins;

/// A project's folder beside a home, for `private` or a dot file at its top.
struct Project {
    _temp: link_test_kit::TempDir,
    root: PathBuf,
    app: PathBuf,
}

impl Project {
    fn new() -> Self {
        let temp = link_test_kit::TempDir::new("start");
        let root = crate::resolve(&temp);
        let app = root.join("app");
        std::fs::create_dir_all(app.join("src")).unwrap();
        std::fs::create_dir(root.join("home")).unwrap();
        // Where it's there, lefthook reads others beside it.
        std::fs::write(app.join("lefthook.yml"), "").unwrap();
        Self {
            _temp: temp,
            root,
            app,
        }
    }

    /// A sandbox writing the project, with `hide` hidden and `given` written
    /// too.
    fn paths(&self, hide: &[&str], given: &[&str]) -> Paths {
        let at = |names: &[&str]| -> Vec<PathBuf> {
            names.iter().map(|name| self.app.join(name)).collect()
        };
        let common = Common {
            write: std::iter::once(self.app.clone()).chain(at(given)).collect(),
            closed: at(hide),
            home: self.root.join("home"),
            ..Common::default()
        };
        Paths {
            common,
            ..Paths::default()
        }
    }

    fn settings(&self) -> PathBuf {
        self.root.join("settings")
    }

    /// What a start of `paths` for process `me` gives bubblewrap, each source
    /// opened as it's mounted.
    fn started(&self, paths: &Paths, me: &str) -> anyhow::Result<Vec<String>> {
        let start = locked(&self.settings(), |listed| {
            paths.start(listed, &self.settings(), me)
        })?;
        let mut argv = ["bwrap", MOUNTS_HERE, "--", "x", "confine", "--", "sh"]
            .map(str::to_string)
            .to_vec();
        fill(&mut argv, start.words, &start.mounts)?;
        Pins::of(&mut argv)?;
        Ok(argv)
    }
}

/// What `argv` mounts at `path`.
fn mounted(argv: &[String], path: &Path) -> &'static str {
    let path = path.display().to_string();
    let options = &argv[..argv.iter().position(|word| word == "--").unwrap()];
    let is = |flag: &str, nth: usize| {
        options
            .iter()
            .enumerate()
            .any(|(at, word)| word == flag && options.get(at + nth) == Some(&path))
    };
    let told = |flag: &str| {
        let mut pairs = argv.windows(2).filter(|pair| pair[0] == flag);
        pairs.any(|pair| pair[1] == path || pair[1].ends_with(&format!(":{path}")))
    };
    let read = is("--ro-bind", 2) || is("--ro-bind-try", 2);
    match (is("--tmpfs", 1), read, is("--bind-try", 2)) {
        (true, false, false) if told("--closed") => "a folder hides it",
        (false, true, false) if told("--closed") => "a device hides it",
        (false, true, false) if told("--kept") => "read only",
        (false, false, true) => "written",
        (false, false, false) if argv.contains(&format!("0:0:{path}")) => "hidden once there",
        (false, false, false) if !told("--closed") && !told("--kept") => "nothing",
        _ => "more than one",
    }
}

/// Puts `state` at `at`, the top of `project`.
fn put(project: &Project, state: &str, at: &str, live: &str) {
    let path = project.app.join(at);
    let other = |name: &str| {
        project.started(&project.paths(&[], &[]), name).unwrap();
        if !path.exists() {
            std::fs::write(&path, "made").unwrap();
        }
    };
    match state {
        "nothing" => {}
        "a file" => std::fs::write(&path, "held").unwrap(),
        "a folder" => std::fs::create_dir(&path).unwrap(),
        "a link inside" => std::os::unix::fs::symlink("src", &path).unwrap(),
        "a link to nowhere" => std::os::unix::fs::symlink("gone", &path).unwrap(),
        "a live run's" => other(live),
        "a killed run's" => other(GONE),
        _ => unreachable!("{state}"),
    }
}

/// Each start mounts by what's there then and what the policy says, and as
/// it ends takes away what runs left and nothing else.
#[test]
fn a_start_mounts_by_what_is_there_and_what_the_policy_says() {
    let (dot, second) = (".vscode", "lefthook-local.toml");
    // Its place, what's hidden and what's given.
    let rules: [(&str, &str, &[&str], &[&str]); 5] = [
        ("hidden", "private", &["private"], &[]),
        ("hidden, a dot file", dot, &[dot], &[]),
        ("kept", dot, &[], &[]),
        ("swept", second, &[], &[]),
        ("given", dot, &[], &[dot]),
    ];
    // What's mounted, and whether it's there after.
    let (hidden, device) = (("a folder hides it", true), ("a device hides it", true));
    let (kept, written) = (("read only", true), ("written", true));
    let (refused, nothing) = (("refused", true), ("nothing", false));
    let later = "hidden once there";
    let gone = |(mounted, _): (&'static str, bool)| (mounted, false);
    let table = [
        (
            "nothing",
            [(later, false), gone(hidden), gone(kept), nothing, nothing],
        ),
        ("a file", [device, device, kept, kept, written]),
        ("a folder", [hidden, hidden, kept, kept, written]),
        ("a link inside", [refused; 5]),
        (
            "a link to nowhere",
            [(later, true), refused, refused, refused, refused],
        ),
        // Its placeholder, or what it made where one is swept.
        ("a live run's", [device, hidden, kept, gone(kept), written]),
        (
            "a killed run's",
            [device, gone(hidden), gone(kept), nothing, nothing],
        ),
    ];
    for (state, expected) in table {
        for ((rule, at, hide, given), expected) in rules.iter().zip(expected) {
            let project = Project::new();
            let (this, live) = (run(&project.settings()), run(&project.settings()));
            put(&project, state, at, &live.name);
            let (path, me) = (project.app.join(at), this.name.as_str());
            let started = project.started(&project.paths(hide, given), me);
            let found = started
                .as_ref()
                .map_or("refused", |argv| mounted(argv, &path));
            release(&project.settings(), &[], me).unwrap();
            let there = path.symlink_metadata().is_ok();
            assert_eq!((found, there), expected, "{state}, {rule}: {started:?}");
        }
    }
}

/// A saved command opens a folder its last run closed again, and holds what
/// it finds there.
#[test]
fn a_folder_closed_since_its_command_was_saved_is_opened_again() {
    use std::os::unix::fs::PermissionsExt;
    if !link_test_kit::gate::ordinary() {
        return;
    }
    let project = Project::new();
    let git = project.app.join(".git");
    std::fs::create_dir_all(git.join("hooks")).unwrap();
    let mode = |bits| {
        std::fs::set_permissions(&project.app, std::fs::Permissions::from_mode(bits)).unwrap()
    };
    mode(0o000);
    let this = run(&project.settings());
    let me = this.name.as_str();
    let started = project.started(&project.paths(&[], &[]), me);
    release(&project.settings(), &[], me).unwrap();
    mode(0o755);
    assert_eq!(mounted(&started.unwrap(), &git), "read only");
    assert!(git.join("hooks").is_dir());
}

/// A command may be wrapped by one user and run by another, who can't write the
/// first one's settings. Where it keeps no dot file, it has nothing to list
/// there, and starts; where it does, it says it can't.
#[test]
fn a_start_with_nothing_to_keep_needs_no_list() {
    use std::os::unix::fs::PermissionsExt;
    if !link_test_kit::gate::ordinary() {
        return;
    }
    let project = Project::new();
    let theirs = project.root.join("theirs");
    std::fs::create_dir(&theirs).unwrap();
    std::fs::set_permissions(&theirs, std::fs::Permissions::from_mode(0o500)).unwrap();
    let starts = |paths: &Paths| {
        let given = super::super::Placeholders {
            dir: theirs.join("settings"),
            paths: Some(serde_json::to_string(paths).unwrap()),
            command: ["true", MOUNTS_HERE, "--"].map(str::to_string).to_vec(),
        };
        let run = |program: &str| link_test_kit::env::command(program, &project.root);
        super::super::held(given, run, link_secretive::process::Terminal::Passed)
    };
    let mut paths = project.paths(&["private"], &[]);
    let kept = format!("{:#}", starts(&paths).unwrap_err());
    assert!(kept.contains("Permission denied"), "{kept}");
    paths.common.open = vec![project.app.clone()];
    assert_eq!(starts(&paths).unwrap(), 0);
}

/// What a failed sweep left is a run's still: a start that finds it holds
/// it, and takes away what's there as it ends.
#[test]
fn what_a_sweep_left_is_held_by_the_next_start() {
    use std::os::unix::fs::MetadataExt;
    let project = Project::new();
    let (this, live) = (run(&project.settings()), run(&project.settings()));
    let (at, me) = (project.app.join("lefthook-local.toml"), this.name.as_str());
    std::fs::write(&at, "made").unwrap();
    let there = at.metadata().unwrap();
    locked(&project.settings(), |Listed { records, .. }| {
        records.push(super::super::Record {
            path: at.clone(),
            folder: project.app.clone(),
            dev: there.dev(),
            ino: there.ino(),
            file: true,
            sweep: true,
            holders: vec![live.name.clone()],
        });
        Ok(())
    })
    .unwrap();
    let argv = project.started(&project.paths(&[], &[]), me).unwrap();
    // Gone by the time it's mounted, it has nothing left to keep.
    let path = at.display().to_string();
    let mut mounts = argv.windows(3).filter(|mount| mount[2] == path);
    assert!(mounts.any(|mount| mount[0] == "--ro-bind-try"), "{argv:?}");
    // Another that ends meanwhile leaves it in place.
    release(&project.settings(), &[], GONE).unwrap();
    assert!(at.exists(), "taken from under this run");
    // One made in its place since is a run's too.
    std::fs::rename(&at, project.root.join("moved")).unwrap();
    std::fs::write(&at, "again").unwrap();
    release(&project.settings(), &[], me).unwrap();
    assert!(!at.exists());
}

/// Only paths from `/` are read back, and nothing the stage doesn't know.
#[test]
fn saved_paths_read_back_whole_or_not_at_all() {
    let project = Project::new();
    let paths = project.paths(&["private"], &[".vscode"]);
    let text = serde_json::to_string(&paths).unwrap();
    assert_eq!(Paths::read(&text).unwrap(), paths);
    let app = project.app.display().to_string();
    let more = text.replacen('{', r#"{"more":1,"#, 1);
    for bad in ["{}", "", &more, &text.replace(&app, "app")] {
        assert!(Paths::read(bad).is_err(), "{bad}");
    }
}
