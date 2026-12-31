//! Configuring OpenClaw: what configure reads, its `.env`, its MCP
//! servers and the config sections it sets.

use super::*;
use crate::workarounds::boot_identity as boot;
use link_files::nofollow::Dir;
use link_format::Reported;
use link_harness_contract::harness::traces::Sent;
use std::process::Stdio;
use std::time::Duration;

/// The MCP servers Link added to OpenClaw's settings, in its home's
/// `.openclaw/`, so it removes only its own.
pub(crate) const TOOLS_RECORD: &str = "link-tools.json";

/// What [`configure`] tells OpenClaw for `settings` at `prefix`, as bytes to
/// tell whether it changed since the last one. Taken from what it writes,
/// never from the settings less a list of names: Link hands addresses
/// holding each start's own secret, and one more of them would run
/// OpenClaw's CLI at every start. What `.env` holds is refreshed on every
/// configure, so a key or an address that changed is none of it.
pub(super) fn told(settings: &Settings, prefix: &Path) -> anyhow::Result<Vec<u8>> {
    let model = &settings.model;
    let facts = settings.model_facts.as_ref().map(|known| &known.facts);
    Ok(serde_json::to_vec(&(
        sections(settings, prefix)?,
        providers(model, facts),
        &model.provider,
        model_id(model),
        model.base_url.is_some(),
    ))?)
}

/// Refreshes the values OpenClaw reads from `.env`. This is deliberately
/// apart from its structural configuration: keys can rotate at every
/// start, while the JSON they support usually does not change.
pub(super) fn configure_environment(settings: &Settings) -> Result<(), Report> {
    let env_file = prefix().join(".env");
    // Link's own gateway token, kept across runs.
    let token = link_secretive::Secret::new(
        // Link's key for this start, which its bridge sends: else its own.
        match (
            &settings.endpoint_key,
            harness::read_env_file(&env_file, "LNK_OPENCLAW_GATEWAY_TOKEN")?,
        ) {
            (Some(key), _) => key.expose_owned(),
            (None, Some(token)) => token,
            (None, None) => harness::random_token().within("making its gateway token")?,
        },
    );
    let model = &settings.model;
    if model.provider == "local" {
        return Err(
            Report::error(sentence!("OpenClaw runs local models through Ollama only."))
                .why(sentence!("For another runtime, use Hermes or an API key."))
                .next(cmd!("lnk agent harness set hermes"), "use Hermes instead")
                .exit(Exit::Usage),
        );
    }
    let mut secrets = vec![
        ("ANTHROPIC_API_KEY", None),
        ("OPENAI_API_KEY", None),
        ("OPENROUTER_API_KEY", None),
        // OpenClaw's marker for a local Ollama, which needs no key.
        (
            "OLLAMA_API_KEY",
            (model.provider == "ollama").then_some("ollama-local"),
        ),
        // Where each secret is written: its `.env`, mode 600, which
        // OpenClaw reads; never a command line.
        ("LNK_OPENCLAW_GATEWAY_TOKEN", Some(token.expose().as_str())),
        // The model's address, which holds the proxy's secret for a
        // model on this machine: its provider's entry names the variable.
        // Gone only once no entry names it (below).
        (MODEL_URL, model.base_url.as_deref()),
        // Link's bridge carries every connection: no bot's token here.
        ("TELEGRAM_BOT_TOKEN", None),
        ("SLACK_BOT_TOKEN", None),
        ("SLACK_APP_TOKEN", None),
        ("DISCORD_BOT_TOKEN", None),
    ];
    for entry in &mut secrets {
        if Some(entry.0) == model.key_env() {
            entry.1 = Some(model.api_key.expose());
        }
    }
    secrets.retain(|(name, value)| *name != MODEL_URL || value.is_some());
    harness::merge_env_file(&own(env_file), &secrets).within("writing its .env")?;
    Ok(())
}

/// Refresh native MCP endpoints even when only the proxy's address or
/// credential changed, without invoking the structural Node CLI.
pub(super) fn configure_endpoints(settings: &Settings) -> Result<(), Report> {
    Ok(endpoints_in(&link_files::home_dir(), settings)?)
}

/// Link's tools at their own addresses, as `configure` kept them for
/// `serve`, in OpenClaw's home `prefix`.
pub(super) fn served_tools(prefix: &Path) -> PathBuf {
    prefix.join("link-served.json")
}

