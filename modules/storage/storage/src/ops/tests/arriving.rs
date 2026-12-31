//! A pull whose files arrive in a folder of Link's first.

use super::*;

/// Files that arrive elsewhere first end as those that don't: one here
/// that differs is kept but to replace it, one that fails keeps none
/// after it from coming, and the same pull again brings the rest.
#[test]
fn a_pull_by_way_of_a_folder_brings_what_it_can() {
    let mut s = setup("arriving-pull");
    s.clouds.truncate(1);
    s.push(&["photos", "notes.txt"]);
    // Each a part of its own.
    for entry in s.manifest.files.values_mut() {
        entry.size = crate::constants::COPIED_MAX;
    }
    std::fs::remove_dir_all(s.root.join("photos")).unwrap();
    std::fs::write(s.root.join("notes.txt"), "mine").unwrap();
    let failing = "photos/2019/a.jpg";
    s.engine.archived.borrow_mut().push(failing.into());
    let mut pull = |replace: bool| {
        let all = paths(&["photos", "notes.txt"]);
        let plan = plan_pull(&s.root, &s.manifest, &s.clouds, &all, false).unwrap();
        let options = Download {
            replace,
            ..Download::default()
        };
        let done = apply_pull(&s.engine, &s.root, &mut s.manifest, &plan, &options).unwrap();
        s.engine.archived.borrow_mut().clear();
        assert_eq!(
            std::fs::read_dir(s.engine.arriving.get().unwrap())
                .unwrap()
                .count(),
            0
        );
        done.into_iter().next().unwrap()
    };
    let first = pull(false);
    assert_eq!(first.same, ["photos/2019/b.jpg"]);
    assert_eq!(first.differs, ["notes.txt"]);
    assert_eq!(first.errors[0].0, failing);
    assert!(first.failed.is_some());
    let second = pull(false);
    assert_eq!(second.same, [failing]);
    assert!(second.errors.is_empty());
    let third = pull(true);
    assert_eq!(third.same, ["notes.txt"]);
    assert!(third.failed.is_none());
    assert_eq!(std::fs::read(s.root.join("notes.txt")).unwrap(), b"n");
}
