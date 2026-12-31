//! A Mac's Keychain, of a stand-in for Apple's `security`: what keeps a
//! cloud's secrets there keeps them through a save that stops.

use super::*;

/// A run that changes a section, as rclone does with a sign-in's token,
/// saves it again. A Keychain that takes no new value then, as one that
/// locks does, still holds the old one.
#[test]
fn a_save_the_keychain_stops_loses_no_password() {
    let home = TempDir::new("storage-keychain-stops");
    let safe = home.join(".lnk/safe/storage");
    std::fs::create_dir_all(&safe).unwrap();
    std::fs::create_dir_all(home.join("Link/Drive")).unwrap();
    std::fs::create_dir_all(home.join("disk/bucket")).unwrap();
    let clouds = drive_cloud(&home, "disk", "personal", true);
    std::fs::write(safe.join("clouds.toml"), format!("schema = 1\n{clouds}")).unwrap();
    std::fs::write(
        safe.join("rclone.conf"),
        "[disk]\ntype = local\n\n[disk-personal-crypt]\ntype = crypt\nremote = disk:bucket\n",
    )
    .unwrap();
    let list = "schema = 1\n[sections]\ndisk-personal-crypt = [\"password\"]\n";
    std::fs::write(safe.join("rclone-keychain.toml"), list).unwrap();
    let keychain = link_test_kit::keychain::stand_in(&home.join("keychain"));
    let item = home.join("keychain/items/storage/disk-personal-crypt/password");
    std::fs::create_dir_all(item.parent().unwrap()).unwrap();
    std::fs::write(&item, "made-up").unwrap();
    // It answers, and takes nothing new.
    let locked = home.join("security");
    write_program(
        &locked,
        format!(
            "#!/bin/sh\nif [ \"$1\" = -i ]; then cat > /dev/null; exit 36; fi\nexec '{}' \"$@\"\n",
            keychain.display()
        ),
    )
    .unwrap();
    let rclone = home.join("rclone");
    write_program(
        &rclone,
        r#"#!/bin/sh
sed 's/^type = crypt$/&\ntoken = fresh/' "$2" > "$2.new" && mv "$2.new" "$2"
case "$*" in
  *"backend features"*) echo '{"Hashes": [], "Features": {}}' ;;
  *" lsjson "*) echo '[]' ;;
esac
"#,
    )
    .unwrap();
    let program = std::env::var_os("LNK_TEST_STORAGE_PROGRAM")
        .unwrap_or_else(|| env!("CARGO_BIN_EXE_lnk-storage").into());
    let done = env::command(program, &home)
        .env("LNK_RCLONE", &rclone)
        .env("LNK_SECURITY", &locked)
        .args(["list", "--tree", "--refresh"])
        .output()
        .unwrap();
    let says = said(&done.stderr);
    assert!(says.contains("could not be saved"), "{says}");
    assert_eq!(
        std::fs::read_to_string(&item).unwrap_or_default(),
        "made-up"
    );
    let listed = std::fs::read_to_string(safe.join("rclone-keychain.toml")).unwrap();
    assert!(listed.contains("password"), "{listed}");
}

/// A Keychain that can't keep an encrypted bucket's password (locked, or
/// asking for a person) fails `lnk storage create`: no bucket is made, and
/// the password is in no file.
#[test]
#[cfg(unix)]
fn a_failing_keychain_fails_create_and_keeps_no_file() {
    let home = TempDir::new("storage-refusing");
    let rclone = home.join("rclone");
    write_program(
        &rclone,
        format!(
            r#"#!/bin/sh
echo "$*" >> "{log}"
case "$*" in
  *"config providers"*) echo '[{{"Name": "b2", "Options": []}}]' ;;
  *"backend features"*) echo '{{"Features": {{"BucketBased": true}}}}' ;;
  *obscure*) cat > /dev/null; echo OBSCURED-PASSWORD ;;
