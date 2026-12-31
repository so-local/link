//! `agent-call`, by the action it carries. `agent.agent.list` answers the
//! agents kept here; `agent.chat.send` echoes `you said: <text>` in two
//! UTF-8-safe pieces, then the whole answer, as its events;
//! `agent.agent.connect` records the connection in `connected.json`;
//! `agent.agent.show` and storage's file actions reach the agent's
//! folders ([`crate::files`]); `agent.team.list` and `agent.team.show`
//! answer the teams `agent-team` keeps here (`teams.json` and each
//! `teams/<id>.toml`), and a chat naming a team is answered as an agent's
//! is. `answer-<action>.json` supplies a typed result for another action,
//! which completes with nothing when no answer was supplied. `calls.jsonl` records
//! each call, and `chats.jsonl` each chat's agent (or team and member),
//! thread and text.
//!
//! Fixture controls: `unsent-<action>` refuses that action before it's
//! sent, as one the account's API doesn't take; `silent-agent-list`
//! fails the list; `chat-steered` answers with nothing, as a message that
//! joined a running turn; `chat-refused` refuses a chat with its text;
//! `chat-later`, holding a count, refuses that many chats for now, each
//! with a `retry_at` a second on, kept in `chat-later-at`, taking nothing,
//! and fails a chat sent again before that time; `chat-stalls` publishes
//! `chat.pid` after flushing the first event, then waits so tests can
//! exercise cancellation.

use std::io::Write;

use anyhow::{Context, ensure};
use link_actions::call::Outcome;
use link_agent_place::{
    Called, CalledEnded, CalledEvent, CalledLater, CalledUnsent, HostedAgent, Request,
};
use serde_json::{Value, json};

use crate::host::{Host, read_json, write_json};

impl Host {
    /// `agent-call`: its events, as JSON lines, then how it ended.
    pub(crate) fn call(&self, request: &Request) -> anyhow::Result<()> {
        let call = request.call.as_ref().context("no call")?;
        let mut calls = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(self.dir.join("calls.jsonl"))?;
        writeln!(calls, "{}", serde_json::to_string(call)?)?;
        if self.dir.join(format!("unsent-{}", call.action)).exists() {
            return print(&Called::Unsent(CalledUnsent {
                why: format!("{} isn't offered on the REST API", call.action),
            }));
        }
        let outcome = match call.action.as_str() {
            "agent.agent.list" if self.dir.join("silent-agent-list").exists() => Outcome::Failed {
                reason: "the fixture was told not to list".into(),
            },
            "agent.agent.list" => Outcome::Completed {
                output: self.listed()?,
            },
            "agent.chat.send" => return self.chat(&call.args),
            "agent.team.list" => Outcome::Completed {
                output: self.teams_listed()?,
            },
            "agent.team.show" => Outcome::Completed {
                output: self.team_shown(&call.args)?,
            },
            "agent.agent.show" => self.shown(&call.args)?,
            "storage.file.list" | "storage.file.read" | "storage.file.write" => {
                self.file(&call.action, &call.args)?
            }
            "agent.chat.create" => Outcome::Completed {
                output: self.created(&call.args)?,
            },
            "agent.chat.list" => Outcome::Completed {
                output: json!({"chats": self.chats()?}),
            },
            "agent.agent.connect" => {
                let agent = self.agent_of(&call.args)?;
                write_json(
                    &self.dir.join("connected.json"),
                    &json!({"agent": agent, "connection": call.args["connection"], "secret": call.args["secret"]}),
                )?;
                Outcome::Completed {
                    output: json!({"blocks": [], "exit": 0}),
                }
            }
            _ => {
                let path = self.dir.join(format!("answer-{}.json", call.action));
                let output = match std::fs::read(&path) {
                    Ok(bytes) => serde_json::from_slice(&bytes)
                        .with_context(|| format!("reading {}", path.display()))?,
                    Err(err) if err.kind() == std::io::ErrorKind::NotFound => Value::Null,
                    Err(err) => {
                        return Err(err).with_context(|| format!("reading {}", path.display()));
                    }
                };
                Outcome::Completed { output }
            }
        };
        print(&ended(outcome))
    }

