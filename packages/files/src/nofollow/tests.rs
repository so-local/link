use super::*;
use std::io::{Read, Write};
use std::os::unix::fs::symlink;

fn temp(tag: &str) -> link_test_kit::TempDir {
    link_test_kit::TempDir::new(&format!("nofollow-{tag}"))
}

#[test]
fn search_parent_reaches_children_without_following_a_link() {
    let temp = temp("search-parent");
    let root = temp.canonicalize().unwrap();
    std::fs::create_dir(root.join("child")).unwrap();
    std::fs::write(root.join("child/event"), b"hello").unwrap();
    let parent = Dir::search_unlinked(&root).unwrap();
    let child = parent.folder(OsStr::new("child")).unwrap();
    assert_eq!(
        read_open(
            child
                .open_file(OsStr::new("event"), libc::O_RDONLY, 0)
                .unwrap(),
            5
        )
        .unwrap(),
        b"hello"
    );
    symlink(&root, root.join("alias")).unwrap();
    assert!(Dir::search_unlinked(&root.join("alias")).is_err());
}

#[cfg(target_os = "macos")]
#[test]
fn search_parent_in_seatbelt_keeps_other_children_private() {
    const ROOT: &str = "LNK_TEST_SEARCH_ROOT";
    if let Some(root) = std::env::var_os(ROOT).map(PathBuf::from) {
        assert_eq!(
            Dir::open_unlinked(&root).unwrap_err().kind(),
            io::ErrorKind::PermissionDenied
        );
        let parent = Dir::search_unlinked(&root).unwrap();
        let child = parent.folder(OsStr::new("child")).unwrap();
        assert_eq!(child.names().unwrap(), [OsString::from("event")]);
        assert!(
            parent
                .open_file(OsStr::new("secret"), libc::O_RDONLY, 0)
                .is_err()
        );
        return;
    }
    if !link_test_kit::gate::program(
        "/usr/bin/sandbox-exec",
        &["-p", "(version 1)(allow default)", "/usr/bin/true"],
    ) {
        return;
    }
    let temp = temp("search-seatbelt");
    let root = temp.canonicalize().unwrap();
    std::fs::create_dir(root.join("child")).unwrap();
    std::fs::write(root.join("child/event"), b"hello").unwrap();
    std::fs::write(root.join("secret"), b"private").unwrap();
    let path = root
        .display()
        .to_string()
        .replace('\\', "\\\\")
        .replace('"', "\\\"");
    let profile = format!(
        "(version 1)(allow default)(deny file-read-data (literal \"{path}\") (literal \"{path}/secret\"))"
    );
    let output = link_test_kit::env::command("/usr/bin/sandbox-exec", &temp)
        .args(["-p", &profile])
        .arg(link_secretive::process::program().unwrap())
        .args([
            "--exact",
            "nofollow::tests::search_parent_in_seatbelt_keeps_other_children_private",
            "--nocapture",
        ])
        .env(ROOT, &root)
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
}

/// The one safe connect reaches a socket of this user's, and refuses a
/// link swapped in where the socket was, or a path that isn't a socket:
/// a sandboxed program can't redirect the connection.
#[test]
fn connect_reaches_only_a_socket_of_this_users() {
    use std::os::unix::net::{UnixListener, UnixStream};
    let dir = temp("connect");
    let root = dir.canonicalize().unwrap();
    let socket = root.join("in.sock");
    let _listener = UnixListener::bind(&socket).unwrap();
    // The real socket: reached.
    assert!(connect(&socket).is_ok());
    // A path that isn't a socket: refused, not connected.
    let file = root.join("file");
    std::fs::write(&file, b"x").unwrap();
    assert_eq!(
        connect(&file).unwrap_err().kind(),
        io::ErrorKind::PermissionDenied
    );
    // A link where the socket goes, pointing at a real socket elsewhere:
    // refused (O_NOFOLLOW), so a swapped link can't redirect the connect.
    let elsewhere = root.join("elsewhere.sock");
    let _other = UnixListener::bind(&elsewhere).unwrap();
    let link = root.join("link.sock");
    symlink(&elsewhere, &link).unwrap();
    assert!(connect(&link).is_err());
    // A plain connect would have followed the link and reached it.
    assert!(UnixStream::connect(&link).is_ok());
}

