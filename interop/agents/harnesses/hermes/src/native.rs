//! `lnk-hermes native <home>`: Hermes set up to run a home outside Link,
//! as `lnk agent migrate --to hermes` writes it. The home Link copied
//! was set up for its sandbox: the model behind Link's proxy, ACP's
//! toolset, its own cron off and Link's tools as MCP servers. Each is
//! put back as Hermes runs on its own, the model's key in its `.env`.
//! Then its own program is installed unless one that reads the home is
//! there, and its gateway service turned on for the home.

use std::borrow::Cow;
use std::path::{Path, PathBuf};

use link_format::{Done, Out, Report, WithinExt};
use link_harness_contract::harness::home_files::Kept;
use link_harness_contract::harness::{
    self,
    traces::{Identity, Kind, NativeInstall},
};

use super::configuring::{
    ACP_TOOLSET, CRON_TOOLSET, MODEL_URL, hermes_provider, mcp_servers, model_url,
};
use super::{COMMIT, INSTALLER, TRACES};

/// What of a harness home under Link stays Link's: its endpoint's key,
/// where its tools answer, its threads and imports, Link's own hidden state, and the copies of its settings
/// Hermes backed up while Link ran it, which hold Link's, and its
/// gateway's lock and state of that run. The original
/// install keeps its own.
pub(super) const LEAVE: &[&str] = &[
    ".hermes/link.env",
    ".hermes/link-served.json",
    ".hermes/link-threads.json",
    // Which session each conversation from elsewhere became: Link's
    // record, for a switch back.
    ".hermes/link-imports.json",
    ".hermes/.lnk",
    ".hermes/backups",
    // Its gateway's lock and state, of the run under Link, which a run
    // outside makes again.
    ".hermes/gateway.lock",
    ".hermes/gateway_state.json",
    ".hermes/state",
    ".hermes/runtime",
    ".hermes/channel_directory.json",
    // The bytecode of the plugins Hermes installs itself, made again where
    // it runs. A gateway running there rewrites it as it's copied, which
    // stops the move.
    ".hermes/plugins/google/__pycache__",
    ".hermes/plugins/hermes-mobile-app-connector/__pycache__",
    ".hermes/plugins/hermes-mobile-app-connector/device/__pycache__",
    ".hermes/plugins/hermes-mobile-app-connector/push/__pycache__",
    ".hermes/plugins/qqbot/__pycache__",
    ".hermes/plugins/weixin/__pycache__",
];

/// The names Hermes gives no profile.
pub(super) const RESERVED: &[&str] = &["default", "hermes", "test", "tmp", "root", "sudo"];

/// The paths in its `state.db` that are identities: a session's ID is a
/// hash of its receipt's `profile_id`, the home it began in, so one that
/// names another home no longer matches its session.
pub(super) const IDENTITIES: &[Identity] = &[Identity {
    table: Cow::Borrowed("state_meta"),
    column: Cow::Borrowed("value"),
    field: Cow::Borrowed("profile_id"),
}];

/// `native <home> [--profile <name>] [--check]`.
pub(super) fn native(
    out: &mut Out,
    home: &Path,
    profile: Option<&str>,
    check: bool,
) -> Result<Done, Report> {
    let folder = link_files::home_dir();
    let program = place(Kind::Program, &folder).within("finding where Hermes's program goes")?;
    let reused = program.is_file();
    // Its gateway's service where the user has a manager to run it; else
    // the gateway run by hand.
    let manager = link_service::user_manager();
    let installed = |service: Option<PathBuf>| NativeInstall {
        program: program.display().to_string(),
        reused,
        service: service.map(|s| s.display().to_string()),
        refused: None,
        start: (!manager).then(|| by_hand(home, &program)),
    };
    if check {
        // One there runs again once a manager does.
        let service = service_of(&folder, profile).filter(|at| manager || at.is_file());
        return answer(out, &installed(service));
    }
    let mut input = String::new();
    std::io::Read::read_to_string(&mut std::io::stdin(), &mut input)
        .within("reading the model on stdin")?;
    let model: Option<harness::Model> =
        serde_json::from_str(&input).within("reading the model on stdin")?;
    set_up(home, model.as_ref())?;
    if !reused {
        let staging = link_files::private_temp_dir("hermes-native")
            .within("making a folder for its installer")?;
        harness::run_installer_in(
            &staging,
            &INSTALLER,
            &[
                "--non-interactive".as_ref(),
                "--commit".as_ref(),
                COMMIT.as_ref(),
            ],
            &[],
        )
        .within("installing Hermes's own program")?;
    }
    // Hermes gives a profile no gateway of its own unless its settings ask.
    if profile.is_some() {
        runs_alone(&Kept::theirs(home.join("config.yaml")))?;
    }
    if manager {
        harness::run_quiet(
            link_secretive::process::command(&program)
                .env("HERMES_HOME", home)
                .args(["gateway", "install"]),
        )
        .within("turning Hermes's gateway service on")?;
    }
    Ok(Done::shown())
}

