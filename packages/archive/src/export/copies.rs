//! What a thing keeps more than once. Its chats are a copy to read in its
//! folder, the record in its data, what a chat was exported as, and what a
//! store or another place held; its memory is kept in as many. Leaving out
//! one copy leaves out all of them: the others say the same.

use std::path::{Component, Path, PathBuf};

use crate::Replaced;

/// The folder of a thing's folder that holds what it reads and writes
/// itself, beside its files folder.
const OWN: &str = "agent";

/// The start of the name of each folder of what was kept elsewhere.
const UNREAD: &str = "unread-from-";

const CHATS: &str = "chats";
const MEMORY: &str = "memory";

/// The folder of what a chat was exported as, which holds its words.
const EXPORTS: &str = "exports";

/// A thing's kept jobs and their answers, which hold what was said.
const SCHEDULE: &str = "schedule";

/// What memory's engines name their index and its parts, which hold the
/// words of what they read.
const INDEX: &str = "index.sqlite";

/// What a path of chats or memory asks to leave out.
pub(super) enum Copied {
    /// Every chat, or the one of this folder name.
    Chats(Option<PathBuf>),
    /// All of memory: its index holds the words of every note.
    Memory { whole: bool },
}

impl Copied {
    /// Whether it's chats or memory by name, of which there may be none.
    pub(super) fn whole(&self) -> bool {
        matches!(self, Copied::Chats(None) | Copied::Memory { whole: true })
    }
}

/// What `path` names of them, in any case of its letters, none where it
/// names something else. Its Home's own `memory` and `chats` folders go
/// with them only when all of it is asked. The agent's own folder is both.
pub(super) fn of(path: &Path) -> Vec<Copied> {
    let parts: Vec<_> = path
        .components()
        .filter(|part| *part != Component::CurDir)
        .map(|part| part.as_os_str())
        .collect();
    let is = |part: &std::ffi::OsStr, name: &str| part.eq_ignore_ascii_case(name);
    let parts = match parts.first() {
        Some(first) if is(first, OWN) && parts.len() == 1 => {
            return vec![Copied::Chats(None), Copied::Memory { whole: true }];
        }
        Some(first) if is(first, OWN) => &parts[1..],
        _ => &parts[..],
    };
    match parts.first() {
        Some(first) if is(first, CHATS) => vec![Copied::Chats(parts.get(1).map(PathBuf::from))],
        Some(first) if is(first, MEMORY) => vec![Copied::Memory {
            whole: parts.len() == 1,
        }],
        _ => Vec::new(),
    }
}

/// Each index of memory in `folder`, on the disk or only carried there:
/// anything left out may be in it, and a new one is made from the files.
pub(super) fn indexes(folder: &Path, replaced: &[Replaced]) -> Vec<PathBuf> {
    let memory = folder.join(MEMORY);
    let listed = |dir: &Path| {
        let entries = std::fs::read_dir(dir).into_iter().flatten().flatten();
        entries.map(|entry| entry.path()).collect::<Vec<_>>()
    };
    let on_disk = listed(&memory)
        .into_iter()
        .flat_map(|engine| listed(&engine));
    let carried = replaced.iter().filter_map(|r| {
        let mut parts = r.file.strip_prefix(&memory).ok()?.components();
        Some(memory.join(parts.next()?).join(parts.next()?))
    });
    let mut found: Vec<PathBuf> = on_disk
        .chain(carried)
        .filter(|path| {
            let name = path.file_name().and_then(|name| name.to_str());
            name.is_some_and(|name| name.starts_with(INDEX))
        })
        .collect();
    found.sort();
    found.dedup();
    found
}

impl Copied {
    /// Each place in `folder` a copy may be, with what's `replaced` there.
    pub(super) fn in_folder(&self, folder: &Path, replaced: &[Replaced]) -> Vec<PathBuf> {
        let own = folder.join(OWN);
        // Those on the disk, and those only carried there.
        let on_disk = std::fs::read_dir(&own)
            .into_iter()
            .flatten()
            .flatten()
            .map(|entry| entry.file_name());
        let carried = replaced.iter().filter_map(|r| {
            let first = r.file.strip_prefix(&own).ok()?.components().next()?;
            Some(first.as_os_str().to_os_string())
        });
        let mut unread: Vec<PathBuf> = on_disk
            .chain(carried)
            .filter(|name| name.to_str().is_some_and(|name| name.starts_with(UNREAD)))
            .map(|name| own.join(name))
            .collect();
        unread.sort();
        unread.dedup();
        let bases = [folder.to_path_buf(), own.clone(), folder.join(super::FILES)]
            .into_iter()
            .chain(unread);
        match self {
            Copied::Chats(one) => {
                let mut places: Vec<PathBuf> = bases
                    .map(|base| match one {
                        Some(one) => base.join(CHATS).join(one),
                        None => base.join(CHATS),
                    })
                    .collect();
                places.push(own.join(EXPORTS));
                places.push(folder.join(SCHEDULE));
                places
            }
            Copied::Memory { .. } => bases.map(|base| base.join(MEMORY)).collect(),
        }
    }
}