/// The hub's key, the gateway's token too, in its `.env`.
pub(super) const ENDPOINT_KEY: &str = "LNK_OPENCLAW_GATEWAY_TOKEN";

/// [`configure_endpoints`] of home `home`.
fn endpoints_in(home: &std::path::Path, settings: &Settings) -> anyhow::Result<()> {
    let prefix = crate::installing::prefix_in(home);
    let own = |name| Kept::in_home(home, prefix.join(name));
    // Each at the hub, which says whose message a call answers and passes it
    // on: one set for every chat, as OpenClaw takes no session's own.
    let tools = link_harness_hub::Tools::of(settings);
    tools.keep(home, &served_tools(&prefix))?;
    let key = harness::read_env_file(&prefix.join(".env"), ENDPOINT_KEY)?
        .within("the hub has no key for its tools' addresses")?;
    let servers = tools.addresses(crate::endpoint_port(), &key.into());
    let gone = harness::tools_gone(&own(TOOLS_RECORD), &servers)?;
    write_mcp_servers(&own("openclaw.json"), &servers, &gone)
}

/// `path` of this home, which the agent writes: never followed out of it.
fn own(path: PathBuf) -> Kept {
    Kept::in_home(&link_files::home_dir(), path)
}

/// OpenClaw's settings in home `home`, which is leaving Link, set aside where
/// OpenClaw couldn't read them either.
pub(super) fn set_aside_unread(home: &Path) -> anyhow::Result<()> {
    let path = crate::installing::prefix_in(home).join("openclaw.json");
    home_files::set_aside_unread(home, &path, |text| match crate::json5::parse(text) {
        Ok(serde_json::Value::Object(_)) => Ok(()),
        Ok(_) => Err("it isn't an object".to_string()),
        Err(err) => Err(err.to_string()),
    })
}

/// Sets OpenClaw up for `settings`: whether all of it is done. What it
/// couldn't unset is said, and left for the next start to unset.
pub(super) fn configure(settings: &Settings) -> Result<bool, Report> {
    if !bin().is_file() {
        return Err(Report::error(sentence!("OpenClaw isn't installed."))
            .next(cmd!("lnk agent start"), "install it by starting the agent"));
    }
    // An older install's config, which this release's `config set`
    // refuses until its doctor has taken it in: the doctor first.
    if prefix().join("openclaw.json").is_file() {
        doctor()?;
    }
    let model = &settings.model;
    // Link's bridge carries every connection: the sections of OpenClaw's
    // channels that are plugins of their own are unset, Telegram's off
    // ([`sections`]).
    let config = prefix().join("openclaw.json");
    let mut whole = true;
    for connection in CHANNELS_OFF {
        if !held(&config, &["channels", connection]) {
            continue;
        }
        let unset = harness::run_quiet(openclaw().args([
            "config",
            "unset",
            &format!("channels.{connection}"),
        ]));
        whole &= unset.is_ok();
        harness::note_run_failed(&format!("unset OpenClaw's {connection} channel"), unset);
    }
    let facts = settings.model_facts.as_ref().map(|known| &known.facts);
    let providers = providers(model, facts);
    let record = own(prefix().join(PROVIDERS_SET));
    // Another model's, set earlier: OpenClaw would pick it when no model
    // is named. Only those Link set; gone already is fine. One that
    // doesn't go stays in the record, to be unset next time.
    let mut kept = Vec::new();
    for name in providers_gone(&record, &providers)? {
        if !held(&config, &["models", "providers", name]) {
            continue;
        }
        let unset = harness::run_quiet(openclaw().args([
            "config",
            "unset",
            &format!("models.providers.{name}"),
        ]));
        if unset.is_err() {
            harness::note_run_failed(&format!("unset OpenClaw's provider {name}"), unset);
            kept.push(name);
        }
    }
    // All of it in one run of its CLI, which takes seconds to start: a run
    // per section would be most of a start.
    let set: Vec<serde_json::Value> = sections(settings, &prefix())?
        .into_iter()
        .map(|(path, value)| json!({"path": path, "value": value}))
        .chain(providers.iter().filter_map(|(name, entry)| {
            let path = format!("models.providers.{name}");
            Some(json!({"path": path, "value": entry.as_ref()?}))
        }))
        .collect();
    let set = serde_json::Value::from(set).to_string();
    boot::run_quiet(openclaw().args(["config", "set", "--batch-json", &set, "--merge"]))?;
    searching::record(&own(prefix().join(searching::NOTES_SET)), &notes(settings))?;
    record_providers(&record, &providers, &kept)?;
    whole &= kept.is_empty();
    // No entry names the model's address now: OpenClaw refuses a config
    // naming a variable that isn't set, so it goes only then.
    if model.base_url.is_none() && kept.is_empty() {
        harness::merge_env_file(&own(prefix().join(".env")), &[(MODEL_URL, None)])
            .within("writing its .env")?;
    }
    // A fresh install skipped onboarding, which sets up and migrates the
    // state database; the gateway refuses to start until this has run.
    // It runs here, in the box and its setup sandbox (`<name>-setup`),
    // while the gateway is stopped. Once per install of this release
    // (an upgrade migrates it again), until it succeeds.
    // Silent: its report is long, and shows only if doctor fails.
    doctor()?;
    // A hosted model's key is Link's to give, through its proxy: OpenClaw's
    // own copy of it goes, once doctor has taken an older install's
    // profiles in.
    let hosted = providers
        .iter()
        .any(|(name, entry)| *name == model.provider && *name != "ollama" && entry.is_some());
    if hosted && doctor_ran() {
        forget_keys(&model.provider);
    }
    match model_id(model) {
        // `models set` accepts a model its catalog doesn't list yet.
        Some(id) => boot::run_quiet(openclaw().args(["models", "set", &id]))?,
        // No model named: OpenClaw's own default for the provider.
        None if held(&config, &["agents", "defaults", "model"]) => {
            let unset =
                harness::run_quiet(openclaw().args(["config", "unset", "agents.defaults.model"]));
            whole &= unset.is_ok();
            harness::note_run_failed("unset OpenClaw's default model", unset);
        }
        None => {}
    }
    // Its own memory search answers from an index: one not built yet has
    // the agent tell its owner to run `openclaw`, which they may not have.
    let indexed = run_within(openclaw().args(["memory", "index"]), INDEXING);
    harness::note_run_failed("build OpenClaw's memory index", indexed);
    Ok(whole)
}

