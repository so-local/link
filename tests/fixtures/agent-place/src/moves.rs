//! Move state is separate from hosted state. `moves/<move>.json` records
//! direction, agent and recipient; `staging/<id>/` receives a move in.
//! Copy transfers files while the source answers. Switch seals private
//! state, pauses the source and promotes the destination's staging folder.
//!
//! Fixture controls: `refuse.json` refuses entry, `managed-models` advertises
//! managed models, `held.json` supplies messages handed over on leaving, and
//! `attachments-left.json` says how many attachments a switch left behind.

use std::io::{BufRead, Write};

use anyhow::{Context, ensure};
use link_agent_contract::moving::{self, Have, Phase};
use link_agent_place::{self as cloud, HostedAgent, Reply, Request};
use serde_json::{Value, json};

use crate::host::{Host, read_json, size, write_json};

impl Host {
    /// The agent's move `id`, one it started: which way (`in`,
    /// `out`), and whose.
    fn the_move(&self, id: &str) -> anyhow::Result<(String, HostedAgent)> {
        moving::check_move_id(id)?;
        let record = read_json(&self.dir.join("moves").join(format!("{id}.json")))?;
        let agent: HostedAgent = serde_json::from_value(record["agent"].clone())?;
        Ok((record["way"].as_str().unwrap_or_default().into(), agent))
    }

    /// How many attachments a switch says it left behind.
    pub(crate) fn attachments_left(&self) -> anyhow::Result<Option<u64>> {
        let control = self.dir.join("attachments-left.json");
        match control.exists() {
            true => Ok(read_json(&control)?.as_u64()),
            false => Ok(None),
        }
    }

    pub(crate) fn new_move(&self, way: &str, agent: &HostedAgent) -> anyhow::Result<String> {
        let id = moving::new_move_id()?;
        let recipient = (way == "in").then(link_secretive::Recipient::new);
        write_json(
            &self.dir.join("moves").join(format!("{id}.json")),
            &json!({"way": way, "agent": agent,
                "recipient": recipient.map(|r| r.keep().expose().clone())}),
        )?;
        Ok(id)
    }

    pub(crate) fn recipient(&self, id: &str) -> anyhow::Result<link_secretive::Recipient> {
        moving::check_move_id(id)?;
        let record = read_json(&self.dir.join("moves").join(format!("{id}.json")))?;
        let kept = link_secretive::Secret::new(
            record["recipient"]
                .as_str()
                .context("no receiver")?
                .to_owned(),
        );
        link_secretive::Recipient::from_kept(&kept).context("invalid receiver")
    }

    /// Accept an incoming move, reporting staged files and a sealing recipient.
    pub(crate) fn move_in(&self, request: &Request) -> anyhow::Result<Reply> {
        let agent = request.agent.clone().context("no agent")?;
        if let Ok(refused) = read_json(&self.dir.join("refuse.json")) {
            return Ok(Reply {
                refused: Some(serde_json::from_value(refused)?),
                ..Reply::default()
            });
        }
        let staging = self.staging(&agent.id)?;
        let mut have = moving::have_of(&staging.join("files"), "files")?;
        have.extend(moving::have_of(&staging.join("memory"), "memory")?);
        let id = self.new_move("in", &agent)?;
        Ok(Reply {
            seal_to: Some(self.recipient(&id)?.seal_to().clone()),
            managed_models: self.dir.join("managed-models").exists().then_some(true),
            r#move: Some(id),
            have,
            ..Reply::default()
        })
    }

    /// Start an outgoing move while the agent still answers here.
    pub(crate) fn move_out(&self, request: &Request) -> anyhow::Result<Reply> {
        let named = request.agent.clone().context("no agent")?;
        let dir = self.agent_dir(&named.id)?;
        let agent: HostedAgent = serde_json::from_value(read_json(&dir.join("agent.json"))?)
            .context("no such agent here")?;
        Ok(Reply {
            r#move: Some(self.new_move("out", &agent)?),
            size: Some(size(&dir.join("files"))),
            ..Reply::default()
        })
    }

