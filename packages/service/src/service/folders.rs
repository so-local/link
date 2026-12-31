//! The folders services' files are written in, which an uninstall takes away.

use super::*;

/// Takes away the folders a service's unit was written in, once nothing is
/// in them: an uninstall leaves none that Link made. One that holds
/// anything, or a link, stays.
pub fn forget_folders() -> anyhow::Result<()> {
    if cfg!(target_os = "macos") {
        return Ok(());
    }
    let units = unit_path_of("");
    let config = match std::env::var_os("XDG_CONFIG_HOME") {
        // Someone's own choice of folder, never Link's to remove.
        Some(_) => None,
        None => units.ancestors().nth(2),
    };
    let folders = [Some(units.as_path()), units.parent(), config];
    // What systemd puts the units it starts at login in.
    let wanted = units.join("default.target.wants");
    for folder in std::iter::once(wanted.as_path()).chain(folders.into_iter().flatten()) {
        match std::fs::remove_dir(folder) {
            Ok(()) => {}
            Err(err) if err.kind() == std::io::ErrorKind::NotFound && folder == wanted => {}
            Err(err)
                if matches!(
                    err.kind(),
                    std::io::ErrorKind::NotFound
                        | std::io::ErrorKind::DirectoryNotEmpty
                        | std::io::ErrorKind::NotADirectory
                ) =>
            {
                return Ok(());
            }
            Err(err) => return Err(err).with_context(|| format!("removing {}", folder.display())),
        }
    }
    Ok(())
}
