//! `lnk storage delete` and `disconnect`: what a cloud holds is looked at
//! before anything of it goes, and one that isn't there holds what it was
//! last seen to.

use super::*;

/// `lnk storage delete` asks each cloud what it holds now, never only
/// what this machine remembers: a file another machine sent, one whose
/// other copy is gone since, and one whose other cloud can't be asked
/// have their only copy there, so nothing is deleted without
/// `--everywhere`.
#[test]
fn a_cloud_is_deleted_only_once_each_copy_elsewhere_is_seen() {
    for (case, disk, spare) in [
        (
            "another machine's",
            r#"[{"Path": "theirs.txt", "Size": 5}]"#,
            "echo '[]'",
        ),
        (
            "gone since",
            r#"[{"Path": "mine.txt", "Size": 4}]"#,
            "echo '[]'",
        ),
        (
            // Written again by another machine since it was checked: what's
            // in the other cloud is the older one.
            "written again",
            r#"[{"Path": "mine.txt", "Size": 4, "ModTime": "2026-12-02T00:00:00Z"}]"#,
            r#"echo '[{"Path": "mine.txt", "Size": 4, "ModTime": "2026-12-01T00:00:00Z"}]'"#,
        ),
        (
            "unasked",
            r#"[{"Path": "mine.txt", "Size": 4}]"#,
            "echo 'no answer' >&2; exit 1",
        ),
    ] {
        let home = TempDir::new("storage-delete-last");
        let safe = home.join(".lnk/safe/storage");
        std::fs::create_dir_all(&safe).unwrap();
        std::fs::create_dir_all(home.join("Link/Drive")).unwrap();
        std::fs::write(
            safe.join("clouds.toml"),
            format!(
                "schema = 1\n{}{}",
                drive_cloud(&home, "disk", "personal", false),
                drive_cloud(&home, "spare", "personal", false)
            ),
        )
        .unwrap();
        std::fs::create_dir_all(home.join("disk/bucket")).unwrap();
        // What this machine remembers: one file, in both.
        std::fs::write(
            safe.join("manifest-personal.json"),
            r#"{"schema":1,"files":{"mine.txt":{"size":4,"clouds":{
                "disk":{"size":4,"checked":20,"stamp":"2026-12-01T00:00:00Z"},
                "spare":{"size":4,"checked":20,"stamp":"2026-12-01T00:00:00Z"}}}}}"#,
        )
        .unwrap();
        let rclone = home.join("rclone");
        write_program(
            &rclone,
            format!(
                r#"#!/bin/sh
echo "$*" >> "{log}"
case "$*" in
  *"backend features"*) echo '{{"Hashes": [], "Features": {{}}}}' ;;
  *" lsjson "*{home}/disk*) echo '{disk}' ;;
  *" lsjson "*disk:*) echo '{disk}' ;;
  *" lsjson "*) {spare} ;;
esac
"#,
                log = home.join("rclone.log").display(),
                home = home.display(),
            ),
        )
        .unwrap();
        let run = |args: &[&str]| {
            let program = std::env::var_os("LNK_TEST_STORAGE_PROGRAM")
                .unwrap_or_else(|| env!("CARGO_BIN_EXE_lnk-storage").into());
            env::command(program, &home)
                .env("LNK_RCLONE", &rclone)
                .args(args)
                .output()
                .unwrap()
        };
        let purged = || !home.join("disk/bucket").exists();
        let refused = run(&["delete", "disk", "--yes"]);
        let says = said(&refused.stderr);
        assert_eq!(refused.status.code(), Some(2), "{case}: {says}");
        assert!(says.contains("this version only in disk"), "{case}: {says}");
        assert!(
            says.contains(".txt") && says.contains("--everywhere"),
            "{case}: {says}"
        );
        assert!(!purged(), "{case}: the bucket was deleted");
        let done = run(&["delete", "disk", "--everywhere", "--yes"]);
        assert!(done.status.success(), "{case}: {}", said(&done.stderr));
        assert!(purged(), "{case}");
    }
}

