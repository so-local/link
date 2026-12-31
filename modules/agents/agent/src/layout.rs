//! The agent's folder, laid out as `link_agent_contract::folder` says, in
//! one place ([`lay_out`]): wherever an agent is made, arrives or starts,
//! Home's folders and one folder a collection in its own (`agent/`) are
//! made. Nothing is moved from anywhere else, and nothing is followed
//! through a link.

use std::io;
use std::path::{Component, Path};

pub(crate) use link_files::nofollow::step_down;
use link_files::nofollow::{Dir, Kind};
use link_format::WithinExt;
use link_sandbox_contract::dot_files::run_outside;

use crate::settings::Settings;

/// Makes each folder of `agent`'s layout that isn't there; what's there is
/// left. An error where its own folder, or a collection's in it, is a link.
pub fn lay_out(agent: &Settings) -> anyhow::Result<()> {
    let folder = agent.folder();
    std::fs::create_dir_all(&folder.home).within(format!("creating {}", folder.home.display()))?;
    folder.make()
}

/// The folder `name` in `dir`, made if it's missing, only this user's.
/// A harness that writes `dir` may have left anything at that name, which
/// goes ([`clear_for`]), but for a folder, opened again if it's closed to
/// this user.
pub fn own_folder(dir: &Dir, name: &str) -> std::io::Result<Dir> {
    clear_for(dir, name, Kind::Folder)?;
    match dir.owner_rights(name.as_ref(), 0o700, true) {
        Err(err) if err.kind() != std::io::ErrorKind::NotFound => return Err(err),
        _ => {}
    }
    let folder = dir.create_folder(name.as_ref(), 0o700)?;
    folder.set_mode(0o700)?;
    Ok(folder)
}

/// Removes what `name` in `dir` is unless it's a `kind`: a link itself,
/// never what it names.
pub fn clear_for(dir: &Dir, name: &str, kind: Kind) -> std::io::Result<()> {
    match dir.kind(name.as_ref()) {
        Ok(found) if found != kind => dir.remove_all(name.as_ref()),
        Err(err) if err.kind() != std::io::ErrorKind::NotFound => Err(err),
        _ => Ok(()),
    }
}

/// Whether `files` is the agent's Home `home` or a folder in it that's
/// plain: no `..`, nothing a person's own tools run from
/// ([`run_outside`]), no link on the way, and what's missing yet to be
/// made.
pub(crate) fn in_home(home: &Path, files: &Path) -> bool {
    let Ok(inside) = files.strip_prefix(home) else {
        return false;
    };
    let plain = |part| match part {
        Component::Normal(name) => !run_outside(&name.to_string_lossy()),
        _ => false,
    };
    inside.components().all(plain)
        && match step_down(home, inside, None) {
            Ok(_) => true,
            Err(err) => err.kind() == io::ErrorKind::NotFound,
        }
}

/// `agent`'s files folder, open, made if it's missing: one in its Home by
/// stepping down from there ([`step_down`]), so never through a link; one
/// you chose elsewhere as you named it.
pub(crate) fn files(agent: &Settings) -> anyhow::Result<Dir> {
    let (home, files) = (agent.home(), agent.files());
    let inside = files.strip_prefix(&home).ok();
    let top = inside.map_or(&files, |_| &home);
    std::fs::create_dir_all(top).within(format!("creating {}", top.display()))?;
    Ok(step_down(
        top,
        inside.unwrap_or(Path::new("")),
        Some(0o755),
    )?)
}

#[cfg(test)]
mod tests {
    use link_agent_contract::folder::Folder;

    /// An agent's folder, as `dir`, its Home `dir/home`.
    fn agent_folder(name: &str) -> (std::path::PathBuf, Folder) {
        let dir = std::env::temp_dir().join(format!("lnk-layout-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("home")).unwrap();
        let folder = Folder::new(&dir, &dir.join("data"), None);
        (dir, folder)
    }

    /// Each folder of the layout is made, and what is there is left.
    #[test]
    fn each_folder_of_the_layout_is_made_and_the_rest_left() {
        let (dir, folder) = agent_folder("made");
        std::fs::write(folder.home.join("notes.txt"), "mine").unwrap();
        folder.make().unwrap();
        folder.make().unwrap();
        assert!(folder.agent.join("skills").is_dir());
        assert_eq!(
            std::fs::read_to_string(folder.home.join("notes.txt")).unwrap(),
            "mine"
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// A link where its own folder or a collection's is: refused, never
    /// followed.
    #[test]
    fn a_link_for_its_own_folder_is_refused() {
        let (dir, folder) = agent_folder("own-link");
        let elsewhere = dir.join("elsewhere");
        std::fs::create_dir_all(&elsewhere).unwrap();
        std::fs::create_dir_all(&folder.agent).unwrap();
        std::os::unix::fs::symlink(&elsewhere, folder.agent.join("skills")).unwrap();
        assert!(folder.make().is_err());
        assert!(std::fs::read_dir(&elsewhere).unwrap().next().is_none());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