/// The key profiles of `provider` a listing (`models auth list --json`)
/// names: an API key's or a token's, never a login's (OAuth), which
/// can't be given another way.
fn key_profiles(listed: &serde_json::Value, provider: &str) -> Vec<String> {
    listed["profiles"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|p| p["provider"] == provider)
        .filter(|p| matches!(p["type"].as_str(), Some("api_key" | "token")))
        .filter_map(|p| p["id"].as_str().map(str::to_string))
        .collect()
}

/// The files an older install kept auth profiles in, in `folder`, an
/// agent's: `auth-profiles.json`, and the backups doctor keeps
/// beside it once it has taken them in.
fn profile_files(folder: &Dir) -> std::io::Result<Vec<std::ffi::OsString>> {
    let mut files = folder.names()?;
    files.retain(|name| name.as_encoded_bytes().starts_with(b"auth-profiles"));
    Ok(files)
}

/// OpenClaw's own copies of `provider`'s key: each key profile logged
/// out of each agent's store, and the files an older install kept them
/// in, which doctor has taken in, removed. One that doesn't go is said.
fn forget_keys(provider: &str) {
    let listing = openclaw()
        .args(["models", "auth", "list", "--provider", provider, "--json"])
        .output();
    let listed = match listing {
        Ok(o) if o.status.success() => serde_json::from_slice::<serde_json::Value>(&o.stdout)
            .map_err(|err| anyhow::anyhow!("its listing wasn't JSON: {err}")),
        Ok(o) => Err(anyhow::anyhow!(
            "it ended with {}: {}",
            o.status,
            harness::stderr_tail(&o.stderr)
        )),
        Err(err) => Err(anyhow::anyhow!("{err}")),
    };
    let listed = match listed {
        Ok(listed) => listed,
        Err(err) => {
            harness::note_run_failed(&format!("list OpenClaw's keys for {provider}"), Err(err));
            return;
        }
    };
    for id in key_profiles(&listed, provider) {
        if let Err(err) =
            harness::run_quiet(openclaw().args(["models", "auth", "logout", &id, "--yes"]))
        {
            link_format::aside(
                Report::warning(sentence!(
                    "OpenClaw still holds a key of its own for {}.",
                    provider.to_string()
                ))
                .why(sentence!(
                    "The system said: {}.",
                    Foreign::new(&format!("{err:#}"))
                )),
            );
        }
    }
    match agent_folders(&prefix()) {
        Ok(folders) => {
            for (folder, at) in folders {
                match profile_files(&folder) {
                    Ok(files) => {
                        for file in files {
                            let removed = folder.remove_file(&file);
                            link_format::aside_unless_missing(&at.join(&file), removed);
                        }
                    }
                    failed => failed.reported(&format!("list {}", at.display())),
                }
            }
        }
        failed => failed.reported("list its agents' folders"),
    }
}