/// Whether the profile with settings `config` is run by a gateway of its
/// own alone: the install's own gateway serves any other too.
pub(super) fn standalone(config: &serde_norway::Value) -> bool {
    let standalone = config.get("gateway").and_then(|g| g.get("standalone"));
    standalone.and_then(serde_norway::Value::as_bool) == Some(true)
}

/// Has the profile with settings `file` run by a gateway of its own
/// (`gateway.standalone`), as it ran under Link: its sessions keep the names
/// they were begun with, and the install's own gateway leaves it alone.
fn runs_alone(file: &Kept) -> anyhow::Result<()> {
    use serde_norway::{Mapping, Value};
    let mut config: Value = file
        .settings(|text| serde_norway::from_str(text))?
        .unwrap_or_else(|| Mapping::new().into());
    let root = config
        .as_mapping_mut()
        .within(format!("reading {} as a mapping", file.path().display()))?;
    let key = Value::from("gateway");
    if !root.get(&key).is_some_and(Value::is_mapping) {
        root.insert(key.clone(), Mapping::new().into());
    }
    root.get_mut(&key)
        .and_then(Value::as_mapping_mut)
        .expect("made a mapping above")
        .insert("standalone".into(), true.into());
    file.write(serde_norway::to_string(&config)?.as_bytes())?;
    Ok(())
}

/// How a person runs home `home`'s gateway with Hermes's `program`, where
/// no service manager of theirs runs it.
fn by_hand(home: &Path, program: &Path) -> String {
    format!(
        "HERMES_HOME={} {} gateway run",
        link_settings::folders::tilde(home),
        link_settings::folders::tilde(program)
    )
}

