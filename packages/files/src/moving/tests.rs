use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};
use std::path::PathBuf;

use link_test_kit::TempDir;
use link_test_kit::fault::Swapping;

use super::*;

/// A folder on the disk and one in memory, two file systems no rename
/// goes between: none where this machine's are one, or it has no such
/// folder.
fn two_disks(name: &str) -> Option<(TempDir, TempDir)> {
    let (disk, memory) = (TempDir::new(name), TempDir::in_memory(name));
    link_test_kit::gate::two_disks(disk.path(), memory.path()).then_some((disk, memory))
}

/// A folder with a file, a script, a link to nowhere and an empty
/// folder nothing may write in.
fn tree(at: &Path) -> PathBuf {
    std::fs::create_dir_all(at.join("sub/sealed")).unwrap();
    std::fs::write(at.join("note"), "ITS OWN").unwrap();
    std::fs::write(at.join("sub/run"), "#!/bin/sh\n").unwrap();
    let mode = |path: &str, mode| {
        std::fs::set_permissions(at.join(path), std::fs::Permissions::from_mode(mode)).unwrap();
    };
    mode("sub/run", 0o750);
    mode("note", 0o600);
    symlink("/nowhere", at.join("sub/linked")).unwrap();
    std::fs::write(at.join("sub/sealed/kept"), "SEALED").unwrap();
    mode("sub/sealed", 0o555);
    at.to_path_buf()
}

fn names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

fn mode(path: &Path) -> u32 {
    path.symlink_metadata().unwrap().mode() & 0o777
}

/// Across disks, all of a folder goes, as it was, and nothing of it, nor
/// of the copying, is left on either side.
#[test]
fn a_folder_goes_whole_to_another_disk() {
    let Some((disk, memory)) = two_disks("moving-folder") else {
        return;
    };
    let from = tree(&disk.path().join("home"));
    let to = memory.path().join("kept");
    let written = from.join("note").metadata().unwrap().modified().unwrap();
    move_whole(&from, &to).unwrap();
    assert_eq!(names(&to), ["note", "sub"]);
    assert_eq!(std::fs::read_to_string(to.join("note")).unwrap(), "ITS OWN");
    assert_eq!(mode(&to.join("note")), 0o600);
    assert_eq!(
        to.join("note").metadata().unwrap().modified().unwrap(),
        written
    );
    assert_eq!(names(&to.join("sub")), ["linked", "run", "sealed"]);
    assert_eq!(mode(&to.join("sub/run")), 0o750);
    assert_eq!(mode(&to.join("sub/sealed")), 0o555);
    assert_eq!(
        to.join("sub/linked").read_link().unwrap(),
        Path::new("/nowhere")
    );
    assert!(names(disk.path()).is_empty(), "{:?}", names(disk.path()));
    assert_eq!(names(memory.path()), ["kept"]);
}

/// A file alone goes so too.
#[test]
fn a_file_goes_whole_to_another_disk() {
    let Some((disk, memory)) = two_disks("moving-file") else {
        return;
    };
    let from = disk.path().join("one.toml");
    std::fs::write(&from, "a = 1\n").unwrap();
    move_whole(&from, &memory.path().join("one.toml")).unwrap();
    assert!(names(disk.path()).is_empty());
    assert_eq!(names(memory.path()), ["one.toml"]);
}

/// What can't be copied stays whole where it was.
#[test]
fn a_copy_that_fails_leaves_the_folder_where_it_was() {
    let Some((disk, memory)) = two_disks("moving-fails") else {
        return;
    };
    let from = tree(&disk.path().join("home"));
    let err = move_whole(&from, &memory.path().join("missing/kept")).unwrap_err();
    assert!(format!("{err:#}").contains("moving"), "{err:#}");
    assert_eq!(
        std::fs::read_to_string(from.join("note")).unwrap(),
        "ITS OWN"
    );
    assert_eq!(names(disk.path()), ["home"]);
    assert!(names(memory.path()).is_empty());
}