#[test]
fn a_link_is_never_followed() {
    let dir = temp("links");
    let outside = dir.join("outside");
    std::fs::create_dir(&outside).unwrap();
    std::fs::write(outside.join("secret"), "key").unwrap();
    let home = dir.join("home");
    std::fs::create_dir(&home).unwrap();
    symlink(&outside, home.join("folder")).unwrap();
    symlink(outside.join("secret"), home.join("file")).unwrap();

    let open = Dir::open(&home).unwrap();
    assert!(open.folder(OsStr::new("folder")).is_err());
    assert!(open.create_folder(OsStr::new("folder"), 0o700).is_err());
    let err = open.open_entry(OsStr::new("file")).unwrap_err();
    assert!(is_link(&err), "{err}");
    assert!(open.create_new(OsStr::new("file"), 0o600).is_err());
    assert_eq!(open.kind(OsStr::new("file")).unwrap(), Kind::Link);
    assert_eq!(
        open.read_link(OsStr::new("file")).unwrap(),
        outside.join("secret")
    );
    // Renaming over a link replaces the link, never its target.
    open.create_new(OsStr::new("new"), 0o600)
        .unwrap()
        .write_all(b"mine")
        .unwrap();
    open.rename(OsStr::new("new"), OsStr::new("file")).unwrap();
    assert_eq!(
        std::fs::read_to_string(outside.join("secret")).unwrap(),
        "key"
    );
    let mut read = String::new();
    open.open_entry(OsStr::new("file"))
        .unwrap()
        .read_to_string(&mut read)
        .unwrap();
    assert_eq!(read, "mine");
    assert_eq!(
        open.names().unwrap(),
        [OsString::from("file"), OsString::from("folder")]
    );
    // Truncating is refused before anything is opened.
    let err = open
        .open_file(OsStr::new("file"), libc::O_WRONLY | libc::O_TRUNC, 0)
        .unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::InvalidInput, "{err}");
    assert_eq!(
        read_open(open.open_entry(OsStr::new("file")).unwrap(), 10).unwrap(),
        b"mine"
    );
}

/// A tree of folders alone, too wide or too deep, is refused past its
/// limit; one within it is copied.
#[test]
fn folders_too_many_or_too_deep_are_refused() {
    let dir = temp("limits");
    std::fs::create_dir_all(dir.join("deep/a/b/c")).unwrap();
    for name in ["x", "y", "z"] {
        std::fs::create_dir_all(dir.join("wide").join(name)).unwrap();
    }
    let top = Dir::open(&dir).unwrap();
    let copy = |from: &str, folders: usize, depth: usize| {
        let to = format!("{from}-{folders}-{depth}");
        let target = top.create_new_folder(OsStr::new(&to), 0o700).unwrap();
        let copying = Copying {
            limit: Some(Limit {
                files: 10,
                bytes: 1 << 20,
                folders,
                depth,
                what: "the test's",
            }),
            ..Copying::private(Links::Refuse)
        };
        top.folder(OsStr::new(from))
            .unwrap()
            .copy_into(&target, &copying)
            .map_err(|err| err.to_string())
    };
    assert_eq!(copy("deep", 10, 3).unwrap().folders, 3);
    assert!(
        copy("deep", 10, 2)
            .unwrap_err()
            .contains("more than 2 deep")
    );
    // Unlimited, a tree deeper than DEEPEST is refused all the same.
    let mut deep = dir.join("deeper");
    for _ in 0..=DEEPEST {
        deep.push("d");
    }
    std::fs::create_dir_all(&deep).unwrap();
    let target = top
        .create_new_folder(OsStr::new("deeper-copy"), 0o700)
        .unwrap();
    let err = top
        .folder(OsStr::new("deeper"))
        .unwrap()
        .copy_into(&target, &Copying::private(Links::Refuse))
        .unwrap_err();
    assert!(
        err.to_string()
            .contains(&format!("more than {DEEPEST} folders deep")),
        "{err}"
    );
    assert_eq!(copy("wide", 3, 1).unwrap().folders, 3);
    assert!(
        copy("wide", 2, 1)
            .unwrap_err()
            .contains("more than 2 folders")
    );
}

