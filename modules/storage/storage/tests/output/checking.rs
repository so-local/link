//! How each copy is checked.

use super::*;

/// One copy without a checksum, as another program that sends in parts
/// leaves it, is read back, and none of those beside it.
#[test]
fn only_a_copy_without_a_checksum_is_read_back() {
    for (counted, read) in [("1 hashes", "a/two"), ("Some hashes", "a/one\na/two")] {
        let home = TempDir::new("storage-unsummed");
        let safe = home.join(".lnk/safe/storage");
        std::fs::create_dir_all(&safe).unwrap();
        std::fs::create_dir_all(home.join("Link/Drive/a")).unwrap();
        for file in ["one", "two"] {
            std::fs::write(home.join("Link/Drive/a").join(file), "mine").unwrap();
        }
        std::fs::write(
            safe.join("clouds.toml"),
            format!(
                "schema = 1\n{}",
                drive_cloud(&home, "disk", "personal", false)
            ),
        )
        .unwrap();
        // It names the copy without one only in a listing with checksums.
        let rclone = home.join("rclone");
        write_program(
            &rclone,
            format!(
                r#"#!/bin/sh
for arg; do [ "$last" != --files-from-raw ] || list=$arg; last=$arg; done
case "$*" in
  *"backend features"*) echo '{{"Hashes": ["md5"], "Features": {{}}}}' ;;
  *" lsjson "*" --hash "*) echo '[{{"Path": "a/one", "Hashes": {{"md5": "synthetic"}}}}, {{"Path": "a/two", "Hashes": {{}}}}]' ;;
  *" lsjson "*) echo '[]' ;;
  *" check "*--download*) cat "$list" > '{read}'; sed 's/^/= /' "$list" ;;
  *" check "*) sed 's/^/= /' "$list"; echo '2026/12/23 00:00:00 NOTICE: disk: {counted} could not be checked' >&2 ;;
esac
"#,
                read = home.join("read").display()
            ),
        )
        .unwrap();
        let program = std::env::var_os("LNK_TEST_STORAGE_PROGRAM")
            .unwrap_or_else(|| env!("CARGO_BIN_EXE_lnk-storage").into());
        let pushed = env::command(program, &home)
            .env("LNK_RCLONE", &rclone)
            .args(["push", "a"])
            .output()
            .unwrap();
        assert!(pushed.status.success(), "{}", said(&pushed.stderr));
        let asked = std::fs::read_to_string(home.join("read")).unwrap();
        assert_eq!(asked.trim(), read, "{counted}");
    }
}

/// Small files go to a bucket many at once, and are asked for by name:
/// larger ones, and any other storage's, a few at a time. What the user
/// asks for wins.
#[test]
fn small_files_go_to_a_bucket_many_at_once() {
    for (kind, size, many) in [
        ("s3", 4 << 10, true),
        ("s3", 5 << 20, false),
        ("drive", 4 << 10, false),
    ] {
        let home = TempDir::new("storage-at-once");
        let safe = home.join(".lnk/safe/storage");
        std::fs::create_dir_all(&safe).unwrap();
        std::fs::create_dir_all(home.join("Link/Drive")).unwrap();
        let file = std::fs::File::create(home.join("Link/Drive/one")).unwrap();
        file.set_len(size).unwrap();
        let cloud = match kind {
            "drive" => drive_cloud(&home, "disk", "personal", false),
            _ => "[[cloud]]\nname = \"disk\"\nkind = \"s3\"\n[cloud.buckets.personal]\n\
                  id = \"a1b2c3d4e5f6\"\nname = \"lnk-bucket-test\"\nencrypted = false\n"
                .to_string(),
        };
        std::fs::write(safe.join("clouds.toml"), format!("schema = 1\n{cloud}")).unwrap();
        let (rclone, log) = (home.join("rclone"), home.join("disk/bucket/log"));
        // In the bucket, where alone what sends to a drive can write.
        std::fs::create_dir_all(home.join("disk/bucket")).unwrap();
        write_program(
            &rclone,
            format!(
                r#"#!/bin/sh
echo "$*" >> '{log}'
case "$*" in
  *"backend features"*) echo '{{"Hashes": ["md5"], "Features": {{}}}}' ;;
  *" lsjson "*) echo '[]' ;;
  *" check "*) echo '= one' ;;
esac
"#,
                log = log.display()
            ),
        )
        .unwrap();
        let program = std::env::var_os("LNK_TEST_STORAGE_PROGRAM")
            .unwrap_or_else(|| env!("CARGO_BIN_EXE_lnk-storage").into());
        let pushed = env::command(program, &home)
            .env("LNK_RCLONE", &rclone)
            .args(["push", "one", "--"])
            .args(["--transfers", "8", "--checkers=3", "--tpslimit", "9"])
            .output()
            .unwrap();
        assert!(pushed.status.success(), "{}", said(&pushed.stderr));
        let log = std::fs::read_to_string(log).unwrap();
        let ran = |word: &str| {
            let line = log.lines().find(|line| line.contains(word));
            line.unwrap_or_else(|| panic!("{kind} {size}: no{word}in {log}"))
        };
        let sent = ran(" copy ");
        assert_eq!(
            sent.contains("--transfers=32"),
            many,
            "{kind} {size}: {sent}"
        );
        assert!(sent.contains("--transfers 8"), "{sent}");
        assert!(!sent.ends_with("--transfers=32"), "{sent}");
        assert_eq!(sent.contains("--buffer-size=0"), many, "{sent}");
        for word in [" check ", " lsjson "] {
            assert!(ran(word).contains("--checkers=3 --tpslimit 9"), "{log}");
        }
        // Asked for by name, it says nothing of the bucket, which a key may
        // not be allowed to make.
        for flag in ["--no-traverse", "--s3-no-check-bucket"] {
            assert_eq!(sent.contains(flag), kind == "s3", "{sent}");
        }
        let listed = ran(" lsjson ");
        assert_eq!(listed.contains("--no-traverse"), kind == "s3", "{listed}");
    }
}

