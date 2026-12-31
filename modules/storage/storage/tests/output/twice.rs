//! One place under two names would count as two copies: connecting it
//! again is refused, naming the cloud that has it.

use super::linked::Shared;

/// The same drive, through another path to it too, and nothing of the
/// second name is kept: the first goes on as it was.
#[test]
fn a_drive_already_connected_is_refused() {
    let Some(shared) = Shared::new("storage-twice-drive", false) else {
        return;
    };
    let disk = shared.home.join("disk").display().to_string();
    std::os::unix::fs::symlink(&disk, shared.home.join("again")).unwrap();
    let again = shared.home.join("again").display().to_string();
    for path in [&disk, &again] {
        let create = ["create", "drive", "--path", path, "--name", "other"];
        let (worked, says) = shared.run(&create);
        assert!(!worked, "{says}");
        assert!(
            says.contains("already connected, as disk")
                && says.contains("lnk storage disconnect disk"),
            "{says}"
        );
        let safe = shared.home.join(".lnk/safe/storage");
        for file in ["clouds.toml", "rclone.conf"] {
            let kept = std::fs::read_to_string(safe.join(file)).unwrap();
            assert!(!kept.contains("other"), "{file}: {kept}");
        }
    }
    let (pushed, says) = shared.run(&["push", "a"]);
    assert!(pushed, "{says}");
    // As the refusal says: the first forgotten, the name is free.
    let (gone, says) = shared.run(&["disconnect", "disk", "--yes"]);
    assert!(gone, "{says}");
    let create = ["create", "drive", "--path", &disk, "--name", "other"];
    let (worked, says) = shared.run(&create);
    assert!(worked, "{says}");
}

/// The same storage over the network, whose address is
/// written another way. Nothing answers there: it's told by its settings.
#[test]
fn a_folder_already_connected_is_refused() {
    let Some(shared) = Shared::new("storage-twice-remote", false) else {
        return;
    };
    let safe = shared.home.join(".lnk/safe/storage");
    let add = |file: &str, more: &str| {
        let was = std::fs::read_to_string(safe.join(file)).unwrap();
        std::fs::write(safe.join(file), was + more).unwrap();
    };
    add(
        "clouds.toml",
        "[[cloud]]\nname = \"nas\"\nkind = \"rclone\"\nbackend = \"webdav\"\n\
         [cloud.buckets.personal]\nid = \"b2c3d4e5f6a1\"\nname = \"Backups/Link\"\n",
    );
    add(
        "rclone.conf",
        "\n[nas]\ntype = webdav\nurl = http://localhost:1/dav/\nvendor = other\n",
    );
    let connect = |bucket: &str| {
        shared.run(&[
            "connect",
            "webdav",
            "--setting",
            "url=http://LOCALHOST:1/dav",
            "--setting",
            "vendor=other",
            "--bucket",
            bucket,
            "--name",
            "other",
        ])
    };
    // Whichever folder there: an owner's would be one under both names.
    for bucket in ["Backups/Link", "Backups/Other"] {
        let (worked, says) = connect(bucket);
        assert!(!worked, "{says}");
        assert!(says.contains("is already connected, as nas"), "{says}");
    }
}
