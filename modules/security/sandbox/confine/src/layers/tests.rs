//! What each path gets, by grants inside each other in every way.

use std::path::{Path, PathBuf};

use super::{Gets, layers};
use crate::Rules;

/// What the sandbox may do with `path`: the nearest layer above it.
fn gets(rules: &Rules, path: &Path) -> Option<Gets> {
    let layers = layers(&rules.common, &[], &[]);
    let mut above = layers.iter().rev().filter(|layer| !layer.linked);
    above
        .find(|layer| path.starts_with(&layer.at))
        // A folder above another layer is written as the rest.
        .map(|layer| match layer.gets {
            Gets::Pinned => Gets::Written,
            gets => gets,
        })
}

/// The rules for these paths under `root`, each made as a folder.
fn rules(root: &Path, write: &[&str], read: &[&str], hide: &[&str]) -> Rules {
    let under = |paths: &[&str]| -> Vec<PathBuf> {
        let paths = paths.iter().map(|path| root.join(path));
        paths
            .inspect(|path| std::fs::create_dir_all(path).unwrap())
            .collect()
    };
    let policy = crate::tests::confinement(under(write), under(read), under(hide), Vec::new());
    Rules::of(&policy).unwrap()
}

/// Written inside hidden inside written, hidden inside written inside
/// hidden, and a read in each: the nearest decides, in whatever order
/// they're given, and none comes before one it's inside.
#[test]
fn the_nearest_layer_above_a_path_decides() {
    let temp = link_test_kit::TempDir::new("layers-nested");
    let root = crate::resolve(&temp);
    let mut write = ["w", "w/h/w", "h/w"];
    let mut hide = ["w/h", "w/h/w/h", "h", "h/w/h"];
    let mut read = ["w/r", "w/h/r", "h/r", "r"];
    for _ in 0..2 {
        write.reverse();
        hide.reverse();
        read.reverse();
        let rules = rules(&root, &write, &read, &hide);
        for (path, expected) in [
            ("w/a", Gets::Written),
            ("w/r/a", Gets::Written),
            ("w/h/a", Gets::Hidden),
            ("w/h/r/a", Gets::Read),
            ("w/h/w/a", Gets::Written),
            ("w/h/w/h/a", Gets::Hidden),
            ("h/a", Gets::Hidden),
            ("h/r/a", Gets::Read),
            ("h/w/a", Gets::Written),
            ("h/w/h/a", Gets::Hidden),
            ("r/a", Gets::Read),
        ] {
            assert_eq!(gets(&rules, &root.join(path)), Some(expected), "{path}");
        }
        let layers = layers(&rules.common, &[], &[]);
        for (nth, layer) in layers.iter().enumerate() {
            let mut later = layers[nth + 1..].iter();
            let over = later.find(|later| layer.at != later.at && layer.at.starts_with(&later.at));
            assert_eq!(over, None, "{layer:?} is covered");
        }
    }
}

/// A folder written inside another keeps its own dot files, one written
/// inside what's kept is written, and what's kept there is kept.
#[test]
fn what_is_kept_in_a_folder_written_inside_another_is_kept() {
    let temp = link_test_kit::TempDir::new("layers-kept");
    let root = crate::resolve(&temp);
    std::fs::create_dir_all(root.join("app/.git")).unwrap();
    let rules = rules(
        &root,
        &["app", "app/web", "app/.vscode/out"],
        &["app/.git/x"],
        &[],
    );
    for (path, expected) in [
        ("app/.git/config", Gets::Kept),
        ("app/.git/x/y", Gets::Kept),
        ("app/.vscode/tasks.json", Gets::Kept),
        ("app/.vscode/out/file", Gets::Written),
        ("app/.vscode/out/.git/config", Gets::Kept),
        ("app/web/.git/config", Gets::Kept),
        ("app/web/HEAD", Gets::Kept),
        ("app/web/file", Gets::Written),
    ] {
        assert_eq!(gets(&rules, &root.join(path)), Some(expected), "{path}");
    }
}