esac
"#,
            log = home.join("rclone.log").display()
        ),
    )
    .unwrap();
    let refusing = link_test_kit::keychain::refusing(&home.join("keychain"));
    let program = std::env::var_os("LNK_TEST_STORAGE_PROGRAM")
        .unwrap_or_else(|| env!("CARGO_BIN_EXE_lnk-storage").into());
    let out = env::command(program, &home)
        .env("LNK_RCLONE", &rclone)
        .env("LNK_SECURITY", &refusing)
        .args(["create", "b2", "--setting", "account=x"])
        .args(["--encrypt", "--yes"])
        .output()
        .unwrap();
    assert!(!out.status.success(), "{}", said(&out.stdout));
    assert!(
        said(&out.stderr).contains("Keychain"),
        "{}",
        said(&out.stderr)
    );
    let log = std::fs::read_to_string(home.join("rclone.log")).unwrap_or_default();
    assert!(!log.lines().any(|l| l.contains(" mkdir ")), "{log}");
    let conf =
        std::fs::read_to_string(home.join(".lnk/safe/storage/rclone.conf")).unwrap_or_default();
    assert!(!conf.contains("OBSCURED-PASSWORD"), "{conf}");
}

/// A remote renamed or copied in rclone's own setup keeps its password,
/// which is in the Keychain and rclone never sees, and one deleted there
/// leaves it: it may be the only copy.
#[test]
fn a_remote_renamed_in_the_setup_keeps_its_password() {
    let home = TempDir::new("storage-keychain-renamed");
    let safe = home.join(".lnk/safe/storage");
    std::fs::create_dir_all(&safe).unwrap();
    let items = home.join("keychain/items/storage");
    let keychain = link_test_kit::keychain::stand_in(&home.join("keychain"));
    let rclone = home.join("rclone");
    // Its setup, as the person edits: the script beside it.
    write_program(
        &rclone,
        format!(
            "#!/bin/sh\nsed -f '{}' \"$2\" > \"$2.new\" && mv \"$2.new\" \"$2\"\n",
            home.join("edit").display()
        ),
    )
    .unwrap();
    let setup = |edit: &str| {
        for name in ["old", "other"] {
            std::fs::create_dir_all(items.join(name)).unwrap();
            std::fs::write(items.join(name).join("password"), format!("made-up-{name}")).unwrap();
        }
        std::fs::write(
            safe.join("rclone.conf"),
            "[old]\ntype = crypt\nremote = b2:mine\n\n[other]\ntype = crypt\nremote = b2:x\n\n",
        )
        .unwrap();
        let list = "schema = 1\n[sections]\nold = [\"password\"]\nother = [\"password\"]\n";
        std::fs::write(safe.join("rclone-keychain.toml"), list).unwrap();
        std::fs::write(home.join("edit"), edit).unwrap();
        let program = std::env::var_os("LNK_TEST_STORAGE_PROGRAM")
            .unwrap_or_else(|| env!("CARGO_BIN_EXE_lnk-storage").into());
        let done = env::command(program, &home)
            .env("LNK_RCLONE", &rclone)
            .env("LNK_SECURITY", &keychain)
            .args(["rclone", "config"])
            .output()
            .unwrap();
        assert!(done.status.success(), "{}", said(&done.stderr));
        std::fs::read_to_string(safe.join("rclone-keychain.toml")).unwrap()
    };
    let password =
        |name: &str| std::fs::read_to_string(items.join(name).join("password")).unwrap_or_default();
    // Renamed.
    let listed = setup("s/^\\[old\\]$/[new]/");
    assert_eq!(password("new"), "made-up-old");
    assert_eq!(password("old"), "");
    assert_eq!(password("other"), "made-up-other");
    assert!(
        listed.contains("new") && !listed.contains("old"),
        "{listed}"
    );
    // Renamed and changed too, or deleted: nothing says whose it is now.
    for edit in ["s/^\\[old\\]$/[new]/;s/mine/yours/", "/^\\[old\\]$/,/^$/d"] {
        std::fs::remove_dir_all(&items).unwrap();
        let listed = setup(edit);
        assert_eq!(password("old"), "made-up-old", "{edit}");
        assert_eq!(password("new"), "", "{edit}");
        assert!(listed.contains("old"), "{listed}");
    }
    // Copied: both have it.
    let copied = "/^remote = b2:mine$/a\\\n\\\n[new]\\\ntype = crypt\\\nremote = b2:mine";
    let listed = setup(copied);
    assert_eq!(password("old"), "made-up-old");
    assert_eq!(password("new"), "made-up-old");
    assert!(listed.contains("old") && listed.contains("new"), "{listed}");
    std::fs::remove_dir_all(items.join("new")).unwrap();
    // One deleted, and another given its name: it's the other's now.
    let listed = setup("/^\\[old\\]$/,/^$/d;s/^\\[other\\]$/[old]/");
    assert_eq!(password("old"), "made-up-other");
    assert_eq!(password("other"), "");
    assert!(!listed.contains("other"), "{listed}");
    // Each given the other's name.
    setup("s/^\\[old\\]$/[was]/;s/^\\[other\\]$/[old]/;s/^\\[was\\]$/[other]/");
    assert_eq!(password("old"), "made-up-other");
    assert_eq!(password("other"), "made-up-old");
    // Given the same settings as another, which still has its own: each
    // keeps the password it had.
    setup("s/^remote = b2:mine$/remote = b2:x/");
    assert_eq!(password("old"), "made-up-old");
    assert_eq!(password("other"), "made-up-other");
    // Given another there: that's the one from here on.
    let listed = setup("s/^remote = b2:mine$/&\\npassword = another/");
    assert_eq!(password("old"), "");
    assert!(!listed.contains("old"), "{listed}");
    let kept = std::fs::read_to_string(safe.join("rclone.conf")).unwrap();
    assert!(kept.contains("password = another"), "{kept}");
}

