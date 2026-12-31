//! Links on the way to what a sandbox is given, runs and hides.

use super::*;

/// A link on the way to what's hidden is followed where the sandbox
/// couldn't have made it, or where it leads to nothing the sandbox sees.
/// One that leads into what it sees is refused, or above it.
#[test]
fn a_hidden_path_follows_no_link_a_sandbox_may_have_made_to_what_it_sees() {
    use std::os::unix::fs::symlink;
    let temp = link_test_kit::TempDir::new("links-hidden");
    let root = resolve(&temp);
    let at = |path: &str| root.join(path);
    for folder in ["app/src", "seen/in", "apart"] {
        std::fs::create_dir_all(at(folder)).unwrap();
    }
    symlink("app", at("mine")).unwrap();
    for (link, leads) in [
        ("inside", "src"),
        ("whole", "."),
        ("above", "../.."),
        ("seen", "../seen/in"),
        ("apart", "../apart"),
        ("nowhere", "gone"),
        ("round", "round"),
    ] {
        symlink(leads, at("app").join(link)).unwrap();
    }
    let (write, seen) = ([at("app")], [at("seen")]);
    let given = Given {
        write: &write,
        seen: &[&seen],
    };
    let one = |path: &str| hidden_one(&at(path), &given, |_| false).map(|found| found.at);
    for (path, real) in [
        ("app/gone/more", "app/gone/more"),
        ("app/apart", "apart"),
        ("app/apart/gone", "app/apart/gone"),
        ("app/nowhere", "app/nowhere"),
        ("app/round/in", "app/round/in"),
    ] {
        assert_eq!(one(path).unwrap(), at(real), "{path}");
    }
    for (path, link) in [
        ("mine", "../mine"),
        ("mine/src", "../mine"),
        ("app/inside", "inside"),
        ("mine/inside", "inside"),
        ("app/whole/src", "whole"),
        ("app/above", "above"),
        ("app/seen", "seen"),
    ] {
        let said = one(path).unwrap_err().to_string();
        let link = crate::lexical(&at("app").join(link));
        let away = format!("rm {}", link.display());
        assert!(said.ends_with(&away), "{path}: {said}");
    }
    // Yours, in a folder no sandbox writes: hidden where it leads.
    let yours = |path: &str| hidden_one(&at(path), &given, |folder| folder == root);
    for (path, real) in [("mine", "app"), ("mine/src", "app/src")] {
        assert_eq!(yours(path).unwrap().at, at(real), "{path}");
    }
    yours("app/whole").unwrap_err();
}

/// What a path is comes from the look that followed it there, a folder on the
/// way that's closed to its owner told from one that holds nothing.
#[test]
fn a_hidden_path_is_what_the_look_that_found_it_saw() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    if !link_test_kit::gate::ordinary() {
        return;
    }
    let temp = link_test_kit::TempDir::new("links-looked");
    let root = resolve(&temp);
    let at = |path: &str| root.join(path);
    std::fs::create_dir_all(at("app/k/in")).unwrap();
    std::fs::write(at("app/k/held"), "").unwrap();
    symlink("app/k/in", at("mine")).unwrap();
    let write = [at("app")];
    let given = Given {
        write: &write,
        seen: &[],
    };
    // Every folder here is one no sandbox writes, so no link is judged.
    let one = |path: &str| hidden_one(&at(path), &given, |_| true).unwrap();
    let is = |path: &str| Seen::There(Is::of(&at(path).metadata().unwrap()));
    for (path, real, seen) in [
        ("app/k/held", "app/k/held", is("app/k/held")),
        ("mine", "app/k/in", is("app/k/in")),
        ("mine/..", "app/k", is("app/k")),
        ("app/k/held/more", "app/k/held/more", Seen::Missing),
        ("app/gone/../k", "app/k", is("app/k")),
    ] {
        let real = at(real);
        assert_eq!(one(path), Found { at: real, seen }, "{path}");
    }
    let mode = |bits| std::fs::set_permissions(at("app/k"), PermissionsExt::from_mode(bits));
    mode(0).unwrap();
    let found = ["app/k/held", "mine", "app/k/in/more"].map(one);
    let common = crate::Common {
        write: write.to_vec(),
        ..Default::default()
    };
    let refused = found
        .iter()
        .map(|one| crate::layers::refuse_untold(&common, std::slice::from_ref(one)));
    let refused: Vec<_> = refused.map(|refused| refused.is_err()).collect();
    mode(0o755).unwrap();
    for one in &found {
        assert_eq!(one.seen, Seen::Closed(at("app/k")), "{}", one.at.display());
    }
    assert_eq!(refused, [true; 3]);
}

