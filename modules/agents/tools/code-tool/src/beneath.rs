//! Reading a file the tool asks about: from the files folder or a folder
//! of the owner's the agent is granted, opened folder by folder from that
//! folder's handle, never through a link.

use std::path::{Path, PathBuf};

use anyhow::{Context, bail};
use link_files::nofollow::Dir;

use crate::Code;
use crate::limits::limits;

/// The folder holding `path` of those it reads, the innermost: the files
/// folder or an owner's folder it's granted; none, outside them all.
pub(crate) fn holding<'a>(code: &'a Code, path: &Path) -> Option<&'a Path> {
    std::iter::once(&code.files)
        .chain(&code.yours)
        .filter(|root| path.starts_with(root))
        .max_by_key(|root| root.components().count())
        .map(PathBuf::as_path)
}

/// The text of `path`, a file in the files folder or a folder granted,
/// opened folder by folder from that folder's handle, never through a
/// link; refused outside them, not a regular file, past `file-max` bytes
/// or not text.
pub(crate) fn read_beneath(code: &Code, path: &Path) -> anyhow::Result<String> {
    let name = path.file_name().context("it isn't a file")?;
    let folder = path.parent().context("it isn't in your files folder")?;
    let dir = folder_beneath(code, folder)?;
    let bytes = dir.read(name, limits().file_max).map_err(refused)?;
    String::from_utf8(bytes).ok().context("it isn't text")
}

/// `path`, the files folder or a folder granted or one in them, opened
/// folder by folder from that folder's handle, never through a link.
pub(crate) fn folder_beneath(code: &Code, path: &Path) -> anyhow::Result<Dir> {
    use std::path::Component;
    let root = holding(code, path).context("it isn't in your files folder")?;
    let relative = path
        .strip_prefix(root)
        .ok()
        .context("it isn't in your files folder")?;
    let mut parts: Vec<&std::ffi::OsStr> = Vec::new();
    for part in relative.components() {
        match part {
            Component::Normal(name) => parts.push(name),
            _ => bail!("it isn't in your files folder"),
        }
    }
    let mut dir = Dir::open(root)?;
    for folder in parts {
        // A link where a folder was is refused as ENOTDIR on Linux.
        dir = dir.folder(folder).map_err(|err| match err.raw_os_error() {
            Some(libc::ENOTDIR) => anyhow::anyhow!("a link or a file on its way, never followed"),
            _ => refused(err),
        })?;
    }
    Ok(dir)
}

/// `err`, a link refused or a file that isn't one, said so.
fn refused(err: std::io::Error) -> anyhow::Error {
    match link_files::nofollow::is_link(&err) {
        true => anyhow::anyhow!("a link on its way, never followed"),
        false if err.kind() == std::io::ErrorKind::InvalidData => {
            anyhow::anyhow!("it isn't a file, or it's past {} bytes", limits().file_max)
        }
        false => err.into(),
    }
}