/// A setting the engine changed that the Keychain can't keep leaves the
/// one it had, there and in the list, so the cloud still signs in. One it
/// can keep takes its place, and one the engine dropped goes.
#[test]
fn a_secret_the_keychain_cant_keep_leaves_the_last() {
    use link_test_kit::keychain;
    let home = TempDir::new("storage-keychain");
    let safe = home.join(".lnk/safe/storage");
    let items = home.join("keychain/items/storage/b2");
    std::fs::create_dir_all(&safe).unwrap();
    std::fs::create_dir_all(&items).unwrap();
    std::fs::write(safe.join("rclone.conf"), "[b2]\ntype = b2\n").unwrap();
    std::fs::write(
        safe.join("rclone-keychain.toml"),
        "schema = 1\n[sections]\nb2 = [\"secret_access_key\", \"session_token\"]\n",
    )
    .unwrap();
    std::fs::write(items.join("secret_access_key"), "first").unwrap();
    std::fs::write(items.join("session_token"), "spent").unwrap();
    // The engine saves a new key in its config file, as one refreshed is.
    let rclone = home.join("rclone");
    write_program(
        &rclone,
        "#!/bin/sh\nprintf '[b2]\\ntype = b2\\nsecret_access_key = %s\\n' \"$(cat \"$0.key\")\" > \"$2\"\n",
    )
    .unwrap();
    // It refuses one key, whose hex this is.
    let refuses = home.join("security");
    write_program(
        &refuses,
        format!(
            "#!/bin/sh\nif [ \"$1\" = -i ]; then\n  read -r line\n  \
             case \"$line\" in *' 6b6b6b'*) exit 36 ;; esac\n  \
             printf '%s\\n' \"$line\" | '{0}' -i\n  exit\nfi\nexec '{0}' \"$@\"\n",
            keychain::stand_in(&home.join("keychain")).display()
        ),
    )
    .unwrap();
    let run = |key: &str| {
        std::fs::write(home.join("rclone.key"), key).unwrap();
        let program = std::env::var_os("LNK_TEST_STORAGE_PROGRAM")
            .unwrap_or_else(|| env!("CARGO_BIN_EXE_lnk-storage").into());
        let out = env::command(program, &home)
            .env("LNK_RCLONE", &rclone)
            .env(keychain::SECURITY, &refuses)
            .args(["rclone", "lsf", "b2:"])
            .output()
            .unwrap();
        assert!(out.status.success(), "{}", said(&out.stderr));
        said(&out.stderr)
    };
    let list = || std::fs::read_to_string(safe.join("rclone-keychain.toml")).unwrap_or_default();
    let says = run("kkk");
    assert!(says.contains("could not be saved"), "{says}");
    let kept = std::fs::read_to_string(items.join("secret_access_key")).unwrap_or_default();
    assert_eq!(kept, "first", "{says}");
    assert!(list().contains("secret_access_key"), "{}", list());

    let says = run("second");
    let kept = std::fs::read_to_string(items.join("secret_access_key")).unwrap();
    assert_eq!(kept, "second", "{says}");
    assert!(!items.join("session_token").exists());
    assert!(list().contains("secret_access_key") && !list().contains("session_token"));
}

