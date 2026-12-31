//! `lnk-claude`: the Claude Code adapter. `lnk-agent` runs it; see
//! `link_harness_contract::harness` for the commands.
//!
//! Claude Code runs as the ACP organization's adapter,
//! `claude-agent-acp`, installed from npm at a pinned version
//! ([`VERSION`]) on a pinned Node ([`NODE`]) of its own, all in
//! its published program tree. This program is its endpoint (`serve`): ACP on its
//! port's `/acp`, each thread a session of one `claude-agent-acp` behind
//! it, through the hub (`link_harness_hub`). Claude Code's own folder
//! (`CLAUDE_CONFIG_DIR`) is `~/.lnk/data/harnesses/claude/claude`, never the owner's
//! `~/.claude`: its settings and its `CLAUDE.md`, whose Link block holds
//! who the agent is. Link's tools go with each session, as its
//! `mcpServers` (`link_harness_hub::Tools`). Its API key is in Link's env file,
//! handed to it in its environment, never on a command line.

mod features;
mod sandbox;
mod telemetry;

use link_claude::cli::Command;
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
use serde_json::{Value, json};

// Installer pins are generated from this owner's authoritative records.
include!(concat!(env!("OUT_DIR"), "/installer-pins.rs"));

/// The npm package Link installs.
const PACKAGE: &str = "@agentclientprotocol/claude-agent-acp";

/// Its endpoint's port: this, unless Link gives the agent another base
/// port (`LNK_PORT`).
fn port() -> u16 {
    harness::base_port(18830)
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
    match link_claude::cli::parse() {
        Command::Uninstall(given) => {
            let args = &given;
            uninstall(args)?;
            return Ok(Done::shown());
        }

        Command::ClaudeContract(_) => answer(out, serde_json::to_string(&contract()))?,
        Command::ClaudeInstall(_) => return install(out),
        Command::ClaudeConfigure(_) => {
            let mut input = String::new();
            std::io::stdin()
                .read_to_string(&mut input)
                .within("reading settings on stdin")?;
            let settings = serde_json::from_str(&input).within("reading settings on stdin")?;
            configure(out, &settings)?;
        }
        Command::ClaudeCommand(_) => answer(out, serde_json::to_string(&launch()?))?,
        Command::ClaudeHealth(_) => {
            if !harness::http_ok(port(), "/health") {
                return Ok(Done::passed(1));
            }
        }
        Command::ClaudeEndpoint(_) => {
            let url = format!(
                "http://127.0.0.1:{}{}",
                port(),
                link_connection_contract::acp::ACP_PATH
            );
            answer(out, serde_json::to_string(&url))?;
        }
        // It speaks no connection itself: Link carries them.
        Command::ClaudeConnections(_) => answer(out, serde_json::to_string(&Vec::<Value>::new()))?,
        // Its state holds no version: nothing to refuse.
        Command::ClaudeWritten(_) => {
            answer(out, serde_json::to_string(&traces::Written::default()))?
        }
        Command::ClaudeLogins(_) => answer(out, serde_json::to_string(&logins()))?,
        Command::ClaudeTraces(_) => answer(out, serde_json::to_string(&*TRACES))?,
        Command::StateExport(_) => answer(out, serde_json::to_string(&export(&root())?))?,
        Command::StateShow(_) => answer(out, serde_json::to_string(&state()))?,
        Command::ClaudeInternetHosts(_) => answer(out, serde_json::to_string(&HOSTS))?,
        // Only any program: it runs the Node it installed in its home. It
        // runs in Link's sandbox, its own off, its model through Link's
        // proxy ([`sandbox`]).
        Command::ClaudeNeeds(_) => {
            let needs = harness::Needs {
                needs: vec![harness::Need::runs(
                    &programs_root(),
                    "Claude Code runs its own programs, and the commands your agent asks for",
                )],
                // Its install unpacks Node and runs its npm in the folder
                // it installs into.
                install_runs_downloads: true,
                ..Default::default()
            };
            answer(out, serde_json::to_string(&needs))?;
        }
        Command::ClaudeServe(_) => serve()?,
    }
    Ok(Done::shown())
}

/// The model Claude Code asks for by itself, for its helpers that only look
/// and its titles. Its own choice is one Link no longer lists.
const SMALL_MODEL: &str = "claude-haiku-5-5";