/// Nothing already there is ever written over.
#[test]
fn a_move_never_replaces_what_is_there() {
    let dir = TempDir::new("moving-there");
    let (from, to) = (dir.path().join("a"), dir.path().join("b"));
    std::fs::write(&from, "NEW").unwrap();
    std::fs::write(&to, "OLD").unwrap();
    let err = move_whole(&from, &to).unwrap_err();
    assert!(err.to_string().contains("is there already"), "{err}");
    assert_eq!(std::fs::read_to_string(&to).unwrap(), "OLD");
    assert_eq!(std::fs::read_to_string(&from).unwrap(), "NEW");
}

/// Two folders are the same only when every name, mode, byte and link is.
#[test]
fn same_finds_each_difference() {
    let dir = TempDir::new("moving-same");
    let a = tree(&dir.path().join("a"));
    let b = tree(&dir.path().join("b"));
    assert!(same(&a, &b).unwrap());
    std::fs::write(b.join("note"), "ITS OWm").unwrap();
    assert!(!same(&a, &b).unwrap());
    std::fs::write(b.join("note"), "ITS OWN").unwrap();
    std::fs::set_permissions(b.join("note"), std::fs::Permissions::from_mode(0o640)).unwrap();
    assert!(!same(&a, &b).unwrap());
    std::fs::set_permissions(b.join("note"), std::fs::Permissions::from_mode(0o600)).unwrap();
    std::fs::write(b.join("more"), "").unwrap();
    assert!(!same(&a, &b).unwrap());
    std::fs::remove_file(b.join("more")).unwrap();
    std::fs::remove_file(b.join("sub/linked")).unwrap();
    symlink("/elsewhere", b.join("sub/linked")).unwrap();
    assert!(!same(&a, &b).unwrap());
}

/// What keeps a folder from its other disk is named by the file, with
/// what to do: a mode a disk doesn't keep is no change of the file.
#[test]
fn what_differs_is_named_by_its_file() {
    let dir = TempDir::new("moving-differs");
    let (a, b) = (dir.path().join("a"), dir.path().join("b"));
    for at in [&a, &b] {
        std::fs::create_dir_all(at.join("sub")).unwrap();
        std::fs::write(at.join("sub/note"), "ITS OWN").unwrap();
        std::fs::set_permissions(at.join("sub/note"), std::fs::Permissions::from_mode(0o640))
            .unwrap();
    }
    let found = || {
        let ((in_a, name_a), (in_b, name_b)) = (within(&a).unwrap(), within(&b).unwrap());
        differing(&in_a, name_a, &in_b, name_b, &a).unwrap()
    };
    assert_eq!(found(), None);
    std::fs::set_permissions(b.join("sub/note"), std::fs::Permissions::from_mode(0o666)).unwrap();
    assert_eq!(found(), Some(Differing::Mode(a.join("sub/note"))));
    std::fs::write(b.join("sub/note"), "another").unwrap();
    std::fs::set_permissions(b.join("sub/note"), std::fs::Permissions::from_mode(0o640)).unwrap();
    assert_eq!(found(), Some(Differing::Rest(a.join("sub/note"))));
    let said = unkept(&a.join("sub/note")).to_string();
    assert!(
        said.contains("sub/note can't keep its permissions"),
        "{said}"
    );
}

/// A file its owner may not read stops the move, naming it and what lets
/// it be read, and all of the folder stays.
#[test]
fn a_file_that_can_t_be_read_is_named_with_what_to_do() {
    if !link_test_kit::gate::ordinary() {
        return;
    }
    let Some((disk, memory)) = two_disks("moving-unread") else {
        return;
    };
    let from = tree(&disk.path().join("home"));
    let note = from.join("note");
    std::fs::set_permissions(&note, std::fs::Permissions::from_mode(0o000)).unwrap();
    let said = format!(
        "{:#}",
        move_whole(&from, &memory.path().join("kept")).unwrap_err()
    );
    assert!(said.contains(&note.display().to_string()), "{said}");
    assert!(said.contains("chmod u+rwX"), "{said}");
    assert_eq!(names(disk.path()), ["home"]);
    assert!(names(memory.path()).is_empty());
}