/// Each agent's own folder in OpenClaw home `root` (`agents/<agent>/agent`),
/// and where it is. A link among them leads out of the home, to what isn't
/// the home's to change: it's never followed.
fn agent_folders(root: &Path) -> std::io::Result<Vec<(Dir, PathBuf)>> {
    let mut folders = Vec::new();
    let Some(agents) = home_files::own_folders(root, &["agents"])? else {
        return Ok(folders);
    };
    for agent in agents.names()? {
        if let Some(agent_home) = home_files::own_folder(&agents, &agent)?
            && let Some(folder) = home_files::own_folder(&agent_home, "agent".as_ref())?
        {
            folders.push((folder, root.join("agents").join(agent).join("agent")));
        }
    }
    Ok(folders)
}

/// Secrets `values` taken out of a copy of an install in home `home`,
/// before OpenClaw starts there: every SQLite database of its keeps none
/// ([`crate::key_stores::forget`]), and in each agent's auth profiles
/// files each profile holding one goes, and a file left with none goes
/// with it. A link in the copy is never followed.
pub(super) fn forget_values(home: &Path, values: &[link_secretive::Secret]) -> anyhow::Result<()> {
    let values: Vec<&str> = values.iter().map(|v| v.expose().as_str()).collect();
    let root = home.join(".openclaw");
    let reading = || format!("reading {}", root.display());
    // The copy's own home: a link there leads out of it.
    if home_files::own_folders(home, &[".openclaw"])
        .within(reading())?
        .is_none()
    {
        return Ok(());
    }
    crate::key_stores::forget(&root, &values)?;
    for (folder, at) in agent_folders(&root).within(reading())? {
        for name in profile_files(&folder).within(format!("reading {}", at.display()))? {
            let file = at.join(&name);
            let Some(bytes) = home_files::read_own(&folder, &name)
                .within(format!("reading {}", file.display()))?
            else {
                continue;
            };
            let text = String::from_utf8(bytes).within(format!("reading {}", file.display()))?;
            if !values.iter().any(|v| text.contains(v)) {
                continue;
            }
            match without(&text, &values) {
                Some(kept) => folder.write_whole(&name, kept.as_bytes(), 0o600),
                None => folder.remove_file(&name),
            }
            .within(format!("taking secrets out of {}", file.display()))?;
        }
    }
    Ok(())
}

/// Each auth profile store in OpenClaw's home `root`, by the file it's
/// in: its databases' ([`crate::key_stores`]), then each agent's
/// `auth-profiles.json`.
pub(super) fn profile_stores(root: &Path) -> anyhow::Result<Vec<(PathBuf, serde_json::Value)>> {
    let mut stores = crate::key_stores::stores(root)?;
    for agent in crate::key_stores::agents(root)? {
        let file = agent.join("agent/auth-profiles.json");
        if file.is_file() {
            let reading = || format!("reading {}", file.display());
            let text = std::fs::read_to_string(&file).within(reading())?;
            let store = serde_json::from_str(&text).within(reading())?;
            stores.push((file, store));
        }
    }
    Ok(stores)
}

