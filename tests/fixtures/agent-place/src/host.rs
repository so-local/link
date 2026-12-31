//! Hosted state lives in `agents/<id>/`: `agent.json`, a move manifest,
//! and the `files/`, `memory/`, `harness/` and `connections/` folders.
//! `backups/<id>/` holds the last file backup and its timestamp, `at`.
//!
//! Fixture controls: `no-backups` makes backups unsupported. `teams.json`
//! and `teams/<id>.toml` are the teams it keeps ([`crate::teams`]), and
//! `team-move.json`, where a test wrote it, the movement a team's move out
//! begins with.

use std::path::{Path, PathBuf};

use anyhow::{Context, bail, ensure};
use link_agent_contract::moving;
use link_agent_place::{HostedAgent, Reply, Request};
use serde_json::{Value, json};

pub(crate) struct Host {
    pub(crate) dir: PathBuf,
}

pub(crate) fn read_json(path: &Path) -> anyhow::Result<Value> {
    let bytes = std::fs::read(path).with_context(|| format!("reading {}", path.display()))?;
    Ok(serde_json::from_slice(&bytes)?)
}

pub(crate) fn write_json(path: &Path, value: &Value) -> anyhow::Result<()> {
    std::fs::create_dir_all(path.parent().context("no folder")?)?;
    std::fs::write(path, serde_json::to_vec_pretty(value)?)?;
    Ok(())
}

impl Host {
    pub(crate) fn create(&self, request: &Request) -> anyhow::Result<Reply> {
        let name = &request.create.as_ref().context("no create")?.name;
        link_machine::machine::check_name(name)?;
        // The ID a test has it answer, whoever has it.
        let given = self.dir.join("create-id");
        let agent = HostedAgent {
            id: match given.exists() {
                true => std::fs::read_to_string(given)?,
                false => link_id::candidate()?,
            },
            name: name.clone(),
            state: Some("running".into()),
            ..Default::default()
        };
        let dir = self.agent_dir(&agent.id)?;
        std::fs::create_dir_all(dir.join("files"))?;
        write_json(&dir.join("agent.json"), &serde_json::to_value(&agent)?)?;
        write_json(
            &dir.join("manifest.json"),
            &json!({
                "format":moving::PROTOCOL.current,"phase":"switch","move":moving::new_move_id()?,
                "agent":{"workload":format!("agent:{}", agent.id),"name":name},"harness":"link",
                "model":{"provider":"openai","name":"managed/default","api_key":""},"removed":[]
            }),
        )?;
        Ok(Reply {
            agent: Some(agent),
            ..Default::default()
        })
    }

    pub(crate) fn agent_dir(&self, id: &str) -> anyhow::Result<PathBuf> {
        link_machine::machine::check_id(id)?;
        Ok(self.dir.join("agents").join(id))
    }

    pub(crate) fn staging(&self, id: &str) -> anyhow::Result<PathBuf> {
        link_machine::machine::check_id(id)?;
        Ok(self.dir.join("staging").join(id))
    }

    pub(crate) fn spool(&self) -> PathBuf {
        self.dir.join("spool")
    }

    /// `agent-backup`: the agent's files copied aside, with when; with
    /// `restore`, put back in their place.
    pub(crate) fn backup(&self, request: &Request, restore: bool) -> anyhow::Result<Reply> {
        if self.dir.join("no-backups").exists() {
            // As `link_agent_place::NoCommand` reads it.
            bail!("lnk-agent-place-fixture has no command \"agent-backup\"");
        }
        let id = &request.agent.as_ref().context("no agent")?.id;
        let agent = self.agent_dir(id)?;
        ensure!(agent.join("agent.json").exists(), "no such agent here");
        let kept = self.dir.join("backups").join(id);
        let at = match restore {
            false => {
                let _ = std::fs::remove_dir_all(&kept);
                std::fs::create_dir_all(&kept)?;
                copy_folder(&agent.join("files"), &kept.join("files"))?;
                let at = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)?
                    .as_secs();
                std::fs::write(kept.join("at"), at.to_string())?;
                at
            }
            true => {
                let at: u64 = std::fs::read_to_string(kept.join("at"))
                    .context("no backup of that agent here")?
                    .trim()
                    .parse()?;
                let _ = std::fs::remove_dir_all(agent.join("files"));
                copy_folder(&kept.join("files"), &agent.join("files"))?;
                at
            }
        };
        Ok(Reply {
            at: Some(at),
            ..Reply::default()
        })
    }

    /// `agent-team`'s list and each team's file, as the test or a move wrote
    /// them: `teams.json` (a list of `HostedTeam`) and `teams/<id>.toml`;
    /// and the start of a team's move.
    pub(crate) fn team(&self, request: &Request) -> anyhow::Result<Reply> {
        use link_agent_place::teams::{Action, Reply as TeamReply, TeamFile};
        let team = match request.team.as_ref().context("no team action")? {
            Action::List(_) => TeamReply {
                teams: Some(self.kept_teams()?),
                ..TeamReply::default()
            },
            Action::BeginIn(asked) => TeamReply {
                movement: Some(self.team_in(asked)?),
                ..TeamReply::default()
            },
            Action::BeginOut(asked) => TeamReply {
                movement: Some(match self.dir.join("team-move.json") {
                    // As the test wrote it, whichever team is asked for.
                    written if written.exists() => serde_json::from_value(read_json(&written)?)?,
                    _ => self.team_out(asked)?,
                }),
                ..TeamReply::default()
            },
            Action::Get(link_agent_place::teams::TeamActionGet { team }) => {
                let path = self.team_file(team)?;
                TeamReply {
                    file: Some(TeamFile {
                        file: std::fs::read_to_string(&path)
                            .with_context(|| format!("reading {}", path.display()))?,
                        version: 1,
                        joined: Vec::new(),
                    }),
                    ..TeamReply::default()
                }
            }
            other => bail!("lnk-agent-place-fixture keeps no team for {other:?}"),
        };
        Ok(Reply {
            team: Some(team),
            ..Reply::default()
        })
    }
}

/// The bytes of the files under `path`.
pub(crate) fn size(path: &Path) -> u64 {
    let Ok(meta) = std::fs::symlink_metadata(path) else {
        return 0;
    };
    if !meta.is_dir() {
        return meta.len();
    }
    std::fs::read_dir(path)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| size(&e.path()))
        .sum()
}

/// Folder `from`'s files and folders, copied to `to`; links left out.
fn copy_folder(from: &Path, to: &Path) -> anyhow::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        let target = to.join(entry.file_name());
        if kind.is_dir() {
            copy_folder(&entry.path(), &target)?;
        } else if kind.is_file() {
            std::fs::copy(entry.path(), &target)?;
        }
    }
    Ok(())
}
