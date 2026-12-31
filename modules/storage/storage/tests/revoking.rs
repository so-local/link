//! `lnk storage revoke` where the cloud account a key was made in isn't
//! the one connected under its name any more: a stand-in `lnk cloud` and
//! adapter, whose account is what `account` in the test's folder says.

link_test_kit::program!(system);

use link_test_kit::{TempDir, env, write_program};

const OWNER: &str = "job:k3v9q2x7m1ab";
const BUCKET: &str = "lnk-bucket-k3v9q2x7m1ab";

fn storage(home: &TempDir, args: &[&str]) -> (bool, String) {
    let program = std::env::var_os("LNK_TEST_STORAGE_PROGRAM")
        .unwrap_or_else(|| env!("CARGO_BIN_EXE_lnk-storage").into());
    let out = env::command(program, home)
        .env("LNK_EXE", home.join("bin/lnk"))
        .env(
            "PATH",
            format!("{}:/usr/bin:/bin", home.join("bin").display()),
        )
        .args(args)
        .output()
        .unwrap();
    let said = [out.stdout, out.stderr].concat();
    (
        out.status.success(),
        String::from_utf8_lossy(&said).into_owned(),
    )
}

/// A home whose job has a bucket in the account `first`, `lnk cloud`'s
/// `work`.
fn home(test: &str) -> TempDir {
    let home = TempDir::new(test);
    let safe = home.join(".lnk/safe/storage");
    std::fs::create_dir_all(&safe).unwrap();
    std::fs::create_dir_all(home.join("bin")).unwrap();
    std::fs::write(
        safe.join("clouds.toml"),
        format!(
            "schema = 1\n[[cloud]]\nname = \"work\"\nkind = \"gcp\"\naccount = \"work\"\n\
             [cloud.buckets.\"{OWNER}\"]\nid = \"a1b2c3d4e5f6\"\nname = \"{BUCKET}\"\n"
        ),
    )
    .unwrap();
    std::fs::write(home.join("account"), "first").unwrap();
    write_program(
        &home.join("bin/lnk"),
        format!(
            "#!/bin/sh\ncase \"$*\" in\n\
             'cloud list --json') [ -f {0}/no-cloud-list ] && exit 1 || echo '[{{\"name\": \"work\", \"kind\": \"fake\"}}]' ;;\n\
             'cloud env work --json') echo '{{\"name\": \"work\", \"kind\": \"fake\", \"place\": \"moon-1\", \"env\": {{}}}}' ;;\n\
             *) exit 1 ;;\nesac\n",
            home.display()
        ),
    )
    .unwrap();
    // Only `first` has the bucket, until it's deleted there.
    write_program(
        &home.join("bin/lnk-fake"),
        format!(
            "#!/bin/sh\ncat > /dev/null\naccount=$(cat {0}/account)\necho \"$1\" >> {0}/asked\n\
             case \"$1\" in\n\
             buckets) if [ -f {0}/down ]; then exit 1; fi; if [ $account = first ] && [ ! -f {0}/deleted ]; then found='{{\"bucket\": \"{BUCKET}\", \"place\": \"moon-1\", \"labels\": {{\"lnk-folder\": \"job-k3v9q2x7m1ab\", \"lnk-folder-name\": \"nightly\"}}}}'; fi\n\
             echo \"{{\\\"cloud_account\\\": \\\"$account\\\", \\\"buckets\\\": [$found]}}\" ;;\n\
             bucket-credential) echo '{{\"credential\": {{\"key\": \"made-up\"}}}}' ;;\n\
             *) echo \"{{\\\"cloud_account\\\": \\\"$account\\\"}}\" ;;\nesac\n",
            home.display()
        ),
    )
    .unwrap();
    home
}

