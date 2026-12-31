//! Hermes's agent state, for the hub's ASP ([`link_harness_hub::Store`]):
//! its sessions through its own storage interface (`sessions.py`, run by its
//! Python), who it is and what it remembers as [`crate::identity`] reads
//! and writes them, and the MCP servers its owner added to its
//! `config.yaml`. Its settings are Link's, which `configure` writes.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::LazyLock;

use link_format::WithinExt;
use link_harness_contract::asp::acp::schema::v1::{McpServer, SessionId};
use link_harness_contract::asp::methods::{Imported, NotTaken};
use link_harness_contract::asp::{AgentState, Kind, State};
use link_harness_contract::harness::{home_files, identity, transcript::or_left};
use serde_json::{Value, json};
use serde_norway::Value as Yaml;
mod sessions;
pub(crate) use sessions::saved_imports;

/// What every install of Hermes has (`state/defaults.toml`).
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Defaults {
    plugins: Vec<String>,
}

static DEFAULTS: LazyLock<Defaults> = LazyLock::new(|| {
    toml::from_str(include_str!("state/defaults.toml")).expect("defaults.toml is checked in")
});

/// Where, in the user's home, Link archives the sessions it imported.
const IMPORTS: &str = ".hermes/link-imports.json";

/// The kinds it gives and takes: all but settings.
const KINDS: [Kind; 5] = [
    Kind::Sessions,
    Kind::Instructions,
    Kind::Skills,
    Kind::Tools,
    Kind::Memory,
];

/// Hermes in `home` (the user's), its sessions working in `cwd`.
pub struct Hermes {
    pub home: PathBuf,
    pub programs: PathBuf,
    pub cwd: String,
}

/// What it gives and takes, as its contract says and its hub
/// advertises.
pub fn kinds() -> AgentState {
    AgentState {
        export: KINDS.into_iter().chain([Kind::Schedules]).collect(),
        import: KINDS.to_vec(),
    }
}

pub fn content() -> Vec<link_harness_contract::harness::switching::SessionContent> {
    use link_harness_contract::harness::switching::SessionContent;
    vec![SessionContent::Tools, SessionContent::Images]
}

impl link_harness_hub::Store for Hermes {
    fn kinds(&self) -> AgentState {
        kinds()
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
        let asked = |kind| kinds.contains(&kind);
        let shipped = match asked(Kind::Skills) {
            true => self.shipped()?,
            false => BTreeSet::new(),
        };
        let mut state = crate::identity::export(&self.home, &shipped)?;
        state.omissions.retain(|omitted| asked(omitted.kind));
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
            let what = "What config.yaml sets of its tools";
            let left = &mut state.omissions;
            if let Some((tools, omitted)) = or_left(self.tools(), Kind::Tools, what, left) {
                state.tools = Some(tools);
                state.omissions.extend(omitted);
            }
        }
        if asked(Kind::Sessions) {
            let archive = self.archive()?;
            self.each_session(|session| {
                let what = format!(
                    "Conversation {}",
                    session["id"].as_str().unwrap_or("unnamed")
                );
                let read = serde_json::from_value::<sessions::Exported>(session);
                let read = read.map_err(anyhow::Error::from);
                let left = &mut state.omissions;
                let Some(native) = or_left(read, Kind::Sessions, what, left) else {
                    return;
                };
                if let Some(saved) = archive.get(&native.id) {
                    if let Some(restored) = saved.restore(&native) {
                        each(restored);
                        return;
                    }
                    // Native history diverged: keep both complete branches.
                    let mut old = saved.session.clone();
                    old.session_id = SessionId::new(format!("{}~imported", native.id));
                    each(old);
                }
                each(sessions::exported(&native));
            })?;
        }
        if asked(Kind::Schedules) {
            // An unreadable schedule file never keeps the rest of the agent
            // from leaving: the schedules are named not-carried, with the
            // file's path, and the export goes on.
            let jobs = self.home.join(".hermes").join(crate::schedules::JOBS);
            state.schedules = or_left(
                crate::schedules::export(&self.home),
                Kind::Schedules,
                jobs.display(),
                &mut state.omissions,
            );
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
        let mut contract = link_harness_contract::harness::Contract::new(true);
        contract.session_content = content();
        let omitted = contract.session_omissions(&state);
        if !omitted.is_empty() {
            imported.not_taken.push(NotTaken {
                kind: Kind::Sessions,
                reason: format!(
                    "{} stay in the portable archive and are not used in native context",
                    omitted
                        .into_iter()
                        .map(|kind| kind.words())
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
            });
        }
        if state.settings.as_ref().is_some_and(|s| !s.is_empty()) {
            imported.not_taken.push(NotTaken {
                kind: Kind::Settings,
                reason: "Hermes takes its settings from Link's".into(),
            });
        }
        if let Some(text) = &state.instructions {
            identity::write_outside(&self.home.join(".hermes/SOUL.md"), text)?;
            imported.taken.push(Kind::Instructions);
        }
        if let Some(skills) = &state.skills {
            let root = self.home.join(".hermes/skills");
            for skill in skills {
                self.write_skill(&root, skill)?;
            }
            imported.taken.push(Kind::Skills);
        }
        if let Some(servers) = &state.tools {
            self.take_tools(servers)?;
            imported.taken.push(Kind::Tools);
        }
        if let Some(notes) = &state.memory {
            crate::identity::remember(&self.home, notes)?;
            imported.taken.push(Kind::Memory);
        }
        if let Some(sessions) = &state.sessions {
            let projected: Vec<_> = sessions.iter().map(sessions::projected).collect();
            let asked: Vec<Value> = sessions
                .iter()
                .zip(&projected)
                .map(|(session, messages)| {
                    json!({"id": session.session_id.0, "title": session.title,
                    "cwd": self.cwd, "messages": messages, "portable": session})
                })
                .collect();
            let Made {
                taken: made,
                refused,
            } = self.import_sessions(&asked)?;
            for (id, why) in refused {
                imported.not_taken.push(NotTaken {
                    kind: Kind::Sessions,
                    reason: format!("Hermes refused conversation {id}: {why}"),
                });
            }
            let mut archive = self.archive()?;
            for (session, projected) in sessions.iter().zip(projected) {
                if let Some(id) = made.get(&*session.session_id.0) {
                    archive.insert(
                        id.clone(),
                        sessions::Archive {
                            session: session.clone(),
                            projected,
                        },
                    );
                }
            }
            home_files::write_in(
                &self.home,
                &self.home.join(IMPORTS),
                &link_files::saved::print_json(&sessions::Imports { sessions: archive })?,
            )?;
            imported.sessions = made
                .into_iter()
                .map(|(old, new)| (SessionId::new(old), SessionId::new(new)))
                .collect();
            imported.taken.push(Kind::Sessions);
        }
        Ok(imported)
    }
}

/// What `sessions.py import` prints: each session Hermes made, by the
/// thread it was asked for, and why it refused any other.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Made {
    taken: BTreeMap<String, String>,
    refused: BTreeMap<String, String>,
}

