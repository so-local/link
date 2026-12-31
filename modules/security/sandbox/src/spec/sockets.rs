//! Which folders a spec may name where programs keep their sockets: none
//! but a project of yours that holds none.

use std::path::{Path, PathBuf};

use anyhow::{Context, bail, ensure};
use link_sandbox_client::socket_folders;

/// An error if `path` is in a folder of other programs' sockets, or holds
/// one, as written or resolved: `/` holds `/run`. One of yours in a folder
/// people keep projects in too ([`projects`]) is told by what it holds.
pub(super) fn refused(path: &Path) -> anyhow::Result<()> {
    let session = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from);
    refused_beside(path, session.filter(|own| own.is_absolute()))
}

/// [`refused`], where `session` is the session's own folder
/// (`$XDG_RUNTIME_DIR`): nothing in or over it is a project's, wherever it is.
fn refused_beside(path: &Path, session: Option<PathBuf>) -> anyhow::Result<()> {
    let overlap = |a: &Path, b: &Path| a.starts_with(b) || b.starts_with(a);
    let real = link_sandbox_confine::resolve;
    let at = real(path);
    let folders = socket_folders();
    let held = folders
        .iter()
        .find(|folder| overlap(path, folder) || overlap(&at, &real(folder)));
    let Some(folder) = held else {
        return Ok(());
    };
    if let Some(own) = session.filter(|own| overlap(path, own) || overlap(&at, &real(own))) {
        bail!(
            "{}: {} is your session's own ($XDG_RUNTIME_DIR), where programs keep sockets that run \
             what they're sent outside the sandbox. No spec reads or writes what's in it: name a \
             folder elsewhere",
            path.display(),
            own.display()
        );
    }
    ensure!(
        projects().iter().any(|shared| yours(path, &at, shared)),
        "{}: {} holds other programs' sockets (a session's bus, Docker's), which \
         run what they're sent outside the sandbox. No spec reads or writes what's there but a \
         folder of your own in {}, once it's made: name that, or a folder elsewhere",
        path.display(),
        folder.display(),
        link_sandbox_client::shared_folders().join(" or ")
    );
    if let Some(socket) = socket_in(&at)? {
        bail!(
            "{}: {} is a program's socket, which runs what it's sent outside the sandbox. Stop \
             that program and remove it, or name the folders beside it",
            path.display(),
            socket.display()
        );
    }
    Ok(())
}

/// The folders of [`socket_folders`] people keep projects in too, resolved:
/// those for temporary files, and where a disk you plug in is.
fn projects() -> Vec<PathBuf> {
    link_sandbox_client::shared_folders()
        .iter()
        .map(|folder| link_sandbox_confine::resolve(Path::new(folder)))
        .collect()
}

/// Whether `path`, really `at`, is yours in `shared`: there, with no link
/// below `shared`, and in nothing another could put something else in its
/// place in.
fn yours(path: &Path, at: &Path, shared: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    // SAFETY: geteuid has no preconditions.
    let me = unsafe { libc::geteuid() };
    let Ok(below) = at.strip_prefix(shared) else {
        return false; // not in it
    };
    let mut above = shared.to_path_buf();
    let mut names = below.components().peekable();
    if names.peek().is_none() || !path.ends_with(below) {
        return false;
    }
    while let Some(name) = names.next() {
        above.push(name);
        let Ok(meta) = above.symlink_metadata() else {
            return false; // not there, or not to be looked at
        };
        let last = names.peek().is_none();
        let swapped = meta.mode() & 0o1002 == 0o002;
        let mine = meta.uid() == me || !last && meta.uid() == 0;
        if !mine || !last && (!meta.is_dir() || swapped) {
            return false;
        }
    }
    true
}