/// One file between two open folders, on one disk and onto another: its
/// bytes, mode and time go with it, and what's there, a link itself, is
/// replaced only when asked.
#[test]
fn a_file_moves_between_open_folders() {
    let one = TempDir::new("moving-file");
    let mut places = vec![one.path().to_path_buf()];
    let disks = two_disks("moving-file-disks");
    places.extend(disks.iter().map(|(_, memory)| memory.path().to_path_buf()));
    for place in places {
        let (from, to, outside) = (one.join("from"), place.join("to"), place.join("outside"));
        std::fs::create_dir_all(&from).unwrap();
        std::fs::create_dir_all(&to).unwrap();
        std::fs::write(&outside, "OUTSIDE").unwrap();
        symlink(&outside, to.join("a")).unwrap();
        std::fs::write(from.join("a"), "came").unwrap();
        std::fs::set_permissions(from.join("a"), std::fs::Permissions::from_mode(0o640)).unwrap();
        let written = from.join("a").metadata().unwrap().modified().unwrap();
        let (source, into) = (Dir::open(&from).unwrap(), Dir::open(&to).unwrap());
        let name = OsStr::new("a");
        let refused = move_file(&source, name, &into, name, false).unwrap_err();
        assert_eq!(refused.kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(
            (names(&from), names(&to)),
            (vec!["a".into()], vec!["a".into()])
        );
        move_file(&source, name, &into, name, true).unwrap();
        assert!(names(&from).is_empty());
        assert_eq!(names(&to), ["a"]);
        assert_eq!(std::fs::read_to_string(to.join("a")).unwrap(), "came");
        assert_eq!(std::fs::read_to_string(&outside).unwrap(), "OUTSIDE");
        assert_eq!(mode(&to.join("a")), 0o640);
        assert_eq!(
            to.join("a").metadata().unwrap().modified().unwrap(),
            written
        );
    }
}

/// The file moved to swapped for a link as one moves there, on one disk
/// and from another: nothing is written where the link leads. One moved
/// that's a link itself is never read through.
#[test]
fn a_file_moves_through_no_link_swapped_in() {
    let one = TempDir::new("moving-file-swapped");
    let mut places = vec![one.path().to_path_buf()];
    let disks = two_disks("moving-file-swapped-disks");
    places.extend(disks.iter().map(|(_, memory)| memory.path().to_path_buf()));
    let name = OsStr::new("a");
    for place in &places {
        let (from, to) = (one.join("from"), place.join("to"));
        let (outside, link) = (place.join("outside"), place.join("link"));
        std::fs::create_dir_all(&from).unwrap();
        std::fs::create_dir_all(&to).unwrap();
        std::fs::write(&outside, "OUTSIDE").unwrap();
        std::fs::write(to.join("a"), "there").unwrap();
        symlink(&outside, &link).unwrap();
        let (source, into) = (Dir::open(&from).unwrap(), Dir::open(&to).unwrap());
        let swapping = Swapping::start(&to.join("a"), &link);
        for _ in 0..1000 {
            std::fs::write(from.join("a"), "came").unwrap();
            move_file(&source, name, &into, name, true).unwrap();
            assert_eq!(std::fs::read_to_string(&outside).unwrap(), "OUTSIDE");
        }
        drop(swapping);
        symlink(&outside, from.join("a")).unwrap();
        // Moved as the link it is, or refused onto another disk.
        if move_file(&source, name, &into, name, true).is_ok() {
            assert_eq!(into.kind(name).unwrap(), crate::nofollow::Kind::Link);
        }
        assert_eq!(std::fs::read_to_string(&outside).unwrap(), "OUTSIDE");
        std::fs::remove_dir_all(&from).unwrap();
    }
}