/// A tree removed whole, each link removed itself and never what it
/// names; one deeper than [`DEEPEST`] goes too, never through a link in it.
#[test]
fn remove_all_removes_links_never_their_targets_however_deep() {
    let dir = temp("remove-all");
    let kept = dir.join("kept");
    std::fs::create_dir_all(kept.join("inside")).unwrap();
    std::fs::write(kept.join("inside/file"), "keep").unwrap();
    let tree = dir.join("tree");
    std::fs::create_dir_all(tree.join("a/b")).unwrap();
    std::fs::write(tree.join("a/b/file"), "x").unwrap();
    std::os::unix::fs::symlink(&kept, tree.join("a/to-folder")).unwrap();
    std::os::unix::fs::symlink(kept.join("inside/file"), tree.join("to-file")).unwrap();
    let top = Dir::open(&dir).unwrap();
    top.remove_all(OsStr::new("tree")).unwrap();
    assert!(!tree.exists());
    assert_eq!(
        std::fs::read_to_string(kept.join("inside/file")).unwrap(),
        "keep"
    );
    // A link itself, named: removed, its target kept.
    std::os::unix::fs::symlink(&kept, dir.join("link")).unwrap();
    top.remove_all(OsStr::new("link")).unwrap();
    assert!(kept.join("inside/file").exists());

    for branch in ["deep/a", "deep/b"] {
        let end = nested(&dir.join(branch), 3 * DEEPEST);
        end.symlink(&kept, OsStr::new("to-folder")).unwrap();
    }
    std::fs::create_dir_all(dir.join("deep/lnk-raised-1/taken")).unwrap();
    top.remove_all(OsStr::new("deep")).unwrap();
    assert!(!dir.join("deep").exists());
    assert!(kept.join("inside/file").exists());
}

/// `deep` folders, each in the one before, from `top` down: the last,
/// each made from its folder's handle, past what one path may name.
fn nested(top: &Path, deep: usize) -> Dir {
    std::fs::create_dir_all(top).unwrap();
    (0..deep).fold(Dir::open(top).unwrap(), |dir, _| {
        dir.create_folder(OsStr::new("d"), 0o755).unwrap()
    })
}

/// Closed folders of this user's, as Go's module cache leaves read only,
/// are emptied and removed; a part too deep is left, named by its path, and
/// everything beside it still goes.
#[test]
fn remove_all_empties_closed_folders_and_names_what_it_leaves() {
    use std::os::unix::fs::PermissionsExt;
    let dir = temp("remove-read-only");
    let module = dir.join("tree/go/pkg/mod/example@v1");
    std::fs::create_dir_all(&module).unwrap();
    std::fs::write(module.join("go.mod"), "module example").unwrap();
    for folder in [module.clone(), dir.join("tree/go/pkg/mod")] {
        std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o555)).unwrap();
    }
    let top = Dir::open(&dir).unwrap();
    top.remove_all(OsStr::new("tree")).unwrap();
    assert!(!dir.join("tree").exists());

    // One closed to its owner whole goes too.
    let closed = dir.join("closed/inside");
    std::fs::create_dir_all(closed.join("deeper")).unwrap();
    std::fs::set_permissions(&closed, std::fs::Permissions::from_mode(0o000)).unwrap();
    top.remove_all(OsStr::new("closed")).unwrap();
    assert!(!dir.join("closed").exists());

    nested(&dir.join("mixed/deep"), DEEPEST * (DEEPEST + 1));
    std::fs::create_dir_all(dir.join("mixed/beside")).unwrap();
    std::fs::write(dir.join("mixed/beside/file"), "x").unwrap();
    std::fs::write(dir.join("mixed/top"), "x").unwrap();
    let err = top.remove_all(OsStr::new("mixed")).unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::InvalidInput, "{err}");
    let named = err.to_string();
    let named = named.split(": ").next().unwrap();
    assert!(dir.join(named).is_dir(), "{err}");
    assert!(!dir.join("mixed/beside").exists() && !dir.join("mixed/top").exists());
    // What went stays gone, so removing it again finishes.
    top.remove_all(OsStr::new("mixed")).unwrap();
}

/// A folder too deep that can't be raised counts for nothing, so its
/// removal ends with why, never with a try again that can't go further.
#[test]
fn a_folder_that_cant_be_raised_isnt_counted() {
    let dir = temp("raise");
    let top = Dir::open(&dir).unwrap();
    let mut raised = 0;
    let err = top
        .raise(OsStr::new("gone"), &top, &mut raised)
        .unwrap_err();
    assert_eq!((err.kind(), raised), (io::ErrorKind::NotFound, 0));
}

/// A rename that replaces nothing leaves whatever is at the name, a file,
/// an empty folder or a link, and what was to take it.
#[test]
fn a_rename_that_replaces_nothing_leaves_what_is_there() {
    let dir = temp("rename-new");
    let top = Dir::open(&dir).unwrap();
    std::fs::write(dir.join("from"), "came").unwrap();
    std::fs::write(dir.join("file"), "there").unwrap();
    std::fs::create_dir(dir.join("folder")).unwrap();
    symlink("nowhere", dir.join("link")).unwrap();
    for there in ["file", "folder", "link"] {
        let err = top
            .rename_new_to(OsStr::new("from"), &top, OsStr::new(there))
            .unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::AlreadyExists, "{there}: {err}");
    }
    assert_eq!(std::fs::read_to_string(dir.join("file")).unwrap(), "there");
    top.rename_new_to(OsStr::new("from"), &top, OsStr::new("new"))
        .unwrap();
    assert_eq!(std::fs::read_to_string(dir.join("new")).unwrap(), "came");
}

