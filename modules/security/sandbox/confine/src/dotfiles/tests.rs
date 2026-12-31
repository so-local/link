//! What's kept for a folder and its git's settings, by made folders.

use super::*;

/// What's kept where the sandbox writes `folder` alone.
fn of(folder: &Path, home: &Path, swept: bool) -> anyhow::Result<Vec<Entry>> {
    let data = swept.then(|| folder.to_path_buf());
    across(&[folder], home, data.as_slice())
}

/// What's kept where it writes each of `write`.
fn across(write: &[&Path], home: &Path, data: &[PathBuf]) -> anyhow::Result<Vec<Entry>> {
    let write: Vec<PathBuf> = write.iter().map(|path| path.to_path_buf()).collect();
    let named = crate::git_settings::named(&kept(&write, &[]), home)?;
    Ok(super::of(&write, &[], &named, data))
}

/// The folder, kept while the test holds it, and its canonical path.
fn temp(name: &str) -> (link_test_kit::TempDir, PathBuf) {
    let kept = link_test_kit::TempDir::new(&format!("dotfiles-{name}"));
    let dir = kept.canonicalize().unwrap();
    (kept, dir)
}

/// A folder the whole machine writes has no dot files. One of yours
/// has them whatever its mode, which a program in it can change.
#[test]
fn only_a_folder_that_is_everyones_has_no_dot_files() {
    use std::os::unix::fs::PermissionsExt;
    let (_kept, dir) = temp("shared");
    let (home, folder) = (dir.join("home"), dir.join("app"));
    std::fs::create_dir_all(folder.join(".git")).unwrap();
    std::fs::create_dir_all(&home).unwrap();
    for mode in [0o755, 0o1777] {
        std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(mode)).unwrap();
        assert!(
            of(&folder, &home, false)
                .unwrap()
                .iter()
                .any(|e| e.rel == Path::new(".git")),
            "{mode:o}"
        );
    }
    assert!(
        of(&crate::resolve(Path::new("/tmp")), &home, false)
            .unwrap()
            .is_empty()
    );
}

/// Whose a folder is tells: another user's isn't a program's to
/// change, and root's sandbox changes any but the machine's own.
#[test]
fn a_folder_is_everyones_by_its_owner_or_its_name() {
    let (app, tmp) = (Path::new("/srv/app"), Path::new("/tmp"));
    let (root, me, other) = (0, 1000, 1001);
    for (folder, owner, runner, expected) in [
        (app, me, me, false),
        (app, other, me, true),
        (app, root, me, true),
        (tmp, root, me, true),
        (tmp, me, me, true),
        (app, root, root, false),
        (app, other, root, false),
        (tmp, root, root, true),
        (&tmp.join("app"), root, root, false),
    ] {
        assert_eq!(
            everyones(folder, owner, runner),
            expected,
            "{} of {owner}, run by {runner}",
            folder.display()
        );
    }
}

#[test]
fn a_project_has_its_dot_files_and_what_its_settings_name() {
    let (_kept, dir) = temp("project");
    let home = dir.join("home");
    let folder = dir.join("app");
    std::fs::create_dir_all(folder.join(".git/hooks")).unwrap();
    std::fs::create_dir_all(&home).unwrap();
    std::fs::write(
        folder.join(".git/config"),
        "[core]\n\thooksPath = .husky/_\n[include]\n\tpath = ../.gitconfig.project\n\tpath = ../../elsewhere\n",
    )
    .unwrap();
    std::fs::write(folder.join(".envrc"), "").unwrap();
    let entries = of(&folder, &home, false).unwrap();
    let found: Vec<(String, Kind, bool)> = entries
        .iter()
        .map(|e| (e.rel.display().to_string(), e.kind, e.exists))
        .collect();
    assert_eq!(
        found,
        [
            (".git".to_string(), Kind::Folder, true),
            (".envrc".into(), Kind::File, true),
            (".vscode".into(), Kind::Folder, false),
            (".idea".into(), Kind::Folder, false),
            ("HEAD".into(), Kind::Folder, false),
            (".husky".into(), Kind::Folder, false),
            (".gitconfig.project".into(), Kind::File, false),
        ]
    );
    // Each is had while it runs, what isn't there as a placeholder,
    // but a new .envrc, which direnv won't run unasked.
    let wanted: Vec<String> = wanted(&entries)
        .iter()
        .map(|w| format!("{} {}", w.rel.display(), w.file))
        .collect();
    assert_eq!(
        wanted,
        [
            ".git false",
            ".envrc true",
            ".vscode false",
            ".idea false",
            "HEAD false",
            ".husky false",
            ".gitconfig.project true"
        ]
    );
    assert_eq!(entries.iter().filter(|e| e.placeholder()).count(), 5);
    std::fs::remove_file(folder.join(".envrc")).unwrap();
    let envrc = of(&folder, &home, false).unwrap().remove(1);
    assert!(!envrc.placeholder() && !envrc.mounted());
}