/// A cloud that can't be listed is disconnected all the same, going by
/// what was last seen there, and said.
#[test]
fn a_cloud_that_does_not_answer_is_disconnected() {
    let home = TempDir::new("storage-disconnect-unseen");
    let safe = home.join(".lnk/safe/storage");
    std::fs::create_dir_all(&safe).unwrap();
    std::fs::create_dir_all(home.join("Link/Drive")).unwrap();
    std::fs::write(
        safe.join("clouds.toml"),
        format!(
            "schema = 1\n{}",
            drive_cloud(&home, "disk", "personal", false)
        ),
    )
    .unwrap();
    let rclone = home.join("rclone");
    write_program(&rclone, "#!/bin/sh\necho 'no answer' >&2\nexit 1\n").unwrap();
    let program = std::env::var_os("LNK_TEST_STORAGE_PROGRAM")
        .unwrap_or_else(|| env!("CARGO_BIN_EXE_lnk-storage").into());
    let done = env::command(program, &home)
        .env("LNK_RCLONE", &rclone)
        .args(["disconnect", "disk", "--yes"])
        .output()
        .unwrap();
    let says = said(&done.stderr);
    assert!(done.status.success(), "{says}");
    assert!(
        says.contains("last seen") && says.contains("no answer"),
        "{says}"
    );
    let left = std::fs::read_to_string(safe.join("clouds.toml")).unwrap();
    assert!(!left.contains("disk"), "{left}");
}

/// A drive's folder isn't there while its disk isn't mounted, which rclone
/// says as it says of any folder that's gone. What it was last seen to
/// hold is still on the disk, so nothing is called deleted, and a
/// disconnect says whose only copy is there before it forgets the
/// encryption password.
#[test]
fn a_drive_that_is_not_mounted_is_unseen_and_never_empty() {
    let home = TempDir::new("storage-unmounted");
    let safe = home.join(".lnk/safe/storage");
    std::fs::create_dir_all(&safe).unwrap();
    std::fs::create_dir_all(home.join("Link/Drive")).unwrap();
    let connected = format!(
        "schema = 1\n{}",
        drive_cloud(&home, "disk", "personal", true)
    );
    std::fs::remove_dir_all(home.join("disk")).unwrap();
    std::fs::write(safe.join("clouds.toml"), &connected).unwrap();
    let held = r#"{"schema":1,"files":{"mine.txt":{"size":4,"clouds":{
        "disk":{"size":4,"checked":20}}}}}"#;
    std::fs::write(safe.join("manifest-personal.json"), held).unwrap();
    let kept = "[disk]\ntype = local\n\n[disk-personal-crypt]\ntype = crypt\npassword = made-up\n";
    std::fs::write(safe.join("rclone.conf"), kept).unwrap();
    let rclone = home.join("rclone");
    // What rclone 1.75.1 says of a local folder that isn't there.
    write_program(
        &rclone,
        "#!/bin/sh\ncase \"$*\" in\n  *\"backend features\"*) echo '{\"Hashes\": [], \
         \"Features\": {}}'; exit 0 ;;\nesac\n\
         echo 'ERROR : error listing: directory not found' >&2\nexit 3\n",
    )
    .unwrap();
    let run = |args: &[&str]| {
        let program = std::env::var_os("LNK_TEST_STORAGE_PROGRAM")
            .unwrap_or_else(|| env!("CARGO_BIN_EXE_lnk-storage").into());
        let done = env::command(program, &home)
            .env("LNK_RCLONE", &rclone)
            .args(args)
            .output()
            .unwrap();
        (
            done.status.success(),
            said(&done.stderr) + &said(&done.stdout),
        )
    };
    let whole = |step: &str| {
        let clouds = std::fs::read_to_string(safe.join("clouds.toml")).unwrap();
        assert!(clouds.contains("disk"), "{step}: {clouds}");
        let config = std::fs::read_to_string(safe.join("rclone.conf")).unwrap();
        assert!(config.contains("made-up"), "{step}: {config}");
    };
    let (done, says) = run(&["delete", "disk", "--yes"]);
    assert!(
        !done && says.contains("lnk storage disconnect disk"),
        "{says}"
    );
    // Which does nothing either while its disk isn't there.
    assert!(!says.contains("--everywhere"), "{says}");
    whole("delete");
    // Told to delete it seen or not: its disk is still what holds it.
    let (done, says) = run(&["delete", "disk", "--everywhere", "--yes"]);
    assert!(
        !done && says.contains("lnk storage disconnect disk"),
        "{says}"
    );
    assert!(!says.contains("Deleted"), "{says}");
    whole("delete --everywhere");
    // With no terminal and no yes, the only copies said and nothing done.
    let (done, says) = run(&["disconnect", "disk"]);
    assert!(
        !done && says.contains("this version only in disk"),
        "{says}"
    );
    assert!(says.contains("lnk storage disconnect disk --yes"), "{says}");
    assert!(!says.contains("panicked"), "{says}");
    whole("disconnect");
    // Its mount point stays as an empty folder: the same.
    std::fs::create_dir_all(home.join("disk")).unwrap();
    for args in [
        &["delete", "disk", "--yes"][..],
        &["delete", "disk", "--everywhere", "--yes"],
    ] {
        let (done, says) = run(args);
        assert!(
            !done && says.contains("lnk storage disconnect disk"),
            "{args:?}: {says}"
        );
        whole("delete with its mount point there");
    }
    // What it names works.
    let (done, says) = run(&["disconnect", "disk", "--yes"]);
    assert!(done, "{says}");
}

