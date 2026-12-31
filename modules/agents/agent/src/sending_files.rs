//! A file the agent sends to its owner's chat: opened from its files folder,
//! with no link followed, and copied where only Link reaches, which the
//! connection's program then sends.

use std::ffi::OsStr;
use std::io::Read;
use std::os::unix::fs::MetadataExt;
use std::path::{Component, Path, PathBuf};

use anyhow::{Context as _, bail, ensure};
use link_files::nofollow::Dir;

/// A file of the agent's files folder, open.
pub(crate) struct Source {
    file: std::fs::File,
    name: String,
    /// Its full path.
    pub path: PathBuf,
    most: u64,
}

/// `given`, a path in the files folder `files`, open: else why it can't be
/// sent, in words for the model. A dot file, a link, a file with another
/// name and one past `most` bytes are refused.
pub(crate) fn open(files: &Path, given: &str, most: u64) -> anyhow::Result<Source> {
    let given = Path::new(given);
    let inside = match given.is_absolute() {
        true => given.strip_prefix(files).with_context(|| {
            format!(
                "only a file in your files folder, {}, is sent: copy it there first",
                files.display()
            )
        })?,
        false => given,
    };
    let mut names = Vec::new();
    for part in inside.components() {
        match part {
            Component::CurDir => {}
            Component::Normal(name) if !name.as_encoded_bytes().starts_with(b".") => {
                names.push(name)
            }
            _ => bail!("a path with .. or a name starting with a dot isn't sent"),
        }
    }
    let Some((name, folders)) = names.split_last() else {
        bail!("name a file");
    };
    let mut folder = Dir::open(files).context("opening your files folder")?;
    for part in folders {
        folder = folder
            .folder(part)
            .context("no folder there, or a link, which isn't followed")?;
    }
    let file = folder
        .open_file(name, libc::O_RDONLY, 0)
        .context("no file there, or a link, which isn't followed")?;
    let about = file.metadata()?;
    ensure!(
        about.nlink() == 1,
        "a file with a second name isn't sent: copy it first"
    );
    ensure!(
        about.len() <= most,
        "it's larger than {} (connections.file_max)",
        link_actions::value::Size::bytes(most)
    );
    Ok(Source {
        file,
        name: name.to_string_lossy().into_owned(),
        path: files.join(inside),
        most,
    })
}

/// A copy to be sent, gone once dropped.
pub(crate) struct Staged {
    folder: PathBuf,
    pub path: PathBuf,
}

impl Source {
    /// Copies it into `state`, a connection's folder, never held whole in
    /// memory.
    pub(crate) fn staged(self, state: &Path) -> anyhow::Result<Staged> {
        link_files::create_private_dir(state)?;
        let token = link_files::random_token()?;
        let folder = Dir::open(state)?
            .create_folder(OsStr::new("outgoing"), 0o700)?
            .create_new_folder(OsStr::new(&token), 0o700)?;
        let staged = Staged {
            folder: state.join("outgoing").join(&token),
            path: state.join("outgoing").join(&token).join(&self.name),
        };
        let mut copy = folder.create_new(OsStr::new(&self.name), 0o600)?;
        let copied = std::io::copy(&mut self.file.take(self.most + 1), &mut copy)?;
        ensure!(copied <= self.most, "it grew past connections.file_max");
        Ok(staged)
    }
}

impl Drop for Staged {
    fn drop(&mut self) {
        if let Err(err) = std::fs::remove_dir_all(&self.folder) {
            link_format::daemon::warn!("removing {}: {err}", self.folder.display());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_file_of_the_files_folder_is_sent() {
        let root = link_test_kit::TempDir::new("sending-files");
        let files = root.join("files");
        std::fs::create_dir_all(files.join("work")).unwrap();
        std::fs::write(files.join("work/a.csv"), "a,b").unwrap();
        std::fs::write(files.join("work/.env"), "KEY=1").unwrap();
        std::fs::write(root.join("secret"), "x").unwrap();
        std::os::unix::fs::symlink(root.join("secret"), files.join("work/link")).unwrap();
        std::os::unix::fs::symlink(&*root, files.join("out")).unwrap();
        std::fs::hard_link(root.join("secret"), files.join("work/hard")).unwrap();
        for refused in [
            "../secret",
            "work/.env",
            "work/link",
            "out/secret",
            "work/hard",
            "/etc/hostname",
            "work",
        ] {
            assert!(open(&files, refused, 100).is_err(), "{refused}");
        }
        assert!(open(&files, "work/a.csv", 2).is_err());
        let state = root.join("state");
        let full = files.join("work/a.csv");
        let staged = open(&files, full.to_str().unwrap(), 3)
            .unwrap()
            .staged(&state)
            .unwrap();
        assert!(staged.path.ends_with("a.csv"));
        assert_eq!(std::fs::read(&staged.path).unwrap(), b"a,b");
        let path = staged.path.clone();
        drop(staged);
        assert!(!path.exists());
    }
}
