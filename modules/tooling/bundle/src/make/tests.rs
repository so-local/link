use super::*;

/// Run from a checkout's root, one folder above Link's public source,
/// `create` once failed reading a `Cargo.toml` that isn't there. Its
/// refusal names the folder it builds from and how to run it there.
#[test]
fn a_folder_that_is_no_workspace_names_the_one_to_build_from() {
    let dir = link_test_kit::temp::TempDir::new("bundle-checkout-root");
    let root = dir.path().canonicalize().unwrap();
    let public = root.join("public");
    std::fs::create_dir_all(public.join("core/cli")).unwrap();
    std::fs::write(public.join(crate::constants::INSTALLER), "").unwrap();
    std::fs::write(public.join("Cargo.toml"), "[workspace]\n").unwrap();

    let refused = format!("{:#}", workspaces(&[], &root).unwrap_err());
    assert!(
        refused.contains(&format!("{} isn't a Cargo workspace", root.display())),
        "{refused}"
    );
    assert!(
        refused.contains(&format!("cd {} && lnk bundle create", public.display())),
        "{refused}"
    );
    let given = format!(
        "{:#}",
        workspaces(std::slice::from_ref(&root), &public).unwrap_err()
    );
    assert!(given.contains("--source"), "{given}");
    assert_eq!(workspaces(&[], &public).unwrap(), vec![public]);
}

#[test]
fn a_bundles_folder_is_its_commits_unless_its_version_names_it() {
    let commit = "0123456789abcdef0123456789abcdef01234567";
    assert_eq!(folder_name("0.0.0", commit), "0.0.0-g0123456789ab");
    assert_ne!(
        folder_name("0.0.0", commit),
        folder_name("0.0.0", "fedcba9876543210fedcba9876543210fedcba98"),
        "two commits at one version never meet"
    );
    let dev = "0.0.0-dev.202612051200.g0123456789ab";
    assert_eq!(folder_name(dev, commit), dev);
}

#[test]
fn a_failed_create_leaves_no_half_a_bundle() {
    let dir = link_test_kit::temp::TempDir::new("bundle-unmade");
    let (failed, made) = (dir.path().join("failed/v1"), dir.path().join("made/v1"));
    for dist in [&failed, &made] {
        std::fs::create_dir_all(dist).unwrap();
        std::fs::write(dist.join("lnk.tar.gz"), "part").unwrap();
    }
    drop(Unmade::new(&failed));
    assert!(!failed.exists(), "a create that failed leaves its folder");
    Unmade::new(&made).done();
    assert!(made.join("lnk.tar.gz").is_file(), "a made bundle is kept");
}

#[test]
fn parts_hold_one_set_of_programs() {
    let linux = "x86_64-unknown-linux-musl";
    let mac = "aarch64-apple-darwin";
    let names = |programs: &[(&str, &str)]| {
        programs
            .iter()
            .map(|(p, t)| crate::asset(p, t))
            .collect::<Vec<_>>()
    };
    let whole = names(&[
        ("lnk", linux),
        ("lnk-box", linux),
        ("lnk-box", mac),
        ("lnk", mac),
    ]);
    assert!(same_programs(whole.iter().map(String::as_str)).is_ok());
    let short = names(&[("lnk", linux), ("lnk-box", linux), ("lnk", mac)]);
    let refused = same_programs(short.iter().map(String::as_str)).unwrap_err();
    assert!(refused.to_string().contains("lnk-box"), "{refused}");
    assert!(same_programs(["lnk-core-sparc.tar.gz"].into_iter()).is_err());
    assert!(same_programs(std::iter::empty()).is_err());
}

#[test]
fn only_a_tracked_change_stops_a_build() {
    let dir = link_test_kit::temp::TempDir::new("bundle-committed");
    let root = dir.path();
    let git = |args: &[&str]| run("git", args, root).unwrap();
    git(&["init", "-q"]);
    std::fs::write(root.join("built.rs"), "one").unwrap();
    git(&["add", "built.rs"]);
    git(&[
        "-c",
        "user.name=t",
        "-c",
        "user.email=t@example.com",
        "commit",
        "-qm",
        "one",
    ]);
    std::fs::write(root.join("run.log"), "a run's log").unwrap();
    assert!(committed(root).unwrap(), "an untracked file is never built");
    std::fs::write(root.join("built.rs"), "two").unwrap();
    assert!(!committed(root).unwrap(), "a tracked change is");
}

#[test]
fn one_worktree_follows_the_commits() {
    let dir = link_test_kit::temp::TempDir::new("bundle-worktree");
    let root = dir.path().join("repo");
    let target = dir.path().join("target");
    std::fs::create_dir_all(&root).unwrap();
    let git = |args: &[&str]| run("git", args, &root).unwrap();
    let commit = |message: &str| {
        git(&["add", "-A"]);
        git(&[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@example.com",
            "commit",
            "-qm",
            message,
        ]);
        git(&["rev-parse", "HEAD"]).trim().to_string()
    };
    git(&["init", "-q"]);
    std::fs::write(root.join("kept.rs"), "kept").unwrap();
    std::fs::write(root.join("changed.rs"), "one").unwrap();
    let one = commit("one");
    std::fs::write(root.join("changed.rs"), "two").unwrap();
    let two = commit("two");

    let (path, lock) = checkout(&root, &one, &target).unwrap();
    assert_eq!(path, worktree_place(&target).0);
    let refused = checkout(&root, &two, &target).unwrap_err();
    assert!(
        refused.to_string().contains("another bundle build"),
        "{refused}"
    );
    // A build stamps its version and leaves files behind.
    std::fs::write(path.join("changed.rs"), "stamped").unwrap();
    std::fs::write(path.join("stray.rs"), "left").unwrap();
    let kept_time = |p: &Path| std::fs::metadata(p).unwrap().modified().unwrap();
    let before = kept_time(&path.join("kept.rs"));
    drop(lock);

    // A program another test is starting holds the lock too, until it runs.
    let (again, _lock) = link_test_kit::wait::eventually(
        "the lock let go",
        std::time::Duration::from_secs(10),
        || match checkout(&root, &two, &target) {
            Err(err) if err.to_string().contains("another bundle build") => None,
            taken => Some(taken.unwrap()),
        },
    );
    assert_eq!(again, path, "every build uses one place");
    let read = |name: &str| std::fs::read_to_string(path.join(name)).unwrap();
    assert_eq!(read("changed.rs"), "two");
    assert_eq!(read("kept.rs"), "kept");
    assert!(
        !path.join("stray.rs").exists(),
        "a file the commit lacks is removed"
    );
    assert_eq!(
        kept_time(&path.join("kept.rs")),
        before,
        "a file the commits share keeps its time"
    );
    let at = run("git", &["rev-parse", "HEAD"], &path).unwrap();
    assert_eq!(at.trim(), two);
}