/// A bucket gone from a drive whose others are there was deleted: said,
/// never called deleted by this, and the rest go.
#[test]
fn a_folder_gone_from_a_mounted_drive_is_said() {
    let home = TempDir::new("storage-one-gone");
    let safe = home.join(".lnk/safe/storage");
    std::fs::create_dir_all(&safe).unwrap();
    std::fs::create_dir_all(home.join("Link/Drive")).unwrap();
    let connected = format!(
        "schema = 1\n{}[cloud.buckets.\"job:k3v9q2x7m1ab\"]\nid = \"bbbbbbbbbbbb\"\n\
         name = \"theirs\"\nencrypted = false\n",
        drive_cloud(&home, "disk", "personal", false)
    );
    std::fs::write(safe.join("clouds.toml"), connected).unwrap();
    std::fs::create_dir_all(home.join("disk/bucket")).unwrap();
    let rclone = home.join("rclone");
    write_program(
        &rclone,
        "#!/bin/sh\ncase \"$*\" in\n  *\"backend features\"*) echo '{\"Hashes\": [], \
         \"Features\": {}}' ;;\n  *theirs*|*.link/agent*) \
         echo 'ERROR : error listing: directory not found' >&2; exit 3 ;;\n  \
         *lsjson*) echo '[]' ;;\nesac\n",
    )
    .unwrap();
    let program = std::env::var_os("LNK_TEST_STORAGE_PROGRAM")
        .unwrap_or_else(|| env!("CARGO_BIN_EXE_lnk-storage").into());
    let done = env::command(program, &home)
        .env("LNK_RCLONE", &rclone)
        .args(["delete", "disk", "--yes"])
        .output()
        .unwrap();
    let says = said(&done.stderr) + &said(&done.stdout);
    assert!(done.status.success(), "{says}");
    assert!(says.contains("theirs wasn't there to delete"), "{says}");
    assert!(says.contains("Deleted bucket"), "{says}");
}