/// `secrets <root>`: each key OpenClaw keeps in an auth profile store in
/// its home `root`, as the contract's `stored` JSON: its databases' stores
/// ([`crate::key_stores`], where its own onboarding writes the key it's
/// given), then each agent's `auth-profiles.json`. An API key's or a
/// token's, never a sign-in's, named by its provider's variable
/// (`ANTHROPIC_API_KEY`); then what its secret store and settings keep
/// ([`crate::kept`]); each value once. A link to nothing where one goes is
/// said and passed over. Link makes each its own, as a `.env`'s, and takes
/// it out of the copy with `clean` ([`forget_values`]).
pub(super) fn stored(root: &Path) -> anyhow::Result<String> {
    let mut variables: Vec<serde_json::Value> = Vec::new();
    // Where its settings send keys.
    let config = crate::kept::config(root)?;
    let mut sent = Vec::new();
    link_harness_contract::harness::key_names::pairs(&config, &mut sent);
    let (kept, tools) = crate::kept::found(root)?;
    sent.extend(tools.into_iter().map(|name| Sent {
        name,
        to: String::new(),
    }));
    // Settings kept in a file of their own aren't read here.
    if includes(&config) {
        sent.push(Sent {
            name: "*".into(),
            to: "an address in settings it includes from another file".into(),
        });
    }
    for (_, store) in &profile_stores(root)? {
        for profile in store["profiles"]
            .as_object()
            .into_iter()
            .flat_map(|p| p.values())
        {
            // A key it reads from the environment goes where its provider's
            // address says.
            if let (Some(name), Some(provider)) = (
                profile["keyRef"]["id"].as_str(),
                profile["provider"].as_str(),
            ) && profile["keyRef"]["source"] == "env"
                && let Some(to) = config["models"]["providers"][provider]["baseUrl"].as_str()
            {
                sent.push(Sent {
                    name: name.to_string(),
                    to: to.to_string(),
                });
            }
            let held = match profile["type"].as_str() {
                Some("api_key") => &profile["key"],
                Some("token") => &profile["token"],
                _ => continue,
            };
            let (Some(value), Some(provider)) = (held.as_str(), profile["provider"].as_str())
            else {
                continue;
            };
            if value.trim().is_empty() || variables.iter().any(|v| v["value"] == value) {
                continue;
            }
            let name = link_harness_contract::harness::key_names::of_provider(provider);
            variables.push(serde_json::json!({"name": name, "value": value}));
        }
    }
    for (name, value) in kept {
        if !variables.iter().any(|v| v["value"] == value.as_str()) {
            variables.push(serde_json::json!({"name": name, "value": value}));
        }
    }
    Ok(link_harness_contract::harness::key_names::answered(
        variables,
        sent,
        &[],
    ))
}

/// Whether settings `value` take any of themselves from another file.
fn includes(value: &serde_json::Value) -> bool {
    match value {
        serde_json::Value::Object(fields) => {
            fields.contains_key("$include") || fields.values().any(includes)
        }
        serde_json::Value::Array(items) => items.iter().any(includes),
        _ => false,
    }
}

/// Profiles file `text` without the profiles holding any of `values`, as
/// JSON; none when no profile is left, or it isn't a profiles file.
fn without(text: &str, values: &[&str]) -> Option<String> {
    let mut file: serde_json::Value = serde_json::from_str(text).ok()?;
    let profiles = file.get_mut("profiles")?.as_object_mut()?;
    profiles.retain(|_, p| {
        let held = p.to_string();
        !values.iter().any(|v| held.contains(v))
    });
    if profiles.is_empty() {
        return None;
    }
    serde_json::to_string_pretty(&file).ok()
}

/// One of OpenClaw's commands, as `configure` runs it: on a Mac with
/// Local Link's answer to its boot question ([`boot::prepare`]) and a
/// temporary folder its broker's socket fits in. It opens its settings by
/// their path, so a link there is its own to follow.
pub(super) fn openclaw() -> Command {
    let mut command = link_secretive::process::command(bin());
    command.env_remove("OPENCLAW_HOME").envs(crate::FS_SAFE);
    boot::prepare(&mut command, &crate::installing::programs_root());
    crate::workarounds::spawn_broker::prepare(&mut command);
    command
}

