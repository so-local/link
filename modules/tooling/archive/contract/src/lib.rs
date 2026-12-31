//! What the archive module asks of the modules whose kinds it carries,
//! each answered from files alone: no network call, nothing started or
//! stopped. A module owning a kind in `layout.toml`'s `[owners]` answers
//! all five for its things: [`CHECK`], [`RUNNING`], [`CARRY`], [`MISSING`]
//! and [`ADOPT`].

use std::collections::BTreeMap;
use std::path::PathBuf;

use link_core::answers::Question;
use serde::{Deserialize, Serialize};

/// A thing and its folders, each by the key of the location it's a
/// folder of (`"link.agent-settings"`), or its file where its kind keeps
/// each thing there as one (`"link.team-specs"`): where it is here, or
/// where an import staged it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Thing {
    /// Its kind, as an archive selects it (`agent`).
    pub kind: String,
    /// Its name.
    pub name: String,
    /// Its folders, absolute.
    pub folders: BTreeMap<String, PathBuf>,
}

/// Reads a thing's files with their owning types, refusing what they
/// refuse, or what its files alone don't carry whole: failing, it says
/// why on stderr.
pub const CHECK: Question<Thing, Checked> =
    Question::new("archive.check", include_str!("check.toml"));

/// [`CHECK`]'s answer: its files are its owner's, whole, and the order
/// of the things it brings along.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Checked {
    /// The labels of the things it brings along ([`Carried::with`]), in
    /// the order a person meets them: a team's lead, then its other
    /// members as its file lists them. Import asks of them, and names
    /// them, in this order; none when it brings nothing.
    #[serde(default)]
    pub order: Vec<String>,
}

/// Whether a thing is running here, so export refuses it.
pub const RUNNING: Question<Thing, Running> =
    Question::new("archive.running", include_str!("running.toml"));

/// [`RUNNING`]'s answer.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Running {
    /// The command that stops it, while it runs; none when it doesn't.
    #[serde(default)]
    pub stop: Option<String>,
}

/// What of a thing's files an export carries in place of its own, so
/// the archive holds nothing of this machine's: the owner writes each
/// file it changes into the staging folder it's given.
pub const CARRY: Question<Carry, Carried> =
    Question::new("archive.carry", include_str!("carry.toml"));

/// [`CARRY`]'s question.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Carry {
    /// The thing, in its folders here.
    pub thing: Thing,
    /// An empty folder of the asker's, where the owner writes the files
    /// it carries in place of its own.
    pub staging: PathBuf,
}

/// [`CARRY`]'s answer: each file of the thing carried in place of its
/// own, or left out, none when its files go as they are; and the other
/// things it brings along, which the archive carries with it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Carried {
    #[serde(default)]
    pub replaced: Vec<Replaced>,
    /// Each thing it brings along, by its owner's own label for it (a
    /// team's member by its name on the team): its selection,
    /// `agent.ceo`.
    #[serde(default)]
    pub with: BTreeMap<String, String>,
    /// What export says of what it carries.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<String>,
    /// Whether the thing has something here it doesn't carry, as `notes`
    /// says.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub missing: bool,
}

/// One file carried in place of another, or left out.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Replaced {
    /// The thing's file, absolute, inside one of its folders, or the one
    /// file it is where its kind keeps each thing there as one.
    pub file: PathBuf,
    /// What goes in its place, absolute, inside the staging folder; none
    /// to leave it out.
    #[serde(default)]
    pub with: Option<PathBuf>,
}

/// What an imported thing still needs to run here, read from its files.
pub const MISSING: Question<Thing, Missing> =
    Question::new("archive.missing", include_str!("missing.toml"));

/// [`MISSING`]'s answer.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Missing {
    pub needs: Vec<Need>,
}

/// One thing it needs, and how it's set up, which import names and
/// never runs.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Need {
    pub what: String,
    pub setup: Setup,
}

/// How a [`Need`] is set up: by the start that starts the thing, which
/// asks it (a team's, for a member it brought along), or by a command
/// of its own.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "by", rename_all = "snake_case")]
pub enum Setup {
    /// The thing's start, [`Adopted::next`], asks it.
    Start,
    /// A command of its own (`lnk agent connect telegram --agent work`).
    Command { command: String },
}

/// Writes the owner's records in `~/.lnk` for a thing arrived in its
/// folders, under the name chosen.
pub const ADOPT: Question<Adopt, Adopted> =
    Question::new("archive.adopt", include_str!("adopt.toml"));

/// [`ADOPT`]'s question.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Adopt {
    /// The thing, under the name chosen, in its folders here.
    pub thing: Thing,
    /// Its name in the archive.
    pub was: String,
    /// The name each thing it brought along took here, by the label its
    /// export gave it: each is adopted before it.
    #[serde(default)]
    pub with: BTreeMap<String, String>,
}

/// [`ADOPT`]'s answer.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Adopted {
    /// What to tell you of it.
    #[serde(default)]
    pub notes: Vec<String>,
    /// What it is here, label by label, as the result shows it: a team's
    /// `Lead` and `Members`.
    #[serde(default)]
    pub facts: Vec<Fact>,
    /// What it may reach here, each as the flag that grants it
    /// (`--files.write .`), Link's defaults among them: an agent's
    /// sandbox file came with it, so it runs with what its author
    /// granted.
    #[serde(default)]
    pub opens: Vec<String>,
    /// The command that takes back one of [`Adopted::opens`], given its
    /// flag (`lnk agent permission remove --agent ceo`): none when it
    /// opens nothing.
    #[serde(default)]
    pub take_back: Option<String>,
    /// The command that starts it, once what it needs is set up.
    pub next: String,
    /// The command that moves it to a cloud, `<cloud>` in the cloud's
    /// place (`lnk agent team move company --cloud <cloud>`): none when
    /// it moves only with what brought it.
    #[serde(default)]
    pub moves: Option<String>,
}

/// One thing to show of an adopted thing: `Lead`, `ceo`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Fact {
    /// Its label, in Title Case (`Members`).
    pub label: String,
    /// Its value, one list in its order, shown as one (`ceo, coo and
    /// cfo`): a single value is a list of one (`ceo`).
    pub values: Vec<String>,
}

/// The questions, by name, each owner answers all of.
pub const QUESTIONS: [&str; 5] = [
    CHECK.name,
    RUNNING.name,
    CARRY.name,
    MISSING.name,
    ADOPT.name,
];

#[cfg(test)]
link_test_kit::program!(unit);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_question_reads_its_protocol() {
        assert_eq!(RUNNING.protocol().current, 1);
        for protocol in [CHECK.protocol(), MISSING.protocol()] {
            assert_eq!(protocol.current, 2);
        }
        assert_eq!(CARRY.protocol().current, 3);
        assert_eq!(ADOPT.protocol().current, 4);
        assert_eq!(QUESTIONS[0], "archive.check");
    }
}