/// Every folder between one it writes and a layer inside is pinned: it
/// could be renamed, and made again. One in what's kept or hidden can't
/// be. One above what isn't there yet is too, for when it is.
#[test]
fn the_folders_between_a_grant_and_what_is_inside_it_are_pinned() {
    let temp = link_test_kit::TempDir::new("layers-pins");
    let root = crate::resolve(&temp);
    std::fs::create_dir_all(root.join("app/.git")).unwrap();
    let names = "[core]\n\thooksPath = scripts/git/hooks\n";
    std::fs::write(root.join("app/.git/config"), names).unwrap();
    let write = [
        "app",
        "app/packages/web",
        "app/.vscode/a/out",
        "app/shut/a/b",
    ];
    let mut rules = rules(&root, &write, &[], &["app/data/private", "app/shut"]);
    std::fs::create_dir_all(root.join("app/scripts/git/hooks")).unwrap();
    rules.common.closed.push(root.join("app/gone/private"));
    let policy = crate::tests::confinement(
        rules.common.write.clone(),
        Vec::new(),
        rules.common.closed.clone(),
        Vec::new(),
    );
    let rules = Rules::of(&policy).unwrap();
    let pinned: Vec<_> = layers(&rules.common, &[], &[])
        .into_iter()
        .filter(|layer| layer.gets == Gets::Pinned)
        .map(|layer| layer.at.strip_prefix(&root).unwrap().display().to_string())
        .collect();
    let expected = [
        "app/data",
        "app/gone",
        "app/packages",
        "app/scripts",
        "app/scripts/git",
    ];
    assert_eq!(pinned, expected);
}

/// A path both written and hidden is hidden, and one read and written is
/// written; Link's own settings open to nothing in them.
#[test]
fn at_one_path_the_closer_wall_holds() {
    let temp = link_test_kit::TempDir::new("layers-same");
    let root = crate::resolve(&temp);
    let mut rules = rules(
        &root,
        &["both", "app", "safe/w"],
        &["app", "both", "safe/r"],
        &["both"],
    );
    rules.common.hide = vec![root.join("safe")];
    assert_eq!(gets(&rules, &root.join("both/a")), Some(Gets::Hidden));
    assert_eq!(gets(&rules, &root.join("app/a")), Some(Gets::Written));
    for path in ["safe/w/a", "safe/r/a"] {
        assert_eq!(gets(&rules, &root.join(path)), Some(Gets::Hidden), "{path}");
    }
}

/// What each system lets a program do with each of `paths`: read it, write
/// in it, take it away. Linux's by its mounts, macOS's by its profile.
fn open(rules: &Rules, paths: &[PathBuf]) -> Vec<(PathBuf, &'static str, [bool; 3])> {
    use crate::macos::seatbelt::reading::{Reading, What};
    let profile = Reading::of(rules);
    let mounts = crate::linux::bwrap::shown(&rules.common, &rules.linux.own);
    let on_linux = |path: &Path| {
        let on = mounts.iter().rfind(|mount| path.starts_with(&mount.at));
        let gets = on.map(|mount| mount.gets);
        let written = matches!(gets, Some(Gets::Written | Gets::Pinned));
        let mounted = mounts.iter().any(|mount| mount.at == path);
        let above = mounts
            .iter()
            .rfind(|mount| path != mount.at && path.starts_with(&mount.at));
        let above = above.is_some_and(|on| matches!(on.gets, Gets::Written | Gets::Pinned));
        [
            written || matches!(gets, Some(Gets::Read | Gets::Kept)),
            written,
            above && !mounted,
        ]
    };
    let on_macos = |path: &Path| {
        ["file-read-data", "file-write-data", "file-write-unlink"]
            .map(|asked| profile.allows(asked, path, What::Folder))
    };
    paths
        .iter()
        .flat_map(|path| {
            [
                (path.clone(), "Linux", on_linux(path)),
                (path.clone(), "macOS", on_macos(path)),
            ]
        })
        .collect()
}

