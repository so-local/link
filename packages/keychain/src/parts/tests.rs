//! Long secrets over the testing kit's stand-in for `security`. Each step
//! that reads or writes the store is a program of its own, given the
//! stand-in in its environment, so a step can be killed partway.

use super::*;
use link_test_kit::{ChildGroup, TempDir, keychain, process, write_program};
use std::path::{Path, PathBuf};

const STEP: &str = "LNK_TEST_KEYCHAIN_STEP";
const AT: &str = "LNK_TEST_KEYCHAIN_DIR";
const ACCOUNT: &str = "secret/service";

/// The step a test run again is there for, done; whether it was one.
fn stepped() -> bool {
    let Ok(step) = std::env::var(STEP) else {
        return false;
    };
    let dir = PathBuf::from(std::env::var_os(AT).unwrap());
    let out = |text: String| std::fs::write(dir.join("out"), text).unwrap();
    match step.as_str() {
        "set" => {
            let given = std::fs::read_to_string(dir.join("given")).unwrap();
            crate::set(ACCOUNT, &given.into()).unwrap();
        }
        "get" => out(match crate::get(ACCOUNT) {
            Ok(None) => "none".into(),
            Ok(Some(secret)) => format!("some {}", secret.expose_owned()),
            Err(why) => format!("error {why:#}"),
        }),
        "delete" => crate::delete(ACCOUNT).unwrap(),
        "refused" => out(format!("{:#}", crate::delete(ACCOUNT).unwrap_err())),
        "accounts" => out(crate::accounts().unwrap().join(" ")),
        "kept" => {
            let kept = crate::Kept {
                account: ACCOUNT.into(),
                path: dir.join("no-file"),
            };
            out(kept.is_kept().unwrap().to_string());
        }
        other => panic!("no step {other}"),
    }
    true
}

/// A store, and the `security` in front of it: it makes as many changes
/// as `makes` says, and then the program that asks for one more is killed.
/// Where `late` is there, a save's caller is killed as its account's own
/// item is written, which comes a second later, and `came` once it has. It's
/// killed once that write is a session of its own, which its end can't take.
struct Store {
    dir: TempDir,
}

impl Store {
    fn new(name: &str) -> Self {
        let dir = TempDir::new(name);
        let real = keychain::stand_in(&dir.join("keychain"));
        write_program(
            &dir.join("security"),
            format!(
                "#!/bin/sh\nif [ -e '{2}' ] && [ \"$1\" = -i ]; then\n  read -r line\n  \
                 case \"$line\" in *:part:*) printf '%s\\n' \"$line\" | '{1}' -i; exit ;; esac\n  \
                 rm '{2}'\n  \
                 setsid sh -c \"touch '{3}.on'; sleep 1; echo '$line' | '{1}' -i; touch '{3}'\" &\n  \
                 until [ -e '{3}.on' ]; do sleep 0.02; done\n  \
                 kill -9 $PPID; exit 1\nfi\n\
                 case \"$1\" in\n  -i|delete-generic-password)\n    n=$(cat '{0}')\n    \
                 if [ \"$n\" = 0 ]; then kill -9 $PPID; exit 1; fi\n    \
                 echo $((n - 1)) > '{0}' ;;\nesac\nexec '{1}' \"$@\"\n",
                dir.join("makes").display(),
                real.display(),
                dir.join("late").display(),
                dir.join("came").display()
            ),
        )
        .unwrap();
        let store = Self { dir };
        store.makes(999);
        store
    }

    fn makes(&self, changes: usize) {
        std::fs::write(self.dir.join("makes"), changes.to_string()).unwrap();
    }

    /// Has the store let go of no part from now on.
    fn keeps_parts(&self) {
        let security = self.dir.join("security");
        let real = std::fs::read_to_string(&security).unwrap();
        let refuses = "#!/bin/sh\ncase \"$*\" in delete-*:part:*) exit 36 ;; esac\n";
        write_program(&security, real.replacen("#!/bin/sh\n", refuses, 1)).unwrap();
    }

