//! `lnk-openclaw`: the OpenClaw adapter. `lnk-agent` runs it; see
//! `link_harness_contract::harness` for the commands.
//!
//! OpenClaw is installed with its rootless installer into `~/.openclaw`
//! (its own Node included, no Homebrew), at a pinned version ([`VERSION`]), configured with its own `openclaw
//! config set`, and run as `openclaw gateway run` with `openclaw acp`
//! beside it, its ACP over stdio, behind the hub (`link_harness_hub`):
//! this program's `serve` is its endpoint, ACP at `/acp` on the port
//! after the gateway's. Keys go in `~/.openclaw/.env`, never on a command
//! line.

use link_openclaw::cli::Command as Given;
use std::{
    io::Read,
    path::{Path, PathBuf},
    process::Command,
};

use link_format::{
    Done, Exit, Foreign, Note, Out, Path as Shown, Report, WithinExt, cmd, sentence,
};
use link_harness_contract::harness::home_files::{self, Kept};
use link_harness_contract::harness::set_aside;
use link_harness_contract::harness::traces::{self, Kind, Trace};
use link_harness_contract::harness::{self, Launch, Settings};
use serde_json::json;

mod configuring;
mod features;
mod identity;
mod installing;
mod json5;
mod kept;
mod key_stores;
mod logins;
mod native;
mod providers;
mod roster;
mod schedules;
mod searching;
mod standalone;
mod state;
mod telemetry;
mod workarounds;
use configuring::{configure, configure_environment, forget_values, told};
use installing::{bin, configured, doctor_ran, doctored, install, prefix, uninstall};
use providers::{MODEL_URL, PROVIDERS_SET, model_id, providers, providers_gone, record_providers};

// The OpenClaw release Link installs. Changing it means updating
// [`INSTALLER`] to `scripts/install-cli.sh` at that release's tag
// (`git rev-parse v<version>^{commit}` in OpenClaw's repository) and its
// SHA-256 (`git show <commit>:scripts/install-cli.sh | sha256sum`), and
// its sourced install policy the same way, and checking the Mac
// workarounds against its code (Developing's "Move the Pin").
include!(concat!(env!("OUT_DIR"), "/external-pins.rs"));
const VERSION: &str = OPENCLAW_VERSION;

/// How OpenClaw opens what it says itself of a turn that ended early, which
/// it sends as its model's answer.
const OWN_WORDS: &str = "[OpenClaw interruption]";

/// The commands OpenClaw's ACP offers that control it, besides those Link has
/// an action for (`AVAILABLE_COMMANDS` in its `src/acp/commands.ts`). Its
/// `queue` sets a mode, and takes no message.
const CONTROLS: &[&str] = &[
    "help",
    "commands",
    "id",
    "subagents",
    "config",
    "debug",
    "restart",
    "activation",
    "send",
    "think",
    "trace",
    "reasoning",
    "elevated",
    "queue",
    "bash",
];

/// OpenClaw's installer (what `openclaw.ai/install-cli.sh` serves), at
/// [`VERSION`]'s commit.
const INSTALLER: harness::Installer = harness::Installer {
    name: "OpenClaw",
    url: OPENCLAW_URL,
    sha256: OPENCLAW_SHA256,
    companions: &[harness::InstallerFile {
        name: "install-policy.sh",
        url: OPENCLAW_INSTALL_POLICY_URL,
        sha256: OPENCLAW_INSTALL_POLICY_SHA256,
    }],
};

/// The gateway's port: OpenClaw's default, unless Link gives the agent
/// another base port (`LNK_PORT`).
fn port() -> u16 {
    harness::base_port(18789)
}

/// The hub's port, its endpoint: the one after the gateway's, which
/// OpenClaw derives none of its own from.
fn endpoint_port() -> u16 {
    port() + 1
}

fn main() -> std::process::ExitCode {
    // Safe to hold a secret before anything else: no core dump, no other
    // process of this user reading it.
    link_secretive::process::guard();
    // Run by the name `ps`: the stand-in for the system's, which holds
    // no secret and reads no command line of Link's.
    #[expect(
        clippy::disallowed_methods,
        reason = "the ps stand-in reads ps's arguments, not Link's command line"
    )]
    let args: Vec<std::ffi::OsString> = std::env::args_os().collect();
    if workarounds::ps::called(args.first()) {
        return workarounds::ps::run(args);
    }
    link_core::saved::own(&[
        harness::saved_added_tools,
        harness::continuation::saved,
        harness::identity::memory::saved,
        link_harness_hub::SAVED[0],
        link_harness_hub::SAVED[1],
        link_harness_hub::SAVED[2],
        providers::saved,
        searching::saved,
    ]);
    link_core::describe_component!();
    link_settings::output::run(try_main)
}