/// A symbolic link `at` a non-root user owns: made as this user, and
/// where that user is root, given to `nobody` so it reads as another
/// user's. None where neither can make such a link (a non-root user
/// can't give a link away). Its own ownership (`lchown`), not its
/// target's.
pub(crate) fn non_root_link(at: &Path, target: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    std::os::unix::fs::symlink(target, at).unwrap();
    if std::fs::symlink_metadata(at).unwrap().uid() == 0 {
        // Running as root: hand the link itself to another user.
        if std::os::unix::fs::lchown(at, Some(65534), None).is_err() {
            return false;
        }
    }
    std::fs::symlink_metadata(at).unwrap().uid() != 0
}

#[test]
fn a_grant_through_a_non_root_link_is_refused_and_names_the_real_path() {
    let temp = link_test_kit::TempDir::new("grant-non-root-link");
    let root = temp.canonicalize().unwrap();
    let secret = root.join("secret");
    std::fs::create_dir_all(secret.join("key")).unwrap();

    // A grant that is itself a non-root link: refused, the target
    // named, rather than followed to the secret it never named.
    let grant = root.join("shared");
    if !non_root_link(&grant, &secret) {
        link_test_kit::gate::lacks(
            "a link another user owns",
            "root here can't hand a link to nobody (`lchown` is refused)",
            None,
        );
        return;
    }
    let refused = resolve_grant(&grant.join("key")).unwrap_err();
    assert_eq!(refused.grant, grant.join("key"));
    assert_eq!(refused.at, grant);
    assert_eq!(refused.target.as_deref(), Some(secret.as_path()));

    // A non-root link below the grant's own root, where a program
    // swapped a folder for one: refused too.
    let project = root.join("project");
    std::fs::create_dir_all(&project).unwrap();
    let planted = project.join("sub");
    assert!(non_root_link(&planted, &secret));
    assert!(resolve_grant(&project.join("sub/key")).is_err());
}

/// Run by root, a sandboxed program is root too, so a link it left
/// where a grant's folder was is root's: refused as any planted link
/// is, and so is one a system link would lead through. By any other
/// user it's that user's link, refused for that.
#[test]
fn a_link_a_sandbox_could_have_planted_is_refused_whoever_runs_it() {
    let temp = link_test_kit::TempDir::new("grant-planted");
    let root = temp.canonicalize().unwrap();
    let (secret, project) = (root.join("secret"), root.join("project"));
    std::fs::create_dir_all(secret.join("key")).unwrap();
    std::fs::create_dir_all(&project).unwrap();
    let docs = project.join("docs");
    std::os::unix::fs::symlink(&secret, &docs).unwrap();
    for grant in [docs.clone(), docs.join("key"), docs.join("made-later")] {
        let refused = resolve_grant(&grant).unwrap_err();
        assert_eq!(refused.at, docs);
        assert_eq!(refused.target.as_deref(), Some(secret.as_path()));
    }
}