/// The account connected now never had the key, so its "nothing to revoke"
/// isn't believed: the key may still work, which is said with the account
/// to connect. The account that made it is believed, its bucket there or
/// not.
#[test]
fn a_key_made_in_another_account_isnt_said_to_be_revoked() {
    let home = home("storage-revoking");
    let (made, said) = storage(&home, &["keys", "--owner", OWNER]);
    assert!(made, "{said}");
    assert!(said.contains(BUCKET), "{said}");

    std::fs::write(home.join("account"), "second").unwrap();
    let (revoked, said) = storage(&home, &["revoke", "--owner", OWNER]);
    assert!(!revoked, "{said}");
    assert!(said.contains("first") && said.contains("second"), "{said}");
    assert!(said.contains("lnk cloud connect"), "{said}");

    std::fs::write(home.join("account"), "first").unwrap();
    std::fs::write(home.join("deleted"), "").unwrap();
    let (revoked, said) = storage(&home, &["revoke", "--owner", OWNER]);
    assert!(revoked, "{said}");
    assert!(
        std::fs::read_to_string(home.join("asked"))
            .unwrap()
            .ends_with("revoke-key\n")
    );
}

/// `lnk cloud list` failing to name the accounts isn't read as no
/// accounts: the revoke fails rather than answer done without having
/// looked, since a key of the owner's may live in an account it couldn't
/// list. An account is still recorded, so there is something to be sure of.
#[test]
fn a_cloud_list_that_fails_isnt_read_as_no_accounts() {
    let home = home("storage-revoke-no-list");
    std::fs::write(home.join("no-cloud-list"), "").unwrap();
    let (revoked, said) = storage(&home, &["revoke", "--owner", OWNER]);
    assert!(
        !revoked,
        "a failure to list the accounts isn't read as revoked: {said}"
    );
    assert!(
        said.contains("clouds"),
        "names that it couldn't reach the clouds to revoke: {said}"
    );
}

/// A cloud that can't answer when revoke looks for the owner's buckets
/// isn't read as having none: the revoke fails, naming the cloud, so the
/// key it couldn't reach to revoke isn't taken as gone and the owed note
/// stays. The owner has a bucket recorded there with no account to aim at.
#[test]
fn a_cloud_that_cant_be_asked_fails_the_revoke_naming_it() {
    let home = home("storage-revoke-down");
    std::fs::write(home.join("down"), "").unwrap();
    let (revoked, said) = storage(&home, &["revoke", "--owner", OWNER]);
    assert!(
        !revoked,
        "a cloud it couldn't ask isn't read as revoked: {said}"
    );
    assert!(
        said.contains("work"),
        "names the cloud it couldn't ask: {said}"
    );
    // It never believed the key gone by skipping the cloud: it asked, and
    // that ask is the only cloud call it made.
    assert_eq!(
        std::fs::read_to_string(home.join("asked")).unwrap(),
        "buckets\n"
    );
}

const AGENT: &str = "agent:a1b2c3d4e5f6";

/// A home whose agent has a bucket in `lnk cloud`'s `work`, with a stand-in
/// `lnk` and adapter like [`home`]'s, the adapter noting each command it's
/// asked in `asked`. With `revoke_ok` false the adapter fails `revoke-key`,
/// standing for a cloud that can't be reached to revoke.
fn agent_home(test: &str, revoke_ok: bool) -> TempDir {
    let home = TempDir::new(test);
    let safe = home.join(".lnk/safe/storage");
    std::fs::create_dir_all(&safe).unwrap();
    std::fs::create_dir_all(home.join("bin")).unwrap();
    std::fs::write(
        safe.join("clouds.toml"),
        format!(
            "schema = 1\n[[cloud]]\nname = \"work\"\nkind = \"gcp\"\naccount = \"work\"\n\
             [cloud.buckets.\"{AGENT}\"]\nid = \"a1b2c3d4e5f6\"\nname = \"lnk-bucket-agent\"\n"
        ),
    )
    .unwrap();
    write_program(
        &home.join("bin/lnk"),
        "#!/bin/sh\ncase \"$*\" in\n\
         'cloud list --json') echo '[{\"name\": \"work\", \"kind\": \"fake\"}]' ;;\n\
         'cloud env work --json') echo '{\"name\": \"work\", \"kind\": \"fake\", \"place\": \"moon-1\", \"env\": {}}' ;;\n\
         *) exit 1 ;;\nesac\n",
    )
    .unwrap();
    let fail = if revoke_ok {
        ""
    } else {
        "if [ \"$1\" = revoke-key ]; then echo 'the cloud could not be reached' >&2; exit 1; fi\n"
    };
    write_program(
        &home.join("bin/lnk-fake"),
        format!(
            "#!/bin/sh\ncat > /dev/null\necho \"$1\" >> {0}/asked\n{1}\
             echo '{{\"cloud_account\": \"work\"}}'\n",
            home.display(),
            fail
        ),
    )
    .unwrap();
    home
}