/// `conversations list`, `conversations create` and `conversation`: the
/// chats its hub keeps.
fn chats(out: &mut Out, asked: link_harness_hub::Asked<'_>) -> Result<Done, Report> {
    let chats = link_harness_hub::Chats::here("openclaw", prefix().join("link-threads.json"))
        .within("reading its chats")?;
    chats.print(out, asked)?;
    Ok(Done::shown())
}

/// `value` as one line of JSON on stdout: what `lnk-agent` reads.
fn answer(out: &mut Out, line: serde_json::Result<String>) -> Result<Done, Report> {
    let line = line.within("writing its answer")?;
    out.data(format!("{line}\n").as_bytes());
    Ok(Done::shown())
}

fn try_main(out: &mut Out) -> Result<Done, Report> {
    link_files::layout::check_exec_environment().within("checking the program directory")?;
    dispatch(out, link_openclaw::cli::parse())
}

fn dispatch(out: &mut Out, command: Given) -> Result<Done, Report> {
    match command {
        Given::Uninstall(given) => {
            let args = &given;
            uninstall(args)
        }

        // It reaches a hosted model at the proxy's address
        // (`Model.base_url`), so the proxy can hold the key.
        Given::OpenclawContract(_) => {
            let mut contract = harness::Contract::new(true);
            contract.providers = providers::REACHED.map(String::from).to_vec();
            contract.set_aside = SET_ASIDE.clone();
            contract.features = Some(features::honors());
            // Its images; the hub fits the rest to what it reads.
            contract.parts = true;
            // What its hub's agent state gives and takes, which `lnk agent
            // harness set` carries; its own memory files (MEMORY.md and USER.md)
            // among them, exported into Link's folder at a switch away.
            contract.state = state::kinds();
            contract.offline_state = true;
            contract.conversation_history = true;
            contract.native_memory = true;
            // Who the agent is, written into SOUL.md and AGENTS.md and
            // read back out.
            contract.identity = true;
            // Its auth profiles may keep a key Link takes as it brings an
            // install in: it names each, and takes each out of the copy.
            contract.stored = true;
            contract.forget = true;
            contract.logins = true;
            // It takes the spec's [instructions] it carries (persona, owner,
            // standing instructions, skills); its features say which.
            contract.instructions = true;
            // Link's bridge carries every connection to its gateway's chat
            // completions: each chat a session by its key, its default agent.
            contract.proof = true;
            (contract.agent, contract.from) = (true, true);
            // It runs a home outside Link too, as its own install.
            contract.native = Some(traces::Native::leaving(standalone::LEAVE));
            // It works in a workspace of its home, which the next
            // harness never reads: the owner's files there go with them.
            contract.workspace = Some(traces::Workspace {
                folder: identity::WORKSPACE.into(),
                own: identity::OWN.iter().map(|o| o.to_string()).collect(),
            });
            answer(out, serde_json::to_string(&contract))
        }
        Given::OpenclawInstall(_) => {
            let done = install(out)?;
            // On a Mac, the `ps` stand-in's link beside it, and the preload
            // that answers OpenClaw's boot question.
            if cfg!(target_os = "macos") {
                workarounds::ps::place(&installing::programs_root(), &installed())
                    .within("placing the ps stand-in")?;
                workarounds::boot_identity::place(&installing::programs_root())
                    .within("placing the boot identity's preload")?;
            }
            Ok(done)
        }
        Given::OpenclawNative(given) => standalone::native(
            out,
            &PathBuf::from(given.home),
            given.profile.as_deref(),
            given.check,
        ),
        Given::OpenclawConfigure(_) => {
            let mut input = String::new();
            std::io::stdin()
                .read_to_string(&mut input)
                .within("reading settings on stdin")?;
            let settings: Settings =
                serde_json::from_str(&input).within("reading the settings on stdin")?;
            harness::continuation::Context::configure(
                &link_files::home_dir(),
                "openclaw",
                &settings,
            )?;
            if settings.leaving {
                configuring::set_aside_unread(&link_files::home_dir())?;
            }
            // A home brought in from an install, settled before anything
            // of OpenClaw's reads it; once, as after its doctor has run
            // the home is Link's.
            if !doctored().exists() {
                for folder in roster::settle(&link_files::home_dir())? {
                    say_stayed(&folder);
                }
            }
            identity::configure(&link_files::home_dir(), &settings)?;
            if let Some(notes) = &settings.remembered {
                identity::remember(&link_files::home_dir(), notes)?;
            }
            // Endpoint and model keys can rotate without changing any
            // OpenClaw JSON. Refresh them before the structural cache so
            // an ordinary restart does not spawn its CLI for every key.
            configure_environment(&settings)?;
            // Nothing changed since the last one, and its doctor has run
            // for this release: OpenClaw is as it left it. A doctor that
            // failed runs again, however long the settings stay the same.
            let configured = configured();
            let doctored = doctor_ran();
            if doctored && configured.unchanged(&told(&settings, &prefix())?) {
                configuring::configure_endpoints(&settings)?;
                configured
                    .done(&told(&settings, &prefix())?)
                    .within("recording the settings it configured")?;
                return Ok(Done::shown());
            }
            configured.forget();
            let whole = configure(&settings)?;
            configuring::configure_endpoints(&settings)?;
            // What it couldn't unset, the next start tries again.
            if whole {
                configured
                    .done(&told(&settings, &prefix())?)
                    .within("recording the settings it configured")?;
            }
            Ok(Done::shown())
        }
        Given::OpenclawCommand(_) => answer(out, serde_json::to_string(&launch())),
        Given::OpenclawServe(_) => {
            // The hub's logs and the gateway's own lines are on this terminal.
            out.hand_over();
            serve()
        }
        Given::OpenclawHealth(_) => Ok(if harness::http_ok(endpoint_port(), "/health") {
            Done::shown()
        } else {
            Done::passed(1)
        }),
        // For `lnk module add`, which checks it is the release it asked for.
        Given::OpenclawWritten(given) => {
            let home = PathBuf::from(given.home);
            answer(out, serde_json::to_string(&written(&home)))
        }
        // The keys its agents' auth profiles keep in an install's home.
        Given::OpenclawSecrets(given) => {
            let said = configuring::stored(&PathBuf::from(given.home))?;
            answer(out, Ok(said))
        }
        // The providers it could reach with an auth profile of its own.
        Given::OpenclawLogins(given) => {
            let logins = logins::logins(&PathBuf::from(given.home).join(".openclaw"))?;
            answer(out, serde_json::to_string(&logins))
        }
        // Secrets Link took from a copy of an install: its profiles keep
        // none of them.
        Given::OpenclawClean(given) => {
            let home = PathBuf::from(given.home);
            let mut input = String::new();
            std::io::stdin()
                .read_to_string(&mut input)
                .within("reading the secrets on stdin")?;
            let values: Vec<link_secretive::Secret> =
                serde_json::from_str(&input).within("reading the secrets on stdin")?;
            forget_values(&home, &values)?;
            Ok(Done::shown())
        }
        Given::OpenclawTraces(_) => answer(out, serde_json::to_string(TRACES)),
        // `state schedules`: its own scheduled jobs, and their revision.
        Given::StateSchedules(given) => {
            let schedules =
                schedules::export_or_named(&PathBuf::from(given.root), given.agent.as_deref());
            answer(out, serde_json::to_string(&schedules))
        }
        Given::StateClearSchedules(given) => {
            schedules::clear_root(&PathBuf::from(given.root), &given.revision)?;
            Ok(Done::shown())
        }
        // `state export`: who the agent is and what it remembers, in
        // ASP's portable forms, for a switch away from it.
        Given::StateExport(_) => {
            let home = link_files::home_dir();
            let state = link_harness_hub::Store::export(
                &state::OpenClaw { home: home.clone() },
                &link_harness_contract::asp::Kind::ALL,
            )?;
            let state = link_harness_hub::export_personal(
                &home,
                "openclaw",
                prefix().join("link-threads.json"),
                state,
            )?;
            answer(out, serde_json::to_string(&state))
        }
        Given::OpenclawConversation(given) => {
            let asked = link_harness_hub::Asked::Conversation {
                thread: &given.thread,
                json: out.is_json(),
            };
            chats(out, asked)
        }
        Given::ConversationsList(_) => chats(out, link_harness_hub::Asked::List),
        Given::ConversationsCreate(given) => {
            chats(out, link_harness_hub::Asked::Create(given.title.as_deref()))
        }
        Given::StateShow(_) => answer(out, serde_json::to_string(&state())),
        Given::OpenclawEndpoint(_) => {
            let url = format!(
                "http://127.0.0.1:{}{}",
                endpoint_port(),
                link_connection_contract::acp::ACP_PATH
            );
            answer(out, serde_json::to_string(&url))
        }
        // It speaks no connection itself: Link's bridge carries them.
        Given::OpenclawConnections(_) => {
            out.data(b"[]\n");
            Ok(Done::shown())
        }
        Given::OpenclawInternetHosts(_) => answer(out, serde_json::to_string(HOSTS)),
        Given::OpenclawNeeds(_) => {
            let mut input = String::new();
            std::io::stdin()
                .read_to_string(&mut input)
                .within("reading settings on stdin")?;
            let settings: Settings =
                serde_json::from_str(&input).within("reading the settings on stdin")?;
            answer(
                out,
                serde_json::to_string(&needs(&settings, cfg!(target_os = "macos"))),
            )
        }
        // Nothing it links itself: Signal's account is `lnk-signal`'s.
        Given::OpenclawLink(request) => Err(harness::unsupported_link(&request.connection)),
    }
}

