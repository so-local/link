//! What a command saved with its sandbox, as a service's is, meets as it's
//! started later: each start goes by what's there then.

use std::io::Read;
use std::os::fd::AsRawFd;
use std::os::unix::fs::symlink;
use std::os::unix::net::UnixListener;
use std::process::Stdio;
use std::time::Duration;

use crate::dotfiles::Project;
use crate::dotfiles_across::{printed, saved, saved_reading, skips};

/// A hidden link is hidden where it leads as each run starts.
#[test]
fn a_hidden_link_is_hidden_where_it_leads_now() {
    if skips() {
        return;
    }
    let project = Project::new("saved-link");
    for name in ["one", "two"] {
        std::fs::create_dir(project.dir.join(name)).unwrap();
        std::fs::write(project.dir.join(name).join("held"), name).unwrap();
    }
    let link = project.home.join("private");
    symlink("app/one", &link).unwrap();
    let mut command = saved(
        &project,
        &[&link],
        "cat one/held two/held 2>/dev/null; true",
    );
    assert_eq!(printed(&mut command), "two");
    std::fs::remove_file(&link).unwrap();
    symlink("app/two", &link).unwrap();
    assert_eq!(printed(&mut command), "one");
}

/// A hidden link in a folder some sandbox may write, turned to lead to the
/// project or into it, starts nothing: hidden, that would be an empty one, and
/// what's written there lost. The way out it names works.
#[test]
fn a_hidden_link_turned_to_the_project_starts_nothing() {
    if skips() {
        return;
    }
    let project = Project::new("saved-turned");
    let shared = project.root.join("shared");
    std::fs::create_dir_all(shared.join("private")).unwrap();
    let hidden = shared.join("private");
    let mut command = saved(&project, &[&hidden], "echo x > made && echo ran");
    assert_eq!(printed(&mut command), "ran\n");
    std::fs::remove_dir(&hidden).unwrap();
    let inside = project.dir.join("src");
    std::fs::create_dir(&inside).unwrap();
    for leads in [&project.dir, &project.home, &inside] {
        symlink(leads, &hidden).unwrap();
        let output = command.output().unwrap();
        let said = String::from_utf8_lossy(&output.stderr);
        let away = format!("rm {}", hidden.display());
        assert!(!output.status.success() && said.contains(&away), "{said}");
        std::fs::remove_file(&hidden).unwrap();
    }
    assert_eq!(printed(&mut command), "ran\n");
}

/// The sockets a sandbox may see and never reach are those there as it
/// starts: one that's gone stops nothing, and one made since is covered.
#[test]
fn sockets_are_covered_as_each_run_finds_them() {
    if skips() {
        return;
    }
    let project = Project::new("saved-sockets");
    let ssh = project.home.join(".ssh");
    std::fs::create_dir(&ssh).unwrap();
    let was = UnixListener::bind(ssh.join("was")).unwrap();
    let script = "for at in was now; do test -S ~/.ssh/$at && echo $at; done; echo ran";
    let mut command = saved_reading(&project, &[], &[&ssh], script);
    assert_eq!(printed(&mut command), "ran\n");
    drop(was);
    std::fs::remove_file(ssh.join("was")).unwrap();
    let _now = UnixListener::bind(ssh.join("now")).unwrap();
    assert_eq!(printed(&mut command), "ran\n");
}

/// A start that waits for another to be done with the list of what runs
/// have says so, and goes on once it is.
#[test]
fn a_start_says_that_it_waits_for_another() {
    if skips() {
        return;
    }
    let project = Project::new("saved-waits");
    let mut command = saved(&project, &[], "echo ran");
    let args: Vec<_> = command.get_args().map(|arg| arg.to_os_string()).collect();
    let dir = args.iter().position(|arg| arg == "--dir").unwrap();
    std::fs::create_dir_all(&args[dir + 1]).unwrap();
    let held = std::fs::File::open(&args[dir + 1]).unwrap();
    // SAFETY: flock on a descriptor this test holds.
    assert_eq!(unsafe { libc::flock(held.as_raw_fd(), libc::LOCK_EX) }, 0);
    let said = project.home.join("said");
    command.stderr(std::fs::File::create(&said).unwrap());
    let mut run = link_test_kit::ChildGroup::spawn(command.stdout(Stdio::piped())).unwrap();
    link_test_kit::wait::eventually("it to say it waits", Duration::from_secs(20), || {
        let said = std::fs::read_to_string(&said).unwrap();
        said.contains("another sandbox").then_some(())
    });
    drop(held);
    let mut out = String::new();
    let mut from = run.take_stdout().unwrap();
    from.read_to_string(&mut out).unwrap();
    assert_eq!(out, "ran\n");
}