/// Two files change places, and one that has nothing to change with stays.
#[test]
fn two_files_change_places() {
    let dir = temp("exchange");
    let top = Dir::open(&dir).unwrap();
    std::fs::write(dir.join("one"), "one").unwrap();
    std::fs::write(dir.join("other"), "other").unwrap();
    let read = |name: &str| std::fs::read_to_string(dir.join(name)).unwrap();
    let expected = match top
        .exchange(OsStr::new("one"), OsStr::new("other"))
        .unwrap()
    {
        true => ("other", "one"),
        false => ("one", "other"),
    };
    assert_eq!((&*read("one"), &*read("other")), expected);
    if expected.0 == "other" {
        let gone = top.exchange(OsStr::new("one"), OsStr::new("gone"));
        assert_eq!(gone.unwrap_err().kind(), io::ErrorKind::NotFound);
        assert_eq!(read("one"), "other");
    }
}

/// Each list of a folder is its own, though threads share its handle.
#[test]
fn threads_that_list_one_folder_at_once_each_see_every_name() {
    let root = temp("names");
    for n in 0..300 {
        std::fs::write(root.join(n.to_string()), "").unwrap();
    }
    let dir = Dir::open(root.path()).unwrap();
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                for _ in 0..50 {
                    assert_eq!(dir.names().unwrap().len(), 300);
                }
            });
        }
    });
}

/// A folder on the way, or the last one, swapped for a link as each is
/// opened, made if it's missing or not: the folder opened is never one the
/// link leads to, and none is made there.
#[test]
fn stepping_down_never_follows_a_link_swapped_in() {
    for (swapped, make) in [
        ("a", None),
        ("a/b", None),
        ("a", Some(0o755)),
        ("a/b", Some(0o755)),
    ] {
        let dir = temp("step-down");
        let (top, outside) = (dir.join("top"), dir.join("outside"));
        for (at, name) in [(&top, "inside"), (&outside, "OUTSIDE")] {
            std::fs::create_dir_all(at.join("a/b")).unwrap();
            std::fs::write(at.join("a/b").join(name), "").unwrap();
        }
        let link = dir.join("link");
        symlink(outside.join(swapped), &link).unwrap();
        let inside = Dir::open(&top.join("a/b")).unwrap();
        let swapping = link_test_kit::fault::Swapping::start(&top.join(swapped), &link);
        let mut opened = 0;
        for _ in 0..2000 {
            if let Ok(found) = step_down(&top, Path::new("a/b"), make) {
                assert_eq!(found.names().unwrap(), ["inside"], "{swapped}");
                opened += 1;
            }
            if make.is_some() {
                let made = step_down(&top, Path::new("a/b/made"), make);
                assert!(!outside.join("a/b/made").exists(), "{swapped}");
                if made.is_ok() {
                    inside.remove_folder(OsStr::new("made")).unwrap();
                }
            }
        }
        drop(swapping);
        assert!(opened > 0, "{swapped}: never opened");
    }
}

/// A file copied in from a reader is whole or not there: one that fails
/// partway leaves the file that was there, and nothing beside it.
#[test]
fn a_copy_that_fails_partway_leaves_what_was_there() {
    use std::io::Read;
    struct Broken;
    impl Read for Broken {
        fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
            Err(io::Error::other("the disk went"))
        }
    }
    let root = link_test_kit::TempDir::new("nofollow-copy-whole");
    let dir = Dir::open(&root).unwrap();
    let name = OsStr::new("input");
    dir.copy_whole(name, &mut &b"first"[..], 0o444).unwrap();
    let failed = dir.copy_whole(name, &mut (&b"sec"[..]).chain(Broken), 0o644);
    assert!(failed.unwrap_err().to_string().contains("the disk went"));
    assert_eq!(std::fs::read(root.join("input")).unwrap(), b"first");
    assert_eq!(dir.names().unwrap(), ["input"]);
}

