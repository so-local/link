//! `lnk-deepseek`: the DeepSeek Harness adapter. `lnk-agent` runs it;
//! see `link_harness_contract::harness` for the commands.
//!
//! DeepSeek Harness (`dsh`) is installed from npm at a pinned version
//! ([`VERSION`]), on a pinned Node ([`NODE`]) of its own. Its home is
//! `~/.dsh`, where `dsh` keeps everything on its own. It speaks no connection, so this program is its endpoint
//! too (`serve`): ACP on its port's `/acp`, each thread a session of one
//! `dsh --profile acp` behind it, through the hub (`link_harness_hub`).
//! `configure` writes `dsh`'s
//! settings as a patch layer of its own, passed with `--patch`, and the
//! model's key in `dsh`'s own store of keys.

mod features;
mod identity;
mod patches;
mod sandbox;
mod schedules;
mod standalone;
mod state;
mod stored;
mod telemetry;

use link_deepseek::cli::Command;
use std::{io::Read, path::PathBuf};

use anyhow::bail;
use link_format::{
    Done, Exit, Foreign, Note, Out, Path, Prose, Report, Sentence, WithinExt, cmd, phrase, sentence,
};
use link_harness_contract::harness::home_files::{self, Kept};
use link_harness_contract::harness::set_aside;
use link_harness_contract::harness::traces::{self, Kind, Trace};
use link_harness_contract::harness::{self, Launch, Settings};
use serde_json::{Value, json};

// Installer pins are generated from this owner's authoritative records.
include!(concat!(env!("OUT_DIR"), "/installer-pins.rs"));

/// Its endpoint's port: this, unless Link gives the agent another base
/// port (`LNK_PORT`).
fn port() -> u16 {
    harness::base_port(18820)
}

/// The variable in `dsh`'s `.env` holding the model's key, which its
/// provider reads by name.
const KEY_ENV: &str = "LNK_MODEL_CREDENTIAL";