#[test]
fn a_path_below_the_top_is_kept_from_its_first_part_and_hook_managers_too() {
    let (_kept, dir) = temp("nested");
    let home = dir.join("home");
    let folder = dir.join("app");
    std::fs::create_dir_all(folder.join(".git")).unwrap();
    std::fs::create_dir_all(folder.join(".husky/_")).unwrap();
    std::fs::create_dir_all(folder.join("cfg")).unwrap();
    std::fs::create_dir_all(&home).unwrap();
    std::fs::write(
        folder.join(".git/config"),
        "[core]\n\thooksPath = .husky/_\n[include]\n\tpath = ../cfg/inc.gitconfig\n",
    )
    .unwrap();
    std::fs::write(folder.join(".pre-commit-config.yaml"), "repos: []\n").unwrap();
    std::fs::write(folder.join("lefthook.yml"), "").unwrap();
    let entries = of(&folder, &home, false).unwrap();
    let found: Vec<(String, Kind, bool, bool)> = entries
        .iter()
        .skip(names().len() + 1)
        .filter(|e| !e.swept)
        .map(|e| (e.rel.display().to_string(), e.kind, e.exists, e.pin))
        .collect();
    // husky's scripts beside `.husky/_` read only; `cfg` pinned, so it
    // can't be renamed and made again, but what else is in it written.
    assert_eq!(
        found,
        [
            (".husky".to_string(), Kind::Folder, true, false),
            (".pre-commit-config.yaml".into(), Kind::File, true, false),
            ("lefthook.yml".into(), Kind::File, true, false),
            ("lefthook-local.yml".into(), Kind::File, false, false),
            (".husky/_".into(), Kind::Folder, true, false),
            ("cfg".into(), Kind::Folder, true, true),
            ("cfg/inc.gitconfig".into(), Kind::File, false, false),
        ]
    );
    // A pinned folder is no placeholder, and needs none.
    assert!(wanted(&entries).iter().all(|w| w.rel != Path::new("cfg")));
    // A hook manager's file that isn't there is no placeholder.
    assert!(
        !wanted(&entries)
            .iter()
            .any(|w| w.rel == Path::new("lefthook.yaml"))
    );
}

/// One in a folder closed to this user may be there: it's never made
/// or removed, and the sandbox is refused by its name.
#[test]
fn one_that_cant_be_looked_at_is_refused_and_never_removed() {
    use std::os::unix::fs::PermissionsExt;
    if !link_test_kit::gate::ordinary() {
        return;
    }
    let (_kept, dir) = temp("unseen");
    let (home, folder) = (dir.join("home"), dir.join("app"));
    std::fs::create_dir_all(folder.join(".git")).unwrap();
    std::fs::create_dir_all(&home).unwrap();
    let mode = |bits| std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(bits));
    mode(0o000).unwrap();
    let entries = of(&folder, &home, true).unwrap();
    let refused = refuse_unkept(&entries, |_| false).unwrap_err().to_string();
    mode(0o755).unwrap();
    assert!(swept(&entries).is_empty(), "{entries:?}");
    assert!(refused.contains("app/.git can't be looked at"), "{refused}");
    assert!(refused.contains("app is closed to you"), "{refused}");
}

