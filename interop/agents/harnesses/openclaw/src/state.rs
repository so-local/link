//! OpenClaw's agent state, for the hub's ASP ([`link_harness_hub::Store`]):
//! who it is and what it remembers, as [`crate::identity`] reads and
//! writes them in its workspace, and the MCP servers its owner added. Its sessions the hub replays through
//! `openclaw acp`'s own `session/list` and `session/load`; none come in,
//! as OpenClaw keeps them behind its gateway, which takes no conversation
//! from outside its own runs. Its settings are Link's.

use anyhow::Context;
use std::path::PathBuf;

use link_harness_contract::asp::acp::schema::v1::McpServer;
use link_harness_contract::asp::methods::{Imported, NotTaken};
use link_harness_contract::asp::{AgentState, Kind, State};
use link_harness_contract::harness::home_files;
use link_harness_contract::harness::identity::{self, Identity};
use link_harness_contract::harness::transcript::or_left;
use serde_json::{Value, json};

/// The kinds it gives and takes.
const KINDS: [Kind; 3] = [Kind::Instructions, Kind::Skills, Kind::Memory];

/// The kinds it gives besides: the MCP servers its owner added, which
/// nothing gives it, as Link's tools reach it from its spec.
const GIVEN: [Kind; 2] = [Kind::Tools, Kind::Schedules];

/// OpenClaw in `home`, the user's.
pub struct OpenClaw {
    pub home: PathBuf,
}

/// What its hub gives and takes, as its contract says: its store's
/// kinds, and its sessions given too, replayed through `openclaw acp`'s
/// own list and load.
pub fn kinds() -> AgentState {
    AgentState {
        export: [Kind::Sessions]
            .into_iter()
            .chain(KINDS)
            .chain(GIVEN)
            .collect(),
        import: [Kind::Sessions].into_iter().chain(KINDS).collect(),
    }
}

impl OpenClaw {
    /// The MCP servers its owner added to `openclaw.json`, as ACP
    /// describes them: those Link added, in `link-tools.json`, left out.
    fn tools(&self) -> anyhow::Result<Vec<McpServer>> {
        let prefix = self.home.join(".openclaw");
        let links = link_harness_contract::harness::tools_added(
            &prefix.join(crate::configuring::TOOLS_RECORD),
        );
        let file = prefix.join("openclaw.json");
        let Some(text) = home_files::read_through(&file)
            .and_then(|bytes| bytes.map(home_files::text).transpose())
            .with_context(|| format!("reading {}", file.display()))?
        else {
            return Ok(Vec::new());
        };
        let config = crate::json5::parse(&text).context("reading openclaw.json")?;
        let Some(servers) = config["mcp"]["servers"].as_object() else {
            return Ok(Vec::new());
        };
        Ok(servers
            .iter()
            .filter(|(name, _)| !links.contains(name))
            .filter_map(|(name, server)| serde_json::from_value(described(name, server)?).ok())
            .collect())
    }
}

/// OpenClaw's server `server` as ACP describes it: over HTTP when it has
/// a `url`, else a command.
fn described(name: &str, server: &Value) -> Option<Value> {
    let pairs = |map: &Value| -> Vec<Value> {
        map.as_object()
            .into_iter()
            .flatten()
            .filter_map(|(k, v)| Some(json!({"name": k, "value": v.as_str()?})))
            .collect()
    };
    if let Some(url) = server["url"].as_str() {
        return Some(json!({"type": "http", "name": name, "url": url,
            "headers": pairs(&server["headers"])}));
    }
    Some(json!({"name": name, "command": server["command"].as_str()?,
        "args": server["args"].as_array().cloned().unwrap_or_default(),
        "env": pairs(&server["env"])}))
}

impl link_harness_hub::Store for OpenClaw {
    fn kinds(&self) -> AgentState {
        AgentState {
            export: [Kind::Sessions]
                .into_iter()
                .chain(KINDS)
                .chain(GIVEN)
                .collect(),
            import: KINDS.to_vec(),
        }
    }

    fn export(&self, kinds: &[Kind]) -> anyhow::Result<State> {
        let mut sessions = Vec::new();
        let state = self.export_each(kinds, &mut |session| sessions.push(session))?;
        Ok(State {
            sessions: kinds.contains(&Kind::Sessions).then_some(sessions),
            ..state
        })
    }

