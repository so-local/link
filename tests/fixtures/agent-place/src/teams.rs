//! A team's move, in and out, as its members' ordinary moves carried in one
//! stream: `moves/<move>.json` records the team's way (`team-in`,
//! `team-out`) and its movement, and `staging/teams/<team>/` what of its
//! stream has come. The team is kept as `teams.json` lists it, with its
//! file, `teams/<id>.toml`, and its shared folder, `teams/<id>/shared`.

use std::io::{BufRead, Seek, Write};
use std::path::{Path, PathBuf};

use anyhow::{Context, bail, ensure};
use link_agent_contract::moving::{self, Have, Phase};
use link_agent_place::teams::{
    HostedTeam, Movement, MovingMember, TeamActionBeginIn, TeamActionBeginOut,
};
use link_agent_place::{HostedAgent, Reply, Request};
use serde_json::{Value, json};

use crate::host::{Host, read_json, write_json};

/// Where a team's stream holds its members' own.
const MEMBERS: &str = "files/members";

/// Where a team's stream holds its shared folder.
const SHARED: &str = "files/shared";

impl Host {
    /// The team's move `request` names, and which way: none when the move
    /// is an agent's own.
    pub(crate) fn team_move(
        &self,
        request: &Request,
    ) -> anyhow::Result<Option<(String, Movement)>> {
        let id = request.r#move.as_deref().context("no move")?;
        moving::check_move_id(id)?;
        let record = read_json(&self.dir.join("moves").join(format!("{id}.json")))?;
        if record["movement"].is_null() {
            return Ok(None);
        }
        let way = record["way"].as_str().unwrap_or_default().to_string();
        Ok(Some((
            way,
            serde_json::from_value(record["movement"].clone())?,
        )))
    }

    fn begin(
        &self,
        way: &str,
        file: String,
        members: Vec<MovingMember>,
    ) -> anyhow::Result<Movement> {
        let movement = Movement {
            id: moving::new_move_id()?,
            file,
            members,
            folder: moving::new_move_id()?,
        };
        write_json(
            &self.dir.join("moves").join(format!("{}.json", movement.id)),
            &json!({"way": way, "movement": movement}),
        )?;
        Ok(movement)
    }

    /// Start a team's move in, each member a move in of its own.
    pub(crate) fn team_in(&self, asked: &TeamActionBeginIn) -> anyhow::Result<Movement> {
        let mut members = Vec::new();
        for agent in &asked.agents {
            let hosted = HostedAgent {
                id: agent.id.clone(),
                name: agent.name.clone(),
                ..Default::default()
            };
            let id = self.new_move("in", &hosted)?;
            members.push(MovingMember {
                id: agent.id.clone(),
                name: agent.name.clone(),
                seal_to: Some(self.recipient(&id)?.seal_to().clone()),
                managed_models: None,
                movement: id,
            });
        }
        self.begin("team-in", asked.file.clone(), members)
    }

    /// Start a team's move out while its members still answer here.
    pub(crate) fn team_out(&self, asked: &TeamActionBeginOut) -> anyhow::Result<Movement> {
        let file = std::fs::read_to_string(self.team_file(&asked.team)?)?;
        let mut members = Vec::new();
        for member in link_agent_spec::parse_team(&file)?.members.values() {
            let dir = self.agent_dir(&member.id)?;
            let agent: HostedAgent = serde_json::from_value(read_json(&dir.join("agent.json"))?)?;
            members.push(MovingMember {
                id: agent.id.clone(),
                name: agent.name.clone(),
                seal_to: None,
                managed_models: None,
                movement: self.new_move("out", &agent)?,
            });
        }
        self.begin("team-out", file, members)
    }

    pub(crate) fn team_file(&self, id: &str) -> anyhow::Result<PathBuf> {
        link_machine::machine::check_id(id)?;
        Ok(self.dir.join("teams").join(format!("{id}.toml")))
    }

    /// Receive a team's stream: each member's own as an agent's move in,
    /// and at the switch, the team's file and shared folder.
    pub(crate) fn take_team(
        &self,
        way: &str,
        movement: &Movement,
        phase: Phase,
        input: &mut impl BufRead,
    ) -> anyhow::Result<Reply> {
        ensure!(way == "team-in", "that move isn't one in");
        let team = link_agent_spec::parse_team(&movement.file)?;
        let staging = self.dir.join("staging/teams").join(&team.id);
        std::fs::create_dir_all(&staging)?;
        gone(&staging.join(MEMBERS))?;
        moving::unpack(input, |value, head| {
            ensure!(
                head.phase == phase && head.move_id == movement.id,
                "the stream is of another move"
            );
            ensure!(value["team"] == movement.file.as_str(), "another team's");
            for removed in &head.removed {
                moving::remove_under(&staging, removed)?;
            }
            Ok(staging.clone())
        })?;
        let mut have = Have::new();
        for member in &movement.members {
            let mut stream = joined(&staging.join(MEMBERS).join(&member.id))?;
            let taken = self.take_one(&member.movement, phase, &mut stream)?;
            have.extend(
                taken
                    .have
                    .into_iter()
                    .map(|(path, hash)| (format!("{MEMBERS}/{}/{path}", member.id), hash)),
            );
        }
        let shared = staging.join(SHARED);
        if phase == Phase::Copy {
            if shared.exists() {
                have.extend(moving::have_of(&shared, SHARED)?);
            }
            return Ok(Reply {
                have,
                ..Reply::default()
            });
        }
        let kept = self.dir.join("teams").join(&team.id);
        gone(&kept)?;
        std::fs::create_dir_all(&kept)?;
        if shared.exists() {
            std::fs::rename(&shared, kept.join("shared"))?;
        }
        gone(&staging)?;
        std::fs::write(self.team_file(&team.id)?, &movement.file)?;
        let mut teams = self.kept_teams()?;
        teams.push(HostedTeam {
            id: team.id.clone(),
            name: team.name.clone(),
            members: movement.members.iter().map(|m| m.id.clone()).collect(),
            owner: None,
            files: None,
        });
        self.put_teams(&teams)?;
        self.switched(&movement.id)?;
        Ok(Reply {
            answers: Some(true),
            attachments_left: self.attachments_left()?,
            ..Reply::default()
        })
    }