#[test]
fn a_link_is_refused_and_nothing_is_made_through_one() {
    let (_kept, dir) = temp("link");
    let folder = dir.join("app");
    std::fs::create_dir_all(dir.join("elsewhere")).unwrap();
    std::fs::create_dir_all(&folder).unwrap();
    std::os::unix::fs::symlink(dir.join("elsewhere"), folder.join(".vscode")).unwrap();
    let entries = of(&folder, &dir, false).unwrap();
    let vscode = entries
        .iter()
        .find(|e| e.rel == Path::new(".vscode"))
        .unwrap();
    assert_eq!(vscode.kind, Kind::Link);
    let err = refuse_unkept(&entries, |_| false).unwrap_err().to_string();
    assert!(
        err.contains("is a link") && err.contains("--files.write_dot_files"),
        "{err}"
    );
    // A hooks folder under a link is a link too, never a placeholder.
    std::os::unix::fs::symlink(dir.join("elsewhere"), folder.join(".husky")).unwrap();
    let hooks = entry(&folder, Path::new(".husky/_"), Kind::Folder);
    assert_eq!(hooks.kind, Kind::Link);
    assert!(refuse_unkept(std::slice::from_ref(&hooks), |_| false).is_err());
    assert!(wanted(&[hooks]).is_empty());
}

#[test]
fn paths_from_settings_outside_the_folder_are_left_out() {
    let (_kept, dir) = temp("outside");
    let folder = dir.join("app");
    std::fs::create_dir_all(folder.join(".git")).unwrap();
    std::fs::write(
        folder.join(".git/config"),
        "[core]\nhooksPath = ../../shared-hooks\n[include]\npath = /etc/other\n",
    )
    .unwrap();
    let entries = of(&folder, &dir, false).unwrap();
    assert_eq!(entries.len(), names().len() + 1);
}

#[test]
fn seatbelt_matches_any_case_and_escapes_the_folder() {
    let regex = seatbelt_regex(Path::new("/Users/a/my.app (1)"), Path::new(".git"), false);
    assert_eq!(regex, r"^/Users/a/my\.app \(1\)/\.[gG][iI][tT](/|$)");
    let regex = seatbelt_regex(Path::new("/a\"b"), Path::new(".vscode"), false);
    assert_eq!(regex, "^/a.b/\\.[vV](s|S|\u{17f})[cC][oO][dD][eE](/|$)");
    let regex = seatbelt_regex(Path::new("/a"), Path::new(".gitconfig.x"), true);
    assert!(regex.ends_with(r"[xX]$"), "{regex}");
    assert!(named(".GIT") && named(".Vscode") && !named(".github"));
}

/// In Link's data folders nothing is made for a name that isn't
/// there: it's swept when a run ends instead, `.envrc` too; what is
/// there is kept read only, as anywhere.
#[test]
fn in_a_data_folder_nothing_is_made_and_what_is_missing_is_swept() {
    let (_kept, dir) = temp("data");
    let folder = dir.join("home");
    std::fs::create_dir_all(folder.join(".idea")).unwrap();
    let entries = of(&folder, &dir, true).unwrap();
    assert!(!entries.iter().any(Entry::placeholder));
    let rels = |list: Vec<crate::linux::mounts::Wanted>| -> Vec<String> {
        list.iter().map(|w| w.rel.display().to_string()).collect()
    };
    assert_eq!(rels(wanted(&entries)), [".idea"]);
    assert_eq!(rels(swept(&entries)), [".git", ".envrc", ".vscode", "HEAD"]);
    // Outside them, today's placeholders, and nothing swept.
    let entries = of(&folder, &dir, false).unwrap();
    assert!(swept(&entries).is_empty());
    assert_eq!(rels(wanted(&entries)), [".git", ".vscode", ".idea", "HEAD"]);
}