/// Where the user running this owns the system's links too, as root
/// does, a link is followed only out of a folder no sandbox writes
/// that no one else does either, and each link it leads on to is
/// judged alike.
#[test]
fn where_a_link_is_says_whose_it_is_when_root_runs_it() {
    use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};
    let temp = link_test_kit::TempDir::new("grant-where");
    let root = temp.canonicalize().unwrap();
    let (home, data) = (root.join("home"), root.join("data/photos"));
    let project = home.join("project");
    for folder in [&home.join("Safe"), &project, &data] {
        std::fs::create_dir_all(folder).unwrap();
    }
    let closed = |folder: &Path, mode| {
        std::fs::set_permissions(folder, std::fs::Permissions::from_mode(mode)).unwrap()
    };
    closed(&home, 0o755);
    let me = std::fs::metadata(&root).unwrap().uid();
    let links = Links {
        system: me,
        runner: me,
        homebrew: Homebrew::here(),
        unwritten: |folder| folder.ends_with("home"),
    };
    // A person's own, in the home, which no sandbox writes.
    symlink(&data, home.join("photos")).unwrap();
    assert_eq!(
        links.resolved(&home.join("photos/new")).unwrap(),
        data.join("new")
    );
    // In a folder a sandbox may write: refused, and through a link
    // that's followed itself.
    symlink(&data, project.join("docs")).unwrap();
    symlink("project/docs", home.join("docs")).unwrap();
    for grant in [project.join("docs"), home.join("docs")] {
        let refused = links.resolved(&grant).unwrap_err();
        assert_eq!(refused.at, project.join("docs"));
        assert_eq!(refused.why, Untrusted::Planted);
        let said = refused.to_string();
        assert!(said.contains("a sandboxed program"), "{said}");
        assert!(said.contains(&data.display().to_string()), "{said}");
    }
    // Another user could have moved one into a folder it writes.
    closed(&home, 0o775);
    assert!(links.resolved(&home.join("photos")).is_err());
    // Run by any other user, the system's links are its own anywhere.
    let other = Links {
        runner: me + 1,
        ..links
    };
    assert_eq!(other.resolved(&project.join("docs")).unwrap(), data);
}

/// A link of the system's own that leads nowhere, or round to itself,
/// is refused for that, never as one someone else controls.
#[test]
fn a_link_that_leads_nowhere_is_refused_as_that() {
    use std::os::unix::fs::{MetadataExt, symlink};
    let temp = link_test_kit::TempDir::new("grant-nowhere");
    let root = temp.canonicalize().unwrap();
    let me = std::fs::metadata(&root).unwrap().uid();
    let links = Links {
        system: me,
        runner: me + 1,
        homebrew: Homebrew::here(),
        unwritten: |_| true,
    };
    symlink(root.join("gone"), root.join("dangling")).unwrap();
    symlink("round", root.join("round")).unwrap();
    for name in ["dangling", "round"] {
        let refused = links.resolved(&root.join(name).join("sub")).unwrap_err();
        assert_eq!(refused.at, root.join(name));
        let said = refused.to_string();
        assert!(said.contains("leads nowhere"), "{said}");
        for never in ["non-root user", "a sandboxed program", "real path"] {
            assert!(!said.contains(never), "{said}");
        }
    }
}

/// The system's own links are followed, whoever runs it.
#[test]
fn the_systems_links_are_followed() {
    let link = ["/bin", "/tmp", "/var/run"].map(Path::new);
    let Some(link) = link.into_iter().find(|link| link.is_symlink()) else {
        link_test_kit::gate::lacks(
            "a link of the system's own",
            "no /bin, /tmp or /var/run link",
            None,
        );
        return;
    };
    assert_eq!(resolve_grant(link).unwrap(), link.canonicalize().unwrap());
}

/// A Homebrew prefix in `root`, its library owned as its links are:
/// by whoever runs the test, or by nobody when that's root.
fn homebrew_in(root: &Path) -> (Homebrew, PathBuf) {
    let prefix = root.join("homebrew");
    let library = prefix.join("Library/Homebrew");
    std::fs::create_dir_all(&library).unwrap();
    let version = prefix.join("Cellar/python@3.13/3.13.1/bin");
    std::fs::create_dir_all(&version).unwrap();
    std::fs::create_dir_all(prefix.join("bin")).unwrap();
    let program = version.join("python3.13");
    std::fs::write(&program, "").unwrap();
    let homebrew = toml::from_str(&format!(
        "targets = [\"Cellar\", \"opt\"]\n[[prefixes]]\npath = {:?}\nlibrary = {:?}\n",
        prefix.display().to_string(),
        library.display().to_string(),
    ))
    .unwrap();
    (homebrew, prefix)
}

/// As a grant follows `homebrew`'s links, no other sandbox's writing
/// in question.
fn homebrew_links(homebrew: &Homebrew) -> Links<'_> {
    Links {
        system: 0,
        runner: 0,
        homebrew,
        unwritten: |_| false,
    }
}

/// Hands `library` to whoever owns `link`.
fn owned_alike(library: &Path, link: &Path) {
    use std::os::unix::fs::MetadataExt;
    let owner = std::fs::symlink_metadata(link).unwrap().uid();
    std::os::unix::fs::lchown(library, Some(owner), None).unwrap();
}

