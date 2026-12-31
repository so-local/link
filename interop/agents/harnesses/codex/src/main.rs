//! `lnk-codex`: the Codex adapter. `lnk-agent` runs it; see
//! `link_harness_contract::harness` for the commands.
//!
//! Codex runs as the ACP organization's adapter,
//! `codex-acp`, installed from npm at a pinned version
//! ([`VERSION`]) on a pinned Node ([`NODE`]) of its own, all in
//! `~/.lnk/data/harnesses/codex`. This program is its endpoint (`serve`): ACP on its
//! port's `/acp`, each thread a session of one `codex-acp` behind
//! it, through the hub (`link_harness_hub`). Codex's own folder
//! (`CODEX_HOME`) is `~/.lnk/data/harnesses/codex/codex`, never the owner's
//! `~/.codex`: its `config.toml` and its `AGENTS.md`, whose Link block
//! holds who the agent is. Link's tools go with each session, as its
//! `mcpServers` (`link_harness_hub::Tools`). Its API key is in Link's env file,
//! handed to it in its environment, never on a command line.

mod features;
mod sandbox;
mod telemetry;

use link_codex::cli::Command;
use std::{io::Read, path::PathBuf};

use anyhow::bail;
use link_format::{
    Done, Exit, Foreign, Note, Out, Path, Prose, Report, Sentence, WithinExt, cmd, phrase, sentence,
};
use link_harness_contract::harness::guarding::SandboxedBy;
use link_harness_contract::harness::home_files::Kept;
use link_harness_contract::harness::set_aside;
use link_harness_contract::harness::traces::{self, Kind, Trace};
use link_harness_contract::harness::{self, Launch, Settings, identity, tool_limits};
use serde_json::Value;

// Installer pins are generated from this owner's authoritative records.
include!(concat!(env!("OUT_DIR"), "/installer-pins.rs"));

/// The npm package Link installs.
const PACKAGE: &str = "@agentclientprotocol/codex-acp";

/// Its endpoint's port: this, unless Link gives the agent another base
/// port (`LNK_PORT`).
fn port() -> u16 {
    harness::base_port(18840)
}

fn main() -> std::process::ExitCode {
    // Safe to hold a secret before anything else: no core dump, no other
    // process of this user reading it.
    link_secretive::process::guard();
    link_core::describe_component!();
    link_settings::output::run(try_main)
}

/// A failure with its own words as the why: `headline` says what didn't
/// happen, `err` what stopped it, and the retry is what was typed.
fn failed(out: &Out, headline: Sentence, err: anyhow::Error) -> Report {
    Report::error(headline)
        .why(Prose::from(Sentence::adopt(&format!("{err:#}"))))
        .next(out.typed(), phrase!("try again"))
        .cause(err)
}

/// An answer for the program that runs it (`lnk agent`): one line of JSON.
fn answer(out: &mut Out, json: serde_json::Result<String>) -> Result<(), Report> {
    let text = json.within("writing its answer")?;
    out.data(format!("{text}\n").as_bytes());
    Ok(())
}