/// Says that `folder`, which its settings name, didn't come into Link.
fn say_stayed(folder: &Path) {
    link_format::aside(
        Report::warning(sentence!(
            "OpenClaw's folder {} didn't come into Link.",
            Shown::new(folder)
        ))
        .why(sentence!(
            "It is outside the install's own folder, which is all Link copies. The original keeps it."
        )),
    );
}

/// What OpenClaw needs beyond Link's defaults with `settings`, on macOS
/// (`macos`) or not: any program, as it runs what it installed in its
/// home (Link's bridge carries its connections, so it opens no connection's
/// socket of its own), with [`LIMITER`] on Linux; and where its browser's ports are on the machine's
/// loopback ([`browser_open`]), its managed browser, which it runs without
/// unless allowed ([`browser`]).
fn needs(settings: &Settings, macos: bool) -> harness::Needs {
    // Its installer unpacks Node, then runs it.
    let mut needs = harness::Needs {
        install_runs_downloads: true,
        ..Default::default()
    };
    let mut programs = harness::Need::runs(&installing::programs_root(), PROGRAMS);
    if !macos && let Some(commands) = &mut programs.spec.commands {
        commands
            .allow
            .get_or_insert_default()
            .push(LIMITER.to_string());
    }
    needs.needs.push(programs);
    if browser_open(settings, macos) {
        needs.risks.push(harness::Risk {
            name: BROWSER_RISK.into(),
            why: "OpenClaw's browser opens a door on this computer with no password, so any \
                  person or program here could take control of that browser"
                .into(),
            without: Some("OpenClaw runs with its browser off".into()),
        });
    }
    needs
}

