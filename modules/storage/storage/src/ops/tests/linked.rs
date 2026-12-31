//! A pull and a clean while a folder here is swapped for a link.

use super::*;

/// A link put where a file goes, or where a folder on the way to it
/// is, as the files arrive: nothing is written where it leads, and the
/// pull says the file didn't come.
#[test]
fn a_pull_never_writes_through_a_link_put_there_as_it_arrives() {
    for (at, replace) in [
        ("photos/2019", false),
        ("photos/2019", true),
        ("photos", false),
        ("photos/2019/a.jpg", false),
        ("photos/2019/a.jpg", true),
    ] {
        let mut s = setup("pull-linked");
        s.push(&["photos"]);
        std::fs::remove_file(s.root.join("photos/2019/a.jpg")).unwrap();
        let outside = link_test_kit::TempDir::new("ops-pull-linked-outside");
        std::fs::create_dir_all(outside.join("2019")).unwrap();
        for name in ["a.jpg", "2019/a.jpg"] {
            std::fs::write(outside.join(name), "aa?").unwrap();
        }
        let to = match at.ends_with("a.jpg") {
            true => outside.join("a.jpg"),
            false => outside.path().to_path_buf(),
        };
        *s.engine.linked_while_arriving.borrow_mut() = Some((s.root.join(at), to));
        let names = paths(&["photos/2019/a.jpg"]);
        let plan = plan_pull(&s.root, &s.manifest, &s.clouds, &names, false).unwrap();
        let options = Download {
            replace,
            ..Download::default()
        };
        let pulled = apply_pull(&s.engine, &s.root, &mut s.manifest, &plan, &options);
        // A link where the file goes is replaced where that was asked.
        let came = pulled.is_ok_and(|reports| reports.iter().all(|r| r.all_same()));
        assert_eq!(came, replace && at.ends_with("a.jpg"), "{at}");
        for name in ["a.jpg", "2019/a.jpg"] {
            let there = std::fs::read(outside.join(name)).unwrap();
            assert_eq!(there, b"aa?", "{at}: {name}");
        }
    }
}

/// A folder swapped for a link as a clean deletes the files in it: none
/// goes where the link leads, nor a folder that's empty there.
#[test]
fn a_clean_never_deletes_through_a_link_swapped_in() {
    for _ in 0..10 {
        let s = setup("clean-swapped");
        let outside = link_test_kit::TempDir::new("ops-clean-swapped-outside");
        let link = outside.join("link");
        std::os::unix::fs::symlink(outside.join("many"), &link).unwrap();
        for n in 0..200 {
            let folder = format!("many/{n}");
            std::fs::create_dir_all(s.root.join(&folder)).unwrap();
            std::fs::write(s.root.join(&folder).join("a"), "a").unwrap();
            std::fs::create_dir_all(outside.join(&folder)).unwrap();
            if n % 2 == 0 {
                std::fs::write(outside.join(&folder).join("a"), "OUTSIDE").unwrap();
            }
        }
        // Keeps the folder itself there.
        std::fs::write(s.root.join("many/kept"), "kept").unwrap();
        let mut files = files::walk(&s.root, "many").unwrap();
        files.retain(|local| local.path != "many/kept");
        let same = files.iter().map(|local| local.path.clone()).collect();
        let check = Checked {
            same,
            ..Checked::default()
        };
        let plan = CleanPlan {
            files,
            checks: vec![check],
        };
        assert!(plan.safe());
        let swapping = link_test_kit::fault::Swapping::start(&s.root.join("many"), &link);
        let kept = apply_clean(&s.root, &plan);
        drop(swapping);
        for n in 0..200 {
            let folder = outside.join(format!("many/{n}"));
            assert!(folder.is_dir(), "{n}: its folder is gone");
            assert_eq!(folder.join("a").exists(), n % 2 == 0, "{n}: its file");
        }
        assert!(kept.is_ok(), "{kept:?}");
    }
}

/// A folder, or one above it, swapped for a link as the empty ones are
/// removed: an empty folder where the link leads stays.
#[test]
fn no_empty_folder_is_removed_through_a_link() {
    for swapped in ["a", "a/b"] {
        let dir = link_test_kit::TempDir::new("bucket-parents-swapped");
        let (root, outside) = (dir.join("root"), dir.join("outside"));
        for at in [&root, &outside] {
            std::fs::create_dir_all(at.join("a/b/c")).unwrap();
        }
        // Keeps what's swapped there.
        std::fs::write(root.join(swapped).join("kept"), "kept").unwrap();
        let link = dir.join("link");
        std::os::unix::fs::symlink(outside.join(swapped), &link).unwrap();
        let swapping = link_test_kit::fault::Swapping::start(&root.join(swapped), &link);
        for _ in 0..1000 {
            files::remove_empty_parents(&root, &["a/b/c/d.txt"]);
            assert!(outside.join("a/b/c").is_dir(), "{swapped}");
        }
        drop(swapping);
    }
}