    /// The chats created here, as `agent.chat.list` answers them.
    fn chats(&self) -> anyhow::Result<Vec<Value>> {
        match std::fs::read(self.dir.join("chats.json")) {
            Ok(bytes) => Ok(serde_json::from_slice(&bytes)?),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
            Err(err) => Err(err.into()),
        }
    }

    /// A new chat, as `agent.chat.create` answers it: its ID the next of
    /// those made here.
    fn created(&self, args: &Value) -> anyhow::Result<Value> {
        let mut chats = self.chats()?;
        let mut chat =
            json!({"id": format!("chat:{:0>12}", chats.len() + 1), "made": "2026-11-29T09:00:00Z"});
        if let Some(title) = args["title"].as_str() {
            chat["title"] = title.into();
        }
        chats.push(chat.clone());
        write_json(&self.dir.join("chats.json"), &json!(chats))?;
        chat["messages"] = json!([]);
        Ok(chat)
    }

    /// The agents kept here, as `agent.agent.list` answers them.
    fn listed(&self) -> anyhow::Result<Value> {
        let mut agents = Vec::new();
        for entry in std::fs::read_dir(self.dir.join("agents"))
            .into_iter()
            .flatten()
            .flatten()
        {
            let Ok(agent) = read_json(&entry.path().join("agent.json")) else {
                continue;
            };
            let agent: HostedAgent = serde_json::from_value(agent)?;
            let mut entry = json!({"name": agent.name, "workload": format!("agent:{}", agent.id)});
            if let Some(state) = agent.state {
                entry["state"] = state.into();
            }
            agents.push(entry);
        }
        Ok(json!({"agents": agents, "answered": [], "unreached": []}))
    }

    /// The agent a call's arguments name, `agent:<id>`, bare, kept here.
    pub(crate) fn agent_of(&self, args: &Value) -> anyhow::Result<String> {
        let id = args["agent"]
            .as_str()
            .and_then(|written| written.strip_prefix("agent:"))
            .context("the call names no agent")?
            .to_string();
        ensure!(self.agent_dir(&id)?.is_dir(), "no agent {id} here");
        Ok(id)
    }

    /// `agent.chat.send`: the answer in pieces, then whole, as its events.
    #[expect(
        clippy::disallowed_methods,
        reason = "a fake host that stalls on purpose"
    )]
    fn chat(&self, args: &Value) -> anyhow::Result<()> {
        let agent = match args["team"].as_str() {
            Some(team) => format!("{team}/{}", args["member"].as_str().unwrap_or("lead")),
            None => self.agent_of(args)?,
        };
        let thread = args["chat"].as_str().context("no chat")?;
        link_connection_contract::check_chat(thread)?;
        let text = args["message"].as_str().context("no message")?;
        if let Some(line) = self.later()? {
            return print(&line);
        }
        let mut chats = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(self.dir.join("chats.jsonl"))?;
        writeln!(
            chats,
            "{}",
            json!({"agent": agent, "thread": thread, "text": text})
        )?;
        let answered = |answer: &str| {
            Called::Event(CalledEvent {
                event: json!({"kind": "answered", "chat": thread, "answer": answer, "held": []}),
            })
        };
        let completed = ended(Outcome::Completed {
            output: Value::Null,
        });
        let lines = if self.dir.join("chat-steered").exists() {
            vec![answered(""), completed]
        } else if let Ok(refused) = std::fs::read_to_string(self.dir.join("chat-refused")) {
            vec![ended(Outcome::Refused {
                reason: refused.trim().to_string(),
            })]
        } else {
            let answer = format!("you said: {text}");
            let mut half = answer.len() / 2;
            while !answer.is_char_boundary(half) {
                half -= 1;
            }
            let (first, rest) = answer.split_at(half);
            let piece = |text: &str| {
                Called::Event(CalledEvent {
                    event: json!({"kind": "text", "text": text}),
                })
            };
            vec![piece(first), piece(rest), answered(&answer), completed]
        };
        for line in lines {
            print(&line)?;
            if self.dir.join("chat-stalls").exists() {
                std::fs::write(self.dir.join("chat.pid"), std::process::id().to_string())?;
                std::thread::sleep(std::time::Duration::from_secs(600));
            }
        }
        Ok(())
    }
}

