//! Which cloud has a file's latest version, and what a command does when
//! only an older one, or one never checked, is there.

use super::*;

/// `notes.txt` changed since both clouds had it, sent since only to
/// `drive`, and gone here.
fn newer_on_the_drive(name: &str) -> Setup {
    let mut s = setup(name);
    s.push(&["notes.txt"]);
    rewritten(&s, "notes.txt", "N");
    send(&mut s, 1);
    std::fs::remove_file(s.root.join("notes.txt")).unwrap();
    s
}

/// Sends `notes.txt` to one cloud alone, in place of its copy there.
fn send(s: &mut Setup, to: usize) {
    let to = [s.clouds[to].clone()];
    let options = Push {
        replace: true,
        ..Push::default()
    };
    let names = paths(&["notes.txt"]);
    push(
        &s.engine,
        &s.root,
        &mut s.manifest,
        &to,
        &names,
        &options,
        &|_| Ok(()),
    )
    .unwrap();
}

fn plan(s: &Setup, clouds: &[Cloud], as_is: bool) -> PullPlan {
    plan_pull(&s.root, &s.manifest, clouds, &paths(&["notes.txt"]), as_is).unwrap()
}

/// With both there, the latest is read, wherever the older one would be
/// cheaper or first.
#[test]
fn an_older_copy_is_never_read_for_the_latest() {
    for latest in [0, 1] {
        let mut s = setup("versions-both");
        s.push(&["notes.txt"]);
        rewritten(&s, "notes.txt", "N");
        send(&mut s, latest);
        std::fs::remove_file(s.root.join("notes.txt")).unwrap();
        let reports = pull(&mut s, &["notes.txt"], false);
        assert!(reports.iter().all(Checked::all_same), "{reports:?}");
        assert_eq!(std::fs::read(s.root.join("notes.txt")).unwrap(), b"N");
        assert_eq!(
            s.manifest.files["notes.txt"].current(),
            [s.clouds[latest].name.as_str()]
        );
    }
}

/// With only the older one there, nothing is read and the cloud with the
/// latest is named, and the next push still sends to the other. The older
/// one comes only when it's asked for as it is.
#[test]
fn a_latest_version_that_is_away_is_named() {
    let mut s = newer_on_the_drive("versions-away");
    let there = [s.clouds[0].clone()];
    let named = plan(&s, &there, false);
    assert_eq!(named.newer, [("notes.txt".into(), "drive".into())]);
    assert!(named.download.is_empty() && named.elsewhere.is_empty());
    let asked = plan(&s, &there, true);
    assert_eq!(asked.download.len(), 1);
    let options = Download {
        replace: true,
        ..Download::default()
    };
    apply_pull(&s.engine, &s.root, &mut s.manifest, &asked, &options).unwrap();
    assert_eq!(std::fs::read(s.root.join("notes.txt")).unwrap(), b"n");
    // The drive's is still known to be another.
    let entry = &s.manifest.files["notes.txt"];
    assert_eq!(entry.current(), ["aws"]);
    assert!(!entry.has_another("drive", &[]) && entry.version("drive").is_some());
}

/// A pull of one cloud's copy leaves the other's known to be the same,
/// though the file here has a time of its own.
#[test]
fn a_pulled_file_keeps_its_other_copies() {
    let mut s = setup("versions-kept");
    s.push(&["notes.txt"]);
    std::fs::remove_file(s.root.join("notes.txt")).unwrap();
    pull(&mut s, &["notes.txt"], false);
    let entry = &s.manifest.files["notes.txt"];
    assert_eq!(entry.current(), ["aws", "drive"]);
    assert!(entry.has_another("aws", &[]));
}

/// A copy only a listing said is there is of no known version: no copy to
/// count on, however long it is, and said when another is read.
#[test]
fn a_copy_never_checked_is_no_other() {
    let mut s = setup("versions-unchecked");
    s.engine.put("drive", "notes.txt", b"o");
    refresh(&s.engine, &mut s.manifest, &s.clouds[1]).unwrap();
    rewritten(&s, "notes.txt", "N");
    let clouds = s.clouds.clone();
    push(
        &s.engine,
        &s.root,
        &mut s.manifest,
        &clouds[..1],
        &paths(&["notes.txt"]),
        &Push::default(),
        &|_| Ok(()),
    )
    .unwrap();
    std::fs::remove_file(s.root.join("notes.txt")).unwrap();
    for (cloud, other) in [("aws", "drive"), ("drive", "aws")] {
        assert_eq!(
            only_in(Some(&s.root), &s.manifest, cloud, &[]),
            ["notes.txt"],
            "{other}'s is another"
        );
    }
    let read = plan(&s, &clouds, false);
    assert_eq!(read.download[0].0.name, "aws");
    assert_eq!(read.unknown, ["notes.txt"]);
}