/// Homebrew's `python3`, a link its installer owns into its Cellar, is
/// followed to its real program; a link in its prefix leading out of
/// it is refused. On a Mac, Personal Finance's Python imports were
/// once refused Homebrew's `/opt/homebrew/bin/python3`.
#[test]
fn homebrew_s_own_links_are_followed_into_its_prefix_alone() {
    let temp = link_test_kit::TempDir::new("grant-homebrew");
    let root = temp.canonicalize().unwrap();
    let (homebrew, prefix) = homebrew_in(&root);
    let program = prefix.join("Cellar/python@3.13/3.13.1/bin/python3.13");
    let python = prefix.join("bin/python3");
    if !non_root_link(&python, &program) {
        link_test_kit::gate::lacks(
            "a link another user owns",
            "root here can't hand a link to nobody (`lchown` is refused)",
            None,
        );
        return;
    }
    owned_alike(&prefix.join("Library/Homebrew"), &python);
    assert_eq!(
        homebrew_links(&homebrew).resolved(&python).unwrap(),
        program
    );

    // In its prefix, but leading out of it: refused.
    let secret = root.join("secret");
    std::fs::create_dir_all(&secret).unwrap();
    let out = prefix.join("bin/out");
    assert!(non_root_link(&out, &secret));
    let refused = homebrew_links(&homebrew).resolved(&out).unwrap_err();
    assert_eq!(refused.at, out);

    // Owned by someone but Homebrew's installer: refused. The link is
    // never root's, and `/` always is, so a library there is another
    // user's with no `lchown`, which a user but root can't make.
    let elsewhere: Homebrew = toml::from_str(&format!(
        "targets = [\"Cellar\", \"opt\"]\n[[prefixes]]\npath = {:?}\nlibrary = \"/\"\n",
        prefix.display().to_string(),
    ))
    .unwrap();
    assert!(homebrew_links(&elsewhere).resolved(&python).is_err());
}

/// A non-root link outside Homebrew's prefix stays refused, though it
/// leads into the Cellar, and the refusal names the real path to grant.
#[test]
fn a_non_root_link_elsewhere_is_refused_naming_its_real_path() {
    let temp = link_test_kit::TempDir::new("grant-elsewhere");
    let root = temp.canonicalize().unwrap();
    let (homebrew, prefix) = homebrew_in(&root);
    let program = prefix.join("Cellar/python@3.13/3.13.1/bin/python3.13");
    std::fs::create_dir_all(root.join("bin")).unwrap();
    let python = root.join("bin/python3");
    if !non_root_link(&python, &program) {
        link_test_kit::gate::lacks(
            "a link another user owns",
            "root here can't hand a link to nobody (`lchown` is refused)",
            None,
        );
        return;
    }
    owned_alike(&prefix.join("Library/Homebrew"), &python);
    let refused = homebrew_links(&homebrew).resolved(&python).unwrap_err();
    assert_eq!(refused.at, python);
    assert_eq!(refused.real.as_deref(), Some(program.as_path()));
    let said = refused.to_string();
    assert!(said.contains(&program.display().to_string()), "{said}");
    assert!(said.contains("a non-root user controls"), "{said}");
}

#[test]
fn a_grant_resolves_where_no_non_root_link_lies_on_the_way() {
    let temp = link_test_kit::TempDir::new("grant-plain");
    let root = temp.canonicalize().unwrap();
    let app = root.join("code/app");
    std::fs::create_dir_all(&app).unwrap();
    // A folder that's there, and one it will make under it.
    assert_eq!(resolve_grant(&app).unwrap(), app);
    assert_eq!(
        resolve_grant(&app.join("build/out")).unwrap(),
        app.join("build/out")
    );
}

/// A folder root alone changes holds no link a user's sandbox made; one the
/// user writes may, and so may any where root runs this.
#[test]
fn a_folder_root_alone_changes_is_told_from_the_others() {
    let temp = link_test_kit::TempDir::new("links-roots");
    // SAFETY: geteuid has no preconditions.
    let root = unsafe { libc::geteuid() } == 0;
    assert_eq!(only_roots(Path::new("/usr")), !root);
    assert!(!only_roots(&temp));
    assert!(!only_roots(Path::new("/tmp")));
    assert!(!only_roots(Path::new("/nowhere")));
}