fn try_main(out: &mut Out) -> Result<Done, Report> {
    link_files::layout::check_exec_environment().within("checking the program directory")?;
    match link_codex::cli::parse() {
        Command::Uninstall(given) => {
            let args = &given;
            uninstall(args)?;
            return Ok(Done::shown());
        }

        Command::CodexContract(_) => answer(out, serde_json::to_string(&contract()))?,
        Command::CodexInstall(_) => return install(out),
        Command::CodexConfigure(_) => {
            let mut input = String::new();
            std::io::stdin()
                .read_to_string(&mut input)
                .within("reading settings on stdin")?;
            let settings = serde_json::from_str(&input).within("reading settings on stdin")?;
            configure(out, &settings)?;
        }
        Command::CodexCommand(_) => answer(out, serde_json::to_string(&launch()?))?,
        Command::CodexHealth(_) => {
            if !harness::http_ok(port(), "/health") {
                return Ok(Done::passed(1));
            }
        }
        Command::CodexEndpoint(_) => {
            let url = format!(
                "http://127.0.0.1:{}{}",
                port(),
                link_connection_contract::acp::ACP_PATH
            );
            answer(out, serde_json::to_string(&url))?;
        }
        // It speaks no connection itself: Link carries them.
        Command::CodexConnections(_) => answer(out, serde_json::to_string(&Vec::<Value>::new()))?,
        // Its state holds no version: nothing to refuse.
        Command::CodexWritten(_) => {
            answer(out, serde_json::to_string(&traces::Written::default()))?
        }
        Command::CodexLogins(_) => answer(out, serde_json::to_string(&logins()))?,
        Command::CodexTraces(_) => answer(out, serde_json::to_string(&*TRACES))?,
        Command::StateExport(_) => answer(out, serde_json::to_string(&export(&root())?))?,
        Command::StateShow(_) => answer(out, serde_json::to_string(&state()))?,
        Command::CodexInternetHosts(_) => answer(out, serde_json::to_string(&HOSTS))?,
        // Only any program: it runs the Node it installed in its home. It
        // runs in Link's sandbox with its own turned off, its model
        // through Link's proxy ([`sandbox`]).
        Command::CodexNeeds(_) => {
            let needs = harness::Needs {
                needs: vec![harness::Need::runs(
                    &programs_root(),
                    "Codex runs its own programs, and the commands your agent asks for",
                )],
                // Its install unpacks Node and runs its npm in the folder
                // it installs into.
                install_runs_downloads: true,
                ..Default::default()
            };
            answer(out, serde_json::to_string(&needs))?;
        }
        Command::CodexServe(_) => serve()?,
    }
    Ok(Done::shown())
}

/// What it answers about itself. It reaches the model at the proxy's
/// address (`Model.base_url`), so the proxy can hold the key. The hub
/// proves its endpoint's key, reads which agent a message is for and
/// writes its sender into its text. It carries no ASP state: a
/// switch names its conversations as left behind.
fn contract() -> harness::Contract {
    harness::Contract {
        providers: ["openai", "openrouter", "ollama", "local"]
            .map(String::from)
            .to_vec(),
        proof: true,
        agent: true,
        from: true,
        // Its images; the hub fits the rest to what it reads.
        parts: true,
        // Who the agent is, in its AGENTS.md's Link block.
        identity: true,
        set_aside: SET_ASIDE.clone(),
        instructions: true,
        features: Some(features::honors()),
        logins: true,
        ..harness::Contract::new(true)
    }
}

/// What stays in its home as its agent leaves Link's sandbox
/// (`set_aside.toml`): the rest goes aside.
static SET_ASIDE: std::sync::LazyLock<set_aside::Declared> = std::sync::LazyLock::new(|| {
    set_aside::Declared::read(include_str!("set_aside.toml")).expect("the adapter's set_aside.toml")
});

/// The providers a login of Codex's own reaches past Link: none. Link
/// makes `link` its model provider, at Link's address and with a key from
/// the environment ([`own_config`]), without `requires_openai_auth`.
/// Codex 0.179.0 sends such a provider's requests to its `base_url`
/// whatever the login (`ModelProviderInfo::to_api_provider`) and never
/// with the login (`resolve_provider_auth`, whose own test is
/// `custom_provider_does_not_inherit_ambient_auth_headers`); codex-acp
/// 2.17.0 starts and resumes each thread with the configured provider
/// (`getResumeModelProvider`).
fn logins() -> harness::logins::Logins {
    harness::logins::Logins::default()
}

/// Where it writes when it isn't boxed: its folder, Codex's own
/// folder in it. Never the owner's `~/.codex`.
static TRACES: std::sync::LazyLock<Vec<Trace>> = std::sync::LazyLock::new(|| {
    vec![Trace {
        kind: Kind::Home,
        path: format!(
            "~/{}",
            link_files::layout::Hidden::Codex
                .relative_to_home()
                .display()
        )
        .into(),
        ran: None,
    }]
});