impl Hermes {
    fn archive(&self) -> anyhow::Result<BTreeMap<String, sessions::Archive>> {
        let file = self.home.join(IMPORTS);
        match home_files::read_in(&self.home, &file)? {
            Some(bytes) => Ok(link_files::saved::parse_json::<sessions::Imports>(&bytes)
                .within("reading Hermes's portable session archive")?
                .sessions),
            None => Ok(BTreeMap::new()),
        }
    }

    /// What Hermes made of the sessions `asked`. Its scripts run by Hermes's own Python, with its
    /// packages, in its code: Hermes's launcher (`.hermes/bin/hermes`) runs a module of its code
    /// with them (`--run-module`), and its package manager's
    /// `pm._venv_entry` runs code given to it (`-c`) within that: there is
    /// no Python of Hermes's to run directly, its packages being in an
    /// environment its launcher picks as it starts.
    fn import_sessions(&self, asked: &[Value]) -> anyhow::Result<Made> {
        let made = self.sessions("import", &serde_json::to_vec(asked)?)?;
        serde_json::from_slice(&made).within("reading the sessions Hermes made")
    }

    fn sessions(&self, command: &str, input: &[u8]) -> anyhow::Result<Vec<u8>> {
        self.python(include_str!("sessions.py"), &[command], input)
            .within(format!("Hermes's sessions {command}"))
    }