/// Whatever a program leaves in a folder, a file, a folder, a link to
/// anywhere, or nothing where something was, only ever adds to what's kept
/// there: no path is opened by it, nor freed to be moved aside.
#[test]
fn what_a_program_leaves_only_adds_protection() {
    use crate::git_settings::Named;
    use std::os::unix::fs::symlink;
    let temp = link_test_kit::TempDir::new("layers-adds");
    let root = crate::resolve(&temp);
    let tree = [
        "app/.git",
        "app/a/b/private",
        "app/a/b/beside",
        "app/packages/web/.git",
        "app/packages/web/src",
        "app/docs/more",
        "elsewhere",
    ];
    for folder in tree {
        std::fs::create_dir_all(root.join(folder)).unwrap();
    }
    let paths: Vec<PathBuf> = [
        "app",
        "app/.git",
        "app/.git/config",
        "app/a",
        "app/a/b",
        "app/a/b/private",
        "app/a/b/private/held",
        "app/a/b/beside",
        "app/packages",
        "app/packages/web",
        "app/packages/web/.git",
        "app/packages/web/.git/config",
        "app/packages/web/src",
        "app/docs",
        "app/docs/more",
        "app/new",
        "app/new/a",
        "elsewhere",
        "elsewhere/a",
    ]
    .iter()
    .map(|path| root.join(path))
    .collect();
    let rules = rules(
        &root,
        &["app", "app/packages/web"],
        &["app/docs/more"],
        &["app/a/b/private"],
    );
    let before = open(&rules, &paths);
    // What git's settings name at `place`, each way they may.
    let named = |place: &Path| {
        let there = || [(place.to_path_buf(), [root.join("app")].into())].into();
        let none = Named::default;
        [
            none(),
            Named {
                hooks: there(),
                ..none()
            },
            Named {
                includes: there(),
                ..none()
            },
            Named {
                repositories: there(),
                ..none()
            },
        ]
    };
    let adds = |place: &Path, left: &str| {
        for (nth, named) in named(place).iter().enumerate() {
            for data in [&[][..], &[root.clone()][..]] {
                let mut more = rules.clone();
                let write = &rules.common.write;
                more.common.outside = crate::dotfiles::of(write, &[], named, data);
                for (was, now) in before.iter().zip(open(&more, &paths)) {
                    let opened = (0..3).any(|nth| now.2[nth] && !was.2[nth]);
                    let place = place.display();
                    assert!(
                        !opened,
                        "{left} at {place} ({nth}) opens {now:?}, once {was:?}"
                    );
                }
            }
        }
    };
    // Named where another layer is.
    let places = [
        "a",
        "a/b",
        "a/b/private",
        "packages",
        "packages/web",
        "docs",
        "docs/more",
        "new",
    ];
    for place in places {
        adds(&root.join("app").join(place), "nothing");
    }
    // Left where settings or a hook manager may lead: a file, a hard link to
    // one that's kept, a folder, and a link to anywhere, itself too.
    let config = root.join("app/.git/config");
    std::fs::write(&config, "").unwrap();
    for name in ["link", "lefthook.yml", ".husky"] {
        let at = root.join("app").join(name);
        std::fs::write(&at, "").unwrap();
        adds(&at, "a file");
        std::fs::remove_file(&at).unwrap();
        std::fs::hard_link(&config, &at).unwrap();
        adds(&at, "a hard link");
        std::fs::remove_file(&at).unwrap();
        std::fs::create_dir_all(at.join("_")).unwrap();
        adds(&at, "a folder");
        std::fs::remove_dir_all(&at).unwrap();
        let places = [
            "a",
            "a/b/private",
            "packages/web",
            "docs/more",
            "new",
            ".git",
        ];
        for leads in places.into_iter().chain(["../elsewhere", name]) {
            symlink(leads, &at).unwrap();
            adds(&at, &format!("a link to {leads}"));
            std::fs::remove_file(&at).unwrap();
        }
    }
}

/// Nothing is in a file or a link, so one that's kept leaves the folders
/// above what's hidden pinned.
#[test]
fn what_holds_nothing_keeps_nothing_in_it() {
    use crate::dotfiles::{Entry, Kind};
    let temp = link_test_kit::TempDir::new("layers-holds");
    let root = crate::resolve(&temp);
    let rules = rules(&root, &["app"], &[], &["app/a/b/private"]);
    for (kind, pinned) in [(Kind::Folder, 0), (Kind::File, 1), (Kind::Link, 2)] {
        let mut more = rules.clone();
        more.common.outside = vec![Entry {
            folder: root.join("app"),
            rel: "a".into(),
            kind,
            exists: true,
            pin: false,
            managed: true,
            swept: false,
            within: Default::default(),
            by: Default::default(),
        }];
        let layers = layers(&more.common, &[], &[]);
        let above = [root.join("app/a"), root.join("app/a/b")];
        let pins = layers.iter().filter(|layer| layer.gets == Gets::Pinned);
        let found = pins.filter(|layer| above.contains(&layer.at)).count();
        assert_eq!(found, pinned, "{kind:?}: {layers:?}");
    }
}
