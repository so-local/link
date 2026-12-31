//! What a sweep puts aside in a person's own folders.

use std::path::{Path, PathBuf};

use super::super::tests::{GONE, hold, run};
use super::super::{Wanted, release};
use super::said;

/// Holds `lefthook-local.yml` in `app` as one to sweep, makes it with
/// `make`, and ends the run: what's put aside in `dir`, the first of it.
fn swept(dir: &Path, app: &Path, make: impl FnOnce(&Path)) -> PathBuf {
    let name = "lefthook-local.yml";
    let one = Wanted {
        folder: app.to_path_buf(),
        rel: name.into(),
        file: true,
    };
    let this = run(dir);
    let me = this.name.as_str();
    hold(dir, &[], &[one], me).unwrap();
    make(&app.join(name));
    release(dir, &[], me).unwrap();
    assert!(app.join(name).symlink_metadata().is_err(), "left to run");
    dir.join("set-aside/1").join(name)
}

/// What appeared there is whole where it's put, whatever it is, and each is
/// in a folder of its own; where nothing did, nothing is made.
#[test]
fn what_appeared_in_your_folder_is_put_aside_whole() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let temp = link_test_kit::TempDir::new("set-aside");
    let root = temp.canonicalize().unwrap();
    // On the same disk, then in memory, which is most often another.
    let memory = link_test_kit::TempDir::in_memory("set-aside");
    let dirs = [root.join("near"), memory.join("far")];
    for (nth, dir) in dirs.iter().enumerate() {
        let app = root.join(format!("app-{nth}"));
        std::fs::create_dir(&app).unwrap();
        swept(dir, &app, |_| {});
        assert!(!dir.join("set-aside").exists());
        let aside = swept(dir, &app, |at| {
            std::fs::create_dir_all(at.join("in")).unwrap();
            std::fs::write(at.join("in/run"), "mine\n").unwrap();
            let bits = std::fs::Permissions::from_mode(0o755);
            std::fs::set_permissions(at.join("in/run"), bits).unwrap();
            symlink("/elsewhere", at.join("link")).unwrap();
        });
        let run = aside.join("in/run");
        assert_eq!(std::fs::read_to_string(&run).unwrap(), "mine\n");
        assert_eq!(run.metadata().unwrap().permissions().mode() & 0o777, 0o755);
        assert_eq!(
            aside.join("link").read_link().unwrap(),
            Path::new("/elsewhere")
        );
        swept(dir, &app, |at| std::fs::write(at, "second\n").unwrap());
        let second = dir.join("set-aside/2/lefthook-local.yml");
        assert_eq!(std::fs::read_to_string(second).unwrap(), "second\n");
        assert!(run.is_file(), "the first is still there");
    }
}

/// A placeholder that couldn't be taken away stays listed, for the next run
/// to end to try again.
#[test]
fn a_placeholder_that_couldnt_be_removed_is_kept_in_the_list() {
    let closed = Path::new("/root/lnk-test-any");
    let looked = closed.symlink_metadata().map_err(|err| err.kind());
    if !matches!(looked, Err(std::io::ErrorKind::PermissionDenied)) {
        link_test_kit::gate::lacks(
            "a folder closed to this user",
            "root's home is open here",
            None,
        );
        return;
    }
    let dir = link_test_kit::TempDir::new("kept-listed");
    let listed = || super::super::locked(&dir, |listed| Ok(listed.records.clone())).unwrap();
    let one = super::Record {
        path: closed.to_path_buf(),
        folder: "/root".into(),
        dev: 1,
        ino: 1,
        file: false,
        sweep: false,
        holders: Vec::new(),
    };
    super::super::locked(&dir, |listed| {
        listed.records.push(one.clone());
        Ok(())
    })
    .unwrap();
    release(&dir, &[], GONE).unwrap();
    assert_eq!(listed(), [one]);
}