/// On a Mac, a copy that keeps each file's permissions shares its blocks on
/// disk, so publishing a harness of gigabytes doesn't take its room twice.
/// It is still a file of its own: a write to either leaves the other, its
/// permissions are the copy's, and no attribute or lock comes along.
#[cfg(target_os = "macos")]
#[test]
fn a_copy_on_a_mac_shares_its_blocks_and_nothing_else() {
    use std::os::unix::fs::PermissionsExt;
    // Where the file's first block is on the disk.
    let block = |path: &Path| {
        let file = File::open(path).unwrap();
        file.sync_all().unwrap();
        // SAFETY: a zeroed log2phys is valid to write into.
        let mut at: libc::log2phys = unsafe { std::mem::zeroed() };
        // SAFETY: an open file and a buffer of the command's own type.
        check(unsafe { libc::fcntl(file.as_raw_fd(), libc::F_LOG2PHYS, &mut at) }).unwrap();
        at.l2p_devoffset
    };
    let dir = temp("shared-blocks");
    let from = dir.join("from");
    std::fs::create_dir(&from).unwrap();
    let whole = vec![b'x'; 1 << 20];
    for name in ["plain", "locked", "marked"] {
        std::fs::write(from.join(name), &whole).unwrap();
    }
    std::fs::set_permissions(from.join("plain"), std::fs::Permissions::from_mode(0o477)).unwrap();
    let c = |path: &Path| CString::new(path.as_os_str().as_bytes()).unwrap();
    let marked = c(&from.join("marked"));
    let (name, value) = (c"link.test", b"1");
    // SAFETY: valid C strings and a buffer of the length given.
    check(unsafe {
        libc::setxattr(
            marked.as_ptr(),
            name.as_ptr(),
            value.as_ptr().cast(),
            value.len(),
            0,
            0,
        )
    })
    .unwrap();
    let locked = c(&from.join("locked"));
    // SAFETY: a valid C string.
    check(unsafe { libc::chflags(locked.as_ptr(), libc::UF_IMMUTABLE) }).unwrap();

    let top = Dir::open(&dir).unwrap();
    let target = top.create_new_folder(OsStr::new("to"), 0o700).unwrap();
    let copying = Copying {
        private: false,
        ..Copying::private(Links::Refuse)
    };
    let copied = top
        .folder(OsStr::new("from"))
        .unwrap()
        .copy_into(&target, &copying);
    // SAFETY: a valid C string. Unlocked first, so the folder can go.
    check(unsafe { libc::chflags(locked.as_ptr(), 0) }).unwrap();
    assert_eq!(copied.unwrap().bytes, 3 << 20);

    let to = dir.join("to");
    assert_eq!(block(&from.join("plain")), block(&to.join("plain")));
    let mode = std::fs::metadata(to.join("plain"))
        .unwrap()
        .permissions()
        .mode();
    assert_eq!(mode & 0o777, 0o655);
    let copy = c(&to.join("marked"));
    // SAFETY: valid C strings, and no buffer, which asks for the length.
    let found =
        unsafe { libc::getxattr(copy.as_ptr(), name.as_ptr(), std::ptr::null_mut(), 0, 0, 0) };
    assert_eq!(found, -1, "the copy has its source's attribute");
    for name in ["plain", "locked", "marked"] {
        let modified = |at: &Path| {
            std::fs::metadata(at.join(name))
                .unwrap()
                .modified()
                .unwrap()
        };
        assert_eq!(modified(&from), modified(&to), "{name}");
        std::fs::write(to.join(name), "changed").unwrap();
        assert_eq!(std::fs::read(from.join(name)).unwrap(), whole, "{name}");
    }
}

/// A link planted where a file is copied to is refused, never written
/// through, whether the copy is private or shares its blocks.
#[test]
fn a_copy_never_writes_through_a_link_planted_at_its_name() {
    for private in [true, false] {
        let dir = temp("planted-link");
        std::fs::create_dir(dir.join("from")).unwrap();
        std::fs::write(dir.join("from/file"), "ours").unwrap();
        std::fs::create_dir(dir.join("to")).unwrap();
        symlink(dir.join("outside"), dir.join("to/file")).unwrap();
        let top = Dir::open(&dir).unwrap();
        let copying = Copying {
            private,
            ..Copying::private(Links::Refuse)
        };
        top.folder(OsStr::new("from"))
            .unwrap()
            .copy_into(&top.folder(OsStr::new("to")).unwrap(), &copying)
            .unwrap_err();
        assert!(!dir.join("outside").exists(), "private: {private}");
        // The link alone is there, and nothing half made.
        let left = top.folder(OsStr::new("to")).unwrap().names().unwrap();
        assert_eq!(left, ["file"], "private: {private}");
    }
}