/// Why it runs any program: what it installed in its home.
const PROGRAMS: &str = "OpenClaw runs its own programs, and the commands your agent asks for";

/// The program OpenClaw starts every command its agent runs through on
/// Linux, so none leaves a core dump (`prlimit --core=0:0 -- <command>`):
/// refused, its agent has no shell.
const LIMITER: &str = "prlimit";

/// The risk OpenClaw's managed browser is, by the name `lnk agent
/// openclaw allow` takes it.
const BROWSER_RISK: &str = "browser";

/// Whether, with `settings`, on macOS (`macos`) or not, its managed
/// browser's ports (its extension relay's, and the browsers' debugging
/// ports, which ask for no credential) would be on the machine's
/// loopback: on a Mac, with no sandbox (in the sandbox there the relay's
/// port is refused, and OpenClaw finds no Chrome to start); on Linux,
/// wherever it runs without its proxy: with no sandbox, or with `lan`. Behind
/// its proxy on Linux those ports stay in the sandbox's own network.
fn browser_open(settings: &Settings, macos: bool) -> bool {
    match macos {
        true => settings.unsandboxed,
        false => !settings.proxied,
    }
}

/// OpenClaw's `browser` section, on macOS (`macos`) or not: its managed
/// browser off where its ports would be on the machine's loopback
/// ([`browser_open`]), unless the user allowed it, and on elsewhere.
fn browser(settings: &Settings, macos: bool) -> serde_json::Value {
    let allowed = settings.allowed.iter().any(|a| a == BROWSER_RISK);
    json!({"enabled": !browser_open(settings, macos) || allowed})
}

/// What of `~/.openclaw` is the agent: all of it but its programs (its
/// launcher, its own Node and packages), logs and caches, and `.env`,
/// which `configure` writes from Link's settings.
fn state() -> harness::State {
    let path = |p: &str| format!("~/.openclaw{p}");
    harness::State {
        // signal-cli's account is lnk-signal's to say: `lnk agent move`
        // adds it.
        include: vec![path(""), "~/.lnk/data/agents/context".into()],
        exclude: [
            "/bin",
            "/tools",
            "/lib",
            "/node_modules",
            "/logs",
            "/cache",
            "/.env",
        ]
        .into_iter()
        .map(path)
        .collect(),
    }
}