/// Home `home`'s settings put back as Hermes runs on its own, reaching
/// `model` at its provider with its key.
pub(super) fn set_up(home: &Path, model: Option<&harness::Model>) -> anyhow::Result<()> {
    use serde_norway::{Mapping, Value};
    // What it remembered from elsewhere, labelled so under Link: its own.
    // Behind a link it isn't this home's to change.
    let memories = harness::home_files::own_folders(home, &["memories"])
        .within("reading the home's memories")?;
    for (folder, file) in memories
        .iter()
        .flat_map(|folder| ["MEMORY.md", "USER.md"].map(|file| (folder, file)))
    {
        let read = harness::home_files::read_own(folder, file.as_ref())
            .within(format!("reading memories/{file}"))?;
        // Link's labels are in text it wrote: other bytes hold none.
        let Some(Ok(text)) = read.map(String::from_utf8) else {
            continue;
        };
        let own = super::identity::owned(&text);
        if own != text {
            folder
                .write_whole(file.as_ref(), own.as_bytes(), 0o600)
                .within(format!("writing memories/{file}"))?;
        }
    }
    let file = Kept::theirs(home.join("config.yaml"));
    // Link's tools, listed in link-tools.json, go with the list.
    let tools = home.join("link-tools.json");
    let gone = harness::tools_gone(&Kept::theirs(&tools), &Default::default())?;
    mcp_servers(&file, &Default::default(), &gone)?;
    link_format::aside_unless_missing(&tools, std::fs::remove_file(&tools));
    let mut config: Value = file
        .settings(|text| serde_norway::from_str(text))?
        .unwrap_or_else(|| Mapping::new().into());
    let root = config
        .as_mapping_mut()
        .within(format!("reading {} as a mapping", file.path().display()))?;
    // The skills Link had it read from a folder of Link's: its own. The
    // folders its owner named stay named.
    if let Some(dirs) = root
        .get_mut("skills")
        .and_then(Value::as_mapping_mut)
        .and_then(|skills| skills.get_mut("external_dirs"))
        .and_then(Value::as_sequence_mut)
    {
        let mut kept = Vec::new();
        for dir in dirs.drain(..) {
            match dir
                .as_str()
                .filter(|dir| super::identity::external::is_links(dir))
            {
                Some(from) => {
                    let from = Path::new(from);
                    link_harness_contract::harness::identity::own_skills(
                        from,
                        &home.join("skills"),
                    )
                    .within(format!("copying the skills in {}", from.display()))?;
                }
                None => kept.push(dir),
            }
        }
        *dirs = kept;
    }
    // ACP's toolset was Link's choice; its own cron is its own again.
    if let Some(platforms) = root
        .get_mut("platform_toolsets")
        .and_then(Value::as_mapping_mut)
        && platforms.get("acp") == Some(&vec![Value::from(ACP_TOOLSET)].into())
    {
        platforms.remove("acp");
    }
    if let Some(disabled) = root
        .get_mut("agent")
        .and_then(Value::as_mapping_mut)
        .and_then(|a| a.get_mut("disabled_toolsets"))
        .and_then(Value::as_sequence_mut)
    {
        disabled.retain(|t| t != &Value::from(CRON_TOOLSET));
    }
    // Its tools' own home was for the sandbox: on its own they use the
    // person's again.
    if let Some(terminal) = root.get_mut("terminal").and_then(Value::as_mapping_mut)
        && terminal.get("home_mode") == Some(&"profile".into())
    {
        terminal.remove("home_mode");
    }
    // The port Link pinned is its own agent's: on its own, Hermes picks.
    if let Some(gateway) = root.get_mut("gateway").and_then(Value::as_mapping_mut) {
        gateway.remove("api_port");
    }
    let mut env: Vec<(&str, Option<String>)> =
        vec![(MODEL_URL, None), ("TERMINAL_HOME_MODE", None)];
    if let Some(model) = model {
        if !root.get("model").is_some_and(Value::is_mapping) {
            root.insert("model".into(), Mapping::new().into());
        }
        let section = root
            .get_mut("model")
            .and_then(Value::as_mapping_mut)
            .expect("made a mapping above");
        // A model running here is reached at its own address; a hosted
        // one at its provider's, no proxy between.
        let url = model.is_local().then(|| model_url(model)).flatten();
        let provider = match url {
            Some(_) => "custom".to_string(),
            None => hermes_provider(&model.provider),
        };
        section.insert("provider".into(), provider.into());
        match &url {
            Some(url) => section.insert("base_url".into(), url.as_str().into()),
            None => section.remove("base_url"),
        };
        // The key goes in `.env`, and Hermes knows the model's window.
        section.remove("api_key");
        section.remove("context_length");
        if let Some(name) = &model.name {
            section.insert("default".into(), name.as_str().into());
        }
        if let Some(var) = model.key_env() {
            env.push((var, Some(model.api_key.expose_owned())));
        }
    }
    file.write(serde_norway::to_string(&config)?.as_bytes())?;
    let env: Vec<(&str, Option<&str>)> = env.iter().map(|(k, v)| (*k, v.as_deref())).collect();
    harness::merge_env_file(&Kept::theirs(home.join(".env")), &env)?;
    Ok(())
}

/// Where Hermes keeps its trace of kind `kind`, here, in home folder
/// `folder`: the first of its kind for this machine's system.
fn place(kind: Kind, folder: &Path) -> Option<PathBuf> {
    // Its programs and services name no user ID.
    TRACES
        .iter()
        .filter(|t| t.kind == kind)
        .map(|t| t.at(folder, ""))
        .find(|p| {
            let systemd = p.to_string_lossy().contains("systemd");
            !matches!(kind, Kind::Service) || systemd != cfg!(target_os = "macos")
        })
}

/// The service a home runs from: the install's own, else the one its
/// gateway installed for profile `profile`, if it's there: the own's name,
/// a dash and the profile's (`hermes-gateway-work.service`), whole, so no
/// other profile's is ever taken for it.
fn service_of(folder: &Path, profile: Option<&str>) -> Option<PathBuf> {
    let own = place(Kind::Service, folder)?;
    let Some(profile) = profile else {
        return Some(own);
    };
    let (name, kind) = own.file_name()?.to_str()?.rsplit_once('.')?;
    let named = own.with_file_name(format!("{name}-{profile}.{kind}"));
    named.is_file().then_some(named)
}