/// Codex's mutable home, apart from its installed programs.
fn root() -> PathBuf {
    root_in(&link_files::home_dir())
}

/// [`root`] in home `home`.
fn root_in(home: &std::path::Path) -> PathBuf {
    link_files::layout::Hidden::Codex.at_default(&link_files::layout::Root::Hidden.default_in(home))
}

/// Codex's own folder (`CODEX_HOME`) in root `root`.
fn codex_dir(root: &std::path::Path) -> PathBuf {
    root.join("codex")
}

fn programs_root() -> PathBuf {
    link_files::layout::exec_in(
        link_files::layout::Hidden::CodexPrograms,
        &link_files::home_dir(),
    )
}

fn node_dir() -> PathBuf {
    programs_root().join(format!("node-v{NODE}"))
}

/// Where Node is unpacked before it goes to [`node_dir`]: beside it, so
/// the rename stays on one file system, which the root may not share.
fn node_aside() -> PathBuf {
    node_dir().with_file_name(format!(".node-v{NODE}"))
}

/// Where npm installs the adapter (`--prefix`).
fn prefix() -> PathBuf {
    programs_root().join("acp")
}

/// The installed package's folder.
fn package_dir() -> PathBuf {
    prefix().join("lib/node_modules").join(PACKAGE)
}

/// The installed adapter's program, as its package names it, which
/// Node runs.
fn entry() -> PathBuf {
    prefix().join("bin/codex-acp")
}

/// Where `install` puts this program, which the sandbox runs it from.
fn installed() -> PathBuf {
    programs_root().join("bin/lnk-codex")
}

/// What Link keeps for the endpoint: its key and the model's.
fn link_env() -> PathBuf {
    link_env_in(&root())
}

/// [`link_env`] in root `root`.
fn link_env_in(root: &std::path::Path) -> PathBuf {
    root.join("link.env")
}

/// Each thread's session.
fn sessions_file() -> PathBuf {
    root().join("threads.json")
}

/// Link's tools, as `configure` kept them for `serve`.
fn tools_file() -> PathBuf {
    root().join("tools.json")
}

/// `uninstall` (`link_core::uninstall`): it runs nothing of its own
/// and keeps nothing outside the agents' folders, which are the harness
/// module's (`agents`); what it holds in each agent's home is said
/// there, for `lnk secret list`.
fn uninstall(args: &link_core::uninstall::Flags) -> anyhow::Result<()> {
    use link_core::uninstall as u;
    let homes = harness::homes("codex");
    let kept = u::Kept {
        parts: vec![u::Part {
            name: "agents".into(),
            about: "your agents: their Codex homes".into(),
            paths: kept_paths(&homes, &link_files::home_dir()),
            credentials: held(&homes),
            ..Default::default()
        }],
        ..Default::default()
    };
    u::run(args, &kept, || Ok(()), |_| Ok(()))
}

/// Its root in each home is claimed without creating it.
/// The parent agent module owns the full homes; this also accounts for a
/// standalone adapter installation in the user's real home.
fn kept_paths(homes: &[(String, PathBuf)], home: &std::path::Path) -> Vec<PathBuf> {
    let mut paths: Vec<_> = homes
        .iter()
        .map(|(_, home)| home.as_path())
        .chain(std::iter::once(home))
        .map(root_in)
        .collect();
    paths.sort();
    paths.dedup();
    paths
}

/// What it holds in each of `homes` (an agent's name and its home), as
/// `lnk secret list` shows it: the endpoint's key Link's connections call it
/// with. Its env file also holds a copy of the agent's model key, which
/// the harness module lists.
fn held(homes: &[(String, PathBuf)]) -> Vec<link_core::uninstall::Held> {
    let file = |home: &std::path::Path| link_env_in(&root_in(home));
    harness::home_files::holding(homes, file, "ENDPOINT_KEY")
        .into_iter()
        .map(|(agent, env)| link_core::uninstall::Held {
            what: link_core::uninstall::CredentialKind::AgentKey.into(),
            of: format!("{agent}'s endpoint, in Codex (ENDPOINT_KEY)"),
            kept: format!("{} (only yours)", env.display()),
            may: format!("Asks {agent} for a reply on its endpoint, as Link's connections do"),
        })
        .collect()
}

