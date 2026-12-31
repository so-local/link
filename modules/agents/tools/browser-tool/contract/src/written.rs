//! The folders an agent writes, where no browser is taken from: what is
//! started there runs outside the agent's sandbox, so the agent would
//! choose what runs. A path is in one when any step of it is, each link
//! followed: a program elsewhere that a link in such a folder names is
//! the agent's to change too.

use std::ffi::OsString;
use std::os::unix::fs::MetadataExt;
use std::path::{Component, Path, PathBuf};

use anyhow::Context;

use crate::constants;

/// The folders an agent writes, known by the folders themselves, not by
/// their names: a link to one, or its name in another case, is that one.
#[derive(Clone, Debug, Default)]
pub struct Written(Vec<(u64, u64)>);

impl Written {
    /// `folders`, absolute, each that's here: one that isn't holds no
    /// program.
    pub fn new(folders: &[PathBuf]) -> anyhow::Result<Written> {
        let mut here = Vec::new();
        for folder in folders {
            match std::fs::metadata(folder) {
                Ok(meta) => here.push((meta.dev(), meta.ino())),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => {
                    return Err(e).with_context(|| {
                        format!(
                            "looking at {}, a folder the agent writes, where no browser is \
                             taken from",
                            folder.display()
                        )
                    });
                }
            }
        }
        Ok(Written(here))
    }

    /// Whether `program` is in one of these, or passes through one on the
    /// way to what it links to. One whose links don't end, or that isn't
    /// there, is in none: it starts nothing.
    pub fn holds(&self, program: &Path) -> bool {
        let Ok(program) = std::path::absolute(program) else {
            // An empty path, which names no program.
            return false;
        };
        // What's left to walk, the next last.
        let mut left: Vec<OsString> = Vec::new();
        let ahead = |path: &Path, left: &mut Vec<OsString>| {
            left.extend(path.components().rev().filter_map(|part| match part {
                Component::Normal(name) => Some(name.to_owned()),
                Component::ParentDir => Some("..".into()),
                _ => None,
            }));
        };
        ahead(&program, &mut left);
        let mut at = PathBuf::from("/");
        let mut links = 0;
        while let Some(part) = left.pop() {
            if part == ".." {
                at.pop();
                continue;
            }
            let next = at.join(part);
            let Ok(meta) = std::fs::symlink_metadata(&next) else {
                // Not there, or not the user's to reach: nothing starts.
                return false;
            };
            if self.0.contains(&(meta.dev(), meta.ino())) {
                return true;
            }
            if !meta.is_symlink() {
                at = next;
                continue;
            }
            links += 1;
            let Ok(to) = std::fs::read_link(&next) else {
                // Gone since it was looked at.
                return false;
            };
            if links > constants::LINKS {
                return false;
            }
            if to.is_absolute() {
                at = PathBuf::from("/");
            }
            ahead(&to, &mut left);
        }
        false
    }
}
