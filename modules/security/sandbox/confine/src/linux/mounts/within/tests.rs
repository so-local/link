//! What's kept of an agent's folder between runs, and how it goes.

use std::path::{Path, PathBuf};

use super::super::tests::{GONE, hold, run};
use super::super::{Theirs, Wanted, release, release_from, which};
use super::kept;

/// An agent's folder in a data folder, and the list's.
struct Agent {
    _temp: link_test_kit::TempDir,
    data: Vec<PathBuf>,
    work: PathBuf,
    dir: PathBuf,
}

impl Agent {
    fn new() -> Self {
        let temp = link_test_kit::TempDir::new("beside");
        let root = temp.canonicalize().unwrap();
        let work = root.join("Agents/main/home/work");
        std::fs::create_dir_all(&work).unwrap();
        Self {
            _temp: temp,
            data: vec![root.join("Agents")],
            work,
            dir: root.join("sandboxes"),
        }
    }

    fn git(&self) -> Wanted {
        Wanted {
            folder: self.work.clone(),
            rel: ".git".into(),
            file: false,
        }
    }

    fn make(&self, text: &str) {
        std::fs::create_dir_all(self.work.join(".git")).unwrap();
        std::fs::write(self.work.join(".git/HEAD"), text).unwrap();
    }

    fn head(&self, at: &Path) -> String {
        std::fs::read_to_string(at.join("HEAD")).unwrap()
    }
}

/// What a run made is kept as it ends, under a name no tool looks for. A
/// second one never takes its place: it's put aside. Emptied, it's gone, with
/// the folders made for it.
#[test]
fn one_is_kept_until_its_emptied_and_never_replaced() {
    let agent = Agent::new();
    let this = run(&agent.dir);
    hold(&agent.dir, &[], &[agent.git()], &this.name).unwrap();
    agent.make("first");
    release(&agent.dir, &agent.data, &this.name).unwrap();
    let at = agent.work.join(".lnk/kept/dot-git");
    assert_eq!(agent.head(&at), "first");
    let found = kept(&agent.git(), &agent.data).unwrap();
    assert_eq!(found.from, at);
    assert!(!agent.work.join(".git").exists());

    let this = run(&agent.dir);
    hold(
        &agent.dir,
        std::slice::from_ref(&found.over),
        &[agent.git()],
        &this.name,
    )
    .unwrap();
    agent.make("second");
    release(&agent.dir, &agent.data, &this.name).unwrap();
    assert_eq!(agent.head(&at), "first");
    assert_eq!(agent.head(&agent.dir.join("set-aside/1/.git")), "second");
    assert!(!agent.work.join(".git").exists());

    let this = run(&agent.dir);
    hold(&agent.dir, &[found.over], &[agent.git()], &this.name).unwrap();
    std::fs::remove_file(at.join("HEAD")).unwrap();
    release(&agent.dir, &agent.data, &this.name).unwrap();
    assert!(!agent.work.join(".git").exists());
    assert!(!agent.work.join(".lnk").exists());
}

/// One another run's program made, and still works in, is left to it. Once
/// that run is gone, however it ended, the next takes it away.
#[test]
fn one_a_live_run_made_is_left_to_it() {
    let agent = Agent::new();
    let (maker, beside) = (run(&agent.dir), run(&agent.dir));
    hold(&agent.dir, &[], &[agent.git()], &maker.name).unwrap();
    agent.make("theirs");
    let at = agent.work.join(".git");
    let theirs: Theirs = vec![(at.clone(), which(&at).unwrap())];
    hold(&agent.dir, &[agent.git()], &[], &beside.name).unwrap();
    release_from(&agent.dir, &agent.data, &beside.name, None, &theirs).unwrap();
    assert!(at.is_dir(), "taken from under its maker");
    // Killed, with a third going on.
    let third = run(&agent.dir);
    hold(&agent.dir, &[agent.git()], &[], &third.name).unwrap();
    drop(maker);
    release(&agent.dir, &agent.data, GONE).unwrap();
    assert!(!at.exists());
    assert!(kept(&agent.git(), &agent.data).is_some());
}

/// Nothing is kept of a folder of a person's, and a link on the way there
/// leads to nothing: what was made is put aside.
#[test]
fn only_a_plain_place_in_links_folders_is_looked_in() {
    let agent = Agent::new();
    let elsewhere = agent.dir.with_file_name("elsewhere");
    std::fs::create_dir_all(elsewhere.join("kept/dot-git")).unwrap();
    let lnk = agent.work.join(".lnk");
    std::os::unix::fs::symlink(&elsewhere, &lnk).unwrap();
    assert_eq!(kept(&agent.git(), &agent.data), None);
    let this = run(&agent.dir);
    hold(&agent.dir, &[], &[agent.git()], &this.name).unwrap();
    agent.make("mine");
    release(&agent.dir, &agent.data, &this.name).unwrap();
    assert_eq!(agent.head(&agent.dir.join("set-aside/1/.git")), "mine");
    std::fs::remove_file(&lnk).unwrap();
    std::fs::create_dir_all(lnk.join("kept/dot-git")).unwrap();
    assert!(kept(&agent.git(), &agent.data).is_some());
    assert_eq!(kept(&agent.git(), &[]), None);
}