/// Disconnecting a cloud an agent backs up to revokes the box keys to its
/// buckets now, while the cloud can still be asked, so no box keeps one this
/// cloud can't be reached to revoke once it's gone. The buckets stay. With
/// `--yes` it says all the same that a box the agent runs on stops backing up
/// there, so the person reads what the disconnect does even where they didn't
/// stop to be asked.
#[test]
fn disconnecting_an_agents_cloud_revokes_its_box_keys_first() {
    let home = agent_home("storage-disconnect-revokes", true);
    let (done, said) = storage(&home, &["disconnect", "work", "--yes"]);
    assert!(done, "{said}");
    assert!(
        std::fs::read_to_string(home.join("asked"))
            .unwrap_or_default()
            .contains("revoke-key"),
        "asked the cloud to revoke the box key: {said}"
    );
    assert!(
        said.contains("Revoked") && said.contains("box key"),
        "says it revoked the box key: {said}"
    );
    assert!(
        said.contains("stops backing up"),
        "says with --yes all the same that a box the agent runs on stops backing up there: {said}"
    );
    assert!(
        said.contains("Disconnected work"),
        "disconnects all the same: {said}"
    );
}

/// Disconnecting a cloud an agent backs up to asks first, rather than take an
/// agent's box key without a word: with no `--yes` and nothing to answer the
/// prompt, nothing is disconnected and no key is revoked, and the warning that
/// a box the agent runs on stops backing up there is said before the ask.
#[test]
fn disconnecting_an_agents_cloud_asks_before_taking_a_box_key() {
    let home = agent_home("storage-disconnect-asks", true);
    let (done, said) = storage(&home, &["disconnect", "work"]);
    assert!(
        !done,
        "with no --yes and no answer, nothing is disconnected: {said}"
    );
    assert!(
        said.contains("stops backing up"),
        "warns that a box the agent runs on stops backing up there, before asking: {said}"
    );
    assert!(
        !std::fs::read_to_string(home.join("asked"))
            .unwrap_or_default()
            .contains("revoke-key"),
        "no key is revoked when the disconnect isn't confirmed: {said}"
    );
    assert!(
        said.contains("Disconnect anyway?"),
        "reaches the confirm prompt, rather than disconnecting unasked: {said}"
    );
}

/// A box key the cloud can't be reached to revoke at disconnect stays: the
/// disconnect goes on and names the key that stays and the exact command to
/// revoke it by hand once the cloud is connected again, so nothing of the
/// key that outlives the record is left unsaid.
#[test]
fn disconnecting_a_cloud_it_cant_reach_names_the_key_and_how_to_revoke_it() {
    let home = agent_home("storage-disconnect-revoke-fails", false);
    let (done, said) = storage(&home, &["disconnect", "work", "--yes"]);
    assert!(
        done,
        "the disconnect goes on even when a key can't be revoked: {said}"
    );
    assert!(
        std::fs::read_to_string(home.join("asked"))
            .unwrap_or_default()
            .contains("revoke-key"),
        "it tried to revoke, rather than skip it: {said}"
    );
    assert!(
        said.contains("lnk-bucket-agent"),
        "names the box key that stays: {said}"
    );
    assert!(
        said.contains(&format!("lnk storage revoke --owner {AGENT}")),
        "names the exact command to revoke it by hand: {said}"
    );
    assert!(
        said.contains("Disconnected work"),
        "disconnects all the same: {said}"
    );
}

