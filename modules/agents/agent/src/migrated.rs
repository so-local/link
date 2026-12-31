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
    /// A harness's own home a move out that stopped had written, put aside
    /// as it held more than that when the move was carried on or cleared.
    Aside {
        harness: String,
        /// In the home folder. It goes by itself, as what a move put aside
        /// does.
        at: Relative,
    },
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
    /// The folders it wrote: its home, or an agent's parts of a home it
    /// shares, where the rest is the other agents'.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub wrote: Vec<Relative>,
}

/// Now, in Unix milliseconds: a [`Record::copied`].
pub fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_millis() as u64)
}

/// A finished migration of one agent: where it left and went, what it
/// kept, and the install it wrote when it went out of Link.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Record {
    /// The agent's name, under Link and in the install.
    pub agent: String,
    /// The place it left, which names the record: `link`, a harness, or a
    /// harness and a number where it left several of its installs.
    pub from: String,
    /// The place it went.
    pub to: String,
    pub kept: Kept,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub written: Option<Written>,
    /// When its copy began, or of a move out ended, in Unix milliseconds:
    /// what changed in the source since isn't in the copy.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub copied: Option<u64>,
    /// Whether its agent was deleted, what it kept there still: an agent of
    /// that name since is another.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub deleted: bool,
}

impl Record {
    /// Whether the agent left Link, its own install running: what's kept is
    /// the agent under Link.
    pub fn is_out(&self) -> bool {
        self.kept == Kept::Agent && self.written.is_some()
    }

    /// The harness whose install agent `agent` answers from once it's gone
    /// from Link, in home folder `home`, where that isn't the install whose
    /// service `at` is off: turned back on, both would answer. It's the one
    /// it went on to, or the last it came back from, while that's there.
    pub fn answers_beside(
        agent: &str,
        at: &Relative,
        home: &std::path::Path,
    ) -> anyhow::Result<Option<String>> {
        let mut last: Option<(Self, &Vec<Relative>, String)> = None;
        let records = Self::of(agent)?;
        let is_there = |place: &Relative| place.under(home).exists();
        if let Some(written) = (records.iter())
            .filter(|record| record.is_out())
            .find_map(|record| record.written.as_ref())
            .filter(|written| is_there(&written.home))
        {
            let own = written.service.as_ref() == Some(at);
            return Ok((!own).then(|| written.harness.clone()));
        }
        for record in &records {
            if let Kept::Install {
                harness,
                places,
                services,
            } = &record.kept
                && places.iter().any(is_there)
                && last
                    .as_ref()
                    .is_none_or(|(last, ..)| last.copied < record.copied)
            {
                last = Some((record.clone(), services, harness.clone()));
            }
        }
        // A service of the last that runs an earlier one too stays off.
        Ok(last
            .filter(|(last, services, _)| {
                !services.contains(at)
                    || records.iter().any(|record| {
                        record != last
                            && matches!(&record.kept, Kept::Install { places, services, .. }
                                if services.contains(at) && places.iter().any(is_there))
                    })
            })
            .map(|(.., harness)| harness))
    }

    /// Of the home a move out of `journal`'s agent had written, put aside at
    /// `kept`, in home folder `home`: its folder's name is the place it
    /// left, so each has a record of its own.
    pub fn aside(
        journal: &crate::journal::Journal,
        kept: &std::path::Path,
        home: &std::path::Path,
    ) -> anyhow::Result<Self> {
        let name = kept.file_name().and_then(std::ffi::OsStr::to_str);
        Ok(Self {
            agent: journal.agent.clone(),
            from: name.within("a folder put aside has a name")?.to_string(),
            to: journal.harness.clone(),
            kept: Kept::Aside {
                harness: journal.harness.clone(),
                at: Relative::within(home, kept)
                    .within(format!("{} isn't in your home folder", kept.display()))?,
            },
            written: None,
            copied: None,
            deleted: false,
        })
    }

    /// Whether what it's of is a home put aside that went since.
    pub fn over(&self, home: &std::path::Path) -> bool {
        matches!(&self.kept, Kept::Aside { at, .. } if at.under(home).symlink_metadata().is_err())
    }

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
    /// kept, and none of a deleted one that had its name.
    pub fn of(agent: &str) -> anyhow::Result<Vec<Self>> {
        Ok(Self::all()?
            .into_iter()
            .filter(|r| r.agent == agent && !r.deleted)
            .collect())
    }

