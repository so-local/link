//! Files another program put in Link's bucket, by the real rclone where
//! one is on the `PATH`.

use super::linked::Shared;
use super::*;
use std::path::PathBuf;

/// A drive's bucket with one file pushed, and five files at its top and
/// one in a folder that Link didn't write, listed first.
fn with_strangers(name: &str, encrypted: bool) -> Option<(Shared, PathBuf)> {
    let shared = Shared::new(name, encrypted)?;
    let (pushed, says) = shared.run(&["push", "a"]);
    assert!(pushed, "{says}");
    let bucket = shared.home.join("disk/local-link/personal");
    for name in ["1.jpg", "2.jpg", "3.jpg", "4.jpg", "5.jpg"] {
        std::fs::write(bucket.join(name), "a stranger's, longer than any header").unwrap();
    }
    std::fs::create_dir_all(bucket.join("2019")).unwrap();
    std::fs::write(bucket.join("2019/wedding.jpg"), "a stranger's").unwrap();
    Some((shared, bucket))
}

/// `delete` names a file it can't read before that goes with the bucket.
#[test]
fn a_bucket_with_files_link_cant_read_is_deleted_only_when_told() {
    let Some((shared, bucket)) = with_strangers("storage-strangers", true) else {
        return;
    };
    let (deleted, says) = shared.run(&["delete", "disk", "--yes"]);
    assert!(
        !deleted && bucket.join("2019/wedding.jpg").exists(),
        "{says}"
    );
    assert!(says.contains("can't read 6 files in disk"), "{says}");
    assert!(
        says.contains(".jpg") && says.contains("--everywhere"),
        "{says}"
    );
    // Said too where a file's last copy is there.
    std::fs::remove_file(shared.home.join("Link/Drive/a/IMG1")).unwrap();
    let (deleted, says) = shared.run(&["delete", "disk", "--yes"]);
    assert!(!deleted && says.contains("only in disk"), "{says}");
    assert!(says.contains("can't read 6 files in disk"), "{says}");
    let (deleted, says) = shared.run(&["delete", "disk", "--everywhere", "--yes"]);
    assert!(deleted && !bucket.exists(), "{says}");
}

/// Without any, it's deleted as before: what Link keeps there is its own.
#[test]
fn a_bucket_with_links_files_alone_is_deleted() {
    let Some(shared) = Shared::new("storage-no-strangers", true) else {
        return;
    };
    let (pushed, says) = shared.run(&["push", "a"]);
    assert!(pushed, "{says}");
    let bucket = shared.home.join("disk/local-link/personal");
    std::fs::create_dir_all(bucket.join(".link/aside")).unwrap();
    std::fs::write(bucket.join(".link/aside/half"), "Link's").unwrap();
    let (deleted, says) = shared.run(&["delete", "disk", "--yes"]);
    assert!(deleted && !bucket.exists(), "{says}");
}

/// The password that opens Link's files opens the bucket, however many
/// others are listed before them, and another opens nothing.
#[test]
fn a_password_is_tried_on_the_files_it_names() {
    for (typed, opens) in [("another", false), ("synthetic", true)] {
        let Some((shared, bucket)) = with_strangers("storage-reconnected", true) else {
            return;
        };
        let (forgotten, says) = shared.run(&["disconnect", "disk", "--yes"]);
        assert!(forgotten, "{says}");
        let mut terminal = link_test_kit::terminal::Terminal::open().unwrap();
        let program = std::env::var_os("LNK_TEST_STORAGE_PROGRAM")
            .unwrap_or_else(|| env!("CARGO_BIN_EXE_lnk-storage").into());
        let disk = shared.home.join("disk").display().to_string();
        let mut command = env::command(program, &shared.home);
        command
            .env("LNK_RCLONE", &shared.rclone)
            .args(["connect", "drive", "--path", &disk, "--name", "disk"])
            .args(["--bucket", "local-link/personal", "--encrypt"])
            .stdin(terminal.stdio().unwrap())
            .stdout(terminal.stdio().unwrap())
            .stderr(terminal.stdio().unwrap());
        let connect = link_test_kit::process::ChildGroup::spawn(&mut command).unwrap();
        // It holds copies of the terminal, which ends once they're closed.
        drop(command);
        terminal.types(&[typed]).unwrap();
        let says = terminal.said(std::time::Duration::from_secs(20));
        let limit = std::time::Duration::from_secs(20);
        let ended = link_test_kit::wait::eventually("connect ending", limit, || {
            connect.try_status().unwrap().ok_or("running")
        });
        assert_eq!(ended.success(), opens, "{typed}: {says}");
        assert_eq!(
            says.contains("doesn't open the files"),
            !opens,
            "{typed}: {says}"
        );
        assert!(bucket.join("1.jpg").exists());
    }
}