/// The hosts `install` and `configure` reach, behind their proxy
/// (`lnk-openclaw hosts`): the installer and Node, and npm for OpenClaw.
const HOSTS: &[&str] = &[
    // Its installer.
    "github.com",
    "*.githubusercontent.com",
    // Node, and OpenClaw's own packages.
    "nodejs.org",
    "registry.npmjs.org",
];

/// Where OpenClaw writes when it isn't boxed: its folder, with its
/// settings and secrets, the installer's launcher and checkout, its own
/// gateway service, its locks and logs.
/// The OpenClaw that last wrote the install whose home is `home`
/// (`meta.lastTouchedVersion` in its `openclaw.json`), whatever it is: Link
/// migrates any OpenClaw's state.
fn written(home: &std::path::Path) -> traces::Written {
    let text = harness::home_files::version_text(&home.join("openclaw.json")).unwrap_or_default();
    // JSON5 in places, so the key and the string after it, not a parse.
    let version = text.split_once("lastTouchedVersion").and_then(|(_, rest)| {
        // The key's closing quote, if it has one, then its colon.
        let rest = rest.strip_prefix(['"', '\'']).unwrap_or(rest).trim_start();
        let rest = rest.strip_prefix(':')?.trim_start();
        let quote = rest.chars().next().filter(|c| *c == '"' || *c == '\'')?;
        Some(rest[1..].split_once(quote)?.0.to_string())
    });
    traces::Written {
        version,
        left: roster::left(home),
        alone: false,
    }
}

/// What stays in its home as its agent leaves Link's sandbox
/// (`set_aside.toml`): the rest goes aside.
static SET_ASIDE: std::sync::LazyLock<set_aside::Declared> = std::sync::LazyLock::new(|| {
    set_aside::Declared::read(include_str!("set_aside.toml")).expect("the adapter's set_aside.toml")
});

const TRACES: &[Trace] = &[
    Trace::new(Kind::Home, "~/.openclaw"),
    Trace::new(Kind::Config, "~/.openclaw/openclaw.json"),
    Trace::new(Kind::Secrets, "~/.openclaw/.env"),
    Trace::new(Kind::Agent, "~/.openclaw/agents/{agent}"),
    Trace::new(Kind::Agent, "~/.openclaw/workspace{-agent}"),
    // A profile (`openclaw --profile`), a whole state folder of its own.
    Trace::profile("~/.openclaw-{agent}", "agents"),
    Trace::new(Kind::Package, "~/openclaw"),
    // Skills it shares with other programs.
    Trace::new(Kind::Shared, "~/.agents"),
    Trace::new(Kind::Program, "~/.local/bin/openclaw"),
    Trace::new(
        Kind::Service,
        "~/Library/LaunchAgents/ai.openclaw.gateway.plist",
    ),
    Trace::new(
        Kind::Service,
        "~/.config/systemd/user/openclaw-gateway.service",
    ),
    // Each profile's own.
    Trace::new(
        Kind::Service,
        "~/Library/LaunchAgents/ai.openclaw.{agent}.plist",
    ),
    Trace::new(
        Kind::Service,
        "~/.config/systemd/user/openclaw-gateway-{agent}.service",
    ),
    Trace::new(Kind::Log, "/tmp/openclaw"),
    Trace::new(Kind::Log, "~/.openclaw/logs"),
    Trace::new(Kind::Lock, "/tmp/openclaw-state-locks-{uid}"),
];

/// Its gateway's port, the hub's after it, and the ones OpenClaw derives
/// from the gateway's: +2 to +4
/// (browser control on +2, when it has a port of its own; the canvas is
/// on the gateway's) and the managed browsers' debugging ports (+11 to
/// +110).
fn ports() -> Vec<u16> {
    let port = port();
    [port, endpoint_port(), port + 2, port + 3, port + 4]
        .into_iter()
        .chain(port + 11..=port + 110)
        .collect()
}

/// OpenClaw's file helper (`@openclaw/fs-safe`) on its own fallbacks, on
/// Linux: its native one opens files with `openat2`, which the sandbox
/// answers as unsupported (ENOSYS), and fails rather than falling back.
/// On a Mac its native one is the only one that makes a private file
/// (the fallback refuses: "private Darwin creation requires native
/// descriptor ACL inspection"), and Seatbelt has no `openat2` to refuse.
const FS_SAFE: Option<(&str, &str)> = if cfg!(target_os = "linux") {
    Some(("FS_SAFE_NATIVE_MODE", "off"))
} else {
    None
};

