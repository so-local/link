//! What's covered again, and what becomes of a sandbox where it can't be.

use super::*;
use link_test_kit::{ChildGroup, TempDir};

fn words(text: &str, root: &Path) -> Vec<String> {
    let root = root.display().to_string();
    let words = text.split_whitespace();
    words.map(|word| word.replace("ROOT", &root)).collect()
}

/// What's hidden or kept in a folder the machine's is shown in, and the
/// folders held above it: nothing in a hidden folder, nor what's only read in
/// one that is, nor what isn't there. A worker's hidden folder is a bind of
/// an empty one, and what the first program is told says so.
#[test]
fn what_is_covered_in_a_folder_that_shows_is_covered_again() {
    let temp = TempDir::new("covers-of");
    for path in [
        "app/k/private/w",
        "app/.git",
        "app/.husky",
        "read/in",
        "read/shut",
    ] {
        std::fs::create_dir_all(temp.join(path)).unwrap();
    }
    std::fs::write(temp.join("app/secret"), "").unwrap();
    let argv = words(
        "bwrap --tmpfs ROOT --bind ROOT/app ROOT/app --bind-try ROOT/app/k ROOT/app/k \
         --bind /empty ROOT/app/k/private --bind-try ROOT/app/k/private/w ROOT/app/k/private/w \
         --ro-bind ROOT/app/.git ROOT/app/.git --ro-bind-try ROOT/app/gone ROOT/app/gone \
         --ro-bind /dev/null ROOT/app/secret --ro-bind ROOT/read ROOT/read \
         --ro-bind ROOT/read/in ROOT/read/in --tmpfs ROOT/read/shut \
         -- lnk-sandbox confine --closed 1:2:ROOT/app/k/private -- sh --closed 1:2:ROOT/app/.git",
        &temp,
    );
    let covers = Covers::of(&argv).unwrap();
    assert_eq!(covers.program, Path::new("lnk-sandbox"));
    let one = |at: &str, gets, shown: &str| Covered {
        at: temp.join(at),
        gets,
        shown: temp.join(shown),
        later: false,
        linked: (shown == "app").then(|| temp.join("app")),
        twice: None,
        holds: at == "app/k/private",
    };
    let expected = [
        one("app/.git", Gets::Kept, "app"),
        one("app/k", Gets::Pinned, "app"),
        one("app/k/private", Gets::Hidden, "app"),
        one("app/secret", Gets::Hidden, "app"),
        one("read/shut", Gets::Hidden, "read"),
    ];
    assert_eq!(covers.covered, expected);
}

/// What's told to be hidden is watched for whatever this moment shows of it: a
/// folder above it that another program closed, a file its owner is just
/// saving, one that isn't there yet.
#[test]
fn what_is_hidden_is_watched_whatever_shows_of_it() {
    use std::os::unix::fs::PermissionsExt;
    let temp = TempDir::new("covers-closed");
    std::fs::create_dir_all(temp.join("app/a")).unwrap();
    std::fs::write(temp.join("app/a/held"), "").unwrap();
    let argv = words(
        "bwrap --tmpfs ROOT --bind ROOT/app ROOT/app --ro-bind /dev/null ROOT/app/a/held \
         --ro-bind /dev/null ROOT/app/saving -- lnk-sandbox confine --closed 1:2:ROOT/app/a/held \
         --closed 1:3:ROOT/app/saving --closed 0:0:ROOT/app/later --closed 0:0:ROOT/other -- sh",
        &temp,
    );
    let mode = |bits| {
        let to = std::fs::Permissions::from_mode(bits);
        std::fs::set_permissions(temp.join("app/a"), to).unwrap();
    };
    mode(0);
    let covers = Covers::of(&argv);
    mode(0o755);
    let at: Vec<_> = covers
        .unwrap()
        .covered
        .into_iter()
        .map(|one| one.at)
        .collect();
    let expected = ["app/a/held", "app/later", "app/saving"];
    assert_eq!(at, expected.map(|path| temp.join(path)));
}