/// The adapter installed, by its package's version.
fn installed_version() -> Option<String> {
    let manifest: Value =
        serde_json::from_slice(&std::fs::read(package_dir().join("package.json")).ok()?).ok()?;
    manifest["version"].as_str().map(str::to_string)
}

/// This machine's Node archive: its name and SHA-256.
fn node_archive() -> anyhow::Result<(String, &'static str)> {
    let os = match std::env::consts::OS {
        "macos" => "darwin",
        "linux" => "linux",
        other => bail!("Codex runs on macOS and Linux here, not {other}"),
    };
    let arch = match std::env::consts::ARCH {
        "aarch64" => "arm64",
        "x86_64" => "x64",
        other => bail!("no Node for {other} here"),
    };
    let platform = format!("{os}-{arch}");
    let sha256 = NODE_ARCHIVES
        .iter()
        .find(|(p, _)| *p == platform)
        .map(|(_, sha)| *sha)
        .within(format!("no Node for {platform} here"))?;
    Ok((format!("node-v{NODE}-{platform}.tar.gz"), sha256))
}

/// Node's npm, trusting the machine's CAs as well as Node's own
/// ([`harness::trusting_machine_cas`]).
fn npm(cas: &[&str]) -> std::process::Command {
    let mut npm = link_secretive::process::command(node_dir().join("bin/npm"));
    harness::trusting_machine_cas(&mut npm, cas);
    npm
}

/// `install`: this program copied into the home, and Node and the adapter
/// put there, the first time only.
fn install(out: &mut Out) -> Result<Done, Report> {
    let headline = || sentence!("Couldn't install Codex's ACP adapter.");
    copy_self().map_err(|err| failed(out, headline(), err))?;
    if node_dir().join("bin/node").is_file() && installed_version().as_deref() == Some(VERSION) {
        return Ok(Done::shown());
    }
    out.block(Note(sentence!(
        "Installing Codex's ACP adapter {} into {} (first time only).",
        Foreign::new(VERSION),
        Path::new(root())
    )));
    // Node and npm write to the terminal themselves.
    out.hand_over();
    install_adapter().map_err(|err| failed(out, headline(), err))?;
    Ok(Done::shown())
}

fn install_adapter() -> anyhow::Result<()> {
    install_node()?;
    let path = format!(
        "{}:/usr/bin:/bin:/usr/sbin:/sbin",
        node_dir().join("bin").display()
    );
    let cache = root().join("npm-cache");
    let result = harness::run(
        npm(harness::SYSTEM_CAS)
            .args([
                "install",
                "--global",
                "--no-fund",
                "--no-audit",
                "--loglevel=error",
                "--prefix",
            ])
            .arg(prefix())
            .arg(format!("{PACKAGE}@{VERSION}"))
            .env("PATH", path)
            .env("npm_config_cache", &cache)
            .env("npm_config_update_notifier", "false"),
    );
    link_format::aside_unless_missing(&cache, std::fs::remove_dir_all(&cache));
    result.within("installing Codex's ACP adapter with npm")?;
    if installed_version().as_deref() != Some(VERSION) {
        bail!(
            "npm finished, but {PACKAGE} {VERSION} isn't in {}",
            prefix().display()
        );
    }
    Ok(())
}