/// Its programs' environment, as the gateway and `openclaw acp` run.
fn env() -> std::collections::BTreeMap<String, String> {
    let prefix = prefix();
    let path = format!(
        "{}:{}:/usr/bin:/bin:/usr/sbin:/sbin",
        prefix.join("bin").display(),
        prefix.join("tools/node/bin").display()
    );
    [
        ("PATH".to_string(), path),
        // No announcing itself on the local network (Bonjour/mDNS): the
        // sandbox blocks what that needs anyway, and it warned every 15 s.
        ("OPENCLAW_DISABLE_BONJOUR".into(), "1".into()),
    ]
    .into_iter()
    .chain(FS_SAFE.map(|(k, v)| (k.into(), v.into())))
    // Its update checks and its telemetry, off (`telemetry.toml`).
    .chain(telemetry::TELEMETRY.env.clone())
    .collect()
}

fn launch() -> Launch {
    Launch {
        argv: vec![installed().display().to_string(), "serve".into()],
        // HOME is its home, so ~/.openclaw is in it. Its locks go to
        // /tmp/openclaw-state-locks-<uid> (a fixed path), which the sandbox
        // allows as /tmp/openclaw*.
        env: env(),
        write: vec![],
        read: vec![],
        ports: ports(),
        serve: Some(served(cfg!(target_os = "macos"))),
        services: vec![
            "ai.openclaw.gateway".into(),
            "openclaw-gateway.service".into(),
        ],
        // Its gateway takes about a minute and a half to answer on a Mac
        // mini.
        wait_secs: Some(180),
    }
}

/// Of its [`ports`], those served on this machine's loopback, on macOS
/// (`macos`) or not: its endpoint, which Link reaches, first. On Linux
/// that's all: the gateway listens in the sandbox's own network, reached
/// only from inside. On a Mac there's no network of its own, and a
/// sandboxed program listens only on the ports it serves, so its gateway's
/// is served too, behind its token. Its browser's relay, which asks for
/// none, is never served, so it stays closed there.
fn served(macos: bool) -> Vec<u16> {
    match macos {
        true => vec![endpoint_port(), port()],
        false => vec![endpoint_port()],
    }
}

/// Where `install` puts this program, in its home: the sandbox runs
/// programs only from there.
pub(crate) fn installed() -> PathBuf {
    installing::programs_root().join("bin/lnk-openclaw")
}

/// Says that stopping the gateway failed at `step`, and why.
fn say_not_stopped(step: &str, err: &std::io::Error) {
    link_format::aside(
        Report::warning(sentence!(
            "Couldn't {} OpenClaw's gateway.",
            step.to_string()
        ))
        .why(sentence!(
            "The system said: {}.",
            Foreign::new(&format!("{err:#}"))
        )),
    );
}

/// The gateway `serve` started, stopped with it.
struct Gateway(Option<std::process::Child>);

impl Drop for Gateway {
    fn drop(&mut self) {
        if let Some(child) = &mut self.0 {
            // OpenClaw owns a SQLite state database. Give its foreground
            // gateway the same Ctrl-C a terminal does so it can release
            // leases and write its clean-close receipt. An immediate
            // `Child::kill` is SIGKILL on Unix; repeated benchmark starts
            // then pay for integrity recovery and can trip its restart-loop
            // breaker.
            // SAFETY: this is the child this adapter started.
            if unsafe { libc::kill(child.id() as i32, libc::SIGINT) } != 0 {
                say_not_stopped("interrupt", &std::io::Error::last_os_error());
            }
            let until = std::time::Instant::now() + std::time::Duration::from_secs(15);
            while std::time::Instant::now() < until
                && child.try_wait().is_ok_and(|status| status.is_none())
            {
                #[expect(
                    clippy::disallowed_methods,
                    reason = "waits for graceful gateway shutdown"
                )]
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            if child.try_wait().is_ok_and(|status| status.is_none())
                && let Err(err) = child.kill()
            {
                say_not_stopped("kill", &err);
            }
            if let Err(err) = child.wait() {
                say_not_stopped("wait for", &err);
            }
        }
    }
}

/// Whether the gateway listens on its port: one started here, or one
/// still running since an earlier start, which a second would find the port taken by.
fn gateway_listening() -> bool {
    listening(port(), &OPENED)
}

