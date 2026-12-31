//! A drive that isn't mounted, its empty mount point still a folder a
//! person can write: no command takes this disk for it.

use super::*;

/// `mine.txt` here, sent before to the drive `disk`, which isn't mounted,
/// and with `spare`, to that one too, which is.
struct Unmounted(TempDir);

impl Unmounted {
    fn new(name: &str, spare: bool) -> Self {
        let home = TempDir::new(name);
        let safe = home.join(".lnk/safe/storage");
        std::fs::create_dir_all(&safe).unwrap();
        std::fs::create_dir_all(home.join("Link/Drive")).unwrap();
        std::fs::write(home.join("Link/Drive/mine.txt"), "mine").unwrap();
        let mut clouds = drive_cloud(&home, "disk", "personal", false);
        // Where it's mounted, and nothing in it.
        std::fs::remove_dir_all(home.join("disk")).unwrap();
        std::fs::create_dir(home.join("disk")).unwrap();
        let mut copies = r#""disk":{"size":4,"checked":20}"#.to_string();
        if spare {
            clouds += &drive_cloud(&home, "spare", "personal", false);
            // Link reads a drive's copies itself.
            std::fs::create_dir_all(home.join("spare/bucket")).unwrap();
            std::fs::write(home.join("spare/bucket/mine.txt"), "mine").unwrap();
            copies += r#","spare":{"size":4,"checked":20}"#;
        }
        std::fs::write(safe.join("clouds.toml"), format!("schema = 1\n{clouds}")).unwrap();
        std::fs::write(
            safe.join("manifest-personal.json"),
            format!(
                r#"{{"schema":1,"files":{{"mine.txt":{{"size":4,"clouds":{{{copies}}}}},
                    "away.txt":{{"size":4,"clouds":{{"disk":{{"size":4,"checked":20}}}}}}}}}}"#
            ),
        )
        .unwrap();
        // As rclone does, a copy makes the folder it's to go to, and a
        // check says what's the same; a cloud says when it was written.
        write_program(
            &home.join("rclone"),
            format!(
                r#"#!/bin/sh
echo "$*" >> '{home}/rclone.log'
case "$*" in
  *"backend features"*) echo '{{"Hashes": ["md5"], "Features": {{}}}}' ;;
  *" lsjson "*) echo '[{{"Path": "mine.txt", "Size": 4, "ModTime": "2026-12-01T00:00:00Z"}}]' ;;
  *" check "*) echo '= mine.txt'; [ ! -e '{home}/goes' ] || rm -r '{home}/disk' ;;
  *" rcat "*) cat > /dev/null ;;
  *" cat "*) echo 'lnk storage connect' ;;
  *" copy "*disk:*) mkdir -p '{home}/disk/bucket' ;;
esac
"#,
                home = home.display()
            ),
        )
        .unwrap();
        Self(home)
    }

    /// `lnk storage` with `args`: whether it worked, and what it said.
    fn run(&self, args: &[&str]) -> (bool, String) {
        let program = std::env::var_os("LNK_TEST_STORAGE_PROGRAM")
            .unwrap_or_else(|| env!("CARGO_BIN_EXE_lnk-storage").into());
        let done = env::command(program, &self.0)
            .env("LNK_RCLONE", self.0.join("rclone"))
            .args(args)
            .output()
            .unwrap();
        let says = format!("{}{}", said(&done.stdout), said(&done.stderr));
        (done.status.success(), says)
    }

    /// Whether the engine was asked to do anything in cloud `name`.
    fn reached(&self, name: &str) -> bool {
        std::fs::read_to_string(self.0.join("rclone.log"))
            .unwrap_or_default()
            .contains(&format!("{name}:"))
    }
}

/// Every command that would read or write there says the disk isn't there,
/// runs nothing on it, and makes and deletes nothing here.
#[test]
fn no_command_takes_an_empty_mount_point_for_its_drive() {
    for args in [
        &["push", "mine.txt"][..],
        &["push", "mine.txt", "--remote", "disk"],
        &["push", "mine.txt", "--replace"],
        &["pull", "mine.txt"],
        &["pull", "mine.txt", "--remote", "disk"],
        &["clean", "mine.txt", "--yes"],
        &["clean", "mine.txt", "--dry"],
        &["remove", "mine.txt", "--yes"],
        &["remove", "mine.txt", "--everywhere", "--yes"],
        &["list", "--tree", "--refresh"],
        &["delete", "disk", "--everywhere", "--yes"],
    ] {
        let disk = Unmounted::new("storage-unmounted", false);
        let (worked, says) = disk.run(args);
        assert!(!worked, "{args:?}: {says}");
        assert!(says.contains("mounted"), "{args:?}: {says}");
        assert!(!disk.reached("disk"), "{args:?}: {says}");
        assert!(!disk.0.join("disk/bucket").exists(), "{args:?}");
        assert!(disk.0.join("Link/Drive/mine.txt").exists(), "{args:?}");
    }
}

