//! A watcher a person runs in a terminal, which no service knows.

use link_test_kit::{ChildGroup, TempDir, env, wait};

/// `lnk measure stop` and the uninstall end a watcher run by hand, as they
/// end the service's: it would go on writing what the uninstall deletes.
#[test]
fn a_watcher_run_by_hand_stops_with_the_rest() {
    for how in [&["stop"][..], &["uninstall", "--delete", "measures"]] {
        let home = TempDir::new("measure-by-hand");
        let command = |args: &[&str]| {
            let mut command = env::command(env!("CARGO_BIN_EXE_lnk-measure"), &home);
            command.args(args).env("LNK_SERVICES", "off");
            command
        };
        // Where no watcher ran, stopping one makes nothing.
        let none = command(&["stop"]).output().unwrap();
        assert!(none.status.success() && !home.join(".lnk/data").exists());
        let watcher = ChildGroup::spawn(&mut command(&["watch"])).unwrap();
        let data = home.join(".lnk/data/measures");
        wait::eventually(
            "the watcher's first look",
            std::time::Duration::from_secs(20),
            || data.join("now.json").exists(),
        );
        let stopped = command(how).output().unwrap();
        assert!(
            stopped.status.success(),
            "{}",
            String::from_utf8_lossy(&stopped.stderr)
        );
        assert!(
            watcher.try_status().unwrap().is_some(),
            "{how:?} left the watcher running"
        );
        assert_eq!(data.exists(), how[0] == "stop", "{how:?}");
    }
}

/// A watcher goes on as the program an upgrade put in its place: nobody
/// has to start it again, and it's the same process to its service.
#[cfg(target_os = "linux")]
#[test]
fn a_watcher_goes_on_as_the_program_an_upgrade_put_in_place() {
    let home = TempDir::new("measure-anew");
    let program = home.join("bin/lnk-measure");
    std::fs::create_dir_all(home.join("bin")).unwrap();
    let (built, ran) = (home.join("bin/built"), home.join("ran"));
    for at in [&program, &built] {
        link_test_kit::copy_program(env!("CARGO_BIN_EXE_lnk-measure").as_ref(), at).unwrap();
    }
    let every = env::command(&program, &home)
        .args(["set", "--every", "1s"])
        .output()
        .unwrap();
    assert!(every.status.success(), "{every:?}");
    let mut watch = env::command(&program, &home);
    let watcher = ChildGroup::spawn(watch.arg("watch")).unwrap();
    let within = std::time::Duration::from_secs(20);
    let looked = home.join(".lnk/data/measures/now.json");
    wait::eventually("the watcher's first look", within, || looked.exists());
    link_test_kit::programs::put_upgrade(&program, &built, &ran).unwrap();
    let id = watcher.id().to_string();
    wait::eventually("it to run the new program", within, || {
        std::fs::read_to_string(&ran).is_ok_and(|ran| ran.trim() == id)
    });
    std::fs::remove_file(&looked).unwrap();
    wait::eventually("the new program's look", within, || looked.exists());
}

/// Whoever asks whether a watcher runs holds its lock for a moment, which
/// a watcher starting just then waits out.
#[cfg(target_os = "linux")]
#[test]
fn a_watcher_starts_while_another_program_asks_for_one() {
    let home = TempDir::new("measure-asked");
    let data = home.join(".lnk/data/measures");
    std::fs::create_dir_all(&data).unwrap();
    let path = link_files::lock_path(&data.join("watch")).unwrap();
    let asking = std::fs::File::create(&path).unwrap();
    asking.lock().unwrap();
    let mut watch = env::command(env!("CARGO_BIN_EXE_lnk-measure"), &home);
    // What it holds open is closed to an ordinary user otherwise.
    watch.env(link_secretive::process::DUMPABLE_ENV, "1");
    let watcher = ChildGroup::spawn(watch.arg("watch")).unwrap();
    let within = std::time::Duration::from_secs(20);
    let open = format!("/proc/{}/fd", watcher.id());
    wait::eventually("the watcher to ask for its lock", within, || {
        let fds = std::fs::read_dir(&open).into_iter().flatten().flatten();
        let mut to = fds.filter_map(|fd| std::fs::read_link(fd.path()).ok());
        to.any(|to| to == path)
    });
    drop(asking);
    wait::eventually("its first look", within, || data.join("now.json").exists());
}