impl Host {
    /// Each team kept here, by its ID, parsed from its file.
    fn teams(&self) -> anyhow::Result<Vec<link_agent_spec::Team>> {
        let listed: Vec<link_agent_place::teams::HostedTeam> =
            serde_json::from_value(read_json(&self.dir.join("teams.json"))?)?;
        listed
            .iter()
            .map(|team| {
                link_machine::machine::check_id(&team.id)?;
                let file = std::fs::read_to_string(
                    self.dir.join("teams").join(format!("{}.toml", team.id)),
                )?;
                link_agent_spec::parse_team(&file)
            })
            .collect()
    }

    /// `agent.team.list`: the teams kept here, as a cloud lists its own.
    fn teams_listed(&self) -> anyhow::Result<Value> {
        let teams: Vec<Value> = self
            .teams()?
            .iter()
            .map(|team| {
                let members: Vec<Value> = team
                    .members
                    .iter()
                    .map(|(name, m)| {
                        json!({"name": name, "workload": format!("agent:{}", m.id),
                        "running": true, "write": m.write, "read": m.read})
                    })
                    .collect();
                json!({"name": team.name, "resource": format!("group:{}", team.id),
                    "lead": team.lead, "members": members})
            })
            .collect();
        Ok(json!({ "teams": teams }))
    }

    /// `agent.team.show`: the team the call names, `group:<id>`, kept here.
    fn team_shown(&self, args: &Value) -> anyhow::Result<Value> {
        let id = args["team"]
            .as_str()
            .and_then(|team| team.strip_prefix("group:"))
            .context("the call names no team by its ID")?;
        let team = self
            .teams()?
            .into_iter()
            .find(|team| team.id == id)
            .context("no such team here")?;
        let members: Vec<Value> = team
            .members
            .iter()
            .map(|(name, m)| json!({"name": name, "workload": format!("agent:{}", m.id), "joined": true}))
            .collect();
        Ok(
            json!({"name": team.name, "resource": format!("group:{}", team.id), "version": 1,
            "lead": team.lead, "members": members}),
        )
    }

    /// A chat's end before anything is taken, by `chat-later`: refused for
    /// now while its count lasts, or failed when sent again before the
    /// time the last refusal said; none otherwise.
    fn later(&self) -> anyhow::Result<Option<Called>> {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_secs();
        let at = self.dir.join("chat-later-at");
        if let Ok(said) = std::fs::read_to_string(&at)
            && now < said.trim().parse::<u64>()?
        {
            return Ok(Some(ended(Outcome::Failed {
                reason: format!("sent again at {now}, before {}", said.trim()),
            })));
        }
        let count = self.dir.join("chat-later");
        let Ok(left) = std::fs::read_to_string(&count) else {
            return Ok(None);
        };
        let left: u32 = left.trim().parse()?;
        if left == 0 {
            return Ok(None);
        }
        std::fs::write(&count, (left - 1).to_string())?;
        let retry_at = now + 1;
        std::fs::write(&at, retry_at.to_string())?;
        Ok(Some(Called::Later(CalledLater {
            why: "it's moving".into(),
            retry_at,
        })))
    }
}

fn ended(outcome: Outcome<Value>) -> Called {
    Called::Ended(CalledEnded {
        outcome: serde_json::to_value(outcome).unwrap_or_default(),
    })
}

fn print(line: &Called) -> anyhow::Result<()> {
    let mut out = std::io::stdout().lock();
    writeln!(out, "{}", serde_json::to_string(line)?)?;
    out.flush()?;
    Ok(())
}