/// An event matters by the name it's of, and where some were lost.
#[test]
fn a_lost_event_is_as_good_as_any() {
    let nothing = named(libc::AT_FDCWD, OsStr::new("/dev/null")).unwrap();
    let mounts = std::fs::File::open("/proc/self/mountinfo").unwrap();
    let mut watch = Watch::of(mounts, nothing).unwrap();
    watch.names = [(1, ["secret".into()].into())].into();
    let event = |wd: i32, mask: u32, name: &str| {
        let mut name = name.as_bytes().to_vec();
        name.resize(16, 0);
        let head = [wd as u32, mask, 0, 16].map(u32::to_ne_bytes).concat();
        [head, name].concat()
    };
    let put = libc::IN_MOVED_TO;
    assert!(!watch.matters(&event(1, put, "other")));
    assert!(!watch.matters(&event(2, put, "secret")));
    let both = [event(1, put, "other"), event(1, put, "secret")].concat();
    assert!(watch.matters(&both));
    assert!(watch.matters(&event(-1, libc::IN_Q_OVERFLOW, "")));
}

/// A helper that ends takes the program with it, whether it had begun or
/// not, but on a machine that can't do what it needs.
#[test]
fn a_program_is_stopped_once_nothing_watches_for_it() {
    let temp = TempDir::new("covers-hold");
    let helper = temp.join("helper");
    let looked = temp.join("looked");
    let why = |why: &str| Word::Why(why.into());
    for (says, stopped, goes) in [
        (vec![Word::Unable, why("too old")], false, "."),
        (vec![Word::Ready, why("why")], true, "."),
        (vec![Word::Ready, Word::Unable], true, "."),
        (vec![why("no room")], true, ""),
        (vec![], true, ""),
    ] {
        let sent = says.iter().flat_map(|word| word.sent().unwrap());
        let sent: String = sent.map(|byte| format!("\\{byte:03o}")).collect();
        let script = format!(
            "#!/bin/sh\ncat > /dev/null\n: > {}\nprintf '{sent}'\n",
            looked.display()
        );
        link_test_kit::programs::write_program(&helper, script).unwrap();
        let mut sleep = link_test_kit::env::command("sleep", &temp);
        let sleep = ChildGroup::spawn(sleep.arg("300")).unwrap();
        let mut covers = Covers {
            go: None,
            program: helper.clone(),
            covered: vec![Covered {
                at: "/a/b".into(),
                gets: Gets::Hidden,
                shown: "/a".into(),
                later: false,
                linked: None,
                twice: None,
                holds: false,
            }],
        };
        let held = pidfd(sleep.id()).unwrap();
        let mut argv = words("bwrap -- lnk-sandbox confine -- true", &temp);
        let waits = covers.waited(&mut argv).unwrap().unwrap();
        let fd = waits.as_raw_fd().to_string();
        assert_eq!(argv[4..6], ["--covered-fd".to_string(), fd]);
        // What the first program inside is told, and that it wasn't before.
        let before = looked.clone();
        let told = std::thread::spawn(move || {
            let mut told = String::new();
            let read = std::fs::File::from(waits).read_to_string(&mut told);
            (read.map(|_| told).unwrap(), before.exists())
        });
        covers.hold(sleep.id(), &held);
        let limit = if stopped { 20_000 } else { 0 };
        assert_eq!(exited(&held, limit).unwrap(), stopped, "{says:?}");
        assert_eq!(told.join().unwrap(), (goes.to_string(), true), "{says:?}");
        std::fs::remove_file(&looked).unwrap();
        if stopped {
            assert!(sleep.try_status().unwrap().is_some());
        }
    }
}

/// A machine that refuses what the helper asks is told from one that's short
/// of something, which another program may have taken, whatever was being done.
#[test]
fn a_machine_that_refuses_is_told_from_one_thats_short() {
    let why = |number| {
        let err = std::io::Error::from_raw_os_error(number);
        anyhow::Error::from(err).context("mounting over a file")
    };
    for refuses in [libc::ENOSYS, libc::EPERM, libc::EACCES, libc::EINVAL] {
        assert!(unable(&why(refuses)), "{refuses}");
    }
    for short in [
        libc::EAGAIN,
        libc::EMFILE,
        libc::ENFILE,
        libc::ENOMEM,
        libc::ENOSPC,
    ] {
        assert!(!unable(&why(short)), "{short}");
    }
    // Refused to a process of several threads, whoever runs it.
    let no_such = join(std::process::id(), Part::Mounts).unwrap_err();
    assert!(no_such.chain().any(|why| why.is::<std::io::Error>()));
}
