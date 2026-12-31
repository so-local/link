//! A push or pull of a folder a cloud account keeps, as the module that
//! reaches it is asked: with what the person asked for, or not at all.

use super::*;

/// A `lnk` whose one module, `shelf`, keeps `job:build`'s folder on the
/// account `host`, writes each push and pull it's asked for to `asked`,
/// and answers that one file went and another differs.
fn kept_on_host(home: &TempDir) -> std::path::PathBuf {
    let lnk = home.join("lnk");
    std::fs::create_dir_all(home.join("Jobs/build")).unwrap();
    write_program(
        &lnk,
        r#"#!/bin/sh
case "$*" in
  "module list --json")
    echo '[{"name": "shelf", "installed": true, "answers": ["storage.folders", "storage.home"]}]' ;;
  *) exit 1 ;;
esac
"#,
    )
    .unwrap();
    write_program(
        &home.join("lnk-shelf"),
        format!(
            r#"#!/bin/sh
case "$*" in
  "--link-answer storage.folders")
    cat > /dev/null
    echo '{{"protocol": 1, "answer": {{"owned": [{{"owner": "job:k3v9q2x7m1ab", "name": "build", "root": "{home}/Jobs/build", "account": "host"}}]}}}}' ;;
  "--link-answer storage.home")
    cat >> '{home}/asked'
    echo '{{"protocol": 1, "answer": {{"sent": ["new"], "same": 0, "differ": ["edited"]}}}}' ;;
  *) exit 1 ;;
esac
"#,
            home = home.display()
        ),
    )
    .unwrap();
    lnk
}

#[test]
fn a_folder_an_account_keeps_goes_as_its_asked() {
    let home = TempDir::new("storage-hosted");
    let lnk = kept_on_host(&home);
    let folder = home.join("Jobs/build").display().to_string();
    // What `way` with `more` asked the module, whether it worked, and
    // what it said.
    let run = |way: &str, more: &[&str]| {
        std::fs::write(home.join("asked"), "").unwrap();
        let done = storage_with(&home, &lnk, &[&[way, &folder], more].concat());
        let asked = std::fs::read_to_string(home.join("asked")).unwrap();
        let asked: Vec<serde_json::Value> = asked
            .lines()
            .map(|line| {
                serde_json::from_str::<serde_json::Value>(line).unwrap()["question"].clone()
            })
            .collect();
        let says = format!("{}{}", said(&done.stdout), said(&done.stderr));
        (asked, done.status.success(), says)
    };
    for way in ["push", "pull"] {
        for (more, replace, dry, worked) in [
            (&[][..], false, false, false),
            (&["--replace"], true, false, false),
            (&["--", "--dry-run"], false, true, true),
            (&["--replace", "--", "-n"], true, true, true),
            (&["--cloud", "host", "--", "--dry-run"], false, true, true),
        ] {
            let (asked, success, says) = run(way, more);
            assert_eq!(asked.len(), 1, "{way} {more:?}: {says}");
            assert_eq!(asked[0]["way"], way);
            assert_eq!(asked[0]["replace"], replace, "{way} {more:?}");
            assert_eq!(asked[0]["dry_run"], dry, "{way} {more:?}");
            // The one that differs was kept, which is named.
            assert_eq!(success, worked, "{way} {more:?}: {says}");
            assert!(says.contains("for example edited"), "{says}");
            assert_eq!(says.contains("would be"), dry, "{says}");
        }
        // What only rclone, or another cloud, could do is refused, and
        // nothing asked.
        for more in [
            &["--", "--ignore-existing"][..],
            &["--", "--dry-run", "--bwlimit=10M"],
            &["--cloud", "aws"],
            &["--remote", "far"],
        ] {
            let (asked, success, says) = run(way, more);
            assert!(
                !success && says.contains("kept on host"),
                "{way} {more:?}: {says}"
            );
            assert_eq!(asked.len(), 0, "{way} {more:?}: {says}");
        }
    }
    let (asked, success, says) = run("push", &["--archive"]);
    assert!(
        !success && asked.is_empty() && says.contains("--archive"),
        "{says}"
    );
}