/// One large file among small ones goes on its own, and they still go
/// many at once.
#[test]
fn a_large_file_slows_none_of_the_small_ones() {
    let home = TempDir::new("storage-mixed");
    let safe = home.join(".lnk/safe/storage");
    std::fs::create_dir_all(&safe).unwrap();
    std::fs::create_dir_all(home.join("Link/Drive/a")).unwrap();
    for (name, size) in [("one", 9), ("large", 5 << 20), ("two", 9)] {
        let file = std::fs::File::create(home.join("Link/Drive/a").join(name)).unwrap();
        file.set_len(size).unwrap();
    }
    std::fs::write(
        safe.join("clouds.toml"),
        "schema = 1\n[[cloud]]\nname = \"disk\"\nkind = \"s3\"\n[cloud.buckets.personal]\n\
         id = \"a1b2c3d4e5f6\"\nname = \"lnk-bucket-test\"\nencrypted = false\n",
    )
    .unwrap();
    let (rclone, log) = (home.join("rclone"), home.join("log"));
    write_program(
        &rclone,
        format!(
            r#"#!/bin/sh
for arg; do [ "$last" != --files-from-raw ] || list=$arg; last=$arg; done
case "$*" in
  *"backend features"*) echo '{{"Hashes": ["md5"], "Features": {{}}}}' ;;
  *" lsjson "*) echo '[]' ;;
  *" copy "*) case "$*" in *--transfers=32*) echo many ;; *) echo few ;; esac >> '{log}'
    (cat "$list"; echo) >> '{log}' ;;
  *" check "*) sed 's/^/= /' "$list" ;;
esac
"#,
            log = log.display()
        ),
    )
    .unwrap();
    let program = std::env::var_os("LNK_TEST_STORAGE_PROGRAM")
        .unwrap_or_else(|| env!("CARGO_BIN_EXE_lnk-storage").into());
    let pushed = env::command(program, &home)
        .env("LNK_RCLONE", &rclone)
        .args(["push", "a"])
        .output()
        .unwrap();
    assert!(pushed.status.success(), "{}", said(&pushed.stderr));
    let log = std::fs::read_to_string(log).unwrap();
    assert_eq!(log, "many\na/one\na/two\nfew\na/large\n");
}