    /// This one under a name of its own, where its agent left another
    /// install of the same harness that's still kept: each trip out may
    /// write a home of its own.
    pub fn beside_others(mut self) -> anyhow::Result<Self> {
        let places = |record: &Self| match &record.kept {
            Kept::Install { places, .. } => places.clone(),
            _ => Vec::new(),
        };
        let mut kept = Self::all()?;
        kept.retain(|other| other.agent == self.agent);
        let left = self.from.clone();
        for nth in 2.. {
            match kept.iter().find(|other| other.from == self.from) {
                Some(other) if places(other) != places(&self) => {
                    self.from = format!("{left}-{nth}");
                }
                _ => break,
            }
        }
        Ok(self)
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
    /// migrations kept is no longer theirs. A home put aside is there still,
    /// and so is an install whose service is off for another agent of it, or
    /// couldn't be turned back on: those say so, and go once it's on.
    pub fn forget_all(agent: &str) -> anyhow::Result<()> {
        for mut record in Self::all()? {
            if record.agent != agent && !record.deleted {
                continue;
            }
            let stays = match &record.kept {
                Kept::Aside { .. } => true,
                Kept::Install { services, .. } => still_off(services)?,
                Kept::Agent => false,
            };
            if !stays {
                record.forget()?;
            } else if !record.deleted {
                record.deleted = true;
                record.save()?;
            }
        }
        Ok(())
    }

    /// Takes the home `wrote`, in home folder `home`, which a move out
    /// wrote, and what's in it out of every install record: it's the live
    /// install now, and no agent's original for a later `--clean` to set
    /// aside. A record stays for its other places, and for each service of
    /// it that's off, so that one can still be turned back on. An install
    /// `wrote` is only a folder of, as a profile is, is an original still. One
    /// it's written over lets go of the harness's `programs` too, which run
    /// what was written.
    pub fn release_overwritten(
        home: &std::path::Path,
        wrote: &Relative,
        programs: &[PathBuf],
    ) -> anyhow::Result<()> {
        for mut record in Self::all()? {
            let Kept::Install {
                places, services, ..
            } = &mut record.kept
            else {
                continue;
            };
            if !let_go(places, home, &wrote.under(home), programs) {
                continue;
            }
            let mut off = Vec::new();
            for service in std::mem::take(services) {
                if is_off(&service, home)? {
                    off.push(service);
                }
            }
            let over = places.is_empty() && off.is_empty();
            *services = off;
            match over {
                true => record.forget(),
                false => record.save(),
            }
            .within("letting go of an install a move out wrote over")?;
        }
        Ok(())
    }
}

/// Takes out of `places`, in home folder `home`, what's in `wrote`, and with
/// that its harness's `programs`: whether any was in it. The programs alone
/// tell nothing, since a profile runs them beside the original.
fn let_go(
    places: &mut Vec<Relative>,
    home: &std::path::Path,
    wrote: &std::path::Path,
    programs: &[PathBuf],
) -> bool {
    let had = places.len();
    places.retain(|place| !place.under(home).starts_with(wrote));
    if places.len() == had {
        return false;
    }
    places.retain(|place| !programs.contains(&place.under(home)));
    true
}

/// Whether any of `services` is off still, kept in Link's safe.
fn still_off(services: &[Relative]) -> anyhow::Result<bool> {
    let home = link_files::try_home_dir()?;
    for service in services {
        if is_off(service, &home)? {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Whether `service`, in home folder `home`, is off, kept in Link's safe.
fn is_off(service: &Relative, home: &std::path::Path) -> anyhow::Result<bool> {
    Ok(!service.under(home).exists() && crate::migrating::stopped_service(service)?.exists())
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

    /// A home written over is no original, nor are its programs. A profile
    /// written beside the original leaves its record whole.
    #[test]
    fn a_move_out_lets_go_of_only_the_install_it_wrote_over() {
        let home = std::path::Path::new("/home/ana");
        let programs = [home.join(".local/bin/hermes"), home.join("hermes-src")];
        let all = [".hermes", ".local/bin/hermes", "hermes-src", "notes"].map(rel);
        let mut places = all.to_vec();
        let profile = home.join(".hermes/profiles/b");
        assert!(!let_go(&mut places, home, &profile, &programs));
        assert_eq!(places, all);
        assert!(let_go(&mut places, home, &home.join(".hermes"), &programs));
        assert_eq!(places, [rel("notes")]);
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
                copied: Some(now()),
                deleted: false,
            },
            Record {
                agent: "main".into(),
                from: "main-hermes-2026-01-02".into(),
                to: "hermes".into(),
                kept: Kept::Aside {
                    harness: "hermes".into(),
                    at: rel(".lnk/data/agents/move/main-hermes-2026-01-02"),
                },
                written: None,
                copied: None,
                deleted: true,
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
                    wrote: vec![rel(".openclaw/agents/work")],
                }),
                copied: Some(now()),
                deleted: false,
            },
        ];
        for record in records {
            let text = toml::to_string(&record).unwrap();
            assert!(text.contains("kind = "), "{text}");
            assert_eq!(toml::from_str::<Record>(&text).unwrap(), record);
        }
    }
}
