//! What only a thing's owner knows, which it answers from files alone:
//! the five questions an archive asks of each thing it carries.

use std::path::{Path, PathBuf};

use link_files::layout::map::Entry;

/// A thing and its folders, by the location each is a folder of
/// (`Home::AgentSettings`, `Hidden::AgentData`), or its file where its
/// kind keeps each thing there as one (a team's `<team>.toml`): where it
/// is here, or where it's staged.
#[derive(Clone, Debug)]
pub struct ThingFolders {
    pub kind: String,
    pub name: String,
    pub folders: Vec<(Entry, PathBuf)>,
}

impl ThingFolders {
    /// Its folder of location `entry`.
    pub fn folder(&self, entry: Entry) -> Option<&PathBuf> {
        self.folders
            .iter()
            .find(|(e, _)| *e == entry)
            .map(|(_, f)| f)
    }
}

/// What an owner said of a thing it adopted.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Adopted {
    /// What to tell you of it.
    pub notes: Vec<String>,
    /// The command that starts it, once its requirements are met.
    pub next: String,
}

/// A thing that's running, so its files may change while they're copied.
#[derive(Clone, Debug, PartialEq)]
pub struct Running {
    /// The command that stops it (`lnk agent stop --agent coder`).
    pub stop: String,
}

/// Something an imported thing needs before it runs here, and the one
/// command that sets it up, which import names and never runs.
#[derive(Clone, Debug, PartialEq)]
pub struct Missing {
    pub what: String,
    pub setup: String,
}

/// A file of a thing's that an export carries in place of its own, or a
/// file or folder it leaves out.
#[derive(Clone, Debug, PartialEq)]
pub struct Replaced {
    /// The thing's file or folder, inside one of its folders.
    pub file: PathBuf,
    /// What goes in its place, inside the staging folder: none to leave
    /// it out.
    pub with: Option<PathBuf>,
}

/// What an export carries of a thing in place of its own files, and the
/// other things it brings along, each by the owner's own label for it
/// (a team's member by its name on the team): export and import carry each
/// with it, and adopt is told the name each took.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Carried {
    pub replaced: Vec<Replaced>,
    pub with: std::collections::BTreeMap<String, crate::Selection>,
}

/// A kind's owner, answering from files alone.
pub trait Owner {
    /// Reads the thing's files with their owning types, refusing what
    /// they refuse, or what its files alone don't carry whole.
    fn check(&self, thing: &ThingFolders) -> anyhow::Result<()>;
    /// Whether it's running here, so export refuses it.
    fn running(&self, thing: &ThingFolders) -> anyhow::Result<Option<Running>>;
    /// The files an export carries in place of the thing's own, or leaves
    /// out, so the archive holds nothing of this machine's, each written
    /// into `staging`, an empty folder: none when its files go as they
    /// are. And the things it brings along, which export carries too.
    fn carry(&self, thing: &ThingFolders, staging: &Path) -> anyhow::Result<Carried>;
    /// What it still needs to run here, read from its files.
    fn missing(&self, thing: &ThingFolders) -> anyhow::Result<Vec<Missing>>;
    /// Writes the owner's own records in `~/.lnk` for a thing arrived in
    /// its folders, under the name chosen (`was` its name in the archive),
    /// once each thing it brought along is adopted: `with` is each one as
    /// it's selected here (`agent.my-scout`), by the label its export gave
    /// it, so the owner checks each one's kind. What to tell you of it
    /// and the command that starts it.
    fn adopt(
        &self,
        thing: &ThingFolders,
        was: &str,
        with: &std::collections::BTreeMap<String, String>,
    ) -> anyhow::Result<Adopted>;
}

/// The owners of the kinds an archive can carry here.
pub trait Owners {
    /// Kind `kind`'s owner, when one here exports and imports it.
    fn of(&self, kind: &str) -> Option<&dyn Owner>;
}