/// A home with a drive — storage with no `lnk cloud` account — that lists an
/// agent's bucket folder. A drive makes no box key, so a disconnect has none
/// to take back.
fn drive_home(test: &str) -> TempDir {
    let home = TempDir::new(test);
    let safe = home.join(".lnk/safe/storage");
    std::fs::create_dir_all(&safe).unwrap();
    std::fs::create_dir_all(home.join("bin")).unwrap();
    let disk = home.join("disk");
    std::fs::create_dir_all(&disk).unwrap();
    std::fs::write(
        safe.join("clouds.toml"),
        format!(
            "schema = 1\n[[cloud]]\nname = \"disk\"\nkind = \"drive\"\npath = \"{}\"\n\
             drive = \"d1a2b3c4e5f6\"\n\
             [cloud.buckets.\"{AGENT}\"]\nid = \"a1b2c3d4e5f6\"\nname = \"lnk-bucket-agent\"\n",
            disk.display()
        ),
    )
    .unwrap();
    // No cloud is asked of a drive: the fake answers nothing.
    write_program(&home.join("bin/lnk"), "#!/bin/sh\nexit 1\n").unwrap();
    home
}

/// Disconnecting a drive names no box key and doesn't stop to ask about one,
/// though it lists an agent's bucket folder: only a storage with an `lnk cloud`
/// account keys a box, so a drive never has a key to revoke, and the disconnect
/// runs clean without the warning or the prompt a cloud's would raise.
#[test]
fn disconnecting_a_drive_says_nothing_of_a_box_key() {
    let home = drive_home("storage-disconnect-drive");
    let (done, said) = storage(&home, &["disconnect", "disk", "--yes"]);
    assert!(done, "the drive disconnects: {said}");
    assert!(
        !said.contains("box key") && !said.contains("stops backing up"),
        "a drive has no box key, so none is said: {said}"
    );
    assert!(
        said.contains("Disconnected disk"),
        "it disconnects all the same: {said}"
    );
}