    /// Receive a move's files into staging. Only a sealed switch promotes
    /// the agent to hosted state.
    pub(crate) fn take(
        &self,
        request: &Request,
        input: &mut impl BufRead,
    ) -> anyhow::Result<Reply> {
        let phase = request.phase.context("no phase")?;
        if let Some((way, movement)) = self.team_move(request)? {
            return self.take_team(&way, &movement, phase, input);
        }
        self.take_one(request.r#move.as_deref().context("no move")?, phase, input)
    }

    /// [`Self::take`], of the agent's move `id`.
    pub(crate) fn take_one(
        &self,
        id: &str,
        phase: Phase,
        input: &mut impl BufRead,
    ) -> anyhow::Result<Reply> {
        ensure!(phase != Phase::Files, "a move's stream is copy or switch");
        let (way, agent) = self.the_move(id)?;
        ensure!(way == "in", "that move isn't one in");
        let staging = self.staging(&agent.id)?;
        let mut manifest = Value::Null;
        let input: Box<dyn std::io::Read + '_> = if phase == Phase::Switch {
            Box::new(link_secretive::stream::Receiver::new(
                input,
                &self.recipient(id)?,
                &moving::stream_about(),
            )?)
        } else {
            Box::new(input)
        };
        moving::unpack(input, |value, head| {
            ensure!(head.phase == phase, "the stream isn't the move's {phase:?}");
            ensure!(head.move_id == id, "the stream is of another move");
            ensure!(
                value["agent"]["workload"] == format!("agent:{}", agent.id).as_str(),
                "another agent's"
            );
            if phase == Phase::Switch {
                for folder in ["harness", "connections", "schedule"] {
                    let _ = std::fs::remove_dir_all(staging.join(folder));
                }
                for removed in &head.removed {
                    moving::remove_under(&staging, removed)?;
                }
            }
            manifest = value.clone();
            Ok(staging.clone())
        })?;
        if phase == Phase::Copy {
            let mut have = moving::have_of(&staging.join("files"), "files")?;
            have.extend(moving::have_of(&staging.join("memory"), "memory")?);
            return Ok(Reply {
                have,
                ..Reply::default()
            });
        }
        // The switch: the agent answers here now.
        let dir = self.agent_dir(&agent.id)?;
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.parent().context("no folder")?)?;
        std::fs::rename(&staging, &dir)?;
        write_json(&dir.join("manifest.json"), &manifest)?;
        let hosted = HostedAgent {
            state: Some("running".into()),
            ..agent
        };
        write_json(&dir.join("agent.json"), &serde_json::to_value(&hosted)?)?;
        self.switched(id)?;
        Ok(Reply {
            answers: Some(true),
            machine: Some("agent-place-fixture-1".into()),
            attachments_left: self.attachments_left()?,
            ..Reply::default()
        })
    }

    /// Send changed files. A switch pauses the agent and seals private state
    /// to the destination's recipient; a copy is unsealed.
    pub(crate) fn give(&self, request: &Request) -> anyhow::Result<()> {
        if let Some((way, movement)) = self.team_move(request)? {
            return self.give_team(&way, &movement, request);
        }
        self.give_one(
            request.r#move.as_deref().context("no move")?,
            request.phase.context("no phase")?,
            &request.have,
            request.seal_to.as_ref(),
            &mut std::io::BufWriter::new(std::io::stdout().lock()),
        )
    }

    /// [`Self::give`], of the agent's move `move_id`, written to `out`.
    pub(crate) fn give_one(
        &self,
        move_id: &str,
        phase: Phase,
        have: &Have,
        seal_to: Option<&link_secretive::SealTo>,
        out: &mut dyn Write,
    ) -> anyhow::Result<()> {
        moving::check_have(have)?;
        ensure!(phase != Phase::Files, "a move's stream is copy or switch");
        let (way, agent) = self.the_move(move_id)?;
        ensure!(way == "out", "that move isn't one out");
        let dir = self.agent_dir(&agent.id)?;
        let stored = read_json(&dir.join("manifest.json"))?;
        if phase == Phase::Switch {
            let paused = HostedAgent {
                state: Some("paused".into()),
                ..agent.clone()
            };
            write_json(&dir.join("agent.json"), &serde_json::to_value(&paused)?)?;
        }
        let mut here = moving::have_of(&dir.join("files"), "files")?;
        here.extend(moving::have_of(&dir.join("memory"), "memory")?);
        let removed: Vec<&String> = have.keys().filter(|p| !here.contains_key(*p)).collect();
        let manifest = match phase {
            Phase::Switch => {
                let mut manifest = stored;
                manifest["phase"] = json!("switch");
                manifest["move"] = json!(move_id);
                manifest["removed"] = json!(removed);
                manifest
            }
            _ => json!({
                "format": moving::PROTOCOL.current, "phase": phase, "move": move_id,
                "version": stored["version"], "agent": stored["agent"],
                "harness": stored["harness"],
            }),
        };
        let write = |out: &mut dyn Write| -> anyhow::Result<()> {
            let mut tar = tar::Builder::new(out);
            tar.follow_symlinks(false);
            moving::append_manifest(&mut tar, &serde_json::to_vec(&manifest)?)?;
            for folder in phase.folders() {
                if dir.join(folder).is_dir() {
                    moving::append_folder(
                        &mut tar,
                        &dir.join(folder),
                        folder,
                        have,
                        None,
                        &self.spool(),
                    )?;
                }
            }
            moving::append_end(&mut tar)?;
            tar.into_inner()?.flush()?;
            Ok(())
        };
        if phase == Phase::Switch {
            let to = seal_to.context("no receiver")?;
            let mut sealed = link_secretive::stream::Sender::new(out, to, moving::stream_about())?;
            write(&mut sealed)?;
            sealed.finish()?.flush()?;
        } else {
            write(out)?;
        }
        Ok(())
    }

    /// Finish an outgoing move and hand over messages held during the switch.
    /// Repeated, it answers the same and deletes nothing more.
    pub(crate) fn left(&self, request: &Request) -> anyhow::Result<Reply> {
        if let Some((way, movement)) = self.team_move(request)? {
            return self.team_left(&way, &movement);
        }
        let id = request.r#move.as_deref().context("no move")?;
        let (way, agent) = self.the_move(id)?;
        ensure!(way == "out", "that move isn't one out");
        let record = self.record(id);
        if let Some(reply) = read_json(&record)?.get("left") {
            return Ok(serde_json::from_value(reply.clone())?);
        }
        let mut held: Vec<cloud::Held> = match read_json(&self.dir.join("held.json")) {
            Ok(mut held) => {
                // Each its own ID, as a cloud that hosts agents names it.
                for (n, message) in held.as_array_mut().into_iter().flatten().enumerate() {
                    message["id"] = format!("{id}-{n}").into();
                }
                serde_json::from_value(held)?
            }
            Err(_) => Vec::new(),
        };
        // Each held for the generation this move makes, as a cloud that
        // hosts agents names it, unless the test named another.
        for message in &mut held {
            if message.generation.is_none() {
                message.generation = request.r#move.clone();
            }
        }
        let reply = Reply {
            held,
            ..Reply::default()
        };
        std::fs::remove_dir_all(self.agent_dir(&agent.id)?)?;
        self.switched(id)?;
        let mut ended = read_json(&record)?;
        ended["left"] = serde_json::to_value(&reply)?;
        write_json(&record, &ended)?;
        let _ = std::fs::remove_file(self.dir.join("held.json"));
        Ok(reply)
    }

    /// What's noted of move `id`.
    pub(crate) fn record(&self, id: &str) -> std::path::PathBuf {
        self.dir.join("moves").join(format!("{id}.json"))
    }

    /// Notes that move `id`, an agent's or a team's, switched: it answers at
    /// the end it was going to.
    pub(crate) fn switched(&self, id: &str) -> anyhow::Result<()> {
        let mut record = read_json(&self.record(id))?;
        record["switched"] = json!(true);
        write_json(&self.record(id), &record)
    }

    /// Discard incoming staging, or resume the source of an outgoing move,
    /// unless the move switched already. Repeated, it answers the same.
    pub(crate) fn abort(&self, request: &Request) -> anyhow::Result<cloud::Ended> {
        let team = self.team_move(request)?;
        let id = request.r#move.as_deref().context("no move")?;
        moving::check_move_id(id)?;
        if read_json(&self.record(id))?["switched"] == true {
            return Ok(cloud::Ended::Switched(cloud::EndedSwitched {
                machine: "agent-place-fixture-1".into(),
            }));
        }
        match team {
            Some((_, movement)) => self.abort_team(&movement)?,
            None => self.abort_one(id)?,
        }
        Ok(cloud::Ended::Undone(cloud::EndedUndone {}))
    }

    /// [`Self::abort`], of the agent's move `id`.
    pub(crate) fn abort_one(&self, id: &str) -> anyhow::Result<()> {
        let (way, agent) = self.the_move(id)?;
        match way.as_str() {
            "in" => {
                let staging = self.staging(&agent.id)?;
                if staging.exists() {
                    std::fs::remove_dir_all(staging)?;
                }
            }
            _ => {
                let dir = self.agent_dir(&agent.id)?;
                if dir.join("agent.json").exists() {
                    let running = HostedAgent {
                        state: Some("running".into()),
                        ..agent
                    };
                    write_json(&dir.join("agent.json"), &serde_json::to_value(&running)?)?;
                }
            }
        }
        Ok(())
    }
}