    /// Runs `step`: whether it ended well, and what it answered.
    fn step(&self, step: &str) -> (bool, String) {
        let dir: &Path = &self.dir;
        let out = dir.join("out");
        std::fs::write(&out, "").unwrap();
        let log = dir.join("step.log");
        let thread = std::thread::current();
        let mut command = process::rerun(thread.name().unwrap(), dir, &log).unwrap();
        command
            .env(STEP, step)
            .env(AT, dir)
            .env(keychain::SECURITY, dir.join("security"));
        let child = ChildGroup::spawn(&mut command).unwrap();
        let status = link_test_kit::eventually(
            "a step over the stand-in",
            std::time::Duration::from_secs(30),
            || child.try_status().unwrap(),
        );
        (status.success(), std::fs::read_to_string(out).unwrap())
    }

    fn does(&self, step: &str) -> String {
        let (well, out) = self.step(step);
        assert!(
            well,
            "{step}: {}",
            process::rerun_said(&self.dir.join("step.log"))
        );
        out
    }

    fn give(&self, secret: &str) {
        std::fs::write(self.dir.join("given"), secret).unwrap();
    }

    fn set(&self, secret: &str) {
        self.give(secret);
        self.does("set");
    }

    /// Each item's file.
    fn items(&self) -> Vec<PathBuf> {
        let mut found: Vec<_> = match std::fs::read_dir(self.dir.join("keychain/items/secret")) {
            Ok(items) => items.map(|item| item.unwrap().path()).collect(),
            Err(_) => Vec::new(),
        };
        found.sort();
        found
    }
}

/// `length` bytes on several lines, each its own, with characters of two
/// and three bytes among them, so a part never ends inside one.
fn long(word: &str, length: usize) -> String {
    let mut text = String::new();
    for line in 0.. {
        if text.len() >= length {
            break;
        }
        text += &format!("{word} é€ {line} \"quoted\"\n");
    }
    text
}

/// A secret no single item takes is kept over several, reads back whole,
/// and is one account in the list. A short one keeps its one item.
#[test]
fn a_long_secret_is_kept_and_reads_back_whole() {
    if stepped() {
        return;
    }
    let store = Store::new("keychain-long");
    store.set("short");
    assert_eq!(store.items().len(), 1);
    for length in [2000, 2400, 3300, 12_000] {
        let secret = long("made-up", length);
        store.set(&secret);
        assert_eq!(store.does("get"), format!("some {secret}"));
        assert!(store.items().len() > 2);
        assert_eq!(store.does("accounts"), ACCOUNT);
        assert_eq!(store.does("kept"), "true");
    }
    store.set("short again");
    assert_eq!(store.does("get"), "some short again");
    assert_eq!(store.items().len(), 1, "the long one's parts are gone");
    // One that reads as the item naming parts is a secret like any other.
    let odd = format!("{MARK} abc");
    store.set(&odd);
    assert_eq!(store.does("get"), format!("some {odd}"));
    store.does("delete");
    assert_eq!(store.does("get"), "none");
    assert!(store.items().is_empty(), "{:?}", store.items());
}

/// A save killed at any step leaves the old secret or the new one, whole,
/// and the next save leaves none of the parts it left.
#[test]
fn a_save_cut_at_any_step_leaves_one_secret_whole() {
    if stepped() {
        return;
    }
    let (first, second) = (long("first", 2100), long("second", 4100));
    for (old, new) in [
        (first.as_str(), second.as_str()),
        ("short", &second),
        (&first, "short"),
    ] {
        let store = Store::new("keychain-cut");
        store.set(old);
        let clean = store.items().len();
        let (mut before, mut after) = (0, 0);
        for makes in 0.. {
            store.give(new);
            store.makes(makes);
            let (done, _) = store.step("set");
            store.makes(999);
            if done {
                break;
            }
            match store.does("get") {
                kept if kept == format!("some {old}") => before += 1,
                kept if kept == format!("some {new}") => after += 1,
                kept => panic!("cut at change {makes}: {:.80}", kept),
            }
            assert_eq!(store.does("accounts"), ACCOUNT);
            store.set(old);
            assert_eq!(store.items().len(), clean, "cut at change {makes}");
        }
        assert!(before > 0, "{before} before, {after} after");
        // Only what goes after the new one is there can be cut after it.
        assert_eq!(after > 0, old != "short", "{before} before, {after} after");
    }
}