/// A worktree's settings are its main repository's, and a submodule's
/// are in the repository above: the hooks folder they name in the
/// working tree is kept as a repository's own is.
#[test]
fn a_worktrees_and_a_submodules_hooks_folders_are_kept() {
    let (_kept, dir) = temp("worktree");
    let (home, main) = (dir.join("home"), dir.join("main"));
    let git = main.join(".git");
    let hooks = "[core]\n\thooksPath = .githooks\n";
    for folder in [&home, &git.join("worktrees/tree"), &git.join("modules/sub")] {
        std::fs::create_dir_all(folder).unwrap();
    }
    std::fs::write(git.join("config"), hooks).unwrap();
    std::fs::write(git.join("worktrees/tree/commondir"), "../..\n").unwrap();
    std::fs::write(git.join("modules/sub/config"), hooks).unwrap();
    let absolute = git.join("worktrees/tree").display().to_string();
    for (tree, named) in [
        (dir.join("tree"), absolute.as_str()),
        (main.join("sub"), "../.git/modules/sub"),
    ] {
        std::fs::create_dir_all(tree.join(".githooks")).unwrap();
        std::fs::write(tree.join(".git"), format!("gitdir: {named}\n")).unwrap();
        let entries = of(&tree, &home, false).unwrap();
        assert!(
            entries.iter().any(|e| e.rel == Path::new(".githooks")),
            "{}: {entries:?}",
            tree.display()
        );
    }
}

/// Your own settings include files too: one in the folder is kept, and
/// so is a hooks folder one elsewhere names, however many there are.
#[test]
fn what_your_own_settings_include_is_kept() {
    let (_kept, dir) = temp("own-includes");
    let (home, folder) = (dir.join("home"), dir.join("home/dotfiles"));
    std::fs::create_dir_all(folder.join(".git")).unwrap();
    let mut own = String::from("[include]\n\tpath = ~/dotfiles/gitconfig\n");
    for n in 0..20 {
        own += &format!("\tpath = ~/more-{n}\n");
        std::fs::write(home.join(format!("more-{n}")), "[user]\n\tname = a\n").unwrap();
    }
    // The first and the last read, whichever end they're read from.
    for n in [0, 19] {
        let hooks = format!("[core]\n\thooksPath = .hooks-{n}\n[include]\n\tpath = more-1\n");
        std::fs::write(home.join(format!("more-{n}")), hooks).unwrap();
    }
    std::fs::write(home.join(".gitconfig"), own).unwrap();
    std::fs::write(folder.join("gitconfig"), "[user]\n\tname = a\n").unwrap();
    let entries = of(&folder, &home, false).unwrap();
    let missed: Vec<_> = ["gitconfig", ".hooks-0", ".hooks-19"]
        .into_iter()
        .filter(|rel| !entries.iter().any(|e| e.rel == Path::new(rel)))
        .collect();
    assert!(missed.is_empty(), "not kept: {missed:?}");
}

/// A name in another encoding hides nothing beside it in the file.
#[test]
fn settings_in_another_encoding_are_read_whole() {
    let (_kept, dir) = temp("encoding");
    let (home, folder) = (dir.join("home"), dir.join("app"));
    std::fs::create_dir_all(folder.join(".git")).unwrap();
    std::fs::create_dir_all(&home).unwrap();
    std::fs::write(
        folder.join(".git/config"),
        b"[user]\n\tname = Jos\xe9\n[core]\n\thooksPath = .githooks\n",
    )
    .unwrap();
    let entries = of(&folder, &home, false).unwrap();
    assert!(
        entries.iter().any(|e| e.rel == Path::new(".githooks")),
        "{entries:?}"
    );
}