    /// Send a team's stream: each member's own as an agent's move out, and
    /// the team's shared folder.
    pub(crate) fn give_team(
        &self,
        way: &str,
        movement: &Movement,
        request: &Request,
    ) -> anyhow::Result<()> {
        ensure!(way == "team-out", "that move isn't one out");
        let phase = request.phase.context("no phase")?;
        moving::check_have(&request.have)?;
        let team = link_agent_spec::parse_team(&movement.file)?;
        let mut tar = tar::Builder::new(std::io::BufWriter::new(std::io::stdout().lock()));
        moving::append_manifest(
            &mut tar,
            &serde_json::to_vec(&json!({
                "format": moving::PROTOCOL.current, "phase": phase, "move": movement.id,
                "team": movement.file, "removed": [],
            }))?,
        )?;
        for member in &movement.members {
            let within = format!("{MEMBERS}/{}/", member.id);
            let have: Have = request
                .have
                .iter()
                .filter_map(|(path, hash)| Some((path.strip_prefix(&within)?.into(), hash.clone())))
                .collect();
            let mut stream = moving::temporary_file()?;
            self.give_one(
                &member.movement,
                phase,
                &have,
                request.seal_to.as_ref(),
                &mut stream,
            )?;
            stream.rewind()?;
            let len = stream.metadata()?.len();
            let mut header = tar::Header::new_gnu();
            header.set_mode(0o600);
            moving::append_file(
                &mut tar,
                &mut header,
                Path::new(&format!("{within}00000000.part")),
                &mut stream,
                len,
                &Default::default(),
                &self.spool(),
            )?;
        }
        let shared = self.dir.join("teams").join(&team.id).join("shared");
        if shared.is_dir() {
            moving::append_folder(
                &mut tar,
                &shared,
                SHARED,
                &request.have,
                None,
                &self.spool(),
            )?;
        }
        moving::append_end(&mut tar)?;
        tar.into_inner()?.flush()?;
        Ok(())
    }

    /// The team is where it went: nothing of it or its members stays.
    /// Repeated, it answers the same.
    pub(crate) fn team_left(&self, way: &str, movement: &Movement) -> anyhow::Result<Reply> {
        ensure!(way == "team-out", "that move isn't one out");
        let team = link_agent_spec::parse_team(&movement.file)?;
        for member in &movement.members {
            gone(&self.agent_dir(&member.id)?)?;
        }
        gone(&self.dir.join("teams").join(&team.id))?;
        let file = self.team_file(&team.id)?;
        if file.exists() {
            std::fs::remove_file(file)?;
        }
        let mut teams = self.kept_teams()?;
        teams.retain(|kept| kept.id != team.id);
        self.put_teams(&teams)?;
        self.switched(&movement.id)?;
        Ok(Reply::default())
    }

    /// Each member's move given up.
    pub(crate) fn abort_team(&self, movement: &Movement) -> anyhow::Result<()> {
        for member in &movement.members {
            self.abort_one(&member.movement)?;
        }
        Ok(())
    }

    pub(crate) fn kept_teams(&self) -> anyhow::Result<Vec<HostedTeam>> {
        Ok(serde_json::from_value(read_json(
            &self.dir.join("teams.json"),
        )?)?)
    }

    fn put_teams(&self, teams: &[HostedTeam]) -> anyhow::Result<()> {
        let teams: Value = serde_json::to_value(teams)?;
        write_json(&self.dir.join("teams.json"), &teams)
    }
}

/// Removes folder `path`, when it's there.
fn gone(path: &Path) -> anyhow::Result<()> {
    match std::fs::remove_dir_all(path) {
        Err(err) if err.kind() != std::io::ErrorKind::NotFound => {
            Err(err).with_context(|| format!("removing {}", path.display()))
        }
        _ => Ok(()),
    }
}

/// A member's stream, its parts in `folder` joined in order.
fn joined(folder: &Path) -> anyhow::Result<std::io::Cursor<Vec<u8>>> {
    let mut parts = std::fs::read_dir(folder)
        .with_context(|| format!("reading {}", folder.display()))?
        .map(|entry| entry.map(|entry| entry.path()))
        .collect::<Result<Vec<_>, _>>()?;
    parts.sort();
    if parts.is_empty() {
        bail!("{} holds no stream", folder.display());
    }
    let mut all = Vec::new();
    for part in parts {
        all.extend(std::fs::read(&part)?);
    }
    Ok(std::io::Cursor::new(all))
}