/// The command that brings a file back is whole on a line of its own in a
/// narrow terminal, and leaves alone a file made there since.
#[test]
fn the_command_that_brings_one_back_is_whole_and_overwrites_nothing() {
    let temp = link_test_kit::TempDir::new("brings back");
    let root = temp.canonicalize().unwrap();
    let app = root.join("a project of mine, in a folder with a long name of its own");
    let dir = root.join("sandboxes");
    std::fs::create_dir(&app).unwrap();
    let aside = swept(&dir, &app, |at| std::fs::write(at, "mine\n").unwrap());
    let at = app.join("lefthook-local.yml");
    let narrow = link_format::render::Ctx {
        width: 80,
        ..link_format::render::Ctx::plain()
    };
    let shown = link_format::render::block(&said(&at, &aside, false).into(), &narrow);
    let words = shown.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(words.contains(link_sandbox_contract::dot_files::PUT_ASIDE));
    let line = shown.lines().find(|line| line.contains("mv -n")).unwrap();
    let command = &line[line.find("mv").unwrap()..line.rfind('\'').unwrap() + 1];
    let brings = || {
        let mut shell = link_test_kit::env::command("/bin/sh", &root);
        assert!(shell.args(["-c", command]).status().is_ok(), "{command}");
        std::fs::read_to_string(&at).unwrap()
    };
    std::fs::write(&at, "since\n").unwrap();
    assert_eq!(brings(), "since\n");
    std::fs::remove_file(&at).unwrap();
    assert_eq!(brings(), "mine\n");
}

/// What its program closed is put aside too, or every later run would end in
/// an error: on another disk, what can't be read there stays beside.
#[test]
fn what_a_program_closed_is_put_aside_too() {
    use std::os::unix::fs::PermissionsExt;
    let mode = |at: &Path, bits| {
        std::fs::set_permissions(at, std::fs::Permissions::from_mode(bits)).unwrap();
    };
    let temp = link_test_kit::TempDir::new("closed-aside");
    let root = temp.canonicalize().unwrap();
    let memory = link_test_kit::TempDir::in_memory("closed-aside");
    for (nth, dir) in [root.join("near"), memory.join("far")].iter().enumerate() {
        let app = root.join(format!("app-{nth}"));
        std::fs::create_dir(&app).unwrap();
        let aside = swept(dir, &app, |at| {
            std::fs::create_dir_all(at.join("in")).unwrap();
            std::fs::write(at.join("in/run"), "mine\n").unwrap();
            mode(&at.join("in"), 0o000);
            mode(at, 0o000);
        });
        let beside = app.join("lefthook-local.yml.set-aside-1");
        let found = if beside.exists() { beside } else { aside };
        mode(&found.join("in"), 0o700);
        assert_eq!(
            std::fs::read_to_string(found.join("in/run")).unwrap(),
            "mine\n"
        );
    }
}

/// A run that finds what another's program made there keeps it read only,
/// and sweeps there too as it ends, after the other has. Its own empty
/// placeholder is left to it.
#[test]
fn a_run_beside_another_sweeps_what_is_made_there_since() {
    let temp = link_test_kit::TempDir::new("beside");
    let root = temp.canonicalize().unwrap();
    let (dir, app) = (root.join("sandboxes"), root.join("app"));
    std::fs::create_dir(&app).unwrap();
    let one = |rel: &str| Wanted {
        folder: app.clone(),
        rel: rel.into(),
        file: true,
    };
    let name = "lefthook-local.yml";
    let at = app.join(name);
    let runs = (run(&dir), run(&dir));
    let (first, second) = (runs.0.name.as_str(), runs.1.name.as_str());
    hold(&dir, &[], &[one(name)], first).unwrap();
    std::fs::write(&at, "first\n").unwrap();
    hold(&dir, &[one(name)], &[], second).unwrap();
    release(&dir, &[], first).unwrap();
    assert!(!at.exists());
    std::fs::write(&at, "second\n").unwrap();
    release(&dir, &[], second).unwrap();
    assert!(!at.exists(), "left to run");
    // Its placeholder there is no one's to put aside.
    let runs = (run(&dir), run(&dir));
    let (first, second) = (runs.0.name.as_str(), runs.1.name.as_str());
    hold(&dir, &[], &[one(name)], first).unwrap();
    hold(&dir, &[one(name)], &[], second).unwrap();
    release(&dir, &[], first).unwrap();
    assert!(at.exists(), "taken from under the other");
    release(&dir, &[], second).unwrap();
    assert!(!at.exists(), "a placeholder left behind");
    assert!(!dir.join("set-aside/3").exists());
}
