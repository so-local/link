//! `archive.toml`: an archive's own record and the only file every
//! archive holds. Its `schema`, a short `title` and a one-line
//! `description` a person picks it by, with the `job` it does, what it
//! `needs` and its `picture`, which a list of archives shows, where each
//! deleted thing's archive records it was deleted, its `[map]` of
//! location keys to paths in the archive, and a table per thing, keyed by
//! its selection, naming the other things it brings along. No digests or
//! requirements: none is state.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// An archive's record.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Manifest {
    /// What it holds, in a few words, as a list shows it (`Fitness Coach`): none
    /// for an archive a person exported.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub title: String,
    /// What it holds, in one line.
    #[serde(default)]
    pub description: String,
    /// The job it does, in a word or two, as a list of archives groups
    /// it (`Code`): none for an archive a person exported.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub job: String,
    /// What it needs beyond Link, each in a few words, as a person reads
    /// it before choosing (`Anthropic`, `search key`): words to read,
    /// never requirements Link checks.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub needs: Vec<String>,
    /// Its picture, a file in one of its things' folders, by its path
    /// in the archive (`Agents/vibe-coder/agent/picture.svg`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picture: Option<String>,
    /// The day the thing it holds was deleted (`2026-11-10`), when a
    /// deletion made it: only such archives expire.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deleted: Option<String>,
    /// Where each location is in the archive, by its key in the map
    /// (`"link.agents" = "Agents"`): the default path a new machine has.
    #[serde(default)]
    pub map: BTreeMap<String, String>,
    /// Each thing it holds, by its selection (`"agent.coder"`).
    #[serde(flatten, deserialize_with = "things")]
    pub things: BTreeMap<String, Thing>,
}

/// Every other key, each a thing's table: a refusal names the key
/// itself, since a flattened map's errors carry no place in the file.
fn things<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<BTreeMap<String, Thing>, D::Error> {
    use serde::de::Error;
    let raw = BTreeMap::<String, toml::Value>::deserialize(deserializer)?;
    raw.into_iter()
        .map(|(key, value)| match value {
            toml::Value::Table(table) => toml::Value::Table(table)
                .try_into::<Thing>()
                .map(|thing| (key.clone(), thing))
                .map_err(|err| D::Error::custom(format!("in [{key:?}]: {}", err.message()))),
            _ => Err(D::Error::custom(format!(
                "unknown field {key:?}: a thing is a table, keyed by its selection"
            ))),
        })
        .collect()
}

/// A thing's table: the other things it brings along, by its owner's
/// label for each (`with = { ceo = "agent.ceo" }`, a team's member by
/// its name on the team), each of which the archive holds too.
/// Nothing else of a thing but its folders is carried.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Thing {
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub with: BTreeMap<String, String>,
}

link_files::specification!(Manifest, include_str!("manifest.schema.toml"));