/// Node, from nodejs.org, checked against its pinned SHA-256.
fn install_node() -> anyhow::Result<()> {
    if node_dir().join("bin/node").is_file() {
        return Ok(());
    }
    let (archive, sha256) = node_archive()?;
    std::fs::create_dir_all(root())?;
    let download = root().join(format!(".{archive}"));
    let result = (|| {
        let pin: Value = serde_json::from_str(include_str!("../externals.json"))?;
        let url = pin["node"]["platforms"]
            .as_object()
            .and_then(|m| m.values().find(|p| p["sha256"].as_str() == Some(sha256)))
            .and_then(|p| p["url"].as_str())
            .within("missing Node artifact")?;
        let bytes = link_runtime::block_on(link_artifact::Cache::shared()?.bytes(
            url,
            sha256,
            100_000_000,
        ))?;
        std::fs::write(&download, bytes)?;
        let aside = node_aside();
        link_format::aside_unless_missing(&aside, std::fs::remove_dir_all(&aside));
        std::fs::create_dir_all(&aside)?;
        harness::run(
            link_secretive::process::command("tar")
                .arg("-xzf")
                .arg(&download)
                .arg("--strip-components=1")
                .arg("-C")
                .arg(&aside),
        )?;
        std::fs::rename(&aside, node_dir())?;
        anyhow::Ok(())
    })();
    link_format::aside_unless_missing(&download, std::fs::remove_file(&download));
    result
}

/// Copies this program into the home, unless it's there as it is.
fn copy_self() -> anyhow::Result<()> {
    let me = link_secretive::process::program().within("finding this program")?;
    let to = installed();
    if std::fs::read(&to).ok() == Some(std::fs::read(&me)?) {
        return Ok(());
    }
    std::fs::create_dir_all(to.parent().within("no folder")?)?;
    let aside = to.with_extension("new");
    std::fs::copy(&me, &aside).within(format!("copying to {}", aside.display()))?;
    std::fs::rename(&aside, &to).within(format!("writing {}", to.display()))?;
    Ok(())
}

/// Writes Codex's `config.toml` and its `AGENTS.md`'s Link block from
/// `settings`, keeping what else is in them; Link's tools, for the hub to
/// give each session; and the endpoint's and model's keys in Link's env
/// file.
fn configure(out: &Out, settings: &Settings) -> Result<(), Report> {
    let own = own_config(settings)?;
    write_config(settings, own)
        .map_err(|err| failed(out, sentence!("Couldn't write Codex's settings."), err))
}

/// Writes Link's block of `AGENTS.md` in `dir`, Codex's own folder: who
/// the agent is and the teams it's on ([`identity::block`]), the rest of
/// the file as its owner left it. With neither, the block is taken out.
fn write_instructions(dir: &std::path::Path, settings: &Settings) -> anyhow::Result<()> {
    identity::write_block(
        &dir.join("AGENTS.md"),
        identity::block(settings).as_deref(),
        settings
            .identity
            .as_ref()
            .and_then(|who| who.persona.as_deref()),
    )
}

fn write_config(settings: &Settings, own: toml::Table) -> anyhow::Result<()> {
    let home = link_files::home_dir();
    let dir = codex_dir(&root());
    let file = Kept::in_home(&home, dir.join("config.toml"));
    let mut config: toml::Table = file
        .settings(|text| toml::from_str(text))?
        .unwrap_or_default();
    config.extend(own);
    link_harness_hub::Tools::of(settings).keep(&home, &tools_file())?;
    file.write(toml::to_string(&config)?.as_bytes())?;
    write_instructions(&dir, settings)?;
    identity::link_skills(
        &link_files::home_dir(),
        &dir.join("skills"),
        settings.identity.as_ref().map_or(&[], |who| &who.skills),
    )?;
    let key = model_key(&settings.model);
    harness::merge_env_file(
        &Kept::in_home(&home, link_env()),
        &[
            (
                "ENDPOINT_KEY",
                settings
                    .endpoint_key
                    .as_ref()
                    .map(|key| key.expose().as_str()),
            ),
            (KEY_ENV, Some(key.expose().as_str())),
        ],
    )?;
    Ok(())
}

/// The variable holding the model's key, which Codex's provider reads by
/// name.
const KEY_ENV: &str = "LNK_MODEL_CREDENTIAL";