/// What an agent keeps in its bucket beside its files, no file of its
/// folder and in no manifest, goes only when it's asked for: `delete`
/// refuses, naming whose it is, `disconnect` says it first, and both take
/// a bucket nobody can look in as one that keeps it.
#[test]
fn an_owners_conversations_go_only_when_asked_for() {
    for case in ["kept", "none", "unseen"] {
        let home = TempDir::new("storage-keeps");
        job_with_a_cloud(&home);
        let safe = home.join(".lnk/safe/storage");
        std::fs::create_dir_all(home.join("Link/Drive")).unwrap();
        std::fs::create_dir_all(home.join("disk/bucket")).unwrap();
        let password = "[disk]\ntype = local\n\n[disk-job-k3v9q2x7m1ab-crypt]\ntype = crypt\n\
                        remote = disk:bucket\npassword = made-up\n";
        std::fs::write(safe.join("rclone.conf"), password).unwrap();
        let answer = match case {
            "kept" => r#"echo '[{"Path": "conversations", "Size": -1}]'"#,
            "none" => "echo 'ERROR : error listing: directory not found' >&2; exit 3",
            _ => "echo 'ERROR : error listing: no answer' >&2; exit 1",
        };
        let rclone = home.join("rclone");
        write_program(
            &rclone,
            format!(
                "#!/bin/sh\necho \"$*\" >> '{}'\ncase \"$*\" in\n  \
                 *\"backend features\"*) echo '{{\"Hashes\": [], \"Features\": {{}}}}' ;;\n  \
                 *.link/agent*) {answer} ;;\n  *lsjson*) echo '[]' ;;\nesac\n",
                home.join("rclone.log").display()
            ),
        )
        .unwrap();
        let run = |args: &[&str]| {
            let program = std::env::var_os("LNK_TEST_STORAGE_PROGRAM")
                .unwrap_or_else(|| env!("CARGO_BIN_EXE_lnk-storage").into());
            let done = env::command(program, &home)
                .env("LNK_RCLONE", &rclone)
                .args(args)
                .output()
                .unwrap();
            (
                done.status.success(),
                said(&done.stderr) + &said(&done.stdout),
            )
        };
        let purged = || !home.join("disk/bucket").exists();
        // Nothing is asked where nothing is kept.
        let (asked, says) = run(&["disconnect", "disk"]);
        assert_eq!(asked, case == "none", "{case}: {says}");
        if case == "none" {
            continue;
        }
        assert!(
            says.contains("conversations, memory and jobs of job:k3v9q2x7m1ab"),
            "{case}: {says}"
        );
        assert!(says.contains("encryption password"), "{case}: {says}");
        let (done, says) = run(&["delete", "disk", "--yes"]);
        assert!(!done && says.contains("--everywhere"), "{case}: {says}");
        if case == "kept" {
            assert!(says.contains("job:k3v9q2x7m1ab"), "{says}");
        }
        assert!(!purged(), "{case}");
        let kept = std::fs::read_to_string(safe.join("rclone.conf")).unwrap();
        assert!(kept.contains("made-up"), "{case}: {kept}");
        let (done, says) = run(&["delete", "disk", "--everywhere", "--yes"]);
        assert!(done && purged(), "{case}: {says}");
    }
}

/// A pull that brings what one cloud has never ends as done when another's
/// copy was changed there since: it's named, with what takes that one.
#[test]
fn a_pull_names_a_copy_changed_in_another_cloud() {
    let home = TempDir::new("storage-pull-changed");
    let safe = home.join(".lnk/safe/storage");
    std::fs::create_dir_all(&safe).unwrap();
    std::fs::create_dir_all(home.join("Link/Drive")).unwrap();
    let clouds = ["one", "two"].map(|name| drive_cloud(&home, name, "personal", false));
    std::fs::write(
        safe.join("clouds.toml"),
        format!("schema = 1\n{}", clouds.concat()),
    )
    .unwrap();
    // Link reads a drive's copies itself.
    for cloud in ["one", "two"] {
        let bucket = home.join(cloud).join("bucket");
        std::fs::create_dir_all(&bucket).unwrap();
        for file in ["a.txt", "b.txt"] {
            std::fs::write(bucket.join(file), "mine").unwrap();
        }
    }
    let copy = r#"{"size":4,"checked":20,"stamp":"2026-12-01T00:00:00Z"}"#;
    std::fs::write(
        safe.join("manifest-personal.json"),
        format!(
            r#"{{"schema":1,"files":{{"a.txt":{{"size":4,"clouds":{{"one":{copy},"two":{copy}}}}},
                "b.txt":{{"size":4,"clouds":{{"one":{copy},"two":{copy}}}}}}}}}"#
        ),
    )
    .unwrap();
    let rclone = home.join("rclone");
    write_program(
        &rclone,
        r#"#!/bin/sh
case "$*" in
  *"backend features"*) echo '{"Hashes": ["md5"], "Features": {}}' ;;
  *" lsjson "*two*) echo '[{"Path": "a.txt", "Size": 4, "ModTime": "2026-12-02T00:00:00Z"},{"Path": "b.txt", "Size": 4, "ModTime": "2026-12-01T00:00:00Z"}]' ;;
  *" lsjson "*) echo '[{"Path": "a.txt", "Size": 4, "ModTime": "2026-12-01T00:00:00Z"}]' ;;
  *" check "*) echo '= a.txt' ;;
