//! What goes into an archive in place of a thing's own files.

use super::*;

/// A file its owner carries where the thing has none goes there, in a
/// folder it has or in one it doesn't.
#[test]
fn an_owner_carries_a_file_the_thing_has_none_of() {
    let dir = TempDir::new("archive-carry-new");
    let (own, staged) = (dir.join("own"), dir.join("staged.md"));
    write(&own.join("a/kept.md"), "kept");
    write(&staged, "carried");
    let replaced: Vec<Replaced> = ["a/new.md", "b/c/new.md"]
        .map(|path| Replaced {
            file: own.join(path),
            with: Some(staged.clone()),
        })
        .into();
    let out = dir.join("out.tar.gz");
    let mut writer = crate::writing::Writer::new(std::fs::File::create(&out).unwrap());
    let bytes = writer.tree_replacing("own", &own, &replaced).unwrap();
    writer.finish().unwrap();
    assert_eq!(bytes, 18);
    let files = files_in(&out);
    let held: Vec<(&str, &str)> = files
        .iter()
        .map(|(path, text)| (path.as_str(), text.as_str()))
        .collect();
    assert_eq!(
        held,
        [
            ("own/a/kept.md", "kept"),
            ("own/a/new.md", "carried"),
            ("own/b/c/new.md", "carried"),
        ]
    );
}

/// A file its owner carries that can't go where it belongs stops the
/// archive, naming it: a pipe is there, a folder, or a file where its
/// folder would be.
#[test]
fn a_carried_file_with_no_room_stops_the_archive() {
    let dir = TempDir::new("archive-carry-stopped");
    let (own, staged) = (dir.join("own"), dir.join("staged.md"));
    write(&own.join("folder/kept.md"), "kept");
    write(&own.join("file"), "kept");
    let pipe = std::ffi::CString::new(own.join("pipe").to_str().unwrap()).unwrap();
    // SAFETY: a path of this test's own.
    assert_eq!(unsafe { libc::mkfifo(pipe.as_ptr(), 0o600) }, 0);
    write(&staged, "carried");
    for path in ["pipe", "folder", "file/new.md"] {
        let replaced = [Replaced {
            file: own.join(path),
            with: Some(staged.clone()),
        }];
        let mut writer = crate::writing::Writer::new(std::io::sink());
        let refused = writer.tree_replacing("own", &own, &replaced).unwrap_err();
        assert!(format!("{refused:#}").contains(path), "{refused:#}");
    }
}