/// `secrets <home>`: the model's key written in `config.yaml` of Hermes's
/// home `home`, by name, and that file where it can't be read as settings,
/// as the contract's `stored` JSON.
pub(super) fn stored(home: &Path) -> anyhow::Result<String> {
    use link_harness_contract::harness::key_names::answered;
    let at = home.join("config.yaml");
    let bytes = match std::fs::read(&at) {
        Ok(bytes) => bytes,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Vec::new(),
        Err(err) => return Err(err).within(format!("reading {}", at.display())),
    };
    let Ok(config) = serde_norway::from_slice::<serde_json::Value>(&bytes) else {
        return Ok(answered(Vec::new(), Vec::new(), &[at]));
    };
    let model = config.get("model");
    let text = |key: &str| model.and_then(|m| m.get(key)).and_then(|v| v.as_str());
    let provider = text("provider").unwrap_or("custom");
    let variables: Vec<_> = text("api_key")
        // One that names a variable is the `.env`'s to say.
        .filter(|key| !key.trim().is_empty() && !key.starts_with("${"))
        // A server on this machine takes a placeholder, which stays.
        .filter(|_| {
            !text("base_url")
                .is_some_and(link_harness_contract::harness::key_names::on_this_machine)
        })
        .map(|key| {
            let name = link_harness_contract::harness::key_names::of_provider(provider);
            serde_json::json!({"name": name, "value": key})
        })
        .into_iter()
        .collect();
    let mut sent = Vec::new();
    link_harness_contract::harness::key_names::pairs(&config, &mut sent);
    // Its model's address takes its provider's key, and OpenAI's where it
    // picks the provider itself.
    if let Some(to) = text("base_url") {
        let of = link_harness_contract::harness::key_names::of_provider;
        let mut names = vec![of(provider)];
        if provider == "auto" {
            names.push(of("custom"));
        }
        sent.extend(
            names
                .into_iter()
                .map(|name| link_harness_contract::harness::traces::Sent {
                    name,
                    to: to.into(),
                }),
        );
    }
    Ok(answered(variables, sent, &[]))
}