/// A folder granted inside a repository: what the repository's settings
/// name in it is kept, and nothing outside it. A folder that's a
/// repository of its own has its own alone.
#[test]
fn a_repository_above_the_folder_has_its_hooks_in_it_kept() {
    let (_kept, dir) = temp("above");
    let (home, main) = (dir.join("home"), dir.join("main"));
    let folder = main.join("web");
    std::fs::create_dir_all(main.join(".git")).unwrap();
    std::fs::create_dir_all(folder.join("hooks")).unwrap();
    std::fs::create_dir_all(&home).unwrap();
    std::fs::write(main.join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();
    std::fs::write(
        main.join(".git/config"),
        "[core]\n\thooksPath = web/hooks\n[include]\n\tpath = ../web/gitconfig\n\tpath = ../other\n",
    )
    .unwrap();
    std::fs::write(folder.join("gitconfig"), "").unwrap();
    let kept = || {
        let entries = of(&folder, &home, false).unwrap();
        assert!(entries.iter().all(|e| e.folder == folder), "{entries:?}");
        ["hooks", "gitconfig"].map(|rel| entries.iter().any(|e| e.rel == Path::new(rel)))
    };
    assert_eq!(kept(), [true, true]);
    // An empty `.git` hides nothing above it; a repository does.
    std::fs::create_dir(folder.join(".git")).unwrap();
    assert_eq!(kept(), [true, true]);
    std::fs::write(folder.join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();
    assert_eq!(kept(), [false, false]);
}
/// Whether each of `rels` is kept in `folder`.
fn is_kept(folder: &Path, home: &Path, rels: &[&str]) -> Vec<bool> {
    let entries = of(folder, home, false).unwrap();
    rels.iter()
        .map(|rel| entries.iter().any(|e| e.rel == Path::new(rel) && !e.pin))
        .collect()
}

/// What isn't a file where git's settings go is never waited on, nor
/// read without end, wherever it is.
#[test]
fn a_pipe_or_a_device_where_settings_go_holds_nothing_up() {
    let (_kept, dir) = temp("pipes");
    let (done, waited) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let home = dir.join("home");
        std::fs::create_dir_all(&home).unwrap();
        let pipe = |at: &Path| {
            let at = std::ffi::CString::new(at.as_os_str().as_encoded_bytes()).unwrap();
            // SAFETY: a valid C string.
            assert_eq!(unsafe { libc::mkfifo(at.as_ptr(), 0o600) }, 0);
        };
        let named = "[core]\n\thooksPath = .githooks\n";
        std::fs::write(home.join(".gitconfig"), named).unwrap();
        for made in ["git", "config", "included", "device"] {
            let folder = dir.join(made);
            std::fs::create_dir_all(&folder).unwrap();
            match made {
                "git" => pipe(&folder.join(".git")),
                "config" => {
                    std::fs::create_dir(folder.join(".git")).unwrap();
                    pipe(&folder.join(".git/config"));
                }
                "included" => {
                    std::fs::create_dir(folder.join(".git")).unwrap();
                    pipe(&folder.join("more"));
                    std::fs::write(folder.join(".git/config"), "[include]\npath = ../more\n")
                        .unwrap();
                }
                _ => std::os::unix::fs::symlink("/dev/zero", folder.join(".git")).unwrap(),
            }
            done.send((made, is_kept(&folder, &home, &[".githooks"])))
                .unwrap();
        }
    });
    for made in ["git", "config", "included", "device"] {
        let found = waited.recv_timeout(std::time::Duration::from_secs(10));
        assert_eq!(found, Ok((made, vec![true])), "{made}");
    }
}

/// A repository kept beside its `.git` file is kept as `.git` is, all
/// of it, and so is the main one a worktree's names there. Nothing is
/// made in it.
#[test]
fn a_repository_the_git_file_names_in_the_folder_is_kept_whole() {
    let (_kept, dir) = temp("beside");
    let (home, folder) = (dir.join("home"), dir.join("app"));
    for at in [
        &home,
        &folder.join("store/bare/hooks"),
        &folder.join("trees/one"),
    ] {
        std::fs::create_dir_all(at).unwrap();
    }
    let bare = folder.join("store/bare");
    std::fs::write(bare.join("config"), "[core]\n\thooksPath = .githooks\n").unwrap();
    std::fs::write(folder.join(".git"), "gitdir: ./store/bare\n").unwrap();
    let rels = ["store/bare", ".githooks"];
    assert_eq!(is_kept(&folder, &home, &rels), [true, true]);
    let entries = of(&folder, &home, false).unwrap();
    let within = |e: &&Entry| e.rel != Path::new("store/bare") && e.rel.starts_with("store/bare");
    assert_eq!(entries.iter().filter(within).count(), 0, "{entries:?}");
    assert!(entries.iter().any(|e| e.rel == Path::new("store") && e.pin));
    // One of its worktrees.
    std::fs::write(folder.join(".git"), "gitdir: trees/one\n").unwrap();
    std::fs::write(folder.join("trees/one/commondir"), "../../store/bare\n").unwrap();
    let rels = ["trees/one", "store/bare", ".githooks"];
    assert_eq!(is_kept(&folder, &home, &rels), [true, true, true]);
}

