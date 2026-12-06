//! What a finished migration kept,
//! `~/.lnk/safe/agents/migrations/<agent>-from-<place>.toml`:
//! the place the agent left, still whole, until `lnk agent migrate --clean`
//! removes it. `--clean`, a rerun of `lnk agent migrate` and `lnk agent
//! show` read the records, so a kept source is found whatever harness the
//! agent runs now, and whether an agent under Link remains. Every path is
//! relative to the home folder.

use link_format::WithinExt;
use std::path::PathBuf;

use link_files::Relative;
use serde::{Deserialize, Serialize};

link_files::specification!(Record, include_str!("migrated.schema.toml"));

/// Each finished migration's record, which an upgrade converts.
pub(crate) fn saved() -> link_files::upgrade::Saved {
    link_files::upgrade::Saved::of::<Record>()
}

/// What a finished migration kept of the place an agent left.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum Kept {
    /// A harness's own install outside Link, its service off: each place
    /// `--clean` removes, and each service kept in Link's safe.
    Install {
        harness: String,
        places: Vec<Relative>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        services: Vec<Relative>,
    },
    /// The agent under Link, stopped, after it moved out.
    Agent,
}

/// A harness's own install a move out wrote: its home, and the service
/// it runs from, which starting the agent under Link again turns off.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Written {
    pub harness: String,
    pub home: Relative,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub service: Option<Relative>,
}

/// A finished migration of one agent: where it left and went, what it
/// kept, and the install it wrote when it went out of Link.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Record {
    /// The agent's name, under Link and in the install.
    pub agent: String,
    /// The place it left: `link` or a harness.
    pub from: String,
    /// The place it went.
    pub to: String,
    pub kept: Kept,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub written: Option<Written>,
}

impl Record {
    /// `~/.lnk/safe/agents/migrations`.
    pub fn dir() -> anyhow::Result<PathBuf> {
        link_files::layout::Hidden::Migrations.try_path()
    }

    /// Where the record of agent `agent`'s migration from place `from` is.
    pub fn path_of(agent: &str, from: &str) -> anyhow::Result<PathBuf> {
        link_machine::machine::check_name(agent)?;
        link_machine::machine::check_name(from)?;
        Ok(Self::dir()?.join(format!("{agent}{FROM}{from}.toml")))
    }

    /// Every record, by agent, then the place it left.
    pub fn all() -> anyhow::Result<Vec<Self>> {
        let Ok(entries) = std::fs::read_dir(Self::dir()?) else {
            return Ok(Vec::new());
        };
        let mut paths: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|e| e == "toml"))
            .collect();
        paths.sort();
        let mut records = Vec::new();
        for path in paths {
            let text =
                std::fs::read_to_string(&path).within(format!("reading {}", path.display()))?;
            let record: Self =
                link_files::saved::parse(&text).within(format!("reading {}", path.display()))?;
            anyhow::ensure!(
                Self::path_of(&record.agent, &record.from)? == path,
                "{} holds the record of {} from {}",
                path.display(),
                record.agent,
                record.from
            );
            records.push(record);
        }
        Ok(records)
    }

    /// Agent `agent`'s records, one for each place it left whose source is
    /// kept.
    pub fn of(agent: &str) -> anyhow::Result<Vec<Self>> {
        Ok(Self::all()?
            .into_iter()
            .filter(|r| r.agent == agent)
            .collect())
    }

    /// Writes it whole, at once, in place of its agent's last from there.
    pub fn save(&self) -> anyhow::Result<()> {
        let path = Self::path_of(&self.agent, &self.from)?;
        link_files::saved::write(&path, self).within(format!("writing {}", path.display()))
    }

    /// Deletes it: its source removed, or its migration undone.
    pub fn forget(&self) -> anyhow::Result<()> {
        let path = Self::path_of(&self.agent, &self.from)?;
        match std::fs::remove_file(&path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                Err(e).within(format!("removing {}", path.display()))
            }
            _ => Ok(()),
        }
    }

    /// Deletes every record of agent `agent`: it's deleted, and what its
    /// migrations kept is no longer theirs.
    pub fn forget_all(agent: &str) -> anyhow::Result<()> {
        for record in Self::of(agent)? {
            record.forget()?;
        }
        Ok(())
    }
}

/// Between an agent's name and the place it left, in a record's file
/// name: neither holds it.
const FROM: &str = "-from-";

#[cfg(test)]
mod tests {
    use super::*;

    fn rel(p: &str) -> Relative {
        Relative::new(p).unwrap()
    }

    #[test]
    fn a_record_says_its_kind_and_reads_back() {
        let records = [
            Record {
                agent: "main".into(),
                from: "hermes".into(),
                to: "link".into(),
                kept: Kept::Install {
                    harness: "hermes".into(),
                    places: vec![rel(".hermes"), rel(".local/bin/hermes")],
                    services: vec![rel(".config/systemd/user/hermes-gateway.service")],
                },
                written: None,
            },
            Record {
                agent: "work".into(),
                from: "link".into(),
                to: "openclaw".into(),
                kept: Kept::Agent,
                written: Some(Written {
                    harness: "openclaw".into(),
                    home: rel(".openclaw"),
                    service: None,
                }),
            },
        ];
        for record in records {
            let text = toml::to_string(&record).unwrap();
            assert!(text.contains("kind = "), "{text}");
            assert_eq!(toml::from_str::<Record>(&text).unwrap(), record);
        }
    }
}