/// Beside a cloud that's there, a push and a pull use that one, and still
/// say that not everything was done. What deletes needs every one.
#[test]
fn the_clouds_that_are_there_are_used_without_it() {
    for (args, uses) in [
        (&["push", "mine.txt"][..], true),
        (&["pull", "mine.txt", "away.txt"], true),
        (&["clean", "mine.txt", "--yes"], false),
        (&["remove", "mine.txt", "--yes"], false),
    ] {
        let disk = Unmounted::new("storage-unmounted-beside", true);
        if args[0] == "pull" {
            std::fs::remove_file(disk.0.join("Link/Drive/mine.txt")).unwrap();
        }
        let (worked, says) = disk.run(args);
        assert!(!worked, "{args:?}: {says}");
        assert!(says.contains("mounted"), "{args:?}: {says}");
        assert!(!disk.reached("disk"), "{args:?}: {says}");
        assert_eq!(disk.reached("spare"), uses, "{args:?}: {says}");
        // Nothing there is wrong with the other: only this one is to do.
        assert!(!says.contains("--replace"), "{args:?}: {says}");
        assert!(!says.contains("couldn't"), "{args:?}: {says}");
    }
    // A pull that needed nothing of it is done.
    let disk = Unmounted::new("storage-unmounted-unneeded", true);
    std::fs::remove_file(disk.0.join("Link/Drive/mine.txt")).unwrap();
    let (worked, says) = disk.run(&["pull", "mine.txt"]);
    assert!(worked && says.contains("Every file came back"), "{says}");
    // The one named that is there is all that's asked for.
    let disk = Unmounted::new("storage-unmounted-named", true);
    std::fs::remove_file(disk.0.join("Link/Drive/mine.txt")).unwrap();
    let (worked, says) = disk.run(&["remove", "mine.txt", "--remote", "spare", "--yes"]);
    assert!(disk.reached("spare"), "{says}");
    // And its copy there is never said to be another, or asked for.
    assert!(!worked && says.contains("--everywhere"), "{says}");
    assert!(!disk.reached("disk"), "{says}");
}

/// What only says what's connected goes on without the drive.
#[test]
fn a_drive_that_is_away_is_still_listed_and_disconnected() {
    let disk = Unmounted::new("storage-unmounted-listed", false);
    for args in [
        &["list"][..],
        &["list", "--tree"],
        &["show", "disk"],
        &["disconnect", "disk", "--yes"],
    ] {
        let (worked, says) = disk.run(args);
        assert!(worked, "{args:?}: {says}");
    }
}

/// A new drive, mounted and empty, has no bucket yet: connecting it makes
/// one, and so does the first push of a folder it has none for.
#[test]
fn a_new_empty_drive_gets_its_buckets() {
    let disk = Unmounted::new("storage-new-drive", false);
    let path = disk.0.join("disk");
    let clouds = format!(
        "schema = 1\n[[cloud]]\nname = \"disk\"\nkind = \"drive\"\npath = \"{}\"\ndrive = \"{}\"\n",
        path.display(),
        link_storage::drives::identify(&path).unwrap()
    );
    std::fs::write(disk.0.join(".lnk/safe/storage/clouds.toml"), clouds).unwrap();
    let (worked, says) = disk.run(&["push", "mine.txt", "--yes"]);
    assert!(worked, "{says}");
    assert!(says.contains("Making a bucket"), "{says}");
    assert!(!says.contains("mounted"), "{says}");
    assert!(path.join("local-link/personal").is_dir(), "{says}");
}

/// The bucket's folder at the mount point, as anything may have made it
/// there, isn't the drive, nor is another disk with its own ID.
#[test]
fn a_folder_or_another_disk_there_is_not_the_drive() {
    for another in [false, true] {
        let disk = Unmounted::new("storage-not-the-drive", false);
        std::fs::create_dir_all(disk.0.join("disk/bucket")).unwrap();
        std::fs::write(disk.0.join("disk/bucket/mine.txt"), "mine").unwrap();
        if another {
            link_storage::drives::identify(&disk.0.join("disk")).unwrap();
        }
        for args in [
            &["push", "mine.txt"][..],
            &["clean", "mine.txt", "--yes"],
            &["pull", "away.txt"],
        ] {
            let (worked, says) = disk.run(args);
            assert!(!worked && says.contains("mounted"), "{args:?}: {says}");
            // For one that was emptied, which mounting doesn't help.
            let next = "lnk storage disconnect disk, then lnk storage create drive";
            assert!(says.contains(next), "{args:?}: {says}");
            assert!(!disk.reached("disk"), "{args:?}: {says}");
            assert!(disk.0.join("Link/Drive/mine.txt").exists(), "{args:?}");
        }
    }
}

