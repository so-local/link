//! Archives: a thing's state carried between machines and people as one
//! `.tar.gz`, by reading and writing files alone.
//!
//! A thing's state is its folders under `~/Link`, and its folder in
//! `~/.lnk/data` where it has one, which `layout.toml`'s `[owners]` names
//! as its owner's `state` parts. An archive holds any number of things,
//! each selected by kind and name (`agent.coder`, [`Selection`]), laid out
//! as a new machine's `~/Link` is, its data at `.lnk/data/...` beside it,
//! and recorded in `archive.toml` ([`Manifest`]). Export copies each thing's folders
//! in ([`export()`]); import reads the whole archive as untrusted data into
//! staging in `~/.lnk` ([`Staged`]), checks it, settles each thing's name
//! ([`names`]) and moves it into place. What only a thing's owner knows
//! it answers through [`Owner`]. Nothing here knows what an agent is.

mod dates;
mod export;
mod import;
mod limits;
mod manifest;
pub mod names;
mod owner;
mod packing;
mod reading;
mod selection;
mod writing;

pub use dates::{day_number, expired};
pub use export::{Exported, default_name, everything, export};
pub use import::{Imported, ImportedThing, import};
pub use limits::{Limits, limits};
pub use manifest::{Manifest, Thing};
pub use owner::{Adopted, Missing, Owner, Owners, Replaced, Running, ThingFolders};
pub use packing::pack;
pub use reading::{Folder, Staged, StagedThing, read_manifest, stage};
pub use selection::{Pick, Selection, parse_picks};
pub use writing::Writer;

/// Where an archive's things are and go on this machine: the Link folder
/// and the installation folder, `~/.lnk`.
#[derive(Clone, Debug)]
pub struct Roots {
    pub link: std::path::PathBuf,
    pub hidden: std::path::PathBuf,
}

impl Roots {
    /// This machine's, as its map says.
    pub fn here() -> anyhow::Result<Self> {
        Ok(Self {
            link: link_files::try_link_dir()?,
            hidden: link_files::try_installation_dir()?,
        })
    }

    /// `~/Link/Archive`, where archives are kept.
    pub fn archive(&self) -> std::path::PathBuf {
        link_files::layout::Home::Archive.at(&self.link)
    }

    /// Where an import is staged, in `~/.lnk`, never in `~/Link`.
    pub fn staging(&self) -> std::path::PathBuf {
        link_files::layout::Hidden::ArchiveStaging.at(&self.hidden)
    }

    /// The folder of thing `name` in state location `entry`.
    fn folder(&self, entry: link_files::layout::map::Entry, name: &str) -> std::path::PathBuf {
        use link_files::layout::map::Entry;
        match entry {
            Entry::Link => self.link.clone(),
            Entry::Home(home) => home.at(&self.link),
            Entry::Hidden(hidden) => hidden.at(&self.hidden),
        }
        .join(name)
    }

    /// Whether `name` is taken here for owner `word`: any of its folders,
    /// in any part, is there.
    pub fn taken(&self, word: &str, name: &str) -> bool {
        link_files::layout::thing_folders(word, name, &self.link, &self.hidden)
            .iter()
            .any(|folder| folder.symlink_metadata().is_ok())
    }
}

/// Where state location `entry` is in an archive, as a new machine lays
/// it out: `Agents` for `~/Link/Agents`, `.lnk/data/agents` for
/// `~/.lnk/data/agents`.
pub(crate) fn archived(entry: link_files::layout::map::Entry) -> String {
    use link_files::layout::{LAYOUT, map::Entry};
    match entry {
        Entry::Hidden(hidden) => format!("{}/{}", LAYOUT.roots.hidden, hidden.relative()),
        other => other.default_path().to_string(),
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
link_test_kit::program!(unit);