esac
"#,
    )
    .unwrap();
    let run = |args: &[&str]| {
        let program = std::env::var_os("LNK_TEST_STORAGE_PROGRAM")
            .unwrap_or_else(|| env!("CARGO_BIN_EXE_lnk-storage").into());
        let done = env::command(program, &home)
            .env("LNK_RCLONE", &rclone)
            .args(args)
            .output()
            .unwrap();
        (done.status.success(), said(&done.stderr))
    };
    let mut next = String::new();
    // The first brings the file, and the second finds it here.
    for time in ["first", "second"] {
        let (worked, says) = run(&["pull", "a.txt"]);
        assert!(home.join("Link/Drive/a.txt").exists(), "{time}: {says}");
        assert!(!worked, "{time}: {says}");
        assert!(
            says.contains("the copy in two is another"),
            "{time}: {says}"
        );
        next = says
            .lines()
            .find_map(|line| line.split_once("lnk storage pull /"))
            .and_then(|(_, rest)| rest.split_once(" --replace"))
            .map(|(rest, _)| format!("/{rest}"))
            .unwrap_or_else(|| panic!("{time}: {says}"));
        assert!(!says.contains("storage push"), "{time}: {says}");
    }
    // What it says to run takes that copy, and leaves another file's edit.
    std::fs::write(home.join("Link/Drive/b.txt"), "edited here").unwrap();
    let mut args = vec!["pull"];
    args.extend(next.split(' '));
    args.push("--replace");
    assert!(
        args.ends_with(&["--remote", "two", "--replace"]),
        "{args:?}"
    );
    let (worked, says) = run(&args);
    assert!(worked, "{args:?}: {says}");
    let edited = std::fs::read_to_string(home.join("Link/Drive/b.txt")).unwrap();
    assert_eq!(edited, "edited here");
}

/// A bucket is named before it's made: a command killed right then, which
/// saves nothing, has said what may be left in the cloud, billed there.
#[test]
fn a_bucket_is_named_before_it_is_made() {
    let home = TempDir::new("storage-create-killed");
    let rclone = home.join("rclone");
    write_program(
        &rclone,
        format!(
            r#"#!/bin/sh
case "$*" in
  *"config providers"*) echo '[{{"Name": "b2", "Options": []}}]' ;;
  *"backend features"*) echo '{{"Hashes": ["sha1"], "Features": {{"BucketBased": true}}}}' ;;
  *" mkdir "*) echo "$*" > '{}'; kill -9 "$PPID" ;;
esac
"#,
            home.join("made").display()
        ),
    )
    .unwrap();
    let program = std::env::var_os("LNK_TEST_STORAGE_PROGRAM")
        .unwrap_or_else(|| env!("CARGO_BIN_EXE_lnk-storage").into());
    let killed = env::command(program, &home)
        .env("LNK_RCLONE", &rclone)
        .args(["create", "b2", "--setting", "account=x", "--yes"])
        .output()
        .unwrap();
    let says = said(&killed.stderr);
    let made = std::fs::read_to_string(home.join("made")).expect("no bucket was made");
    let (_, bucket) = made.trim().rsplit_once(':').unwrap();
    assert!(killed.status.code().is_none(), "not killed: {says}");
    assert!(says.contains(bucket), "{bucket} went unnamed: {says}");
}