    /// Gives `each` of Hermes's sessions as its Python prints it.
    fn each_session(&self, each: impl FnMut(Value)) -> anyhow::Result<()> {
        struct Each<F>(F);
        impl<'de, F: FnMut(Value)> serde::de::Visitor<'de> for Each<F> {
            type Value = ();
            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("Hermes's sessions")
            }
            fn visit_seq<A: serde::de::SeqAccess<'de>>(
                mut self,
                mut all: A,
            ) -> Result<(), A::Error> {
                while let Some(session) = all.next_element()? {
                    (self.0)(session);
                }
                Ok(())
            }
        }
        let read = |printed: std::process::ChildStdout| {
            use serde::Deserializer as _;
            let printed = std::io::BufReader::new(printed);
            let mut sessions = serde_json::Deserializer::from_reader(printed);
            sessions.deserialize_seq(Each(each))?;
            Ok(sessions.end()?)
        };
        self.python_read(include_str!("sessions.py"), &["export"], b"", read)
            .within("reading Hermes's sessions")
    }

    /// `script` run with `args` by Hermes's own Python, as
    /// [`Self::import_sessions`] says, `input` on its stdin: what it
    /// printed.
    fn python(&self, script: &str, args: &[&str], input: &[u8]) -> anyhow::Result<Vec<u8>> {
        self.python_read(script, args, input, |mut printed| {
            let mut all = Vec::new();
            std::io::Read::read_to_end(&mut printed, &mut all)?;
            Ok(all)
        })
    }

    /// [`Self::python`], what it prints given to `read` as it comes.
    fn python_read<T>(
        &self,
        script: &str,
        args: &[&str],
        input: &[u8],
        read: impl FnOnce(std::process::ChildStdout) -> anyhow::Result<T>,
    ) -> anyhow::Result<T> {
        use std::io::Write;
        let hermes = self.home.join(".hermes");
        let payload = crate::workarounds::payload(&self.programs)?;
        let code = payload.code.clone();
        let mut command_line = payload.command(&hermes);
        let mut child = command_line
            .args(["--run-module", "pm._venv_entry"])
            .arg(&code)
            .arg("-c")
            .arg(script)
            .args(args)
            .current_dir(&code)
            .env("HERMES_HOME", &hermes)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .within("running Hermes's Python")?;
        let mut stdin = child
            .stdin
            .take()
            .within("opening the stdin of Hermes's Python")?;
        let printed = child
            .stdout
            .take()
            .within("opening the stdout of Hermes's Python")?;
        let (given, read, out) = std::thread::scope(|threads| {
            let given = threads.spawn(move || stdin.write_all(input));
            let reading = threads.spawn(move || child.wait_with_output());
            let read = read(printed);
            (given.join(), read, reading.join())
        });
        let gone = |_| anyhow::anyhow!("running Hermes's Python was cut off");
        let (given, out) = (given.map_err(gone)?, out.map_err(gone)??);
        anyhow::ensure!(
            out.status.success(),
            "Hermes's Python failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        );
        // One that failed has said why.
        given.within("giving Hermes's Python its input")?;
        read
    }

    /// The folders of its skills folder still as Hermes shipped them, by
    /// Hermes's own rule (`skills.py`): what a switch leaves, since the
    /// next harness brings its own. None where it shipped none.
    fn shipped(&self) -> anyhow::Result<BTreeSet<String>> {
        if !self.home.join(".hermes/skills/.bundled_manifest").is_file() {
            return Ok(BTreeSet::new());
        }
        let printed = self.python(include_str!("state/skills.py"), &[], b"")?;
        serde_json::from_slice(&printed).within("reading the skills Hermes shipped")
    }

    /// `skill` written where Hermes holds one of its name that it didn't
    /// ship, so a switch back leaves no two of it; else as a new one.
    fn write_skill(
        &self,
        root: &std::path::Path,
        skill: &link_harness_contract::asp::forms::Skill,
    ) -> anyhow::Result<()> {
        let manifest = identity::read(&root.join(".bundled_manifest"))?.unwrap_or_default();
        let shipped = manifest
            .lines()
            .any(|line| line.split(':').next().map(str::trim) == Some(skill.name.as_str()));
        let held = identity::skill_folders(&self.home, root, &[])
            .into_iter()
            .map(|folder| self.home.join(folder))
            .find(|folder| {
                identity::skill_form(folder).is_some_and(|held| held.name == skill.name)
            });
        match held
            .as_deref()
            .and_then(|f| Some((f.parent()?, f.file_name()?)))
        {
            Some((parent, folder)) if !shipped => {
                let mut skill = skill.clone();
                skill.name = folder.to_string_lossy().into_owned();
                identity::write_skill(parent, &skill)
            }
            _ => identity::write_skill(root, skill),
        }
    }

    fn config(&self) -> anyhow::Result<Yaml> {
        let path = self.home.join(".hermes/config.yaml");
        let config = home_files::settings(&path, crate::identity::external::settings)?;
        Ok(config.unwrap_or_else(|| Yaml::Mapping(Default::default())))
    }

    /// Link's own tools, which `configure` adds and isn't the owner's.
    fn links(&self) -> Vec<String> {
        link_harness_contract::harness::tools_added(&self.home.join(".hermes/link-tools.json"))
    }

    /// The MCP servers its owner added, as ACP describes them, and what
    /// of them, and of its hooks and plugins, ACP can't carry.
    fn tools(&self) -> anyhow::Result<(Vec<McpServer>, Vec<NotTaken>)> {
        let config = self.config()?;
        let links = self.links();
        let mut tools = Vec::new();
        let mut omitted = Vec::new();
        let mut omit = |reason: String| {
            omitted.push(NotTaken {
                kind: Kind::Tools,
                reason,
            });
        };
        for (name, server) in config["mcp_servers"].as_mapping().into_iter().flatten() {
            let Some(name) = name.as_str() else {
                omit("A tool server with no name stays in Hermes's config.yaml".into());
                continue;
            };
            if links.iter().any(|link| link == name) {
                continue;
            }
            let server: Value =
                serde_json::to_value(server).within(format!("reading the tool server {name}"))?;
            // A server turned off, or cut down to some of its tools, would
            // arrive on and whole: more than its owner allowed.
            let limited = ["include", "exclude"]
                .iter()
                .any(|key| !server["tools"][key].is_null());
            if server["enabled"] == json!(false) || limited {
                omit(format!(
                    "Tool server {name} stays in Hermes: it's turned off or limited to some of \
                     its tools there, and would arrive on and whole"
                ));
                continue;
            }
            let Some(server_as_acp) = described(name, &server)
                .and_then(|described| serde_json::from_value::<McpServer>(described).ok())
            else {
                omit(format!(
                    "Tool server {name} stays in Hermes: it has neither a command nor an address"
                ));
                continue;
            };
            if server.to_string().contains("${") {
                omit(format!(
                    "Tool server {name} names variables of Hermes's .env, which don't come with \
                     it: set them again where it goes"
                ));
            }
            if server["auth"] == json!("oauth") {
                omit(format!(
                    "Tool server {name}'s OAuth login stays in Hermes: sign in again where it goes"
                ));
            }
            tools.push(server_as_acp);
        }
        let hermes = self.home.join(".hermes");
        let hooks = crate::identity::names(&hermes.join("hooks"))?;
        if !hooks.is_empty() || config["hooks"].as_mapping().is_some_and(|h| !h.is_empty()) {
            omit(format!(
                "Its hooks{} run in Hermes only",
                hooks.iter().map(|h| format!(" {h}")).collect::<String>()
            ));
        }
        let plugins: Vec<&str> = config["plugins"]["enabled"]
            .as_sequence()
            .into_iter()
            .flatten()
            .filter_map(Yaml::as_str)
            .filter(|plugin| !DEFAULTS.plugins.iter().any(|d| d == plugin))
            .collect();
        if !plugins.is_empty() {
            omit(format!(
                "Its plugins {} run in Hermes only",
                plugins.join(", ")
            ));
        }
        Ok((tools, omitted))
    }

    /// `servers` added to its `config.yaml`, each under its name: one it
    /// has by that name stays as it is.
    fn take_tools(&self, servers: &[McpServer]) -> anyhow::Result<()> {
        let file = home_files::Kept::in_home(&self.home, self.home.join(".hermes/config.yaml"));
        let mut config: Yaml = file
            .settings(|text| serde_norway::from_str(text))?
            .unwrap_or_else(|| Yaml::Mapping(Default::default()));
        let root = config
            .as_mapping_mut()
            .within("reading Hermes's config.yaml as a mapping")?;
        let key = Yaml::from("mcp_servers");
        if !root.get(&key).is_some_and(Yaml::is_mapping) {
            root.insert(key.clone(), Yaml::Mapping(Default::default()));
        }
        let mcp = root
            .get_mut(&key)
            .and_then(Yaml::as_mapping_mut)
            .expect("made a mapping above");
        for server in servers {
            let wire = serde_json::to_value(server)?;
            let Some(name) = wire["name"].as_str() else {
                continue;
            };
            if mcp.contains_key(name) {
                continue;
            }
            mcp.insert(name.into(), serde_norway::to_value(hermes_form(&wire))?);
        }
        file.write(serde_norway::to_string(&config)?.as_bytes())?;
        Ok(())
    }
}