/// A drive that goes as what was sent is checked has nothing recorded,
/// though the check says that all is there.
#[test]
fn a_drive_that_goes_during_a_push_has_nothing_recorded() {
    let disk = Unmounted::new("storage-goes", false);
    let safe = disk.0.join(".lnk/safe/storage");
    let clouds = drive_cloud(&disk.0, "disk", "personal", false);
    std::fs::write(safe.join("clouds.toml"), format!("schema = 1\n{clouds}")).unwrap();
    std::fs::remove_file(safe.join("manifest-personal.json")).unwrap();
    std::fs::write(disk.0.join("goes"), "").unwrap();
    let (worked, says) = disk.run(&["push", "mine.txt"]);
    assert!(disk.reached("disk"), "{says}");
    assert!(!worked && says.contains("mounted"), "{says}");
    let kept = std::fs::read_to_string(safe.join("manifest-personal.json")).unwrap_or_default();
    assert!(!kept.contains("checked"), "{kept}");
}

/// The latest version only on a drive that's away: the older one in the
/// other cloud isn't brought back in its place, and the pull isn't done.
#[test]
fn a_pull_waits_for_the_drive_with_the_latest_version() {
    let disk = Unmounted::new("storage-latest-away", true);
    std::fs::remove_file(disk.0.join("Link/Drive/mine.txt")).unwrap();
    std::fs::write(
        disk.0.join(".lnk/safe/storage/manifest-personal.json"),
        r#"{"schema":1,"files":{"mine.txt":{"size":4,"modified":30,"clouds":{
            "disk":{"size":4,"checked":40,"stamp":"2026-12-02T00:00:00Z"},
            "spare":{"size":4,"stamp":"2026-12-01T00:00:00Z",
                     "older":{"size":4,"modified":10,"checked":20}}}}}}"#,
    )
    .unwrap();
    let (worked, says) = disk.run(&["pull", "mine.txt"]);
    assert!(!worked, "{says}");
    assert!(says.contains("latest version is in disk"), "{says}");
    assert!(!says.contains("Every file came back"), "{says}");
    assert!(!disk.0.join("Link/Drive/mine.txt").exists());
    // The older one, for who asks for it.
    let (_, says) = disk.run(&["pull", "mine.txt", "--remote", "spare", "--replace"]);
    assert!(disk.0.join("Link/Drive/mine.txt").exists(), "{says}");
}

/// A drive that goes and leaves its empty mount point as a delete looks at
/// what it holds: nothing is forgotten, and no folder is made there.
#[test]
fn a_drive_that_goes_during_its_delete_is_not_forgotten() {
    let disk = Unmounted::new("storage-goes-in-delete", false);
    let home = &disk.0;
    let saved = home.join(".lnk/safe/storage/clouds.toml");
    let clouds = std::fs::read_to_string(&saved).unwrap();
    let (_, id) = clouds.split_once("drive = \"").unwrap();
    let id = id.split('"').next().unwrap();
    write_program(
        &home.join("rclone"),
        format!(
            r#"#!/bin/sh
case "$*" in
  *" lsjson "*.link/agent*) rm -rf '{home}/disk'; mkdir '{home}/disk' ;;
esac
case "$*" in
  *"backend features"*) echo '{{"Hashes": ["md5"], "Features": {{}}}}' ;;
  *" lsjson "*) echo '[]' ;;
esac
"#,
            home = home.display()
        ),
    )
    .unwrap();
    std::fs::create_dir_all(home.join("disk/local-link/.lnk")).unwrap();
    std::fs::create_dir_all(home.join("disk/bucket")).unwrap();
    std::fs::write(home.join("disk/local-link/.lnk/drive"), id).unwrap();
    let (worked, says) = disk.run(&["delete", "disk", "--yes"]);
    assert!(!worked, "{says}");
    assert!(says.contains("mounted"), "{says}");
    assert_eq!(std::fs::read_to_string(&saved).unwrap(), clouds);
    assert_eq!(std::fs::read_dir(home.join("disk")).unwrap().count(), 0);
}