/// Once a file has come, a copy of it no check has seen is compared with
/// it: the same is told, another is named, and one that can't be told
/// stays so.
#[test]
fn a_copy_never_checked_is_compared_once_the_file_came() {
    for (theirs, answers) in [("n", true), ("another", true), ("n", false)] {
        let mut s = setup("versions-beside");
        s.push(&["notes.txt"]);
        s.engine.put("drive", "notes.txt", theirs.as_bytes());
        // As a new computer has them: listed, and never checked.
        s.manifest = Manifest::default();
        let clouds = s.clouds.clone();
        for cloud in &clouds {
            refresh(&s.engine, &mut s.manifest, cloud).unwrap();
        }
        std::fs::remove_file(s.root.join("notes.txt")).unwrap();
        let mut read = plan(&s, &clouds, false);
        assert_eq!(read.unknown, ["notes.txt"]);
        let (root, options) = (&s.root, Download::default());
        let reports = apply_pull(&s.engine, root, &mut s.manifest, &read, &options).unwrap();
        assert!(reports.iter().all(Checked::all_same), "{reports:?}");
        if !answers {
            s.engine.failing.borrow_mut().push("notes.txt".into());
        }
        let from = read.download[0].0.name.clone();
        let beside = clouds.iter().find(|cloud| cloud.name != from).unwrap();
        let came = ["notes.txt".to_string()];
        check_beside(&s.engine, root, &mut s.manifest, &clouds, &mut read, &came);
        let case = format!("{theirs} {answers}");
        assert_eq!(read.unknown.is_empty(), answers, "{case}");
        let named = [("notes.txt".to_string(), beside.name.clone())];
        let named = if theirs == "another" { &named[..] } else { &[] };
        assert_eq!(read.changed, named, "{case}");
    }
}

/// A copy a person changed in one cloud may be newer than every one known:
/// named whichever cloud is read, and whether or not a refresh saw it.
#[test]
fn a_copy_changed_in_another_cloud_is_named() {
    // The one that would be read, seen before; then the other, unseen.
    for (seen, at, read_from) in [(true, 1, "aws"), (false, 0, "drive")] {
        let mut s = setup("versions-changed");
        s.push(&["notes.txt"]);
        let changed = s.clouds[at].name.clone();
        s.engine.put(&changed, "notes.txt", b"second");
        if seen {
            refresh(&s.engine, &mut s.manifest, &s.clouds[at]).unwrap();
        }
        let clouds = s.clouds.clone();
        let named = [("notes.txt".to_string(), changed)];
        // Here already, as the other cloud has it.
        if seen {
            assert_eq!(plan(&s, &clouds, false).changed, named);
        }
        std::fs::remove_file(s.root.join("notes.txt")).unwrap();
        let mut read = plan(&s, &clouds, false);
        look_beside(&s.engine, &mut s.manifest, &clouds, &mut read);
        assert_eq!(read.changed, named, "{seen}");
        assert!(read.unknown.is_empty(), "{seen}: {:?}", read.unknown);
        assert_eq!(read.download[0].0.name, read_from);
        apply_pull(
            &s.engine,
            &s.root,
            &mut s.manifest,
            &read,
            &Download::default(),
        )
        .unwrap();
        assert_eq!(std::fs::read(s.root.join("notes.txt")).unwrap(), b"n");
        // Asked for as it is, that one replaces the file here.
        let only = [s.clouds[at].clone()];
        let asked = plan(&s, &only, true);
        assert_eq!(asked.download.len(), 1, "{seen}");
        let options = Download {
            replace: true,
            ..Download::default()
        };
        apply_pull(&s.engine, &s.root, &mut s.manifest, &asked, &options).unwrap();
        assert_eq!(std::fs::read(s.root.join("notes.txt")).unwrap(), b"second");
        assert!(plan(&s, &only, false).changed.is_empty());
    }
}