fn answer(out: &mut Out, value: &NativeInstall) -> Result<Done, Report> {
    let line = serde_json::to_string(value).within("writing its answer")?;
    out.data(format!("{line}\n").as_bytes());
    Ok(Done::shown())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env_of(home: &Path) -> String {
        std::fs::read_to_string(home.join(".env")).unwrap()
    }

    #[test]
    fn the_models_key_in_its_settings_is_said_with_its_address() {
        let home = link_test_kit::TempDir::new("hermes-stored");
        assert_eq!(stored(&home).unwrap(), r#"{"variables":[]}"#);
        let config = "model:\n  provider: openai\n  api_key: sk-inline\n  \
                      base_url: https://gateway.example.test/v1\n";
        std::fs::write(home.join("config.yaml"), config).unwrap();
        let said = stored(&home).unwrap();
        assert!(
            said.contains(r#"{"name":"OPENAI_API_KEY","to":"https://gateway.example.test/v1"}"#),
            "{said}"
        );
        // With no provider named, its key is still sent to its address.
        let unnamed = "model:\n  api_key: sk-inline\n  base_url: https://gateway.example.test/v1\n";
        std::fs::write(home.join("config.yaml"), unnamed).unwrap();
        let said = stored(&home).unwrap();
        assert!(
            said.contains(r#"{"name":"OPENAI_API_KEY","to":"https://gateway.example.test/v1"}"#),
            "{said}"
        );
        // A local model's placeholder is no secret: it stays where it is.
        let local = "model:\n  provider: custom\n  api_key: ollama\n  \
                     base_url: http://localhost:11434/v1\n";
        std::fs::write(home.join("config.yaml"), local).unwrap();
        let said = stored(&home).unwrap();
        assert!(said.contains(r#""variables":[]"#), "{said}");
    }

    /// Settings that can't be read keep no migration from its other files:
    /// they're named, and no key of theirs is.
    #[test]
    fn settings_that_cant_be_read_are_named() {
        let home = link_test_kit::TempDir::new("hermes-stored-unread");
        let at = home.join("config.yaml");
        for unread in [&b"model: [unclosed\n"[..], b"mine: \xff\n"] {
            std::fs::write(&at, unread).unwrap();
            let said: serde_json::Value = serde_json::from_str(&stored(&home).unwrap()).unwrap();
            assert_eq!(said["unread"], serde_json::json!([at]));
            assert_eq!(said["variables"], serde_json::json!([]));
            assert_eq!(said["sent"][0]["name"], "*");
        }
    }

    #[test]
    fn a_profiles_gateway_is_its_own() {
        let home = link_test_kit::TempDir::new("hermes-alone");
        let file = Kept::theirs(home.join("config.yaml"));
        std::fs::write(home.join("config.yaml"), "gateway:\n  host: theirs\n").unwrap();
        runs_alone(&file).unwrap();
        let text = std::fs::read_to_string(home.join("config.yaml")).unwrap();
        let config: serde_norway::Value = serde_norway::from_str(&text).unwrap();
        assert!(standalone(&config), "{text}");
        assert_eq!(config["gateway"]["host"].as_str(), Some("theirs"), "{text}");
    }

    /// Each home's service is this system's, and its own: never one of a
    /// profile whose name only holds its name.
    #[test]
    fn a_homes_service_is_named_for_it_alone() {
        let home = link_test_kit::TempDir::new("hermes-service");
        let (at, name, kind) = match cfg!(target_os = "macos") {
            true => ("Library/LaunchAgents", "ai.hermes.gateway", "plist"),
            false => (".config/systemd/user", "hermes-gateway", "service"),
        };
        let at = home.join(at);
        std::fs::create_dir_all(&at).unwrap();
        assert_eq!(
            service_of(&home, None),
            Some(at.join(format!("{name}.{kind}")))
        );
        for there in ["", "-robot", "-work"] {
            std::fs::write(at.join(format!("{name}{there}.{kind}")), "").unwrap();
        }
        for none in ["bot", "gate", "robo"] {
            assert_eq!(service_of(&home, Some(none)), None, "{none}");
        }
        assert_eq!(
            service_of(&home, Some("work")),
            Some(at.join(format!("{name}-work.{kind}")))
        );
    }

    #[test]
    fn a_home_set_up_for_link_runs_on_its_own() {
        let home = link_test_kit::TempDir::new("hermes-native");
        std::fs::write(
            home.join("config.yaml"),
            "model:\n  provider: anthropic\n  base_url: ${LNK_HERMES_MODEL_URL}\n  default: claude\n\
             \x20 api_key: ${HERMES_MODEL_API_KEY}\n  context_length: 1000000\n\
             terminal:\n  cwd: /files\n  home_mode: profile\n\
             gateway:\n  api_port: 20001\n  standalone: true\n\
             platform_toolsets:\n  acp:\n  - hermes-api-server\n  cli:\n  - hermes-cli\n\
             agent:\n  disabled_toolsets:\n  - cronjob\n  - web\n\
             mcp_servers:\n  memory:\n    url: http://127.0.0.1:1/_link/url/secret/mcp/memory\n  mine:\n    command: mine\n",
        )
        .unwrap();
        let added: std::collections::BTreeMap<String, String> =
            [("memory".to_string(), "http://127.0.0.1:1/x".to_string())].into();
        harness::tools_gone(&Kept::theirs(home.join("link-tools.json")), &added).unwrap();
        std::fs::write(
            home.join(".env"),
            "LNK_HERMES_MODEL_URL=http://127.0.0.1:1/secret\nTERMINAL_HOME_MODE=profile\n",
        )
        .unwrap();
        let model = harness::Model {
            provider: "anthropic".into(),
            name: Some("claude".into()),
            api_key: link_secretive::Secret::new("sk-ant-test".to_string()),
            ..Default::default()
        };
        set_up(&home, Some(&model)).unwrap();
        let config: serde_norway::Value =
            serde_norway::from_str(&std::fs::read_to_string(home.join("config.yaml")).unwrap())
                .unwrap();
        assert_eq!(config["model"]["provider"].as_str(), Some("anthropic"));
        assert!(config["model"].get("base_url").is_none());
        // The key it had and the window Link gave it aren't this model's.
        assert!(config["model"].get("api_key").is_none(), "{config:?}");
        assert!(config["model"].get("context_length").is_none());
        // Its tools use the person's own home again.
        assert!(config["terminal"].get("home_mode").is_none());
        assert!(!env_of(&home).contains("TERMINAL_HOME_MODE"));
        assert_eq!(config["terminal"]["cwd"].as_str(), Some("/files"));
        // Its gateway picks its own port, Link's agent's never.
        assert!(config["gateway"].get("api_port").is_none(), "{config:?}");
        assert_eq!(config["gateway"]["standalone"].as_bool(), Some(true));
        assert!(config["platform_toolsets"].get("acp").is_none());
        assert_eq!(
            config["platform_toolsets"]["cli"][0].as_str(),
            Some("hermes-cli")
        );
        assert_eq!(
            config["agent"]["disabled_toolsets"],
            serde_norway::Value::from(vec![serde_norway::Value::from("web")])
        );
        assert!(config["mcp_servers"].get("memory").is_none(), "{config:?}");
        assert!(config["mcp_servers"].get("mine").is_some());
        let env = std::fs::read_to_string(home.join(".env")).unwrap();
        assert!(!env.contains("LNK_HERMES_MODEL_URL"), "{env}");
        assert_eq!(
            harness::read_env_file(&home.join(".env"), "ANTHROPIC_API_KEY")
                .unwrap()
                .as_deref(),
            Some("sk-ant-test")
        );
        assert!(!home.join("link-tools.json").exists());
    }

    /// The skills Link gave it become its own, and the folders its owner
    /// named stay named, here or not.
    #[test]
    fn a_home_of_its_own_keeps_the_skills_folders_its_owner_named() {
        let root = link_test_kit::TempDir::new("hermes-native-dirs");
        let home = root.join("home");
        let links = root
            .join("box")
            .join(link_harness_contract::harness::identity::skills_relative());
        for skill in [links.join("given"), root.join("mine/walk")] {
            std::fs::create_dir_all(&skill).unwrap();
            let text = "---\nname: x\ndescription: x\n---\n";
            std::fs::write(skill.join("SKILL.md"), text).unwrap();
        }
        std::fs::create_dir(&home).unwrap();
        let (mine, links) = (root.join("mine"), links.display().to_string());
        let theirs = [
            "~/mine",
            "${MINE}",
            "/nowhere/skills",
            &mine.display().to_string(),
        ]
        .map(String::from)
        .to_vec();
        let dirs = |home: &Path| {
            let text = std::fs::read_to_string(home.join("config.yaml")).unwrap();
            let config: serde_norway::Value = serde_norway::from_str(&text).unwrap();
            config["skills"]["external_dirs"].clone()
        };
        let all = [theirs.clone(), vec![links]].concat();
        let config = serde_json::json!({"skills": {"external_dirs": all}});
        std::fs::write(home.join("config.yaml"), config.to_string()).unwrap();
        set_up(&home, None).unwrap();
        assert_eq!(dirs(&home), serde_norway::to_value(&theirs).unwrap());
        assert!(home.join("skills/given/SKILL.md").is_file());
        assert!(!home.join("skills/walk").exists());
        std::fs::write(
            home.join("config.yaml"),
            "skills:\n  external_dirs: ~/mine\n",
        )
        .unwrap();
        set_up(&home, None).unwrap();
        assert_eq!(dirs(&home).as_str(), Some("~/mine"));
    }

    /// Settings that can't be read are named with what to do, and stay as
    /// they were: never written anew.
    #[test]
    fn unreadable_settings_stop_it_and_stay() {
        let home = link_test_kit::TempDir::new("hermes-native-unread");
        let path = home.join("config.yaml");
        let kept = b"mine: \xff\n";
        std::fs::write(&path, kept).unwrap();
        let said = set_up(&home, None).expect_err("unreadable settings");
        let said = format!("{said:#}");
        assert!(said.contains(&path.display().to_string()), "{said}");
        assert!(said.contains("move it aside"), "{said}");
        assert_eq!(std::fs::read(&path).unwrap(), kept);
    }

    /// Its memories behind a linked folder aren't the home's to change.
    #[test]
    fn a_linked_memories_folder_is_left_alone() {
        let root = link_test_kit::TempDir::new("hermes-native-link");
        let (home, elsewhere) = (root.join("home"), root.join("elsewhere"));
        std::fs::create_dir(&home).unwrap();
        std::fs::create_dir(&elsewhere).unwrap();
        let memory = "Its own.\n§\n(from link) theirs\n";
        std::fs::write(elsewhere.join("MEMORY.md"), memory).unwrap();
        std::os::unix::fs::symlink(&elsewhere, home.join("memories")).unwrap();
        set_up(&home, None).unwrap();
        assert_eq!(
            std::fs::read_to_string(elsewhere.join("MEMORY.md")).unwrap(),
            memory
        );
    }
}