/// What it answers about itself. It reaches the model at the proxy's
/// address (`Model.base_url`), so the proxy can hold the key. The hub
/// proves its endpoint's key, reads which agent a message is for and
/// writes its sender into its text. It carries no ASP state: a
/// switch names its conversations as left behind.
fn contract() -> harness::Contract {
    harness::Contract {
        providers: ["anthropic", "ollama", "local"].map(String::from).to_vec(),
        // Its helpers that only look, and its titles.
        small_models: vec![format!("anthropic/{SMALL_MODEL}")],
        proof: true,
        agent: true,
        from: true,
        // Its images; the hub fits the rest to what it reads.
        parts: true,
        // Who the agent is, in its CLAUDE.md's Link block.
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

/// The providers a login of Claude Code's own reaches past Link: none.
/// Link sets `ANTHROPIC_BASE_URL` wherever its proxy holds the key
/// ([`own_settings`]; where it doesn't, `lnk agent start` judges the
/// provider itself), and Claude Code sends every model request of its first-party provider there,
/// however it's signed in: 2.1.355, given a subscription's token and
/// `ANTHROPIC_BASE_URL`, sent its request to that address. So a
/// subscription's request reaches Link's proxy, which judges it.
fn logins() -> harness::logins::Logins {
    harness::logins::Logins::default()
}

/// Where it writes when it isn't boxed: its folder, Claude Code's own
/// folder in it. Never the owner's `~/.claude`.
static TRACES: std::sync::LazyLock<Vec<Trace>> = std::sync::LazyLock::new(|| {
    vec![Trace {
        kind: Kind::Home,
        path: format!(
            "~/{}",
            link_files::layout::Hidden::Claude
                .relative_to_home()
                .display()
        )
        .into(),
        ran: None,
    }]
});

/// Claude Code's mutable home, apart from its installed programs.
fn root() -> PathBuf {
    root_in(&link_files::home_dir())
}

/// [`root`] in home `home`.
fn root_in(home: &std::path::Path) -> PathBuf {
    link_files::layout::Hidden::Claude
        .at_default(&link_files::layout::Root::Hidden.default_in(home))
}

/// Claude Code's own folder (`CLAUDE_CONFIG_DIR`) in root `root`.
fn claude_dir(root: &std::path::Path) -> PathBuf {
    root.join("claude")
}

fn programs_root() -> PathBuf {
    link_files::layout::exec_in(
        link_files::layout::Hidden::ClaudePrograms,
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
    prefix().join("bin/claude-agent-acp")
}

/// Where `install` puts this program, which the sandbox runs it from.
fn installed() -> PathBuf {
    programs_root().join("bin/lnk-claude")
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
    let homes = harness::homes("claude");
    let kept = u::Kept {
        parts: vec![u::Part {
            name: "agents".into(),
            about: "your agents: their Claude Code homes".into(),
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
            of: format!("{agent}'s endpoint, in Claude Code (ENDPOINT_KEY)"),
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
        other => bail!("Claude Code runs on macOS and Linux here, not {other}"),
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
    let headline = || sentence!("Couldn't install Claude Code's ACP adapter.");
    copy_self().map_err(|err| failed(out, headline(), err))?;
    if node_dir().join("bin/node").is_file() && installed_version().as_deref() == Some(VERSION) {
        return Ok(Done::shown());
    }
    out.block(Note(sentence!(
        "Installing Claude Code's ACP adapter {} into {} (first time only).",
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
    result.within("installing Claude Code's ACP adapter with npm")?;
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

/// Writes Claude Code's settings and its `CLAUDE.md`'s Link block from
/// `settings`, keeping what else is in them; Link's tools, for the hub to
/// give each session; and the endpoint's and model's keys in Link's env
/// file.
fn configure(out: &Out, settings: &Settings) -> Result<(), Report> {
    let (own, key) = own_settings(settings)?;
    write_settings(settings, own, &key).map_err(|err| {
        failed(
            out,
            sentence!("Couldn't write Claude Code's settings."),
            err,
        )
    })
}

/// Writes Link's block of `CLAUDE.md` in `dir`, Claude Code's own folder: who the
/// agent is and the teams it's on ([`identity::block`]), the rest of the
/// file as its owner left it. With neither, the block is taken out.
fn write_instructions(dir: &std::path::Path, settings: &Settings) -> anyhow::Result<()> {
    identity::write_block(
        &dir.join("CLAUDE.md"),
        identity::block(settings).as_deref(),
        settings
            .identity
            .as_ref()
            .and_then(|who| who.persona.as_deref()),
    )
}

fn write_settings(
    settings: &Settings,
    own: Value,
    key: &link_secretive::Secret,
) -> anyhow::Result<()> {
    let home = link_files::home_dir();
    let kept = |path: PathBuf| Kept::in_home(&home, path);
    let dir = claude_dir(&root());
    merge_json(&kept(dir.join("settings.json")), own)?;
    // Link's tools once written here go: each session is given them.
    merge_json(&kept(dir.join(".claude.json")), json!({ "mcpServers": {} }))?;
    link_harness_hub::Tools::of(settings).keep(&home, &tools_file())?;
    write_instructions(&dir, settings)?;
    identity::link_skills(
        &link_files::home_dir(),
        &dir.join("skills"),
        settings.identity.as_ref().map_or(&[], |who| &who.skills),
    )?;
    harness::merge_env_file(
        &kept(link_env()),
        &[
            (
                "ENDPOINT_KEY",
                settings
                    .endpoint_key
                    .as_ref()
                    .map(|key| key.expose().as_str()),
            ),
            ("MODEL_KEY", Some(key.expose().as_str())),
        ],
    )?;
    Ok(())
}

/// Claude Code's own scheduled jobs, off: Link's scheduler fires the
/// agent's schedules, each in its own chat. A `settings.json` counts over
/// the process's environment, and what a session is given over both.
const OWN_JOBS_OFF: &str = "CLAUDE_CODE_DISABLE_CRON";

/// Link's keys of Claude Code's `settings.json`, and the model's key: the
/// model, reached at its address (Link's proxy's, or a runtime's on this
/// machine, when there is one); the sandbox that guards it, Link's with
/// its own off, or its own with `--no-sandbox`, and its permission mode
/// for that sandbox, as nobody is there to answer ([`sandbox`]); no
/// updates and no telemetry ([`telemetry`]); and a wait for a tool that
/// outlasts the tool's own limit ([`tool_limits::PATIENCE`]).
fn own_settings(settings: &Settings) -> Result<(Value, link_secretive::Secret), Report> {
    let model = &settings.model;
    // A runtime on this machine answers Anthropic's API too, as Ollama
    // does; a hosted model is Anthropic's.
    if !matches!(model.provider.as_str(), "anthropic" | "ollama" | "local") {
        return Err(Report::error(sentence!(
            "Claude Code reaches an Anthropic model, or one on this machine, not one from {}.",
            Foreign::new(&model.provider)
        ))
        .next(
            cmd!("lnk agent start --model.default <name>"),
            phrase!("name an Anthropic model, or one on this machine"),
        )
        .exit(Exit::Usage));
    }
    let name = model.named().ok_or_else(|| {
        Report::error(sentence!("The agent's model has no name."))
            .next(
                cmd!("lnk agent start --model.default <name>"),
                phrase!("set one"),
            )
            .exit(Exit::Usage)
    })?;
    // Its updates and its telemetry, each off (`telemetry.toml`).
    let mut env = json!(telemetry::TELEMETRY.env);
    // Its tool search defers most tools' definitions to blocks only
    // Anthropic's API reads, which it does at any address. Said for every
    // model, as a switch keeps what else the file's `env` holds.
    env["ENABLE_TOOL_SEARCH"] = json!(if model.is_local() { "false" } else { "true" });
    if let Some(base) = &model.base_url {
        env["ANTHROPIC_BASE_URL"] = json!(base);
    }
    // A runtime on this machine has the agent's own model, and no other.
    let small = if model.is_local() {
        name.as_str()
    } else {
        SMALL_MODEL
    };
    env["ANTHROPIC_DEFAULT_HAIKU_MODEL"] = json!(small);
    env["MCP_TOOL_TIMEOUT"] = json!(tool_limits::PATIENCE.as_millis().to_string());
    // Its limit on a call that says nothing, which a tool's never does
    // while its owner is asked: off.
    env["CLAUDE_CODE_MCP_TOOL_IDLE_TIMEOUT"] = json!("0");
    env[OWN_JOBS_OFF] = json!("1");
    let guard = sandbox::of(settings.unsandboxed);
    let own = json!({
        "model": name,
        "permissions": {"defaultMode": guard.default_mode},
        "sandbox": guard.in_settings(),
        "env": env,
    });
    // Claude Code asks for a login where its key is empty. A runtime on
    // this machine takes any.
    let key = match model.is_local() && model.api_key.is_empty() {
        true => link_secretive::Secret::from("none".to_string()),
        false => model.api_key.duplicate(),
    };
    Ok((own, key))
}

/// Sets each of `ours`'s keys in the JSON object in `file`, keeping the
/// rest at every depth; a null takes its key out. Readable only by this
/// user, as the addresses in it hold the proxy's secret.
fn merge_json(file: &Kept, ours: Value) -> anyhow::Result<()> {
    let mut settings = file
        .settings(|text| serde_json::from_str(text))?
        .unwrap_or_else(|| json!({}));
    if !settings.is_object() {
        bail!("{} isn't a JSON object", file.path().display());
    }
    merge(&mut settings, ours);
    let text = serde_json::to_string_pretty(&settings)?;
    file.write(format!("{text}\n").as_bytes())?;
    Ok(())
}

/// [`merge_json`]'s, on one value: Link's tools, `mcpServers`, whole.
fn merge(theirs: &mut Value, ours: Value) {
    let Value::Object(mine) = ours else {
        *theirs = ours;
        return;
    };
    if !theirs.is_object() {
        *theirs = json!({});
    }
    for (key, value) in mine {
        match value {
            Value::Null => {
                if let Some(theirs) = theirs.as_object_mut() {
                    theirs.remove(&key);
                }
            }
            whole if key == "mcpServers" => theirs[key] = whole,
            value => merge(&mut theirs[key], value),
        }
    }
}

/// Takes out of Claude Code's `settings.json` what `guard` never leaves
/// there, which the agent may have written since it was configured.
fn settle(guard: &sandbox::Guard) -> anyhow::Result<()> {
    let file = Kept::in_home(
        &link_files::home_dir(),
        claude_dir(&root()).join("settings.json"),
    );
    match file.settings(|text| serde_json::from_str(text))? {
        Some(settings) if guard.finds(&settings) => {
            merge_json(&file, json!({"sandbox": guard.in_settings()}))
        }
        _ => Ok(()),
    }
}

/// What it holds of its own in ASP's portable forms: its `CLAUDE.md`
/// outside Link's block, as the persona. Its conversations and memory
/// stay where they are.
fn export(root: &std::path::Path) -> anyhow::Result<link_harness_contract::asp::State> {
    let persona = identity::read(&claude_dir(root).join("CLAUDE.md"))?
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
        return Err(Report::error(sentence!("Claude Code isn't installed."))
            .next(cmd!("lnk agent harness set claude"), phrase!("install it"))
            .exit(Exit::Failure));
    }
    Ok(Launch {
        argv: vec![installed().display().to_string(), "serve".into()],
        env: [
            (
                "CLAUDE_CONFIG_DIR".to_string(),
                claude_dir(&root()).display().to_string(),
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

/// `claude-agent-acp` on its Node, told whether it's in a sandbox.
fn acp_command(is_sandbox: bool) -> std::process::Command {
    let mut acp = link_secretive::process::command(node_dir().join("bin/node"));
    acp.arg(entry()).env(OWN_JOBS_OFF, "1");
    if is_sandbox {
        // Its mode that never asks, which claude-agent-acp otherwise
        // refuses as root: Link's sandbox guards it.
        acp.env("IS_SANDBOX", "1");
    }
    acp
}

/// The endpoint: ACP on its port until stopped, `claude-agent-acp`
/// behind it, the model's key in its environment, and by what Link says
/// guards it ([`SandboxedBy::said`]), `IS_SANDBOX` and the sandbox each
/// session is given.
fn serve() -> Result<(), Report> {
    let files = harness::guarding::served_files()?;
    let key = harness::read_env_file(&link_env(), "ENDPOINT_KEY")?.filter(|k| !k.is_empty());
    let model_key = harness::read_env_file(&link_env(), "MODEL_KEY")?.unwrap_or_default();
    let guard = sandbox::of(SandboxedBy::said()?.unsandboxed());
    let is_sandbox = guard.is_sandbox;
    let spawn = link_harness_hub::spawning({
        let files = files.clone();
        move || {
            let mut acp = acp_command(is_sandbox);
            acp.env("ANTHROPIC_API_KEY", &model_key).current_dir(&files);
            acp
        }
    });
    let start: link_harness_hub::Start = Box::new(move || {
        settle(guard).map_err(|err| std::io::Error::other(format!("{err:#}")))?;
        spawn()
    });
    link_harness_hub::Hub::single_session(link_harness_hub::Config {
        start,
        cwd: files,
        key: key.map(link_secretive::Secret::from),
        agent: std::env::var("LNK_AGENT").ok().filter(|a| !a.is_empty()),
        sessions: sessions_file(),
        state: None,
        // A subagent in the background goes on after its turn.
        tools: link_harness_hub::Tools::kept(&tools_file())?.leaving_work(),
    })
    .with_session_meta(guard.session_meta())
    // claude-agent-acp says that a session is gone when Claude Code only
    // ended before it started.
    .with_has(|session| has_session(&claude_dir(&root()), session))
    .serve(port())
    .within("serving its endpoint")?;
    Ok(())
}

/// Whether Claude Code keeps `session`, a file of its own in a project's
/// folder under `claude`. What can't be read may hold it.
fn has_session(claude: &std::path::Path, session: &str) -> bool {
    let file = format!("{session}.jsonl");
    let is_there = |path: &std::path::Path| path.try_exists().unwrap_or(true);
    match std::fs::read_dir(claude.join("projects")) {
        Ok(mut projects) => projects
            .any(|project| project.map_or(true, |project| is_there(&project.path().join(&file)))),
        Err(err) => err.kind() != std::io::ErrorKind::NotFound,
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
link_test_kit::program!(unit);