/// Two given each other's name, by a setup the Keychain stops halfway:
/// each has the one it had, or, when that can't be put back, it's said where
/// it is.
#[test]
fn a_swap_the_keychain_stops_loses_no_password() {
    let home = TempDir::new("storage-keychain-swap");
    let safe = home.join(".lnk/safe/storage");
    std::fs::create_dir_all(&safe).unwrap();
    let items = home.join("keychain/items/storage");
    let config =
        "[old]\ntype = crypt\nremote = b2:mine\n\n[other]\ntype = crypt\nremote = b2:x\n\n";
    let list = "schema = 1\n[sections]\nold = [\"password\"]\nother = [\"password\"]\n";
    let keychain = link_test_kit::keychain::stand_in(&home.join("keychain"));
    // It takes as many new values as `takes` says, then locks.
    let locks = home.join("security");
    write_program(
        &locks,
        format!(
            "#!/bin/sh\nif [ \"$1\" = -i ]; then\n  n=$(cat '{0}')\n  \
             if [ \"$n\" = 0 ]; then cat > /dev/null; [ ! -e '{2}' ] || echo 99 > '{0}'; exit 36; fi\n  \
             echo $((n - 1)) > '{0}'\nfi\nexec '{1}' \"$@\"\n",
            home.join("takes").display(),
            keychain.display(),
            home.join("once").display()
        ),
    )
    .unwrap();
    let rclone = home.join("rclone");
    write_program(
        &rclone,
        "#!/bin/sh\nsed 's/^\\[old\\]$/[was]/;s/^\\[other\\]$/[old]/;s/^\\[was\\]$/[other]/' \
         \"$2\" > \"$2.new\" && mv \"$2.new\" \"$2\"\n",
    )
    .unwrap();
    let run = || {
        let program = std::env::var_os("LNK_TEST_STORAGE_PROGRAM")
            .unwrap_or_else(|| env!("CARGO_BIN_EXE_lnk-storage").into());
        env::command(program, &home)
            .env("LNK_RCLONE", &rclone)
            .env("LNK_SECURITY", &locks)
            .args(["rclone", "config"])
            .output()
            .unwrap()
    };
    for (takes, once) in (0..=4).flat_map(|takes| [(takes, false), (takes, true)]) {
        if once {
            std::fs::write(home.join("once"), "").unwrap();
        } else if home.join("once").exists() {
            std::fs::remove_file(home.join("once")).unwrap();
        }
        if items.exists() {
            std::fs::remove_dir_all(&items).unwrap();
        }
        for name in ["old", "other"] {
            std::fs::create_dir_all(items.join(name)).unwrap();
            std::fs::write(items.join(name).join("password"), format!("made-up-{name}")).unwrap();
        }
        std::fs::write(safe.join("rclone.conf"), config).unwrap();
        std::fs::write(safe.join("rclone-keychain.toml"), list).unwrap();
        std::fs::write(home.join("takes"), takes.to_string()).unwrap();
        let done = run();
        let says = said(&done.stderr);
        assert_eq!(done.status.success(), takes == 4, "{takes}: {says}");
        let kept = passwords(&items);
        for password in ["made-up-old", "made-up-other"] {
            assert!(kept.values().any(|p| p == password), "{takes}: {kept:?}");
        }
        assert_eq!(
            says.contains("lnk storage rclone config"),
            takes < 4,
            "{says}"
        );
        // It takes them again: as if the setup never ran.
        if once && takes < 4 {
            assert_eq!(kept.len(), 2, "{takes}: {kept:?}");
            assert_eq!(kept["old"], "made-up-old");
            assert_eq!(kept["other"], "made-up-other");
            let listed = std::fs::read_to_string(safe.join("rclone-keychain.toml")).unwrap();
            assert!(!listed.contains("before"), "{listed}");
        }
        if takes == 4 {
            assert_eq!(kept.len(), 2, "{kept:?}");
            assert_eq!(kept["old"], "made-up-other");
            assert_eq!(kept["other"], "made-up-old");
        }
        // One of them written over, both are where it says.
        if takes == 3 && !once {
            assert!(says.contains("old:before and other:before"), "{says}");
        }
        // Unlocked and run again, as it says: the swap, and nothing lost.
        if !once && takes < 4 {
            std::fs::write(home.join("takes"), "99").unwrap();
            let done = run();
            assert!(done.status.success(), "{takes}: {}", said(&done.stderr));
            let kept = passwords(&items);
            assert_eq!(kept.len(), 2, "{takes}: {kept:?}");
            assert_eq!(kept["old"], "made-up-other", "{takes}");
            assert_eq!(kept["other"], "made-up-old", "{takes}");
        }
    }
}