/// The model's key: a model here takes any.
fn model_key(model: &harness::Model) -> link_secretive::Secret {
    if model.api_key.is_empty() {
        link_secretive::Secret::from("none".to_string())
    } else {
        model.api_key.duplicate()
    }
}

/// A table of one key.
fn table(key: &str, value: impl Into<toml::Value>) -> toml::Value {
    toml::Value::Table([(key.to_string(), value.into())].into_iter().collect())
}

/// Link's keys of Codex's `config.toml`, each replaced whole: the model
/// as a provider of its own (`link`) over the Responses API, reached at
/// its address (Link's proxy's, or a runtime's on this machine, when
/// there is one), its key read from [`KEY_ENV`]; the sandbox that guards
/// it, Link's with its own off, or its own with `--no-sandbox`, never
/// asking, as nobody is there to answer ([`sandbox`]); no update checks
/// or telemetry ([`telemetry`]); and how long it waits for each tool
/// ([`patience`]).
fn own_config(settings: &Settings) -> Result<toml::Table, Report> {
    let model = &settings.model;
    let local = |base: &str| format!("{}/v1", base.trim_end_matches('/'));
    let base_url = match (model.provider.as_str(), &model.base_url) {
        ("ollama" | "local", Some(base)) => local(base),
        ("openai", base) => base
            .clone()
            .unwrap_or_else(|| "https://api.openai.com/v1".into()),
        ("openrouter", base) => base
            .clone()
            .unwrap_or_else(|| "https://openrouter.ai/api/v1".into()),
        (provider, _) => {
            return Err(Report::error(sentence!(
                "Codex reaches an OpenAI or OpenRouter model, or one on this machine, \
                 not one from {}.",
                Foreign::new(provider)
            ))
            .next(
                cmd!("lnk agent start --model.default <name>"),
                phrase!("name an OpenAI or OpenRouter model, or one on this machine"),
            )
            .exit(Exit::Usage));
        }
    };
    let name = model.named().ok_or_else(|| {
        Report::error(sentence!("The agent's model has no name."))
            .next(
                cmd!("lnk agent start --model.default <name>"),
                phrase!("set one"),
            )
            .exit(Exit::Usage)
    })?;
    let provider: toml::Table = [
        ("name", "Link".to_string()),
        ("base_url", base_url),
        ("env_key", KEY_ENV.to_string()),
        ("wire_api", "responses".to_string()),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_string(), v.into()))
    .collect();
    let mut config = toml::Table::new();
    config.insert("model".into(), name.into());
    config.insert("model_provider".into(), "link".into());
    config.insert("model_providers".into(), table("link", provider));
    let guard = sandbox::of(settings.unsandboxed);
    config.insert(
        "approval_policy".into(),
        guard.approval_policy.clone().into(),
    );
    config.insert("sandbox_mode".into(), guard.sandbox_mode.clone().into());
    // Its update checks and its telemetry, each off (`telemetry.toml`).
    config.extend(telemetry::TELEMETRY.config.clone());
    config.insert("mcp_servers".into(), patience(settings).into());
    Ok(config)
}

/// How long Codex waits for each of Link's tools: longer than the tool's
/// own limit ([`tool_limits::PATIENCE`]). A session can't be given it, so
/// it's in Codex's own settings, which the session's address of the tool is
/// laid over ([`SESSIONS_TOOLS`]). A server there needs an address: one
/// that reaches nothing, as a call without its session's says nothing of
/// whose it is.
fn patience(settings: &Settings) -> toml::Table {
    let server: toml::Table = [
        ("url".to_string(), "http://link.invalid/".into()),
        (
            "tool_timeout_sec".to_string(),
            tool_limits::PATIENCE.as_secs().cast_signed().into(),
        ),
    ]
    .into_iter()
    .collect();
    let names = settings.mcp_servers().into_keys();
    names.map(|name| (name, server.clone().into())).collect()
}