/// Each server as OpenClaw's MCP server: at its address, over
/// streamable HTTP.
/// Each server, as [`mcp_servers`] makes it, written into OpenClaw's
/// config, `file`, under `mcp.servers`, and those `gone` taken out; the
/// rest of it as it was. Written here, never with `openclaw config set`:
/// an address holds the proxy's secret, and a command's arguments are any
/// user's to see. The file is this user's alone. It's read as OpenClaw
/// reads it, so one edited by hand into JSON5 (comments, trailing commas)
/// goes on, and written as JSON, as `openclaw config set` writes it.
pub(super) fn write_mcp_servers(
    file: &Kept,
    servers: &std::collections::BTreeMap<String, String>,
    gone: &[String],
) -> anyhow::Result<()> {
    let mut config: serde_json::Value = file
        .settings(crate::json5::parse)?
        .unwrap_or_else(|| json!({}));
    let root = config
        .as_object_mut()
        .within(format!("reading {} as an object", file.path().display()))?;
    let mcp = root.entry("mcp").or_insert_with(|| json!({}));
    if !mcp.is_object() {
        *mcp = json!({});
    }
    let listed = mcp
        .as_object_mut()
        .expect("an object")
        .entry("servers")
        .or_insert_with(|| json!({}));
    if !listed.is_object() {
        *listed = json!({});
    }
    let listed = listed.as_object_mut().expect("an object");
    for name in gone {
        listed.remove(name);
    }
    for (name, server) in mcp_servers(servers) {
        listed.insert(name.clone(), server);
    }
    file.write(serde_json::to_string_pretty(&config)?.as_bytes())?;
    Ok(())
}

fn mcp_servers(
    servers: &std::collections::BTreeMap<String, String>,
) -> Vec<(&String, serde_json::Value)> {
    // Longer than the tool's own limit, which ends the call.
    let patience = harness::tool_limits::PATIENCE.as_secs() * 1000;
    let server = |url| {
        json!({
            "url": url,
            "transport": "streamable-http",
            "requestTimeoutMs": patience,
        })
    };
    servers
        .iter()
        .map(|(name, url)| (name, server(url)))
        .collect()
}

/// Whether OpenClaw's settings at `config` hold anything at `path`. None
/// there holds nothing; one that can't be read may hold it, and
/// OpenClaw says.
fn held(config: &Path, path: &[&str]) -> bool {
    let text =
        match home_files::read(config).and_then(|bytes| bytes.map(home_files::text).transpose()) {
            Ok(Some(text)) => text,
            Ok(None) => return false,
            Err(err) => {
                link_format::aside_failed("read OpenClaw's settings", &err);
                return true;
            }
        };
    let Ok(mut value) = crate::json5::parse(&text) else {
        return true;
    };
    path.iter().all(|key| {
        value
            .get_mut(*key)
            .map(serde_json::Value::take)
            .is_some_and(|v| {
                value = v;
                true
            })
    })
}

/// OpenClaw's channels that are plugins of their own, and WhatsApp:
/// their sections unset at every start, as Link's bridge carries every
/// connection, so none is kept on.
const CHANNELS_OFF: &[&str] = &["slack", "discord", "signal", "whatsapp"];

/// The config sections Link sets, merged into whatever else is there.
/// The gateway's token in OpenClaw's config: the variable its `.env`
/// holds it in, which OpenClaw reads (`${VAR}` in a config value).
const GATEWAY_TOKEN_VAR: &str = "${LNK_OPENCLAW_GATEWAY_TOKEN}";

pub(super) fn sections(
    settings: &Settings,
    prefix: &Path,
) -> anyhow::Result<Vec<(&'static str, serde_json::Value)>> {
    let mut sections = vec![
        (
            "gateway",
            json!({
                "mode": "local",
                "port": port(),
                "bind": "loopback",
                // The token itself is in its `.env`, never on the command
                // line that sets this: OpenClaw reads the variable.
                "auth": {"mode": "token", "token": GATEWAY_TOKEN_VAR},
                // Its chat completions off: Link's bridge reaches it over ACP, through the hub.
                "http": {"endpoints": {"chatCompletions": {"enabled": false}}},
                // Only Link starts it again: restarted by itself, it keeps
                // its start's scope, and runs what was cut off again.
                "reload": {"mode": "off"},
            }),
        ),
        ("commands", json!({"restart": false})),
        // OpenClaw works on a goal in turns of its own. By default a
        // message sent meanwhile joins that turn, and `openclaw acp` ends
        // the message's own with no answer.
        ("messages.queue", json!({"mode": "followup"})),
        (
            "agents.defaults",
            json!({"workspace": prefix.join("workspace")}),
        ),
        ("logging", json!({"file": prefix.join("logs/openclaw.log")})),
        ("discovery.mdns", json!({"mode": "off"})),
        ("browser", browser(settings, cfg!(target_os = "macos"))),
        // Link's bridge carries Telegram too.
        ("channels.telegram", json!({"enabled": false})),
        // Link's scheduler fires the agent's schedules: OpenClaw's own
        // cron off, as its channels are, and its cron tool denied, so the
        // agent sets a schedule with Link's scheduler, never one that
        // would never fire.
        ("cron", json!({"enabled": false})),
        // A command left in the background wakes no turn as it ends: Link
        // asked for none, so its answer would reach no chat. OpenClaw then
        // has the agent collect what it said.
        (
            "tools",
            json!({"deny": denied(prefix)?, "exec": {"notifyOnExit": false}}),
        ),
    ];
    let config = home_files::settings(&prefix.join("openclaw.json"), crate::json5::parse)?;
    sections.push((
        "memory.search",
        searching::section(
            &config.unwrap_or_default(),
            &notes(settings),
            &prefix.join(searching::NOTES_SET),
        )?,
    ));
    // Its update checks and its telemetry, off.
    sections.extend(crate::telemetry::sections());
    Ok(sections)
}