/// A home whose agent has a bucket in each of `lnk cloud`'s `a` and `b`,
/// accounts `acct-a` and `acct-b`. An account is connected while
/// `cloud-<name>` holds the account's own ID, can't be reached while
/// `down-<account>` is there, and has a key while `key-<account>` is.
fn two_clouds(test: &str) -> TempDir {
    let home = TempDir::new(test);
    let safe = home.join(".lnk/safe/storage");
    std::fs::create_dir_all(&safe).unwrap();
    std::fs::create_dir_all(home.join("bin")).unwrap();
    let clouds: String = ["a", "b"]
        .iter()
        .enumerate()
        .map(|(n, name)| {
            std::fs::write(
                home.join(format!("cloud-{name}")),
                format!("acct-{name}"),
            )
            .unwrap();
            format!(
                "[[cloud]]\nname = \"{name}\"\nkind = \"gcp\"\naccount = \"{name}\"\n\
                 [cloud.buckets.\"{AGENT}\"]\nid = \"a1b2c3d4e5f{n}\"\nname = \"lnk-bucket-{name}\"\n"
            )
        })
        .collect();
    std::fs::write(safe.join("clouds.toml"), format!("schema = 1\n{clouds}")).unwrap();
    let at = home.display();
    write_program(
        &home.join("bin/lnk"),
        format!(
            "#!/bin/sh\ncd {at}\ncase \"$*\" in\n\
             'cloud list --json') sep=; printf '['; for c in cloud-*; do [ -f \"$c\" ] || continue; \
             printf '%s{{\"name\": \"%s\", \"kind\": \"fake\"}}' \"$sep\" \"${{c#cloud-}}\"; sep=,; done; echo ']' ;;\n\
             'cloud env '*' --json') [ -f \"cloud-$3\" ] || exit 1; \
             echo \"{{\\\"name\\\": \\\"$3\\\", \\\"kind\\\": \\\"fake\\\", \\\"place\\\": \\\"moon-1\\\", \\\"env\\\": {{}}}}\" ;;\n\
             *) exit 1 ;;\nesac\n"
        ),
    )
    .unwrap();
    // The bucket of account `acct-x` is `lnk-bucket-x`, until `gone-acct-x`.
    write_program(
        &home.join("bin/lnk-fake"),
        format!(
            "#!/bin/sh\ncd {at}\nasked=$(cat)\nfor c in cloud-*; do case \"$asked\" in \
             *\"\\\"name\\\":\\\"${{c#cloud-}}\\\"\"*) account=$(cat \"$c\") ;; esac; done\n\
             echo \"$1 $account\" >> asked\n\
             [ ! -f \"down-$account\" ] || {{ echo \"$account can't be reached\" >&2; exit 1; }}\n\
             case \"$1\" in\n\
             buckets) found=; [ -f \"gone-$account\" ] || found=\"{{\\\"bucket\\\": \\\"lnk-bucket-${{account#acct-}}\\\", \
             \\\"place\\\": \\\"moon-1\\\", \\\"labels\\\": {{\\\"lnk-folder\\\": \\\"agent-a1b2c3d4e5f6\\\", \
             \\\"lnk-folder-name\\\": \\\"main\\\"}}}}\"\n\
             echo \"{{\\\"cloud_account\\\": \\\"$account\\\", \\\"buckets\\\": [$found]}}\" ;;\n\
             bucket-credential) touch \"key-$account\"; echo '{{\"credential\": {{\"key\": \"made-up\"}}}}' ;;\n\
             revoke-key) rm -f \"key-$account\"; echo \"{{\\\"cloud_account\\\": \\\"$account\\\"}}\" ;;\n\
             *) exit 1 ;;\nesac\n"
        ),
    )
    .unwrap();
    home
}

fn keyed(home: &TempDir) {
    let (made, said) = storage(home, &["keys", "--owner", AGENT]);
    assert!(made, "{said}");
    for account in ["acct-a", "acct-b"] {
        assert!(home.join(format!("key-{account}")).exists(), "{said}");
    }
}

fn revoke(home: &TempDir) -> (bool, String) {
    let (done, said) = storage(home, &["revoke", "--owner", AGENT]);
    (done, said.split_whitespace().collect::<Vec<_>>().join(" "))
}

/// The agent's cloud `a` disconnected while it can't be reached, its key
/// left there, and then its `lnk cloud` account gone too.
fn a_disconnected_with_its_key(home: &TempDir) {
    keyed(home);
    std::fs::write(home.join("down-acct-a"), "").unwrap();
    let (done, said) = storage(home, &["disconnect", "a", "--yes"]);
    assert!(done, "{said}");
    std::fs::remove_file(home.join("cloud-a")).unwrap();
}

/// A key left in one cloud isn't gone because another cloud's went: with
/// the first cloud's record and its account both gone from here, a revoke
/// takes the second's key and fails naming the first, until that account
/// is connected and answers. The next one then has nothing left to ask.
#[test]
fn a_key_in_a_cloud_disconnected_since_still_fails_the_revoke() {
    let home = two_clouds("storage-key-left");
    a_disconnected_with_its_key(&home);
    for _ in 0..2 {
        let (done, said) = revoke(&home);
        assert!(!done, "a's key still works: {said}");
        assert!(said.contains("lnk-bucket-a in a"), "{said}");
        assert!(said.contains("acct-a"), "the account to connect: {said}");
        assert!(said.contains("--name a"), "{said}");
        let (reason, _) = said.split_once("Next").unwrap();
        assert!(
            !reason.contains("lnk cloud"),
            "an uninstall shows the reason, when lnk is going: {said}"
        );
        assert!(!said.contains("lnk-bucket-b in b"), "{said}");
    }
    assert!(home.join("key-acct-a").exists());
    assert!(!home.join("key-acct-b").exists());

    std::fs::write(home.join("cloud-a"), "acct-a").unwrap();
    std::fs::remove_file(home.join("down-acct-a")).unwrap();
    let (done, said) = revoke(&home);
    assert!(done, "{said}");
    assert!(!home.join("key-acct-a").exists());
}