/// Whether the gateway has ever listened. OpenClaw listens before it goes
/// on with anything a stop cut off, and before its channels, its cron and
/// its plugins' services start.
fn gateway_opened() -> bool {
    OPENED.load(std::sync::atomic::Ordering::SeqCst) || gateway_listening()
}

static OPENED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Whether anything listens on `port`, noted in `opened` once it does.
fn listening(port: u16, opened: &std::sync::atomic::AtomicBool) -> bool {
    let listens = std::net::TcpStream::connect_timeout(
        &std::net::SocketAddr::from(([127, 0, 0, 1], port)),
        std::time::Duration::from_secs(1),
    )
    .is_ok();
    opened.fetch_or(listens, std::sync::atomic::Ordering::SeqCst);
    listens
}

/// Whether this gateway boot reached OpenClaw's usable readiness. Its
/// listener and ACP process can come up while a recovered agent database
/// still refuses every new session. The pinned release records both the
/// early refusal and the later admission in its configured log.
fn gateway_log_usable(text: &str) -> bool {
    // Its terminal renderer writes `[gateway] ready`; the configured
    // JSON log keeps the message itself as `gateway ready`.
    let ready = text.rfind("gateway ready");
    let listening = text.rfind("http server listening");
    let refused = text.rfind("has not completed startup inspection and preparation");
    let recovered = text.rfind("agent database recovered after background inspection");
    match refused {
        None => ready.is_some(),
        Some(refused) => {
            listening.is_some() && recovered.is_some_and(|recovered| recovered > refused)
        }
    }
}

/// What this gateway boot wrote to its log at `path` since `from`:
/// nothing while there's none to read.
fn gateway_log_since(path: &Path, from: u64) -> String {
    use std::io::{Read, Seek};
    let Ok(Some(mut log)) = home_files::open(path) else {
        return String::new();
    };
    let mut text = String::new();
    match log.seek(std::io::SeekFrom::Start(from)) {
        Ok(_) if log.read_to_string(&mut text).is_ok() => text,
        _ => String::new(),
    }
}

/// What OpenClaw calls the boundary its own resuming ends at: a turn that
/// was cut off goes on by itself only under the same value.
/// Each start has a new one: Link's hub decides what is sent again, and a
/// call that may have run is never made again by itself.
const RESUME_SCOPE: &str = "OPENCLAW_GATEWAY_RESTART_RESUME_SCOPE";

/// Start the gateway unless it's running, and wait until it's usable, or
/// until the agent is `stopping`.
fn start_gateway(
    files: &str,
    openai: bool,
    gateway: &std::sync::Mutex<Gateway>,
    stopping: &std::sync::atomic::AtomicBool,
) -> std::io::Result<()> {
    let stops = || match stopping.load(std::sync::atomic::Ordering::SeqCst) {
        true => Err(std::io::Error::new(
            std::io::ErrorKind::Interrupted,
            "OpenClaw is stopping",
        )),
        false => Ok(()),
    };
    let mut gateway = gateway.lock().unwrap_or_else(|e| e.into_inner());
    stops()?;
    if !gateway_listening() {
        let log = prefix().join("logs/openclaw.log");
        let log_from = std::fs::metadata(&log).map_or(0, |meta| meta.len());
        let running = gateway
            .0
            .as_mut()
            .is_some_and(|child| matches!(child.try_wait(), Ok(None)));
        if !running {
            let mut run = link_secretive::process::command(bin());
            run.args(["gateway", "run"])
                .envs(env())
                .env(
                    RESUME_SCOPE,
                    link_id::candidate().map_err(std::io::Error::other)?,
                )
                .current_dir(files);
            workarounds::ps::first_on_path(&mut run, &installing::programs_root(), openai);
            workarounds::boot_identity::prepare(&mut run, &installing::programs_root());
            workarounds::spawn_broker::prepare(&mut run);
            // The gateway is stopped with SIGINT, so it starts able to
            // take one, though this program may have been started
            // ignoring it, as a shell's background job is.
            use std::os::unix::process::CommandExt;
            // SAFETY: only async-signal-safe calls, in the child before exec.
            unsafe {
                run.pre_exec(|| {
                    libc::signal(libc::SIGINT, libc::SIG_DFL);
                    Ok(())
                });
            }
            match run.spawn() {
                Ok(child) => gateway.0 = Some(child),
                Err(err) => link_format::aside(
                    Report::warning(sentence!("OpenClaw's gateway didn't start.")).why(sentence!(
                        "The system said: {}.",
                        Foreign::new(&format!("{err:#}"))
                    )),
                ),
            }
        }
        // `openclaw acp` hangs up at once on a gateway not yet
        // listening. A listener alone is not usable after an unclean
        // boot either: background database admission can still
        // refuse sessions. Wait for this boot's readiness record and,
        // when needed, its later recovery record.
        let until = std::time::Instant::now() + launch().wait();
        while std::time::Instant::now() < until {
            stops()?;
            let said = gateway_log_since(&log, log_from);
            // On a Mac, OpenClaw's boot question went unanswered:
            // it can't start, and why is the adapter's to say.
            if workarounds::boot_identity::unknown_host(&said, cfg!(target_os = "macos")) {
                *gateway = Gateway(None);
                link_format::aside(workarounds::boot_identity::unanswered());
                std::process::exit(i32::from(Exit::Failure.code()));
            }
            if gateway_listening() && gateway_log_usable(&said) {
                break;
            }
            let alive = gateway
                .0
                .as_mut()
                .is_some_and(|child| matches!(child.try_wait(), Ok(None)));
            if !alive {
                break;
            }
            #[expect(clippy::disallowed_methods, reason = "polls for the gateway's port")]
            std::thread::sleep(std::time::Duration::from_millis(250));
        }
    }
    Ok(())
}

