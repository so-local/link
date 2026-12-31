//! What a specification would open on a machine, asked of `lnk sandbox
//! describe` there by a caller that asks its person before running it.

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// What `lnk sandbox describe` reads: specifications, each its text by a
/// name of the caller's.
#[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Asked {
    /// The folder they're read from there, from its home folder or in
    /// full.
    pub dir: PathBuf,
    pub specs: BTreeMap<String, String>,
}

/// What it prints: what each opens, by the caller's name for it.
pub type Described = BTreeMap<String, Opens>;

/// What one specification opens on that machine.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Opens {
    /// For a person, one line each, as `lnk sandbox run` shows them.
    pub lines: Vec<String>,
    /// Every path resolved through links: what's compared to tell whether
    /// it opens something else since.
    pub opens: String,
}