/// Another account connected under the same name never had the key, so its
/// answer doesn't end it; the account itself does, under any name.
#[test]
fn only_the_account_a_key_was_made_in_says_its_gone() {
    let home = two_clouds("storage-key-account");
    a_disconnected_with_its_key(&home);
    std::fs::write(home.join("cloud-a"), "acct-c").unwrap();
    let (done, said) = revoke(&home);
    assert!(!done, "acct-c never had it: {said}");
    assert!(said.contains("acct-a"), "{said}");

    std::fs::remove_file(home.join("cloud-a")).unwrap();
    std::fs::remove_file(home.join("down-acct-a")).unwrap();
    std::fs::write(home.join("cloud-new"), "acct-a").unwrap();
    let (done, said) = revoke(&home);
    assert!(done, "{said}");
    assert!(!home.join("key-acct-a").exists());
}

/// Buckets deleted by hand, and their record gone from here: the account
/// each key was made in is still asked by the bucket's name, and says it's
/// gone, so the revoke succeeds rather than fail for good. A disconnect
/// that revoked a key leaves nothing to ask either.
#[test]
fn a_deleted_buckets_key_is_still_revoked_and_then_forgotten() {
    let home = two_clouds("storage-key-no-bucket");
    keyed(&home);
    let (done, said) = storage(&home, &["disconnect", "b", "--yes"]);
    assert!(done, "{said}");
    assert!(!home.join("key-acct-b").exists(), "{said}");
    std::fs::write(home.join("gone-acct-a"), "").unwrap();
    std::fs::write(home.join("gone-acct-b"), "").unwrap();
    std::fs::remove_file(home.join(".lnk/safe/storage/clouds.toml")).unwrap();
    let (done, said) = revoke(&home);
    assert!(done, "{said}");
    assert!(!home.join("key-acct-a").exists(), "{said}");

    // Nothing left to ask of: no cloud that's down holds it up.
    std::fs::write(home.join("down-acct-a"), "").unwrap();
    std::fs::write(home.join("down-acct-b"), "").unwrap();
    let (done, said) = revoke(&home);
    assert!(done, "{said}");
}

/// An account that's gone for good answers nothing, ever: the revoke names
/// the bucket whose key to delete there, and the command that says it is,
/// which ends it. It ends that key alone.
#[test]
fn a_key_you_say_is_gone_is_asked_about_no_more() {
    let home = two_clouds("storage-key-by-hand");
    a_disconnected_with_its_key(&home);
    std::fs::write(home.join("down-acct-b"), "").unwrap();
    let (done, said) = revoke(&home);
    assert!(!done, "{said}");
    let ends = format!("lnk storage revoke --owner {AGENT} --gone lnk-bucket-a");
    assert!(said.contains(&ends), "{said}");

    let args = ["revoke", "--owner", AGENT, "--gone", "lnk-bucket-a"];
    let (done, said) = storage(&home, &args);
    assert!(!done, "b's key may still work: {said}");
    assert!(!said.contains("lnk-bucket-a in a"), "{said}");
    std::fs::remove_file(home.join("down-acct-b")).unwrap();
    let (done, said) = revoke(&home);
    assert!(done, "{said}");
}

/// A cloud that can't be asked holds up no owner this computer made no key
/// for and records no bucket of.
#[test]
fn a_cloud_that_is_down_owes_nothing_for_an_owner_with_no_buckets() {
    let home = two_clouds("storage-key-none");
    std::fs::write(home.join("down-acct-a"), "").unwrap();
    let (done, said) = storage(&home, &["revoke", "--owner", OWNER]);
    assert!(done, "{said}");
    assert!(!said.contains('{'), "words, not JSON: {said}");
}