    fn export_each(
        &self,
        kinds: &[Kind],
        each: &mut dyn FnMut(link_harness_contract::asp::forms::Session),
    ) -> anyhow::Result<State> {
        let mut state = crate::identity::export(&self.home)?;
        let asked = |kind| kinds.contains(&kind);
        if !asked(Kind::Instructions) {
            state.instructions = None;
        }
        if !asked(Kind::Skills) {
            state.skills = None;
        }
        if !asked(Kind::Memory) {
            state.memory = None;
        }
        if asked(Kind::Tools) {
            // As below: settings OpenClaw can't read either keep no agent in it.
            let settings = self.home.join(".openclaw/openclaw.json");
            state.tools = or_left(
                self.tools(),
                Kind::Tools,
                settings.display(),
                &mut state.omissions,
            );
        }
        if asked(Kind::Schedules) {
            // An unreadable schedule file never keeps the rest of the agent
            // from leaving: the schedules are named not-carried, with the
            // file's path, and the export goes on.
            let jobs = self.home.join(".openclaw").join(crate::schedules::JOBS);
            state.schedules = or_left(
                crate::schedules::export(&self.home),
                Kind::Schedules,
                jobs.display(),
                &mut state.omissions,
            );
        }
        if asked(Kind::Sessions) {
            (state.omissions).extend(crate::native::export_each(&self.home, each)?);
        }
        Ok(state)
    }