/// The first socket found in `at`, itself one or in any folder there,
/// following no link. An error where it can't be told.
fn socket_in(at: &Path) -> anyhow::Result<Option<PathBuf>> {
    use std::os::unix::fs::FileTypeExt;
    let untold = |folder: &Path| {
        format!(
            "{}: whether a program's socket is in {} can't be told, so name the folders beside it",
            at.display(),
            folder.display()
        )
    };
    let kind = at.symlink_metadata().with_context(|| untold(at))?;
    if kind.file_type().is_socket() {
        return Ok(Some(at.to_path_buf()));
    }
    let mut folders = match kind.is_dir() {
        true => vec![at.to_path_buf()],
        false => Vec::new(),
    };
    while let Some(folder) = folders.pop() {
        let entries = match std::fs::read_dir(&folder) {
            Ok(entries) => entries,
            // Closed to you, so to a program run as you.
            Err(_) if folder.join(".").symlink_metadata().is_err() => continue,
            Err(err) => return Err(err).with_context(|| untold(&folder)),
        };
        for entry in entries {
            let entry = entry.with_context(|| untold(&folder))?;
            let kind = entry.file_type().with_context(|| untold(&folder))?;
            if kind.is_socket() {
                return Ok(Some(entry.path()));
            }
            if kind.is_dir() {
                folders.push(entry.path());
            }
        }
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::super::tests::confined;
    use super::super::*;

    /// A project of yours in a temporary folder is a sandbox's as any other
    /// is, while nothing in it, or on the way to it, is a way out: no
    /// socket, no link, nothing of another's, and it's there.
    #[test]
    fn a_project_in_a_temporary_folder_is_granted_unless_it_holds_a_socket() {
        let root = link_test_kit::TempDir::under(Path::new("/tmp"), "spec-project");
        let root = root.canonicalize().unwrap();
        let path = std::ffi::OsString::from("/usr/bin:/bin");
        let machine = Machine {
            home: Path::new("/Users/me"),
            settings: Path::new("/Users/me/.lnk"),
            hidden: &[],
            spec: None,
            run_path: &path,
        };
        let check = |access: &str, folder: &Path| {
            let folder = folder.display();
            confined(&format!("[files]\n{access} = [\"{folder}\"]"))
                .and_then(|c| check(&c, &machine))
        };
        let project = root.join("app");
        std::fs::create_dir_all(project.join("web/src")).unwrap();
        std::fs::write(project.join("notes.md"), "x").unwrap();
        check("write", &project).unwrap();
        check("read", &project).unwrap();
        check("read", &project.join("notes.md")).unwrap();

        std::os::unix::fs::symlink(&project, root.join("link")).unwrap();
        let elsewhere = root.join("link/web");
        let missing = root.join("later");
        for folder in [&elsewhere, &missing] {
            let refused = check("write", folder).unwrap_err().to_string();
            assert!(refused.contains("sockets"), "{refused}");
        }
        // In a folder anyone may swap one in, unless only its owner may.
        use std::os::unix::fs::PermissionsExt;
        let open = |mode| {
            let mode = std::fs::Permissions::from_mode(mode);
            std::fs::set_permissions(&project, mode).unwrap();
        };
        open(0o777);
        assert!(check("write", &project.join("web")).is_err());
        open(0o1777);
        check("write", &project.join("web")).unwrap();
        open(0o755);

        let socket = project.join("web/src/dev.sock");
        let _held = std::os::unix::net::UnixListener::bind(&socket).unwrap();
        for access in ["read", "write"] {
            let refused = check(access, &project).unwrap_err().to_string();
            assert!(refused.contains("web/src/dev.sock"), "{refused}");
        }
        assert!(check("read", &socket).is_err());
    }

    /// The session's own folder is never a project, even in `/tmp` and with
    /// no socket in it yet, nor is what's in it or holds it.
    #[test]
    fn a_sessions_own_folder_is_refused_wherever_it_is() {
        let root = link_test_kit::TempDir::under(Path::new("/tmp"), "spec-session");
        let root = root.canonicalize().unwrap();
        let session = root.join("runtime/me");
        std::fs::create_dir_all(session.join("app")).unwrap();
        std::fs::create_dir_all(root.join("beside")).unwrap();
        let refused = |path: &Path| super::refused_beside(path, Some(session.clone()));
        for path in [&session.join("app"), &session, &root.join("runtime")] {
            let why = refused(path).unwrap_err().to_string();
            assert!(why.contains("your session's own"), "{why}");
        }
        refused(&root.join("beside")).unwrap();
    }
}