/// The endpoint: the hub on its port until stopped, with `openclaw acp`
/// behind it, and the gateway it reaches started first whenever it isn't
/// running.
fn serve() -> Result<Done, Report> {
    let files = harness::guarding::served_files()?;
    let key = harness::read_env_file(&prefix().join(".env"), configuring::ENDPOINT_KEY)?
        .filter(|k| !k.is_empty());
    // With an OpenAI model, its key is in `.env`, as `configure` wrote it.
    let openai = harness::read_env_file(&prefix().join(".env"), "OPENAI_API_KEY")?
        .is_some_and(|k| !k.is_empty());
    let gateway = std::sync::Arc::new(std::sync::Mutex::new(Gateway(None)));
    let stopping = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let ensure = {
        let (files, gateway, stopping) = (files.clone(), gateway.clone(), stopping.clone());
        move || start_gateway(&files, openai, &gateway, &stopping)
    };
    let acp = link_harness_hub::spawning({
        let files = files.clone();
        move || {
            let mut acp = link_secretive::process::command(bin());
            // With the folder's name before each message, a command such as
            // `/status` is only text to OpenClaw.
            acp.args(["acp", "--no-prefix-cwd"])
                .envs(env())
                .current_dir(&files);
            workarounds::ps::first_on_path(&mut acp, &installing::programs_root(), openai);
            workarounds::boot_identity::prepare(&mut acp, &installing::programs_root());
            workarounds::spawn_broker::prepare(&mut acp);
            workarounds::acp_startup::prepare(&mut acp);
            acp
        }
    });
    let start = Box::new(move || {
        ensure()?;
        acp()
    });
    let config =
        harness::home_files::settings(&prefix().join("openclaw.json"), crate::json5::parse)?
            .within("OpenClaw has no config")?;
    let served = link_harness_hub::Hub::new(link_harness_hub::Config {
        // OpenClaw's own bug, worked around until its fix is pinned.
        start: workarounds::acp_session_ids::translated(start),
        cwd: files,
        key: key.map(link_secretive::Secret::from),
        agent: std::env::var("LNK_AGENT").ok().filter(|a| !a.is_empty()),
        sessions: prefix().join("link-threads.json"),
        state: Some(std::sync::Arc::new(state::OpenClaw {
            home: link_files::home_dir(),
        })),
        // `openclaw acp` refuses a session's MCP servers: Link's tools are
        // the gateway's, in `openclaw.json`, one set for all its chats.
        tools: link_harness_hub::Tools::kept(&configuring::served_tools(&prefix()))?.shared(),
    })
    .with_continuity(&link_files::home_dir())?
    .with_image_most(providers::image_most(&config))
    .with_own_words(OWN_WORDS)
    .with_controls(CONTROLS)
    // What follows `/new` or `/reset` is its new session's first message
    // (`src/auto-reply/reply/session.ts`).
    .with_words_after_a_reset()
    .with_gateway(gateway_listening, gateway_opened)
    .serve(endpoint_port());
    // A start under way ends at this, and lets go of the gateway.
    stopping.store(true, std::sync::atomic::Ordering::SeqCst);
    *gateway.lock().unwrap_or_else(|e| e.into_inner()) = Gateway(None);
    workarounds::spawn_broker::clear();
    served?;
    Ok(Done::shown())
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod pin_tests;

#[cfg(test)]
link_test_kit::program!(unit);