fn main() -> std::process::ExitCode {
    // Safe to hold a secret before anything else: no core dump, no other
    // process of this user reading it.
    link_secretive::process::guard();
    link_core::saved::own(&[
        link_harness_contract::harness::continuation::saved,
        link_harness_hub::SAVED[0],
        link_harness_hub::SAVED[1],
        link_harness_hub::SAVED[2],
    ]);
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

/// `conversations list`, `conversations create` and `conversation`: the
/// chats its hub keeps.
fn chats(out: &mut Out, asked: link_harness_hub::Asked<'_>) -> Result<(), Report> {
    let chats =
        link_harness_hub::Chats::here("deepseek", sessions_file()).within("reading its chats")?;
    chats.print(out, asked)?;
    Ok(())
}

/// An answer for the program that runs it (`lnk agent`): one line of JSON.
fn answer(out: &mut Out, json: serde_json::Result<String>) -> Result<(), Report> {
    let text = json.within("writing its answer")?;
    out.data(format!("{text}\n").as_bytes());
    Ok(())
}

fn try_main(out: &mut Out) -> Result<Done, Report> {
    link_files::layout::check_exec_environment().within("checking the program directory")?;
    match link_deepseek::cli::parse() {
        Command::Uninstall(given) => {
            let args = &given;
            uninstall(args)?;
            return Ok(Done::shown());
        }

        // It reaches a hosted model at the proxy's address
        // (`Model.base_url`), so the proxy can hold the key; its endpoint
        // proves it's the harness before Link's connections send it its key.
        Command::DeepseekContract(_) => {
            // The hub serves it over ACP, reads which agent a message is
            // for, and writes its sender into its text.
            let contract = harness::Contract {
                proof: true,
                agent: true,
                from: true,
                parts: true,
                offline_state: true,
                conversation_history: true,
                state: state::kinds(),
                // Who the agent is, written into its `AGENTS.md` and read
                // back out, and the spec's skills a folder it scans.
                identity: true,
                set_aside: SET_ASIDE.clone(),
                // It takes the spec's [instructions] it carries; its
                // features say which.
                instructions: true,
                features: Some(features::honors()),
                // It runs a home outside Link too, as `dsh` npm installed.
                native: Some(traces::Native::leaving(standalone::LEAVE)),
                // Its keys are in `dsh`'s own store, which it names, and
                // takes out of a copy of an install.
                stored: true,
                forget: true,
                logins: true,
                ..harness::Contract::new(true)
            };
            answer(out, serde_json::to_string(&contract))?;
        }
        Command::DeepseekInstall(_) => return install(out),
        Command::DeepseekConfigure(_) => {
            let mut input = String::new();
            std::io::stdin()
                .read_to_string(&mut input)
                .within("reading settings on stdin")?;
            let settings = serde_json::from_str(&input).within("reading settings on stdin")?;
            configure(out, &settings)?;
        }
        Command::DeepseekCommand(_) => answer(out, serde_json::to_string(&launch()?))?,
        Command::DeepseekHealth(_) => {
            if !harness::http_ok(port(), "/health") {
                return Ok(Done::passed(1));
            }
        }
        Command::DeepseekEndpoint(_) => {
            let url = format!(
                "http://127.0.0.1:{}{}",
                port(),
                link_connection_contract::acp::ACP_PATH
            );
            answer(out, serde_json::to_string(&url))?;
        }
        // It speaks no connection itself: Link carries them.
        Command::DeepseekConnections(_) => {
            answer(out, serde_json::to_string(&Vec::<Value>::new()))?
        }
        // Its state holds no version: nothing to refuse.
        Command::DeepseekWritten(_) => {
            answer(out, serde_json::to_string(&traces::Written::default()))?
        }
        Command::DeepseekTraces(_) => answer(out, serde_json::to_string(&TRACES))?,
        Command::DeepseekLogins(_) => answer(out, serde_json::to_string(&logins()))?,
        Command::DeepseekSecrets(given) => {
            let said = stored::secrets(&PathBuf::from(given.home))?;
            answer(out, Ok(said))?
        }
        // Secrets Link took from a copy of an install: its store keeps none.
        Command::DeepseekClean(given) => {
            let mut input = String::new();
            std::io::stdin()
                .read_to_string(&mut input)
                .within("reading the secrets on stdin")?;
            let values: Vec<link_secretive::Secret> =
                serde_json::from_str(&input).within("reading the secrets on stdin")?;
            stored::forget(&PathBuf::from(given.home), &values)?;
        }
        Command::StateExport(_) => {
            let state = link_harness_hub::Store::export(
                &state::DeepSeek {
                    home: link_files::home_dir(),
                },
                &link_harness_contract::asp::Kind::ALL,
            )?;
            let state = link_harness_hub::export_personal(
                &link_files::home_dir(),
                "deepseek",
                sessions_file(),
                state,
            )?;
            answer(out, serde_json::to_string(&state))?;
        }
        // `state schedules`: `dsh`'s own tasks, and their revision.
        Command::StateSchedules(given) => {
            let schedules = schedules::export_or_named(&PathBuf::from(given.root));
            answer(out, serde_json::to_string(&schedules))?;
        }
        Command::StateClearSchedules(given) => {
            schedules::clear(&PathBuf::from(given.root), &given.revision)?;
        }
        Command::DeepseekConversation(given) => {
            let asked = link_harness_hub::Asked::Conversation {
                thread: &given.thread,
                json: out.is_json(),
            };
            chats(out, asked)?
        }
        Command::ConversationsList(_) => chats(out, link_harness_hub::Asked::List)?,
        Command::ConversationsCreate(given) => {
            chats(out, link_harness_hub::Asked::Create(given.title.as_deref()))?
        }
        Command::StateShow(_) => answer(out, serde_json::to_string(&state()))?,
        Command::DeepseekInternetHosts(_) => answer(out, serde_json::to_string(&HOSTS))?,
        // Only any program: it runs the Node it installed in its home. It
        // runs in Link's sandbox with its own turned off, its model
        // through Link's proxy.
        Command::DeepseekNeeds(_) => {
            let needs = harness::Needs {
                needs: vec![harness::Need::runs(
                    &programs_root(),
                    "DeepSeek Harness runs its own programs, and the commands your agent asks for",
                )],
                // Its install unpacks Node, then runs its npm.
                install_runs_downloads: true,
                ..Default::default()
            };
            answer(out, serde_json::to_string(&needs))?;
        }
        Command::DeepseekServe(_) => serve()?,
        Command::DeepseekNative(given) => {
            return standalone::native(
                out,
                &PathBuf::from(given.home),
                given.profile.as_deref(),
                given.check,
            );
        }
    }
    Ok(Done::shown())
}

/// What stays in its home as its agent leaves Link's sandbox
/// (`set_aside.toml`): the rest goes aside.
static SET_ASIDE: std::sync::LazyLock<set_aside::Declared> = std::sync::LazyLock::new(|| {
    set_aside::Declared::read(include_str!("set_aside.toml")).expect("the adapter's set_aside.toml")
});

/// Where DeepSeek writes when it isn't boxed: its folder, with Node, `dsh`
/// and `dsh`'s own home, its sessions and settings in it.
const TRACES: &[Trace] = &[
    Trace::new(Kind::Home, "~/.dsh"),
    Trace::new(Kind::Secrets, "~/.dsh/.env"),
    // The skills and instructions it shares with other programs.
    Trace::new(Kind::Shared, "~/.agents"),
];

/// `~/.dsh`, `dsh`'s own home (`DSH_HOME`): its sessions, settings and
/// keys, and what Link keeps for it.
fn root() -> PathBuf {
    root_in(&link_files::home_dir())
}

/// [`root`] in home `home`.
fn root_in(home: &std::path::Path) -> PathBuf {
    home.join(&state::LAYOUT.home)
}

fn programs_root() -> PathBuf {
    link_files::layout::exec_in(
        link_files::layout::Hidden::DeepseekPrograms,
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

/// Where npm installs `dsh` (`--prefix`).
fn prefix() -> PathBuf {
    programs_root().join("dsh")
}

/// The installed `dsh` package's entry point.
fn dsh_entry() -> PathBuf {
    prefix().join("lib/node_modules/@deepseek-ai/dsh/lib/bin.js")
}

/// Where `install` puts this program, which the sandbox runs it from.
fn installed() -> PathBuf {
    programs_root().join("bin/lnk-deepseek")
}

/// Link's patch layer over `dsh`'s settings, readable only by this
/// user: the addresses in it (its tools', a model's on this machine) hold
/// the proxy's secret.
fn patch_file() -> PathBuf {
    root().join("link.patch.yml")
}

/// Link's plugin for `dsh` (`guard.mjs`), which sets each session's
/// sandbox as it starts.
fn guard_file() -> PathBuf {
    root().join("link-guard.mjs")
}

/// The tools the hub hands each session.
fn tools_file() -> PathBuf {
    root().join("link-tools.json")
}

/// `dsh`'s store of keys, where the model's goes.
fn credentials_file() -> PathBuf {
    stored::store_in(&root())
}

/// What Link keeps for the endpoint: its key.
fn link_env() -> PathBuf {
    link_env_in(&root())
}

/// [`link_env`] in root `root`.
fn link_env_in(root: &std::path::Path) -> PathBuf {
    root.join("link.env")
}

/// `uninstall` (`link_core::uninstall`): it runs nothing of its own
/// and keeps nothing outside the agents' folders, which are the harness
/// module's (`agents`); what it holds in each agent's home is said
/// there, for `lnk secret list`.
fn uninstall(args: &link_core::uninstall::Flags) -> anyhow::Result<()> {
    use link_core::uninstall as u;
    let kept = u::Kept {
        parts: vec![u::Part {
            name: "agents".into(),
            about: "your agents: their DeepSeek Harness homes".into(),
            credentials: held(&harness::homes("deepseek")),
            ..Default::default()
        }],
        ..Default::default()
    };
    u::run(args, &kept, || Ok(()), |_| Ok(()))
}

/// What it holds in each of `homes` (an agent's name and its home), as
/// `lnk secret list` shows it: the endpoint's key Link's connections call it
/// with. `dsh`'s store of keys also holds a copy of the agent's model
/// key, which the harness module lists.
fn held(homes: &[(String, PathBuf)]) -> Vec<link_core::uninstall::Held> {
    let file = |home: &std::path::Path| link_env_in(&root_in(home));
    harness::home_files::holding(homes, file, "ENDPOINT_KEY")
        .into_iter()
        .map(|(agent, env)| link_core::uninstall::Held {
            what: link_core::uninstall::CredentialKind::AgentKey.into(),
            of: format!("{agent}'s endpoint, in DeepSeek Harness (ENDPOINT_KEY)"),
            kept: format!("{} (only yours)", env.display()),
            may: format!("Asks {agent} for a reply on its endpoint, as Link's connections do"),
        })
        .collect()
}

/// Each thread's `dsh` session.
fn sessions_file() -> PathBuf {
    root().join("threads.json")
}

/// The `dsh` installed, by its package's version.
fn installed_version() -> Option<String> {
    let manifest = prefix().join("lib/node_modules/@deepseek-ai/dsh/package.json");
    let manifest: Value = serde_json::from_slice(&std::fs::read(manifest).ok()?).ok()?;
    manifest["version"].as_str().map(str::to_string)
}

/// This machine's Node archive: its name and SHA-256.
fn node_archive() -> anyhow::Result<(String, &'static str)> {
    let os = match std::env::consts::OS {
        "macos" => "darwin",
        "linux" => "linux",
        other => bail!("DeepSeek Harness runs on macOS and Linux here, not {other}"),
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

/// `install`: this program copied into the home, and Node and `dsh` put
/// there, the first time only.
fn install(out: &mut Out) -> Result<Done, Report> {
    let headline = || sentence!("Couldn't install DeepSeek Harness.");
    copy_self().map_err(|err| failed(out, headline(), err))?;
    if node_dir().join("bin/node").is_file() && installed_version().as_deref() == Some(VERSION) {
        return Ok(Done::shown());
    }
    out.block(Note(sentence!(
        "Installing DeepSeek Harness {} into {} (first time only, about 800 MB).",
        Foreign::new(VERSION),
        Path::new(programs_root())
    )));
    // Node and npm write to the terminal themselves, npm only its errors:
    // while it works, Link says it's still going.
    out.hand_over();
    let _still = harness::progress::Heartbeat::start("installing DeepSeek Harness");
    install_dsh().map_err(|err| failed(out, headline(), err))?;
    Ok(Done::shown())
}

fn install_dsh() -> anyhow::Result<()> {
    install_node()?;
    let path = format!(
        "{}:/usr/bin:/bin:/usr/sbin:/sbin",
        node_dir().join("bin").display()
    );
    let cache = programs_root().join("npm-cache");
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
            .arg(format!("@deepseek-ai/dsh@{VERSION}"))
            .env("PATH", path)
            .env("npm_config_cache", &cache)
            .env("npm_config_update_notifier", "false"),
    );
    link_format::aside_unless_missing(&cache, std::fs::remove_dir_all(&cache));
    result.within("installing DeepSeek Harness with npm")?;
    if installed_version().as_deref() != Some(VERSION) {
        bail!(
            "npm finished, but DeepSeek Harness {VERSION} isn't in {}",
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
    std::fs::create_dir_all(programs_root())?;
    let download = programs_root().join(format!(".{archive}"));
    let result = (|| {
        let pin: serde_json::Value = serde_json::from_str(include_str!("../externals.json"))?;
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

fn configure(out: &Out, settings: &Settings) -> Result<(), Report> {
    harness::continuation::Context::configure(&link_files::home_dir(), "deepseek", settings)?;
    if settings.leaving {
        patches::set_aside_unread(&link_files::home_dir())?;
    }
    identity::configure(&link_files::home_dir(), settings).map_err(|err| {
        failed(
            out,
            sentence!("Couldn't write who the agent is into DeepSeek Harness's instructions."),
            err,
        )
    })?;
    let (patch, key) = patch(settings)?;
    write_settings(settings, &patch, &key).map_err(|err| {
        failed(
            out,
            sentence!("Couldn't write DeepSeek Harness's settings."),
            err,
        )
    })
}

/// `patch` with what the person set in `dsh`'s home that a layer of
/// Link's would otherwise hide: their skill folders, and the MCP servers
/// of profiles Link doesn't run.
fn with_theirs(patch: &Value) -> anyhow::Result<Value> {
    let ours =
        link_files::home_dir().join(link_harness_contract::harness::identity::skills_relative());
    let mut rows = patch.as_array().cloned().unwrap_or_default();
    rows.push(json!({"id": "skill-filesystem", "config": patches::skills_config(&root(), &ours)?}));
    rows.extend(patches::mcp_rows(&root())?);
    rows.extend(state::persistence(&root())?);
    Ok(Value::Array(rows))
}

fn write_settings(
    settings: &Settings,
    patch: &Value,
    key: &link_secretive::Secret,
) -> anyhow::Result<()> {
    let home = link_files::home_dir();
    let write = |path: PathBuf, text: &str| {
        home_files::write_in(&home, &path, text.as_bytes())
            .within(format!("writing {}", path.display()))
    };
    home_files::made_folder(&home, &state::LAYOUT.home).within("making dsh's home")?;
    // The model's rows a move out wrote: Link's own layer says them.
    patches::unwrite(&root())?;
    let text = serde_json::to_string_pretty(&with_theirs(patch)?)?;
    write(guard_file(), sandbox::PLUGIN)?;
    write(patch_file(), &format!("{text}\n"))?;
    link_harness_hub::Tools::of(settings).keep(&home, &tools_file())?;
    // `dsh` refuses its credentials unless only this user can read them.
    stored::keep(&home, &credentials_file(), KEY_ENV, key)?;
    harness::merge_env_file(
        &Kept::in_home(&home, link_env()),
        &[(
            "ENDPOINT_KEY",
            settings
                .endpoint_key
                .as_ref()
                .map(|key| key.expose().as_str()),
        )],
    )?;
    Ok(())
}

/// How `dsh` reaches the model: its API (as `dsh`'s `llm-pi-ai` names
/// it) and its address, Link's proxy when it's given one.
fn route(model: &harness::Model) -> Result<(&'static str, String), Report> {
    let local = |base: &str| format!("{}/v1", base.trim_end_matches('/'));
    Ok(match (model.provider.as_str(), &model.base_url) {
        ("ollama" | "local", Some(base)) => ("openai-completions", local(base)),
        ("anthropic", base) => (
            "anthropic-messages",
            base.clone()
                .unwrap_or_else(|| "https://api.anthropic.com".into()),
        ),
        ("openai", base) => (
            "openai-completions",
            base.clone()
                .unwrap_or_else(|| "https://api.openai.com/v1".into()),
        ),
        ("openrouter", base) => (
            "openai-completions",
            base.clone()
                .unwrap_or_else(|| "https://openrouter.ai/api/v1".into()),
        ),
        (provider, _) => {
            return Err(Report::error(sentence!(
                "DeepSeek Harness can't reach a model from {} here.",
                Foreign::new(provider)
            ))
            .next(
                cmd!("lnk agent start --model.default <name>"),
                phrase!("name a model from another provider"),
            )
            .exit(Exit::Usage));
        }
    })
}

/// Link's patch layer over `dsh`'s settings, and the model's key. A
/// patch replaces each named row's whole `config`, so this one says all
/// of it: the model as a provider of its own (`link`), reached at its
/// address; the sandbox that guards it ([`sandbox`]) and approvals that
/// never ask, as nobody is there to answer; the workspace the agent's
/// files; nothing sent to DeepSeek but the model's requests; and
/// each tool an MCP server at its address on Link's proxy. YAML takes
/// JSON as it is.
fn patch(settings: &Settings) -> Result<(Value, link_secretive::Secret), Report> {
    let model = &settings.model;
    let name = model.named().ok_or_else(|| {
        Report::error(sentence!("The agent's model has no name."))
            .next(
                cmd!("lnk agent start --model.default <name>"),
                phrase!("set one"),
            )
            .exit(Exit::Usage)
    })?;
    let (api, base_url) = route(model)?;
    // A model here takes any key.
    let key = if model.api_key.is_empty() {
        link_secretive::Secret::from("none".to_string())
    } else {
        model.api_key.duplicate()
    };
    let mut listed = json!({"id": name});
    let known = settings.model_facts.as_ref().filter(|it| it.name == name);
    let window = known.and_then(|known| known.facts.window);
    if let Some(window) = window.filter(|window| *window > 0) {
        // Else it takes the model to hold 1,000,000 tokens, and makes room
        // only once a request is refused.
        listed["contextWindow"] = window.into();
    }
    if harness::images::seen_by(&model.provider, &name) {
        listed["input"] = json!(["text", "image"]);
    }
    let files = settings.files.display().to_string();
    let mut patch = vec![
        patches::provider_row(json!({
            "apiKeyEnv": KEY_ENV,
            "api": api,
            "baseURL": base_url,
            "models": [listed],
        })),
        json!({"id": "acp", "config": {"provider": "link", "model": name}}),
        // Web search, through DeepSeek's API.
        json!({"id": "web-search-deepseek", "disabled": true}),
        // Its tool too, which would answer that it has no search.
        json!({"id": "tool-web", "config": {"search": false, "fetch": true}}),
    ];
    patch.extend(sandbox::of(settings.unsandboxed).rows(&files, &guard_file()));
    // Sent otherwise with each request to DeepSeek, the session's log and
    // the plugins installed, and the log to DeepSeek's collector on
    // `/feedback` (`telemetry.toml`).
    let patch = patch
        .into_iter()
        .chain(
            telemetry::TELEMETRY
                .rows
                .iter()
                .map(|id| json!({"id": id, "disabled": true})),
        )
        .collect();
    Ok((Value::Array(patch), key))
}

/// The providers a login of `dsh`'s own reaches past Link: none. `dsh`
/// 0.3.0-rc.4 keeps a DeepSeek account's sign-in, which only its
/// `deepseek-account` route sends, and that route serves only a
/// conversation on it. Every conversation here is on `link`, which
/// [`patch`] sets over `dsh`'s own settings and which has its own address
/// and key; a subagent runs on its parent's route, since its ACP profile
/// offers it no other (`modelSelection` is off), and web search through
/// DeepSeek is off.
fn logins() -> harness::logins::Logins {
    harness::logins::Logins::default()
}

/// What of `~/.dsh` is the agent: its sessions, settings and stores
/// (its schedules among them) and which session is which thread's, but
/// not what `dsh` makes again or `configure` writes again.
fn state() -> harness::State {
    let path = |p: &str| format!("~/.dsh{p}");
    harness::State {
        include: vec![path(""), "~/.lnk/data/agents/context".into()],
        exclude: [
            "/link.env",
            "/link.patch.yml",
            "/link-guard.mjs",
            "/.credentials.yaml",
            "/cache",
            "/logs",
            "/storages/session_projcache",
        ]
        .into_iter()
        .map(path)
        .collect(),
    }
}

/// The hosts `install` and `configure` reach, behind their proxy: Node's
/// releases and npm's registry.
const HOSTS: &[&str] = &["nodejs.org", "registry.npmjs.org"];

fn launch() -> Result<Launch, Report> {
    if !dsh_entry().is_file() {
        return Err(
            Report::error(sentence!("DeepSeek Harness isn't installed."))
                .next(
                    cmd!("lnk agent harness set deepseek"),
                    phrase!("install it"),
                )
                .exit(Exit::Failure),
        );
    }
    Ok(Launch {
        argv: vec![installed().display().to_string(), "serve".into()],
        env: [
            ("DSH_HOME".to_string(), root().display().to_string()),
            (
                "PATH".into(),
                format!(
                    "{}:/usr/bin:/bin:/usr/sbin:/sbin",
                    node_dir().join("bin").display()
                ),
            ),
        ]
        .into_iter()
        // Its telemetry, off whatever its settings say (`telemetry.toml`).
        .chain(telemetry::TELEMETRY.env.clone())
        .collect(),
        // HOME is its home folder: everything is in ~/.dsh.
        write: vec![],
        read: vec![],
        ports: vec![port()],
        serve: Some(vec![port()]),
        services: vec![],
        // The 180 s every harness had before an adapter could say.
        wait_secs: Some(180),
    })
}

/// The endpoint: ACP on its port until stopped, with `dsh` behind it.
fn serve() -> Result<(), Report> {
    let files = harness::guarding::served_files()?;
    let key = harness::read_env_file(&link_env(), "ENDPOINT_KEY")?.filter(|k| !k.is_empty());
    let start = link_harness_hub::spawning({
        let files = files.clone();
        move || {
            let mut dsh = link_secretive::process::command(node_dir().join("bin/node"));
            dsh.arg(dsh_entry())
                .args(["--profile", "acp", "--patch"])
                .arg(patch_file())
                .current_dir(&files);
            dsh
        }
    });
    link_harness_hub::Hub::new(link_harness_hub::Config {
        start,
        cwd: files,
        key: key.map(link_secretive::Secret::from),
        agent: std::env::var("LNK_AGENT").ok().filter(|a| !a.is_empty()),
        sessions: sessions_file(),
        state: Some(std::sync::Arc::new(state::DeepSeek {
            home: link_files::home_dir(),
        })),
        // The ACP adapter advertises HTTP MCP and mounts servers per session.
        tools: link_harness_hub::Tools::kept(&tools_file())?,
    })
    .with_gone("session is not resumable: {id}")
    .without_commands()
    .with_continuity(&link_files::home_dir())?
    .serve(port())
    .within("serving its endpoint")?;
    Ok(())
}

#[cfg(test)]
#[path = "main_tests.rs"]
mod tests;

#[cfg(test)]
link_test_kit::program!(unit);