    fn import(&self, state: State) -> anyhow::Result<Imported> {
        let mut imported = Imported::default();
        if state.schedules.is_some() {
            imported.not_taken.push(NotTaken {
                kind: Kind::Schedules,
                reason: "Link owns portable schedules; native cron is never written on import"
                    .into(),
            });
        }
        let workspace = self.home.join(".openclaw/workspace");
        if let Some(text) = &state.instructions {
            // The persona and owner in `SOUL.md`, the rest in `AGENTS.md`,
            // as `configure` writes the spec's.
            let who = Identity::of_agents_md(text);
            if let Some(soul) = who.who() {
                identity::write_outside(&workspace.join("SOUL.md"), &soul)?;
            }
            if let Some(standing) = &who.standing {
                identity::write_outside(&workspace.join("AGENTS.md"), standing)?;
            }
            imported.taken.push(Kind::Instructions);
        }
        if let Some(skills) = &state.skills {
            for skill in skills {
                identity::write_skill(&workspace.join("skills"), skill)?;
            }
            imported.taken.push(Kind::Skills);
        }
        if let Some(notes) = &state.memory {
            crate::identity::remember(&self.home, notes)?;
            imported.taken.push(Kind::Memory);
        }
        let not_taken = [
            (
                Kind::Sessions,
                state.sessions.is_some(),
                "OpenClaw keeps conversations behind its gateway, which takes none from elsewhere",
            ),
            (
                Kind::Tools,
                state.tools.is_some(),
                "OpenClaw's own MCP servers aren't carried yet",
            ),
            (
                Kind::Settings,
                state.settings.is_some(),
                "OpenClaw takes its settings from Link's",
            ),
        ];
        for (kind, given, reason) in not_taken {
            if given {
                imported.not_taken.push(NotTaken {
                    kind,
                    reason: reason.into(),
                });
            }
        }
        Ok(imported)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use link_harness_contract::asp;
    use link_harness_hub::Store;

    /// The servers its owner added go out as its tools; Link's own don't.
    #[test]
    fn its_owner_s_servers_are_its_tools() {
        let home = link_test_kit::TempDir::new("openclaw-tools");
        let prefix = home.join(".openclaw");
        std::fs::create_dir_all(&prefix).unwrap();
        let config = json!({"mcp": {"servers": {
            "gmail": {"command": "gmail-mcp", "args": ["--read"], "env": {"GMAIL_USER": "maya"}},
            "memory": {"url": "http://127.0.0.1:9/mcp", "transport": "streamable-http"}
        }}});
        std::fs::write(prefix.join("openclaw.json"), config.to_string()).unwrap();
        std::fs::write(
            prefix.join(crate::configuring::TOOLS_RECORD),
            r#"{"tools":["memory"],"schema":1}"#,
        )
        .unwrap();
        let openclaw = OpenClaw {
            home: home.to_path_buf(),
        };
        let tools = openclaw.export(&[Kind::Tools]).unwrap().tools.unwrap();
        let wire = serde_json::to_value(&tools).unwrap();
        assert_eq!(
            wire,
            json!([{"name": "gmail", "command": "gmail-mcp", "args": ["--read"],
                "env": [{"name": "GMAIL_USER", "value": "maya"}]}])
        );
        assert!(openclaw.export(&[Kind::Skills]).unwrap().tools.is_none());
    }

    /// Settings cut short leave its tools behind, named, and nothing else.
    #[test]
    fn unreadable_settings_keep_no_agent_from_leaving() {
        let home = link_test_kit::TempDir::new("openclaw-cut-settings");
        let prefix = home.join(".openclaw");
        std::fs::create_dir_all(prefix.join("workspace")).unwrap();
        std::fs::write(prefix.join("workspace/SOUL.md"), "A careful voice.\n").unwrap();
        std::fs::write(prefix.join("openclaw.json"), r#"{"mcp": {"serv"#).unwrap();
        let openclaw = OpenClaw {
            home: home.to_path_buf(),
        };
        let kinds = [Kind::Instructions, Kind::Tools, Kind::Schedules];
        let state = openclaw.export(&kinds).unwrap();
        assert!(state.instructions.is_some() && state.tools.is_none());
        let left = (state.omissions.iter()).find(|left| left.kind == Kind::Tools);
        let why = &left.unwrap().reason;
        assert!(why.contains("openclaw.json stays where it is"), "{why}");
    }

    #[test]
    fn who_it_is_comes_in_where_configure_writes_the_spec_s() {
        let home = link_test_kit::TempDir::new("openclaw-state");
        let openclaw = OpenClaw {
            home: home.to_path_buf(),
        };
        let workspace = home.join(".openclaw/workspace");
        std::fs::create_dir_all(&workspace).unwrap();
        let soul = identity::with_block("Old voice.\n", Some("From Link."));
        std::fs::write(workspace.join("SOUL.md"), soul).unwrap();
        let who = Identity {
            persona: Some("A careful voice.".into()),
            standing: Some("Answer briefly.".into()),
            ..Identity::default()
        };
        let skill = asp::forms::Skill {
            name: "notes".into(),
            files: [(
                "SKILL.md".to_string(),
                "---\nname: notes\ndescription: Keeps notes.\n---\n# Notes\n".to_string(),
            )]
            .into(),
        };
        let state = State {
            instructions: who.all(),
            skills: Some(vec![skill]),
            sessions: Some(Vec::new()),
            ..State::default()
        };
        let imported = openclaw.import(state).unwrap();
        assert_eq!(imported.taken, [Kind::Instructions, Kind::Skills]);
        assert_eq!(imported.not_taken[0].kind, Kind::Sessions);
        let soul = std::fs::read_to_string(workspace.join("SOUL.md")).unwrap();
        assert!(
            soul.contains("A careful voice.") && soul.contains("From Link."),
            "{soul}"
        );
        assert!(!soul.contains("Old voice."), "{soul}");
        let agents = std::fs::read_to_string(workspace.join("AGENTS.md")).unwrap();
        assert!(agents.contains("Answer briefly."), "{agents}");

        let out = openclaw.export(&KINDS).unwrap();
        let back = Identity::of_agents_md(&out.instructions.unwrap());
        assert_eq!(back.persona, who.persona);
        assert_eq!(back.standing, who.standing);
        assert_eq!(out.skills.unwrap()[0].name, "notes");
        assert_eq!(
            openclaw.export(&[Kind::Skills]).unwrap().kinds(),
            [Kind::Skills]
        );
    }

    /// An unreadable schedule file doesn't stop the rest of the agent from
    /// leaving: the export names the schedules not-carried, with the file's
    /// path, and still carries what it can read.
    #[test]
    fn an_unreadable_schedule_file_doesnt_stop_the_export() {
        let home = link_test_kit::TempDir::new("openclaw-schedules-unreadable");
        let prefix = home.join(".openclaw");
        let workspace = prefix.join("workspace");
        std::fs::create_dir_all(&workspace).unwrap();
        std::fs::write(
            workspace.join("SOUL.md"),
            identity::with_block("A careful voice.\n", None),
        )
        .unwrap();
        // A jobs file Link can't read: a store version it doesn't support.
        std::fs::create_dir_all(prefix.join("cron")).unwrap();
        std::fs::write(prefix.join("cron/jobs.json"), r#"{"version":2,"jobs":[]}"#).unwrap();
        let openclaw = OpenClaw {
            home: home.to_path_buf(),
        };
        let state = openclaw
            .export(&[Kind::Instructions, Kind::Schedules])
            .expect("an unreadable schedule file doesn't fail the whole export");
        assert!(
            state.schedules.is_none(),
            "the unreadable schedules aren't carried"
        );
        assert!(
            state.instructions.is_some(),
            "the rest of the agent still comes"
        );
        let omitted: Vec<&str> = state
            .omissions
            .iter()
            .filter(|o| o.kind == Kind::Schedules)
            .map(|o| o.reason.as_str())
            .collect();
        assert_eq!(
            omitted.len(),
            1,
            "the schedules are named not-carried: {:?}",
            state.omissions
        );
        assert!(
            omitted[0].contains("cron/jobs.json"),
            "names the file's path: {}",
            omitted[0]
        );
    }
}
