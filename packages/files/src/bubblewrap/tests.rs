use std::os::unix::fs::PermissionsExt;

use super::*;

/// Nix, Homebrew on Linux and `/usr/local` installs are looked in.
#[test]
fn where_nix_linuxbrew_and_usr_local_put_bwrap_is_looked_in() {
    let looked: Vec<&str> = PLACES.iter().map(|p| p.path.as_str()).collect();
    for path in [
        "/usr/local/bin/bwrap",
        "/nix/var/nix/profiles/default/bin/bwrap",
        "/run/current-system/sw/bin/bwrap",
        "/home/linuxbrew/.linuxbrew/bin/bwrap",
    ] {
        assert!(looked.contains(&path), "{path} isn't looked in: {looked:?}");
    }
    // The system's own places come first, and only Homebrew's is yours.
    assert_eq!(looked[..2], ["/usr/bin/bwrap", "/bin/bwrap"]);
    for place in PLACES.iter() {
        let yours = place.path.starts_with("/home/linuxbrew/");
        assert_eq!(place.owners == Owners::RootOrYou, yours, "{place:?}");
    }
}

fn me() -> u32 {
    // SAFETY: geteuid has no failure and touches no memory.
    unsafe { libc::geteuid() }
}

fn mode(path: &Path, mode: u32) {
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
}

/// A fixture as a package manager lays one out, `bin/bwrap` a link to
/// `store/bwrap`, in a temp folder whose own ancestors are trusted; None,
/// said as a skip, where they aren't.
fn fixture() -> Option<(link_test_kit::TempDir, PathBuf)> {
    let dir = link_test_kit::TempDir::new("bubblewrap");
    let probe = dir.join("probe");
    std::fs::write(&probe, "").unwrap();
    mode(&probe, 0o600);
    if !link_test_kit::gate::trusted_file(&probe, &[0, me()]) {
        return None;
    }
    let store = dir.join("store");
    let bin = dir.join("bin");
    std::fs::create_dir(&store).unwrap();
    std::fs::create_dir(&bin).unwrap();
    mode(&store, 0o755);
    mode(&bin, 0o755);
    std::fs::write(store.join("bwrap"), "#!/bin/sh\n").unwrap();
    mode(&store.join("bwrap"), 0o755);
    std::os::unix::fs::symlink("../store/bwrap", bin.join("bwrap")).unwrap();
    Some((dir, bin.join("bwrap")))
}

fn place(path: &Path) -> Place {
    Place {
        path: path.to_str().unwrap().to_string(),
        owners: Owners::RootOrYou,
    }
}

/// A program its owners alone could have put there is found at its real
/// path, through its link; a folder others write passes only when sticky.
#[test]
fn a_program_only_its_owners_could_put_there_is_found_at_its_real_path() {
    let Some((dir, bwrap)) = fixture() else {
        return;
    };
    let ids = |_| vec![0, me()];
    let real = dir.join("store").join("bwrap");
    let real = std::fs::canonicalize(real).unwrap();
    assert_eq!(
        search(&[place(&bwrap)], ids).unwrap(),
        real.to_str().unwrap()
    );
    mode(&dir.join("store"), 0o1777);
    assert_eq!(trusted_program(&bwrap, &[0, me()]).unwrap(), real);
}

/// A folder on the way, or the program, that others write is refused,
/// and so is a file no one may run, each named.
#[test]
fn a_program_others_could_have_changed_is_refused_by_name() {
    let Some((dir, bwrap)) = fixture() else {
        return;
    };
    let owners = [0, me()];
    let store = std::fs::canonicalize(dir.join("store")).unwrap();
    mode(&store, 0o775);
    assert_eq!(
        trusted_program(&bwrap, &owners),
        Err(Refusal::Written {
            path: store.clone()
        })
    );
    mode(&store, 0o755);
    mode(&store.join("bwrap"), 0o775);
    assert_eq!(
        trusted_program(&bwrap, &owners),
        Err(Refusal::Written {
            path: store.join("bwrap")
        })
    );
    mode(&store.join("bwrap"), 0o644);
    assert_eq!(
        trusted_program(&bwrap, &owners),
        Err(Refusal::NotAProgram {
            path: store.join("bwrap")
        })
    );
}

/// What another user owns on the way, a link among it, is refused.
#[test]
fn what_another_user_owns_on_the_way_is_refused() {
    let Some((dir, bwrap)) = fixture() else {
        return;
    };
    if me() == 0 {
        let link = std::ffi::CString::new(bwrap.to_str().unwrap()).unwrap();
        // SAFETY: a NUL-terminated path this test owns.
        assert_eq!(unsafe { libc::lchown(link.as_ptr(), 65534, 65534) }, 0);
        let link = std::fs::canonicalize(dir.join("bin"))
            .unwrap()
            .join("bwrap");
        assert_eq!(
            trusted_program(&bwrap, &[0]),
            Err(Refusal::Owner {
                path: link,
                owner: 65534
            })
        );
    } else {
        // Root's alone: the temp folder, this user's, is refused.
        assert!(matches!(
            trusted_program(&bwrap, &[0]),
            Err(Refusal::Owner { owner, .. }) if owner == me()
        ));
    }
}

/// With bubblewrap nowhere it's trusted, the refusal names every place
/// looked in, and why each was passed over.
#[test]
fn a_refusal_names_every_place_looked_in() {
    let dir = link_test_kit::TempDir::new("bubblewrap-missing");
    let places = [place(&dir.join("a/bwrap")), place(&dir.join("b/bwrap"))];
    let missing = search(&places, |_| vec![0, me()]).unwrap_err();
    assert_eq!(missing.looked.len(), 2, "{missing:?}");
    let said = missing.to_string();
    for place in &places {
        assert!(said.contains(&place.path), "{said}");
    }
}