/// Hermes's server `server` as ACP describes it: over HTTP, or SSE where
/// its `transport` says, when it has a `url`, else a command.
fn described(name: &str, server: &Value) -> Option<Value> {
    let pairs = |map: &Value| -> Vec<Value> {
        map.as_object()
            .into_iter()
            .flatten()
            .filter_map(|(k, v)| {
                let value = match v {
                    Value::String(text) => text.clone(),
                    Value::Bool(_) | Value::Number(_) => v.to_string(),
                    _ => return None,
                };
                Some(json!({"name": k, "value": value}))
            })
            .collect()
    };
    if let Some(url) = server["url"].as_str() {
        let kind = match server["transport"].as_str() {
            Some("sse") => "sse",
            _ => "http",
        };
        return Some(json!({"type": kind, "name": name, "url": url,
            "headers": pairs(&server["headers"])}));
    }
    Some(json!({"name": name, "command": server["command"].as_str()?,
        "args": server["args"].as_array().cloned().unwrap_or_default(),
        "env": pairs(&server["env"])}))
}

/// ACP's server `wire` in Hermes's form.
fn hermes_form(wire: &Value) -> Value {
    let map = |list: &Value| -> serde_json::Map<String, Value> {
        list.as_array()
            .into_iter()
            .flatten()
            .filter_map(|p| Some((p["name"].as_str()?.to_string(), p["value"].clone())))
            .collect()
    };
    match wire["url"].as_str() {
        Some(url) => json!({"url": url, "headers": map(&wire["headers"])}),
        None => json!({"command": wire["command"], "args": wire["args"], "env": map(&wire["env"])}),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use link_harness_contract::asp;
    use link_harness_contract::asp::forms::{By, Message, Session};
    use link_harness_hub::Store;

    /// Hermes's launcher, standing in: run as `sessions` runs it
    /// (`--run-module pm._venv_entry <code> -c <sessions.py> <command>`),
    /// `export` prints one session, and `import` keeps what it was given
    /// and makes one.
    const LAUNCHER: &str = "#!/bin/sh\n\
        [ \"$1 $2 $4\" = \"--run-module pm._venv_entry -c\" ] || exit 2\n\
        case \"$6\" in\n\
        export) echo '[{\"id\": \"20261020_a1\", \"title\": \"Plans\", \"messages\": \
        [{\"role\": \"user\", \"content\": \"hello\"}, {\"role\": \"assistant\", \"content\": \"hi\"}]}]' ;;\n\
        '') ;;\n\
        import) cat > \"$HERMES_HOME/asked.json\"; echo '{\"taken\": {\"telegram:42\": \"20261020_b2\"}, \
        \"refused\": {\"telegram:43\": \"its role\"}}' ;;\n\
        esac\n";

    fn hermes(name: &str) -> (link_test_kit::TempDir, Hermes) {
        let home = link_test_kit::TempDir::new(name);
        let programs = link_files::layout::Hidden::HermesPrograms.in_home(&home);
        crate::workarounds::tests::complete_payload(&programs);
        let launcher =
            crate::installing::launcher_in(&programs.join(&crate::workarounds::CONFIG.code));
        std::fs::create_dir_all(launcher.parent().unwrap()).unwrap();
        link_test_kit::write_program(&launcher, LAUNCHER).unwrap();
        std::fs::create_dir_all(home.join(".hermes")).unwrap();
        let hermes = Hermes {
            home: home.to_path_buf(),
            programs,
            cwd: "/files".into(),
        };
        (home, hermes)
    }

    /// A field Link doesn't know, as Gemini's thought signatures come in, is
    /// kept with its conversation, and one conversation that can't be read
    /// stays there and is named: the others go.
    #[test]
    fn a_conversation_that_can_not_be_read_holds_up_no_other() {
        let (home, hermes) = hermes("hermes-state-unread");
        let call = |arguments: Value| {
            json!({"id": "c1", "type": "function", "extra_content": {"google": {"thought_signature": "kept"}},
                "function": {"name": "file__read", "arguments": arguments, "strict": true}})
        };
        let session = |id: &str, call: Value| {
            json!({"id": id, "title": null, "messages": [
                {"role": "user", "content": "hello"},
                {"role": "assistant", "content": "hi", "tool_calls": [call], "refusal": "kept too"}
            ]})
        };
        let held = json!([
            session("signed", call(json!("{}"))),
            session("broken", call(json!(7)))
        ]);
        std::fs::write(home.join("held.json"), held.to_string()).unwrap();
        let code = hermes.programs.join(&crate::workarounds::CONFIG.code);
        let launcher = format!(
            "#!/bin/sh\n[ \"$6\" = export ] && exec cat '{}'\n",
            home.join("held.json").display()
        );
        link_test_kit::write_program(&crate::installing::launcher_in(&code), &launcher).unwrap();
        let state = hermes.export(&[Kind::Sessions]).unwrap();
        let sessions = state.sessions.unwrap();
        assert_eq!(sessions.len(), 1);
        assert_eq!(&*sessions[0].session_id.0, "signed");
        assert_eq!(sessions[0].messages()[1].text, "hi");
        let [left] = state.omissions.as_slice() else {
            panic!("{:?}", state.omissions);
        };
        assert_eq!(left.kind, Kind::Sessions);
        assert!(left.reason.contains("broken"), "{}", left.reason);
    }

    /// An unreadable schedule file doesn't stop the rest of the agent from
    /// leaving: the export names the schedules not-carried, with the file's
    /// path, and still carries what it can read.
    #[test]
    fn an_unreadable_schedule_file_doesnt_stop_the_export() {
        let (home, hermes) = hermes("hermes-schedules-unreadable");
        std::fs::write(
            home.join(".hermes/SOUL.md"),
            identity::with_block("Their own voice.\n", None),
        )
        .unwrap();
        std::fs::create_dir_all(home.join(".hermes/cron")).unwrap();
        // A jobs file Link can't read: its JSON is broken.
        std::fs::write(home.join(".hermes/cron/jobs.json"), b"{ not valid json").unwrap();
        let state = hermes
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

    /// `sessions.py import` run twice by Python against a stand-in of
    /// Hermes's store: what it wrote, and what each run printed.
    fn imported_twice(name: &str, asked: &Value) -> Option<(Value, Vec<Value>)> {
        if !link_test_kit::gate::program("python3", &["--version"]) {
            return None;
        }
        let home = link_test_kit::TempDir::new(name);
        let rows = home.join("rows.json");
        let asked_file = home.join("asked.json");
        std::fs::write(&asked_file, serde_json::to_vec(asked).unwrap()).unwrap();
        let script = [
            include_str!("state/sessions-test.py"),
            include_str!("sessions.py"),
        ]
        .concat();
        let printed = (0..2)
            .map(|_| {
                let mut command = link_test_kit::env::command("python3", &home);
                command
                    .args(["-I", "-c", &script, "import"])
                    .env("SESSIONS_TEST_ROWS", &rows)
                    .env("SESSIONS_TEST_ASKED", &asked_file);
                let output = link_test_kit::Deadline::new(
                    "Hermes's sessions import",
                    std::time::Duration::from_secs(30),
                )
                .output(&mut command);
                assert!(
                    output.status.success(),
                    "{}",
                    String::from_utf8_lossy(&output.stderr)
                );
                serde_json::from_slice(&output.stdout).unwrap()
            })
            .collect();
        let rows = serde_json::from_slice(&std::fs::read(&rows).unwrap()).unwrap();
        Some((rows, printed))
    }

    /// Hermes's Python that fails before it reads what it's given says why.
    #[test]
    fn a_script_that_fails_before_it_reads_says_why() {
        let (_home, hermes) = hermes("hermes-python-fails");
        let code = hermes.programs.join(&crate::workarounds::CONFIG.code);
        let launcher = "#!/bin/sh\necho 'no module named persistence_assembly' >&2\nexit 1\n";
        link_test_kit::write_program(&crate::installing::launcher_in(&code), launcher).unwrap();
        // More than a pipe holds.
        let failed = hermes.sessions("import", &vec![b' '; 1 << 20]).unwrap_err();
        assert!(
            format!("{failed:#}").contains("no module named"),
            "{failed:#}"
        );
    }

    /// Tool calls that aren't JSON leave their own conversation unread, for
    /// its reader to name, and no other's. Half a character leaves none.
    #[test]
    fn tool_calls_that_are_not_json_stop_no_export() {
        if !link_test_kit::gate::program("python3", &["--version"]) {
            return;
        }
        let home = link_test_kit::TempDir::new("hermes-sessions-export");
        let row = |id: &str, calls: &str| json!({"id": id, "messages": [{"role": "assistant", "content": "", "tool_calls": calls}]});
        let rows = json!({"a": row("a", "{cut"), "b": row("b", "[]"), "c": row("HALF", "[]")});
        let file = home.join("rows.json");
        let rows = rows
            .to_string()
            .replace("HALF", r"cut \ud83d, \ud83d\ude00 whole");
        std::fs::write(&file, rows).unwrap();
        let script = [
            include_str!("state/sessions-test.py"),
            include_str!("sessions.py"),
        ]
        .concat();
        let mut command = link_test_kit::env::command("python3", &home);
        command
            .args(["-I", "-c", &script, "export"])
            .env("SESSIONS_TEST_ROWS", &file)
            .env("SESSIONS_TEST_ASKED", &file);
        let limit = std::time::Duration::from_secs(30);
        let output =
            link_test_kit::Deadline::new("Hermes's sessions export", limit).output(&mut command);
        let said = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "{said}");
        let printed: Vec<Value> = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(printed.len(), 3);
        assert_eq!(printed[2]["id"], "cut \u{fffd}, \u{1f600} whole");
        assert_eq!(printed[0]["messages"][0]["tool_calls"], "{cut");
        assert_eq!(printed[1]["messages"][0]["tool_calls"], json!([]));
    }

    #[test]
    fn an_imported_session_is_one_acps_resume_adopts_once() {
        let asked = json!([
            {"id": "chat:brokenbroken", "title": "Other", "cwd": "/files", "portable": {"n": 0},
             "messages": [{"role": "", "content": "hello"}]},
            {"id": "chat:mainmainmain", "title": "Plans", "cwd": "/files", "portable": {"n": 1},
             "messages": [{"role": "user", "content": "hello"}]},
            {"id": "chat:otherotherot", "title": "Plans", "cwd": "/files", "portable": {"n": 2},
             "messages": [{"role": "user", "content": "hi"}]}
        ]);
        let Some((rows, printed)) = imported_twice("hermes-sessions-import", &asked) else {
            return;
        };
        assert_eq!(printed[0], printed[1], "a second import is the first's");
        let rows = rows.as_object().unwrap();
        assert_eq!(rows.len(), 2, "{rows:?}");
        let refused = printed[0]["refused"].as_object().unwrap();
        assert_eq!(refused.len(), 1, "{refused:?}");
        let why = refused["chat:brokenbroken"].as_str().unwrap();
        assert!(why.contains("role must be"), "{why}");
        let taken = &printed[0]["taken"];
        assert_eq!(taken.as_object().unwrap().len(), 2, "{taken}");
        let main = taken["chat:mainmainmain"].as_str().unwrap();
        let row = &rows[main];
        // Hermes adopts a plain `acp` row on resume, never one with provenance.
        assert_eq!(row["source"], "acp");
        assert!(row.get("origin_json").is_none(), "{row}");
        assert_eq!(row["cwd"], "/files");
        assert_eq!(row["messages"], asked[1]["messages"]);
        // An id of the shape `hermes acp` mints: a version 4 UUID.
        assert_eq!(main.len(), 36);
        assert_eq!(&main[14..15], "4", "{main}");
        let other = taken["chat:otherotherot"].as_str().unwrap();
        assert_eq!(rows[other]["title"], format!("Plans ({})", &other[24..]));
    }

    #[test]
    fn its_sessions_persona_and_owners_servers_are_exported() {
        let (home, hermes) = hermes("hermes-state-export");
        let soul = identity::with_block("Their own voice.\n", Some("From Link."));
        std::fs::write(home.join(".hermes/SOUL.md"), soul).unwrap();
        std::fs::write(
            home.join(".hermes/config.yaml"),
            "mcp_servers:\n  mine:\n    command: notes\n    args: [--fast]\n  \
             link-tools:\n    url: http://127.0.0.1:9/mcp\n",
        )
        .unwrap();
        std::fs::write(
            home.join(".hermes/link-tools.json"),
            r#"{"tools":["link-tools"],"schema":1}"#,
        )
        .unwrap();
        let state = hermes.export(&KINDS).unwrap();
        let sessions = state.sessions.unwrap();
        assert_eq!(&*sessions[0].session_id.0, "20261020_a1");
        assert_eq!(sessions[0].title.as_deref(), Some("Plans"));
        assert_eq!(sessions[0].messages()[1].text, "hi");
        assert!(state.instructions.unwrap().contains("Their own voice."));
        let tools = serde_json::to_value(state.tools.unwrap()).unwrap();
        assert_eq!(
            tools,
            json!([{"name": "mine", "command": "notes", "args": ["--fast"], "env": []}])
        );
        let only = hermes.export(&[Kind::Memory]).unwrap();
        assert_eq!(only.kinds(), [Kind::Memory]);
    }

    #[test]
    fn what_comes_in_is_written_into_its_own_files() {
        let (home, hermes) = hermes("hermes-state-import");
        let soul = identity::with_block("Old voice.\n", Some("From Link."));
        std::fs::write(home.join(".hermes/SOUL.md"), soul).unwrap();
        let conversation = [
            Message {
                by: By::User,
                text: "hello".into(),
            },
            Message {
                by: By::Agent,
                text: "hi".into(),
            },
        ];
        let session = Session::of_messages(SessionId::new("telegram:42"), None, &conversation);
        let refused = Session::of_messages(SessionId::new("telegram:43"), None, &conversation);
        let server: McpServer = serde_json::from_value(json!({
            "type": "http", "name": "web", "url": "https://mcp.example/", "headers": []
        }))
        .unwrap();
        let skill = asp::forms::Skill {
            name: "notes".into(),
            files: [("SKILL.md".to_string(), "# Notes\n".to_string())].into(),
        };
        let state = State {
            sessions: Some(vec![session, refused]),
            instructions: Some("New voice.\n".into()),
            skills: Some(vec![skill.clone()]),
            tools: Some(vec![server]),
            settings: Some([("mode".to_string(), json!("ask"))].into()),
            ..State::default()
        };
        let imported = hermes.import(state).unwrap();
        assert_eq!(
            imported.sessions[&SessionId::new("telegram:42")],
            SessionId::new("20261020_b2")
        );
        assert_eq!(imported.not_taken[0].kind, Kind::Settings);
        // The one it refused is named, and isn't said to be in.
        assert_eq!(imported.sessions.len(), 1);
        let why = &imported.not_taken[1].reason;
        assert!(
            why.contains("telegram:43") && why.contains("its role"),
            "{why}"
        );
        let asked: Value =
            serde_json::from_slice(&std::fs::read(home.join(".hermes/asked.json")).unwrap())
                .unwrap();
        assert_eq!(
            asked[0]["messages"],
            json!([
                {"role": "user", "content": "hello"}, {"role": "assistant", "content": "hi"}
            ])
        );
        assert_eq!(asked[0]["portable"]["sessionId"], "telegram:42");
        let soul = std::fs::read_to_string(home.join(".hermes/SOUL.md")).unwrap();
        assert_eq!(
            identity::outside_block(&soul).as_deref(),
            Some("New voice.")
        );
        assert!(soul.contains("From Link."), "{soul}");
        let written = home.join(".hermes/skills/notes/SKILL.md");
        assert_eq!(std::fs::read_to_string(written).unwrap(), "# Notes\n");
        let config = std::fs::read_to_string(home.join(".hermes/config.yaml")).unwrap();
        assert!(config.contains("url: https://mcp.example/"), "{config}");

        let escaping = asp::forms::Skill {
            files: [("../SOUL.md".to_string(), "taken".to_string())].into(),
            ..skill
        };
        let state = State {
            skills: Some(vec![escaping]),
            ..State::default()
        };
        assert!(hermes.import(state).is_err());
    }

    #[test]
    fn tools_no_form_carries_whole_are_named_and_an_sse_server_stays_one() {
        let (home, hermes) = hermes("hermes-state-tools");
        std::fs::write(
            home.join(".hermes/config.yaml"),
            "mcp_servers:\n  off:\n    command: a\n    enabled: false\n  some:\n    command: b\n    \
             tools:\n      include: [one]\n  old:\n    url: https://x.example/sse\n    transport: sse\n  \
             keyed:\n    command: c\n    env:\n      N: 3\n      K: ${K}\n  broken: {}\n\
             plugins:\n  enabled: [google, mine]\n",
        )
        .unwrap();
        std::fs::create_dir_all(home.join(".hermes/hooks/greet")).unwrap();
        let state = hermes.export(&[Kind::Tools]).unwrap();
        let tools = serde_json::to_value(state.tools.unwrap()).unwrap();
        assert_eq!(tools[0]["type"], "sse", "{tools}");
        assert_eq!(tools[1]["env"][0]["value"], "3", "{tools}");
        assert_eq!(tools.as_array().unwrap().len(), 2, "{tools}");
        let said: String = state.omissions.iter().map(|o| o.reason.clone()).collect();
        for named in ["off", "some", "keyed", "broken", "greet", "mine"] {
            assert!(said.contains(named), "{named}: {said}");
        }
        assert!(!said.contains("google"), "{said}");
    }

    /// Settings cut short are named, and hold up nothing they don't set.
    #[test]
    fn a_config_cut_short_stops_no_export() {
        let (home, hermes) = hermes("hermes-state-cut");
        std::fs::write(home.join(".hermes/config.yaml"), "mcp_servers: {a: [b").unwrap();
        let state = hermes.export(&hermes.kinds().export).unwrap();
        assert_eq!(state.sessions.unwrap().len(), 1);
        assert!(state.tools.is_none());
        let named = |kind| state.omissions.iter().any(|left| left.kind == kind);
        for kind in [Kind::Skills, Kind::Tools, Kind::Memory] {
            assert!(named(kind), "{kind:?}: {:?}", state.omissions);
        }
    }

    #[test]
    fn a_skill_coming_back_goes_where_hermes_holds_it() {
        let (home, hermes) = hermes("hermes-state-skill-back");
        let held = home.join(".hermes/skills/writing/notes");
        std::fs::create_dir_all(&held).unwrap();
        let text = "---\nname: notes\ndescription: Notes.\n---\n";
        std::fs::write(held.join("SKILL.md"), text).unwrap();
        let skill = asp::forms::Skill {
            name: "notes".into(),
            files: [("SKILL.md".to_string(), format!("{text}More.\n"))].into(),
        };
        let state = State {
            skills: Some(vec![skill]),
            ..State::default()
        };
        hermes.import(state).unwrap();
        assert!(!home.join(".hermes/skills/notes").exists());
        let written = std::fs::read_to_string(held.join("SKILL.md")).unwrap();
        assert!(written.ends_with("More.\n"), "{written}");
    }
}