/// The bucket of files Link encrypted is never connected as one that
/// isn't, where a push would send files there for anyone with access to
/// read: disconnecting names how, and connecting without it is refused.
#[test]
fn an_encrypted_bucket_is_never_connected_without_its_encryption() {
    let Some((shared, bucket)) = with_strangers("storage-in-the-clear", true) else {
        return;
    };
    let disk = shared.home.join("disk").display().to_string();
    let (forgotten, says) = shared.run(&["disconnect", "disk", "--yes"]);
    assert!(forgotten, "{says}");
    let again = "--name disk --bucket local-link/personal --encrypt";
    assert!(says.contains(again), "{says}");
    let connect = |bucket: &str| {
        let named = ["connect", "drive", "--path", &disk, "--name", "disk"];
        shared.run(&[&named[..], &["--bucket", bucket]].concat())
    };
    let held = || std::fs::read_dir(&bucket).unwrap().count();
    let before = held();
    let (connected, says) = connect("local-link/personal");
    assert!(!connected && says.contains("--encrypt"), "{says}");
    assert_eq!(held(), before, "{says}");
    // One that holds only others' files is no one's encrypted bucket, a
    // name as long as an encrypted one's among them.
    let plain = shared.home.join("disk/plain");
    std::fs::create_dir_all(&plain).unwrap();
    std::fs::write(plain.join("0123456789abcdefghijklmnop"), "a picture").unwrap();
    std::fs::write(plain.join("1.jpg"), "a picture").unwrap();
    let (connected, says) = connect("plain");
    assert!(connected, "{says}");
}

/// The command that connects a cloud again is one that can be typed: a
/// path with a space is one word, and a cloud account is named as one.
#[test]
fn a_disconnected_clouds_command_can_be_typed() {
    let home = TempDir::new("storage-again");
    let safe = home.join(".lnk/safe/storage");
    std::fs::create_dir_all(&safe).unwrap();
    let bucket = "[cloud.buckets.personal]\nid = \"a1b2c3d4e5f6\"\nname = \"b-0123\"";
    let clouds = format!(
        "schema = 1\n[[cloud]]\nname = \"disk\"\nkind = \"drive\"\npath = \"/nowhere/My Drive\"\n\
         {bucket}\nencrypted = true\n[[cloud]]\nname = \"work\"\nkind = \"gcp\"\n{bucket}\n\
         encrypted = false\n"
    )
    .replacen("a1b2c3d4e5f6", "f6e5d4c3b2a1", 1);
    std::fs::write(safe.join("clouds.toml"), clouds).unwrap();
    for (cloud, again) in [
        (
            "disk",
            "lnk storage connect drive --path '/nowhere/My Drive' --name disk --bucket b-0123 --encrypt",
        ),
        (
            "work",
            "lnk storage connect gcp --cloud work --bucket b-0123",
        ),
    ] {
        let done = env::command(env!("CARGO_BIN_EXE_lnk-storage"), &home)
            .env("LNK_RCLONE", home.join("no-rclone"))
            .args(["disconnect", cloud, "--yes"])
            .output()
            .unwrap();
        let says = format!("{}{}", said(&done.stdout), said(&done.stderr));
        assert!(done.status.success(), "{says}");
        assert!(says.contains(&format!("{again}   ")), "{cloud}: {says}");
    }
}