/// Settings reached through a link are kept where they really are, and
/// so is each link on the way that's in the folder.
#[test]
fn settings_reached_through_a_link_are_kept_where_they_are() {
    use std::os::unix::fs::symlink;
    let (_kept, dir) = temp("linked");
    let (home, folder) = (dir.join("home"), dir.join("home/dotfiles"));
    std::fs::create_dir_all(folder.join("hooks")).unwrap();
    std::fs::create_dir_all(folder.join(".git")).unwrap();
    symlink("dotfiles/gitconfig", home.join(".gitconfig")).unwrap();
    symlink(&folder, home.join("linked")).unwrap();
    symlink(dir.join("elsewhere"), folder.join("away")).unwrap();
    std::fs::write(
        folder.join("gitconfig"),
        "[include]\n\tpath = linked/more\n\tpath = linked/away\n[core]\n\thooksPath = ~/linked/hooks\n",
    )
    .unwrap();
    std::fs::write(folder.join("more"), "").unwrap();
    let rels = ["gitconfig", "more", "away", "hooks"];
    assert_eq!(is_kept(&folder, &home, &rels), [true; 4]);
}

/// Files that include each other, by ever longer names, end, and far
/// more of them than anyone keeps are refused by the file they're from.
#[test]
fn settings_that_include_without_end_are_refused_by_name() {
    let (_kept, dir) = temp("endless");
    let (home, folder) = (dir.join("home"), dir.join("app"));
    std::fs::create_dir_all(home.join("x")).unwrap();
    std::fs::create_dir_all(folder.join(".git")).unwrap();
    std::fs::write(home.join(".gitconfig"), "[include]\npath = x/a\n").unwrap();
    std::fs::write(home.join("x/a"), "[include]\npath = ../x/a\n").unwrap();
    assert!(!of(&folder, &home, false).unwrap().is_empty());
    let many: String = (0..20_000).map(|n| format!("path = no-{n}\n")).collect();
    std::fs::write(home.join("x/a"), format!("[include]\n{many}")).unwrap();
    let refused = of(&folder, &home, false).unwrap_err().to_string();
    assert!(refused.contains("x/a leads git to more"), "{refused}");
}

/// Each entry by its path under `dir`: what it is, and whether it's
/// only pinned.
fn shown(entries: &[Entry], dir: &Path) -> Vec<(String, Kind, bool)> {
    let at = |e: &Entry| e.path().strip_prefix(dir).unwrap().display().to_string();
    let all = entries.iter().filter(|e| {
        let first = e.rel.components().next().unwrap().as_os_str();
        !named(&first.to_string_lossy()) && e.rel != Path::new("HEAD")
    });
    all.map(|e| (at(e), e.kind, e.pin)).collect()
}