/// The variable that has `codex-acp` give Codex a session's tools whose
/// names its settings hold too, laid over them, never left out.
const SESSIONS_TOOLS: &str = "DISABLE_MCP_CONFIG_FILTERING";

/// What it holds of its own in ASP's portable forms: its `AGENTS.md`
/// outside Link's block, as the persona. Its conversations and memory
/// stay where they are.
fn export(root: &std::path::Path) -> anyhow::Result<link_harness_contract::asp::State> {
    let persona = identity::read(&codex_dir(root).join("AGENTS.md"))?
        .as_deref()
        .and_then(identity::outside_block);
    Ok(link_harness_contract::asp::State {
        instructions: Some(
            identity::Identity {
                persona,
                ..Default::default()
            }
            .all()
            .unwrap_or_default(),
        ),
        ..Default::default()
    })
}

/// The agent's native data, without the credentials configure writes again.
fn state() -> harness::State {
    let root = root_in(std::path::Path::new("~"));
    harness::State {
        include: vec![root.display().to_string()],
        exclude: vec![root.join("link.env").display().to_string()],
    }
}

/// The hosts `install` and `configure` reach, behind their proxy: Node's
/// releases and npm's registry.
const HOSTS: &[&str] = &["nodejs.org", "registry.npmjs.org"];

fn launch() -> Result<Launch, Report> {
    if !entry().is_file() {
        return Err(Report::error(sentence!("Codex isn't installed."))
            .next(cmd!("lnk agent harness set codex"), phrase!("install it"))
            .exit(Exit::Failure));
    }
    Ok(Launch {
        argv: vec![installed().display().to_string(), "serve".into()],
        env: [
            (
                "CODEX_HOME".to_string(),
                codex_dir(&root()).display().to_string(),
            ),
            (
                "PATH".into(),
                format!(
                    "{}:/usr/bin:/bin:/usr/sbin:/sbin",
                    node_dir().join("bin").display()
                ),
            ),
        ]
        .into(),
        // HOME holds its mutable data; installed programs are read separately.
        write: vec![],
        read: vec![],
        ports: vec![port()],
        serve: Some(vec![port()]),
        services: vec![],
        // The 180 s every harness had before an adapter could say.
        wait_secs: Some(180),
    })
}

/// The endpoint: ACP on its port until stopped, `codex-acp`
/// behind it, the model's key in its environment, and each session in
/// the mode of the sandbox Link says guards it ([`SandboxedBy::said`]),
/// with that sandbox's session config.
fn serve() -> Result<(), Report> {
    let files = harness::guarding::served_files()?;
    let key = harness::read_env_file(&link_env(), "ENDPOINT_KEY")?.filter(|k| !k.is_empty());
    let model_key = harness::read_env_file(&link_env(), KEY_ENV)?.unwrap_or_default();
    let guard = sandbox::of(SandboxedBy::said()?.unsandboxed());
    let mode = guard.agent_mode.as_str();
    let session = serde_json::to_string(&guard.session).within("writing Codex's session config")?;
    let start = link_harness_hub::spawning({
        let files = files.clone();
        move || {
            let mut acp = link_secretive::process::command(node_dir().join("bin/node"));
            acp.arg(entry())
                .env(KEY_ENV, &model_key)
                .env("INITIAL_AGENT_MODE", mode)
                .env(SESSIONS_TOOLS, "true")
                .env("CODEX_CONFIG", &session)
                .current_dir(&files);
            acp
        }
    });
    link_harness_hub::Hub::new(link_harness_hub::Config {
        start,
        cwd: files,
        key: key.map(link_secretive::Secret::from),
        agent: std::env::var("LNK_AGENT").ok().filter(|a| !a.is_empty()),
        sessions: sessions_file(),
        state: None,
        tools: link_harness_hub::Tools::kept(&tools_file())?,
    })
    .with_gone("no rollout found for thread id {id}")
    .serve(port())
    .within("serving its endpoint")?;
    Ok(())
}

#[cfg(test)]
mod tests;

#[cfg(test)]
link_test_kit::program!(unit);