/// A copy to replace that rclone takes for the same, as it has no checksum
/// and is as long, is sent again whatever it looks like.
#[test]
fn a_copy_rclone_takes_for_the_same_is_still_replaced() {
    let home = TempDir::new("storage-replaced");
    let safe = home.join(".lnk/safe/storage");
    std::fs::create_dir_all(&safe).unwrap();
    std::fs::create_dir_all(home.join("Link/Drive/a")).unwrap();
    for name in ["one", "two"] {
        std::fs::write(home.join("Link/Drive/a").join(name), "mine").unwrap();
    }
    std::fs::write(
        safe.join("clouds.toml"),
        "schema = 1\n[[cloud]]\nname = \"disk\"\nkind = \"s3\"\n[cloud.buckets.personal]\n\
         id = \"a1b2c3d4e5f6\"\nname = \"lnk-bucket-test\"\nencrypted = false\n",
    )
    .unwrap();
    let (rclone, sent) = (home.join("rclone"), home.join("sent"));
    // The copy of a/two differs until it's sent with no look at it.
    write_program(
        &rclone,
        format!(
            r#"#!/bin/sh
for arg; do [ "$last" != --files-from-raw ] || list=$arg; last=$arg; done
case "$*" in
  *"backend features"*) echo '{{"Hashes": ["md5"], "Features": {{}}}}' ;;
  *" lsjson "*) echo '[]' ;;
  *" copy "*--ignore-times*) cat "$list" > '{sent}' ;;
  *" check "*) [ -e '{sent}' ] && with== || with='*'
    sed "s/^/= /;s|^= a/two|$with a/two|" "$list" ;;
esac
"#,
            sent = sent.display()
        ),
    )
    .unwrap();
    let push = |flags: &[&str]| {
        let program = std::env::var_os("LNK_TEST_STORAGE_PROGRAM")
            .unwrap_or_else(|| env!("CARGO_BIN_EXE_lnk-storage").into());
        env::command(program, &home)
            .env("LNK_RCLONE", &rclone)
            .args(["push", "a"])
            .args(flags)
            .output()
            .unwrap()
    };
    assert!(!push(&[]).status.success() && !sent.exists());
    let pushed = push(&["--replace"]);
    assert!(pushed.status.success(), "{}", said(&pushed.stdout));
    let sent = std::fs::read_to_string(&sent).unwrap();
    assert_eq!(sent.trim(), "a/two");
}

/// What a refusal says to run is what was typed, its paths and clouds
/// with it: typed as it's shown, it reaches the same files alone.
#[test]
fn a_next_keeps_the_paths_and_clouds_given() {
    let home = TempDir::new("storage-nexts");
    let safe = home.join(".lnk/safe/storage");
    std::fs::create_dir_all(&safe).unwrap();
    std::fs::create_dir_all(home.join("Link/Drive")).unwrap();
    std::fs::write(home.join("Link/Drive/my file"), "mine").unwrap();
    std::fs::write(
        safe.join("clouds.toml"),
        "schema = 1\n[[cloud]]\nname = \"disk\"\nkind = \"s3\"\n[cloud.buckets.personal]\n\
         id = \"a1b2c3d4e5f6\"\nname = \"lnk-bucket-test\"\nencrypted = false\n",
    )
    .unwrap();
    let rclone = home.join("rclone");
    // The one copy there differs.
    write_program(
        &rclone,
        r#"#!/bin/sh
for arg; do [ "$last" != --files-from-raw ] || list=$arg; last=$arg; done
case "$*" in
  *"backend features"*) echo '{"Hashes": ["md5"], "Features": {}}' ;;
  *" lsjson "*) echo '[{"Path": "my file", "Size": 4, "ModTime": "2026-12-01T00:00:00Z"}]' ;;
  *" check "*) sed "s/^/* /" "$list" ;;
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
        said(&done.stderr)
    };
    for (args, nexts) in [
        (
            &["push", "my file", "--remote", "disk"][..],
            &["lnk storage push 'my file' --remote disk --replace"][..],
        ),
        (
            &["push", "my file", "--replace", "--remote", "disk"],
            &["lnk storage push 'my file' --remote disk --replace"],
        ),
        (
            &["pull", "my file", "--remote", "disk"],
            &["lnk storage pull 'my file' --remote disk --replace"],
        ),
        (
            &["remove", "my file", "--remote", "disk"],
            &[
                "lnk storage push 'my file' ",
                "lnk storage remove 'my file' --remote disk --everywhere",
            ],
        ),
        (&["clean", "my file"], &["lnk storage push 'my file' "]),
        (&["remove", "disk"], &["lnk storage delete disk "]),
    ] {
        let says = run(args);
        for next in nexts {
            let shown = says.lines().any(|line| {
                let line = format!("{} ", line.trim());
                line.starts_with(next.trim_end()) && line.contains(&format!("{} ", next.trim_end()))
            });
            assert!(shown, "{args:?}: {next}: {says}");
        }
    }
}