/// What git takes for a repository with no `.git` in it.
#[test]
fn a_folder_is_kept_from_being_a_repository_or_kept_as_one() {
    let (_kept, dir) = temp("itself");
    let folder = dir.join("app");
    std::fs::create_dir_all(&folder).unwrap();
    let head = |swept| {
        let entries = of(&folder, &dir, swept).unwrap();
        let found = entries.into_iter().find(|e| e.rel == Path::new("HEAD"));
        found.map(|e| (e.kind, e.pin, e.placeholder(), e.sweeps()))
    };
    assert_eq!(head(false), Some((Kind::Folder, false, true, false)));
    assert_eq!(head(true), Some((Kind::Folder, false, false, true)));
    // A folder of yours is no HEAD either, and stays yours to write in.
    std::fs::create_dir(folder.join("HEAD")).unwrap();
    assert_eq!(head(false), Some((Kind::Folder, true, false, false)));
    // It may be another run's, which is held so it stays while this one runs.
    let held = wanted(&of(&folder, &dir, false).unwrap());
    assert!(
        held.iter()
            .any(|one| one.rel == Path::new("HEAD") && !one.file)
    );
    std::fs::remove_dir(folder.join("HEAD")).unwrap();
    // One with a repository in `.git` is never taken for one itself.
    for made in [".git/objects", ".git/refs"] {
        std::fs::create_dir_all(folder.join(made)).unwrap();
    }
    assert!(head(false).is_some(), "with no HEAD it's no repository");
    // Nor with one git can't read, and stops at no more than an empty one.
    let number = "0123456789abcdef0123456789abcdef01234567";
    for text in ["", "main\n", "ref: main\n", &number[1..]] {
        std::fs::write(folder.join(".git/HEAD"), text).unwrap();
        assert!(head(false).is_some(), "{text:?}");
    }
    for text in ["ref:\trefs/heads/main\n", number] {
        std::fs::write(folder.join(".git/HEAD"), text).unwrap();
        assert_eq!(head(false), None, "{text:?}");
    }
    std::fs::remove_file(folder.join(".git/HEAD")).unwrap();
    std::os::unix::fs::symlink("refs/heads/main", folder.join(".git/HEAD")).unwrap();
    assert_eq!(head(false), None);
    std::fs::remove_file(folder.join(".git/HEAD")).unwrap();
    std::fs::write(folder.join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();
    // A repository itself.
    std::fs::rename(folder.join(".git"), dir.join("bare")).unwrap();
    let bare = dir.join("bare");
    std::fs::create_dir(bare.join("worktrees")).unwrap();
    std::fs::write(bare.join("config"), "[core]\n\thooksPath = mine\n").unwrap();
    let entries = of(&bare, &dir, false).unwrap();
    let all = [
        ("bare/config", Kind::File, false),
        ("bare/config.worktree", Kind::File, false),
        ("bare/commondir", Kind::File, false),
        ("bare/hooks", Kind::Folder, false),
        ("bare/worktrees", Kind::Folder, false),
        ("bare/mine", Kind::Folder, false),
    ];
    assert_eq!(
        shown(&entries, &dir),
        all.map(|(at, k, p)| (at.into(), k, p))
    );
}

/// What one folder's settings name is kept in whichever holds it, and
/// opened only with the dot files of every folder whose git reads it.
#[test]
fn a_place_is_kept_in_whichever_folder_holds_it() {
    let (_kept, dir) = temp("across");
    let [home, app, tools, inner] =
        ["home", "app", "tools", "tools/inner"].map(|name| dir.join(name));
    for folder in [&home, &app.join(".git"), &tools.join("hooks"), &inner] {
        std::fs::create_dir_all(folder).unwrap();
    }
    let names = |hooks: &str| {
        let text = format!("[core]\n\thooksPath = {hooks}\n");
        std::fs::write(app.join(".git/config"), text).unwrap();
    };
    names("../tools/hooks");
    let entries = across(&[&app, &tools], &home, &[]).unwrap();
    let hooks = [("tools/hooks".to_string(), Kind::Folder, false)];
    assert_eq!(shown(&entries, &dir), hooks);
    // Its link names the folder whose dot files open it.
    std::fs::remove_dir(tools.join("hooks")).unwrap();
    std::os::unix::fs::symlink(&home, tools.join("hooks")).unwrap();
    let entries = across(&[&app, &tools], &home, &[]).unwrap();
    let refused = refuse_unkept(&entries, |_| false).unwrap_err().to_string();
    let next = format!("(--files.write_dot_files {})", app.display());
    assert!(refused.ends_with(&next), "{refused}");
    // Given twice over, it's kept once, from the outermost.
    std::fs::create_dir(inner.join("hooks")).unwrap();
    names("../tools/inner/hooks");
    let entries = across(&[&app, &inner, &tools], &home, &[]).unwrap();
    let found = [
        ("tools/inner".to_string(), Kind::Folder, true),
        ("tools/inner/hooks".into(), Kind::Folder, false),
    ];
    assert_eq!(shown(&entries, &dir), found);
    // Given by name, it's written, and said.
    let write = [app.clone(), inner.join("hooks")];
    let named = crate::git_settings::named(&write, &home).unwrap();
    assert_eq!(given(&write, &named), [inner.join("hooks")]);
    // So is the repository's own, and nothing else in it.
    for made in [".git/hooks", ".git/objects", ".git/refs"] {
        std::fs::create_dir_all(app.join(made)).unwrap();
    }
    std::fs::write(app.join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();
    let write = [".git/hooks", ".git/objects"].map(|at| app.join(at));
    let named = crate::git_settings::named(&write, &home).unwrap();
    assert_eq!(given(&write, &named), write[..1]);
}

/// A folder it writes inside another, with something of its own kept,
/// can't be made again under a folder above it.
#[test]
fn a_folder_above_one_given_inside_another_is_pinned() {
    let (_kept, dir) = temp("between");
    let [app, web, target] = ["app", "app/packages/web", "app/out/target"].map(|n| dir.join(n));
    std::fs::create_dir_all(web.join(".git")).unwrap();
    std::fs::create_dir_all(&target).unwrap();
    let entries = across(&[&app, &web, &target], &dir, &[]).unwrap();
    let found = ["app/packages", "app/packages/web"].map(|at| (at.into(), Kind::Folder, true));
    assert_eq!(shown(&entries, &dir), found);
}

/// Where a folder above what's named isn't there, that one is kept, and
/// what's beside it stays the sandbox's; a sweep takes the named alone.
#[test]
fn the_first_folder_that_isnt_there_is_kept_whole() {
    let (_kept, dir) = temp("first-gone");
    let (home, folder) = (dir.join("home"), dir.join("app"));
    std::fs::create_dir_all(folder.join(".git")).unwrap();
    std::fs::create_dir_all(folder.join("tools")).unwrap();
    let text = "[core]\n\thooksPath = tools/git/hooks\n[include]\n\tpath = ../tools/git/more\n";
    std::fs::write(folder.join(".git/config"), text).unwrap();
    let found = [
        ("app/tools".to_string(), Kind::Folder, true),
        ("app/tools/git".into(), Kind::Folder, false),
    ];
    assert_eq!(shown(&of(&folder, &home, false).unwrap(), &dir), found);
    let swept = swept(&of(&folder, &home, true).unwrap());
    let rels: Vec<_> = swept.iter().map(|w| w.rel.display().to_string()).collect();
    assert!(!rels.contains(&"tools/git".into()), "{rels:?}");
    let named = ["tools/git/hooks", "tools/git/more"].map(String::from);
    assert!(named.iter().all(|rel| rels.contains(rel)), "{rels:?}");
}

/// lefthook reads a second file over its first, and each by the first of its
/// names that's there.
#[test]
fn lefthooks_second_file_is_held_where_its_first_is() {
    let (_kept, dir) = temp("lefthook");
    let folder = dir.join("app");
    std::fs::create_dir_all(folder.join(".config")).unwrap();
    let local = || {
        let entries = of(&folder, &dir, false).unwrap();
        let found = entries
            .into_iter()
            .find(|e| e.rel == Path::new("lefthook-local.yml"));
        found.map(|e| (e.placeholder(), e.sweeps()))
    };
    assert_eq!(local(), None);
    std::fs::write(folder.join(".config/lefthook.toml"), "").unwrap();
    assert_eq!(local(), Some((true, false)));
    let entries = of(&folder, &dir, false).unwrap();
    assert!(
        entries
            .iter()
            .any(|e| e.rel == Path::new(".config") && e.pin)
    );
    // An empty one would turn yours off: only a new one is taken away.
    std::fs::write(folder.join(".lefthook-local.json"), "{}").unwrap();
    assert_eq!(local(), Some((false, true)));
    // Every other name it reads one by is swept, whichever of yours is
    // there or none is: once the run ends, each could be the one it reads.
    let swept = || {
        let entries = of(&folder, &dir, false).unwrap();
        let swept = entries.iter().filter(|e| e.managed && e.sweeps());
        swept.map(|e| e.rel.clone()).collect::<Vec<_>>()
    };
    let every = |but: &[&str]| -> Vec<PathBuf> {
        let names = hook_managers().iter();
        let its = names.filter(|name| name.contains("lefthook"));
        let left = its.filter(|name| !but.contains(&name.as_str()));
        left.map(PathBuf::from).collect()
    };
    let main = ".config/lefthook.toml";
    let (first, yours) = ("lefthook-local.yml", ".lefthook-local.json");
    assert_eq!((every(&[]).len(), swept()), (32, every(&[main, yours])));
    std::fs::write(folder.join(first), "").unwrap();
    assert_eq!(local(), Some((false, false)));
    assert_eq!(swept(), every(&[main, first, yours]));
    for name in [first, yours] {
        std::fs::remove_file(folder.join(name)).unwrap();
    }
    assert_eq!(local(), Some((true, false)));
    assert_eq!(swept(), every(&[main, first]));
}