/// The agent's `memory` folder, where every harness's notes are.
fn notes(settings: &Settings) -> PathBuf {
    settings.files.join(harness::layout::MEMORY)
}

/// The most a start waits for OpenClaw to index its notes: with many, or a
/// slow embedding model, OpenClaw goes on with it as it runs.
const INDEXING: Duration = Duration::from_secs(30);

/// Runs `command`, ended with what it started once `most` has passed: an
/// error then, or when it fails, with what it said on stderr.
#[expect(
    clippy::disallowed_methods,
    reason = "polls a program of its own until it ends or its time is up"
)]
fn run_within(command: &mut Command, most: Duration) -> anyhow::Result<()> {
    use std::io::Read;
    use std::os::unix::process::CommandExt;
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .process_group(0)
        .spawn()
        .within("running openclaw")?;
    let mut stderr = child.stderr.take().within("no stderr")?;
    let said = std::thread::spawn(move || {
        let mut said = Vec::new();
        stderr.read_to_end(&mut said).map(|_| said)
    });
    let until = std::time::Instant::now() + most;
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if std::time::Instant::now() >= until {
            // SAFETY: signals the group of a child not yet waited for.
            unsafe { libc::kill(-(child.id() as i32), libc::SIGKILL) };
            child.wait()?;
            anyhow::bail!("it wasn't done in {} s", most.as_secs());
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    if status.success() {
        return Ok(());
    }
    let said = said.join().ok().within("reading what it said")??;
    anyhow::bail!("{status}: {}", harness::stderr_tail(&said))
}

/// The tools OpenClaw's config at `prefix` denies, with its native cron
/// tool among them: `config set --merge` replaces a list, so the agent's
/// own denials are kept by naming them again.
fn denied(prefix: &Path) -> anyhow::Result<Vec<String>> {
    let config = home_files::settings(&prefix.join("openclaw.json"), crate::json5::parse)?;
    let mut denied: Vec<String> = config
        .as_ref()
        .and_then(|config| config["tools"]["deny"].as_array())
        .into_iter()
        .flatten()
        .filter_map(|tool| tool.as_str().map(str::to_owned))
        .collect();
    if !denied.iter().any(|tool| tool == NATIVE_CRON_TOOL) {
        denied.push(NATIVE_CRON_TOOL.into());
    }
    Ok(denied)
}

/// OpenClaw's own tool that sets a schedule on its cron.
const NATIVE_CRON_TOOL: &str = "cron";

/// `openclaw doctor --fix`, once per install of this release, until it
/// succeeds: it migrates an older install's config and state database.
/// Silent: its report is long, and shows only if doctor fails.
fn doctor() -> Result<(), Report> {
    if !doctor_ran() {
        match boot::run_quiet(openclaw().args(["doctor", "--fix", "--non-interactive"])) {
            Ok(()) => {
                home_files::write_in(&link_files::home_dir(), &doctored(), VERSION.as_bytes())
                    .within("recording its doctor")?
            }
            // Its boot question unanswered on a Mac: no start gets past it.
            Err(boot::Failed::Unanswered) => return Err(boot::unanswered()),
            Err(boot::Failed::Ran(err)) => link_format::aside(
                Report::warning(sentence!("The OpenClaw doctor reported a problem."))
                    .why(sentence!(
                        "The system said: {}.",
                        Foreign::new(&format!("{err:#}"))
                    ))
                    .next(
                        cmd!("lnk agent start"),
                        "start anyway; it runs the doctor again",
                    ),
            ),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