/// The passwords in the stand-in's folder `items`, by section.
fn passwords(items: &std::path::Path) -> std::collections::BTreeMap<String, String> {
    let mut kept = std::collections::BTreeMap::new();
    for section in std::fs::read_dir(items).unwrap() {
        let section = section.unwrap();
        if let Ok(password) = std::fs::read_to_string(section.path().join("password")) {
            kept.insert(section.file_name().into_string().unwrap(), password);
        }
    }
    kept
}

/// The same swap killed at any change it makes to the Keychain: the next
/// command, whichever it is, leaves each cloud with its own password.
#[test]
fn a_swap_killed_midway_is_settled_by_the_next_command() {
    let home = TempDir::new("storage-keychain-killed");
    let safe = home.join(".lnk/safe/storage");
    std::fs::create_dir_all(&safe).unwrap();
    let items = home.join("keychain/items/storage");
    let config =
        "[old]\ntype = crypt\nremote = b2:mine\n\n[other]\ntype = crypt\nremote = b2:x\n\n";
    let keychain = link_test_kit::keychain::stand_in(&home.join("keychain"));
    // It makes as many changes as `makes` says, then its caller is killed.
    let kills = home.join("security");
    write_program(
        &kills,
        format!(
            "#!/bin/sh\ncase \"$1\" in\n  -i|delete-generic-password)\n    n=$(cat '{0}')\n    \
             if [ \"$n\" = 0 ]; then kill -9 $PPID; exit 1; fi\n    \
             echo $((n - 1)) > '{0}' ;;\nesac\nexec '{1}' \"$@\"\n",
            home.join("makes").display(),
            keychain.display()
        ),
    )
    .unwrap();
    let rclone = home.join("rclone");
    write_program(
        &rclone,
        "#!/bin/sh\ncase \"$*\" in *lsf*) exit 0 ;; esac\n\
         sed 's/^\\[old\\]$/[was]/;s/^\\[other\\]$/[old]/;s/^\\[was\\]$/[other]/' \
         \"$2\" > \"$2.new\" && mv \"$2.new\" \"$2\"\n",
    )
    .unwrap();
    let run = |args: &[&str]| {
        let program = std::env::var_os("LNK_TEST_STORAGE_PROGRAM")
            .unwrap_or_else(|| env!("CARGO_BIN_EXE_lnk-storage").into());
        env::command(program, &home)
            .env("LNK_RCLONE", &rclone)
            .env("LNK_SECURITY", &kills)
            .args(args)
            .output()
            .unwrap()
    };
    // The next command comes as the setup left the file, or once someone
    // has written another cloud in it by hand.
    let by_hand = "\n[third]\ntype = local\n";
    let (mut before, mut after) = (0, 0);
    for (makes, edit) in (0..).flat_map(|makes| [(makes, ""), (makes, by_hand)]) {
        if items.exists() {
            std::fs::remove_dir_all(&items).unwrap();
        }
        for name in ["old", "other"] {
            std::fs::create_dir_all(items.join(name)).unwrap();
            std::fs::write(items.join(name).join("password"), format!("made-up-{name}")).unwrap();
        }
        std::fs::write(safe.join("rclone.conf"), config).unwrap();
        let list = "schema = 1\n[sections]\nold = [\"password\"]\nother = [\"password\"]\n";
        std::fs::write(safe.join("rclone-keychain.toml"), list).unwrap();
        std::fs::write(home.join("makes"), makes.to_string()).unwrap();
        if run(&["rclone", "config"]).status.success() {
            break;
        }
        std::fs::write(home.join("makes"), "99").unwrap();
        let left = std::fs::read_to_string(safe.join("rclone.conf")).unwrap();
        std::fs::write(safe.join("rclone.conf"), format!("{left}{edit}")).unwrap();
        let next = run(&["rclone", "lsf", "old:"]);
        assert!(next.status.success(), "{makes}: {}", said(&next.stderr));
        let saved = left != config;
        let (old, other) = match saved {
            true => ("made-up-other", "made-up-old"),
            false => ("made-up-old", "made-up-other"),
        };
        let kept = passwords(&items);
        assert_eq!(kept.len(), 2, "{makes}: {kept:?}");
        assert_eq!((&*kept["old"], &*kept["other"]), (old, other), "{makes}");
        let listed = std::fs::read_to_string(safe.join("rclone-keychain.toml")).unwrap();
        assert!(!listed.contains("before"), "{makes}: {listed}");
        match saved {
            true => after += 1,
            false => before += 1,
        }
    }
    assert!(before >= 4 && after >= 1, "{before} and {after}");
}