/// A first save killed leaves no secret, and its parts are in the list,
/// so an uninstall takes them; so is what a killed removal leaves.
#[test]
fn parts_a_killed_save_or_removal_left_are_listed_and_go() {
    if stepped() {
        return;
    }
    let store = Store::new("keychain-left");
    let secret = long("made-up", 5000);
    store.give(&secret);
    store.makes(2);
    assert!(!store.step("set").0);
    store.makes(999);
    let gone = |left: &str| {
        assert!(!store.items().is_empty(), "{left}");
        assert_eq!(store.does("get"), "none", "{left}");
        assert_eq!(store.does("kept"), "false", "{left}");
        assert_eq!(store.does("accounts"), ACCOUNT, "{left}");
        store.does("delete");
        assert!(store.items().is_empty(), "{left}: {:?}", store.items());
        assert_eq!(store.does("accounts"), "", "{left}");
    };
    gone("a save");
    store.set(&secret);
    store.makes(1);
    assert!(!store.step("delete").0);
    store.makes(999);
    gone("a removal");
}

/// A save that waits its turn behind one killed as `security` still wrote
/// for it is the one kept: the late write comes before it, never after.
#[test]
#[cfg(target_os = "linux")]
fn a_write_whose_save_was_killed_never_lands_on_the_next() {
    if stepped() {
        return;
    }
    let store = Store::new("keychain-late");
    store.give(&long("first", 3000));
    std::fs::write(store.dir.join("late"), "").unwrap();
    assert!(!store.step("set").0);
    let second = long("second", 3000);
    store.set(&second);
    link_test_kit::eventually("the late write", std::time::Duration::from_secs(20), || {
        store.dir.join("came").exists()
    });
    assert_eq!(store.does("get"), format!("some {second}"));
}

/// A removal that can't take every part is an error naming the items
/// left, which hold some of the secret, and none of what they hold.
#[test]
fn a_removal_names_the_parts_that_stay() {
    if stepped() {
        return;
    }
    let store = Store::new("keychain-stay");
    store.set(&long("made-up", 3000));
    store.keeps_parts();
    let said = store.does("refused");
    assert!(said.contains(&format!("link:{ACCOUNT}:part:")), "{said}");
    assert!(!said.contains("made-up"), "{said}");
}

/// What a killed first save left goes with any account's next save: its
/// own may never come.
#[test]
fn parts_of_an_account_never_saved_go_with_any_save() {
    if stepped() {
        return;
    }
    let store = Store::new("keychain-orphans");
    let left = store.dir.join("keychain/items/secret/other:part:0a:0");
    std::fs::create_dir_all(left.parent().unwrap()).unwrap();
    std::fs::write(&left, "made-up").unwrap();
    store.set("short");
    assert!(!left.exists());
    assert_eq!(store.does("accounts"), ACCOUNT);
}

/// A long secret with a part missing or changed is an error that says so
/// and shows none of it, and saving it again makes it whole.
#[test]
fn a_damaged_long_secret_is_an_error_until_its_saved_again() {
    if stepped() {
        return;
    }
    let store = Store::new("keychain-damaged");
    let secret = long("made-up", 5000);
    let part = || {
        let mut items = store.items();
        items.retain(|item| item.display().to_string().contains(":part:"));
        items.pop().unwrap()
    };
    let damages: [&dyn Fn(&Path); 2] = [&|part| std::fs::remove_file(part).unwrap(), &|part| {
        std::fs::write(part, "something else").unwrap()
    }];
    for damage in damages {
        store.set(&secret);
        damage(&part());
        let said = store.does("get");
        assert!(said.starts_with("error "), "{said:.80}");
        assert!(said.contains("save it again"), "{said}");
        assert!(!said.contains("made-up"), "the error holds the secret");
    }
    store.set(&secret);
    assert_eq!(store.does("get"), format!("some {secret}"));
}
