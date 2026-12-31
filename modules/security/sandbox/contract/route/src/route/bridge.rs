//! A route's bridge as it runs: one per module per machine's user, on a
//! socket in the private runtime folder (`sandbox/bridges/<module>.sock`),
//! started by the first proxy whose call needs it ([`reach`]) and gone
//! once no call has come for a while, at once when no agent it served is
//! bound any more, or once an upgrade has replaced its program and no call
//! is in flight ([`serve`]). Where systemd runs Link's services, it's a
//! user unit of its own (`lnk-bridge-<module>`), so no agent's service
//! holds it: restarting one agent leaves every other agent's tools as
//! they were. A lock beside its socket keeps it to one. What it holds for its calls lives in it,
//! shared by every sandbox that calls it, each told apart by its proof.
//!
//! Started, it's handed its context ([`Bridge::start`]: its socket, the
//! keyring its calls are proved against, Link's settings and runtime), never left to
//! find it from the environment it starts in: a proxy runs with its
//! program's, whose `HOME` is a harness's own folder.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use anyhow::{Context, bail};
use serde::de::DeserializeOwned;

use super::Bridge;
use link_sandbox_binding::{Identity, Keyring, Limits};
use link_sandbox_bridge::LOOK_EVERY;
use link_sandbox_contract::owner_network::OwnerNetwork;

/// How long a proxy waits for a bridge it started to listen.
pub const START_WAIT: Duration = Duration::from_secs(10);

/// The most a bridge's log, beside its socket, grows before it's kept
/// once as `<module>.log.1` at the next start.
const MAX_LOG: u64 = 1024 * 1024;

/// How long after someone looked whether a bridge is still there it looks
/// whether it should be.
const LOOKED_AT: Duration = Duration::from_millis(100);

/// What a bridge is started with: what [`Bridge::start`] says, read from
/// the bridge program's generated arguments, declared in its
/// `actions.toml`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Started {
    /// Its socket.
    pub socket: PathBuf,
    /// The keyring its calls are proved against.
    pub keys: PathBuf,
    /// Link's settings, whose user it serves.
    pub settings: PathBuf,
    /// The explicit runtime root, independent of the proxy's environment.
    pub runtime: PathBuf,
}

/// Serves a bridge as `started` says, each stream call ([`super::Call`]
/// its action) handed to `handle` with who called, until no call has
/// come for `idle`, or none is running and its keyring binds no one (the
/// last agent stopped, the last sandbox ended), or its socket is no
/// longer its own: then it returns.
/// Returns at once, serving nothing, when another serves the socket.
pub async fn serve<F, Fut>(
    started: &Started,
    limits: &Limits,
    idle: Duration,
    handle: F,
) -> anyhow::Result<()>
where
    F: Fn(Identity, super::Call, link_sandbox_bridge::stream::Stream) -> Fut,
    Fut: std::future::Future<Output = anyhow::Result<()>>,
{
    serve_as(started, limits, idle, handle).await
}

/// [`serve`], its actions of any type.
#[expect(
    clippy::disallowed_methods,
    reason = "the bridge's own period of looking"
)]
pub async fn serve_as<A, F, Fut>(
    started: &Started,
    limits: &Limits,
    idle: Duration,
    handle: F,
) -> anyhow::Result<()>
where
    A: DeserializeOwned,
    F: Fn(Identity, A, link_sandbox_bridge::stream::Stream) -> Fut,
    Fut: std::future::Future<Output = anyhow::Result<()>>,
{
    link_format::daemon::keeps_running();
    let socket = &started.socket;
    let dir = socket
        .parent()
        .with_context(|| format!("{} is no socket's path", socket.display()))?;
    link_files::create_private_dir(dir).with_context(|| format!("creating {}", dir.display()))?;
    let Some(_lock) = Lock::take(&socket.with_extension("lock"))? else {
        // Another bridge serves it.
        return Ok(());
    };
    link_format::aside_unless_missing(socket, std::fs::remove_file(socket));
    let listener = crate::socket::listen_async(socket, crate::socket::Given::default())?;
    let ours = identity_of(socket)?;
    // Its program as it started: replaced by an upgrade, it ends once
    // idle, and the next call starts the new one.
    let program = link_secretive::process::program()
        .ok()
        .and_then(|exe| Some((identity_of(&exe).ok()?, exe)));
    let keyring = Keyring::at(&started.keys);
    let keys: Arc<dyn link_sandbox_binding::Keys> = Arc::new(keyring.clone());
    let calls = Arc::new(AtomicUsize::new(0));
    let last = Arc::new(std::sync::Mutex::new(Instant::now()));
    // The agents whose calls it has proved: whether any is still bound is
    // read from each one's own file, which a helper reading one agent's
    // key alone opens in a keyring it may pass but not list.
    let proved = Arc::new(std::sync::Mutex::new(std::collections::BTreeSet::new()));
    let stop = AtomicBool::new(false);
    let unproved = tokio::sync::Notify::new();
    let served = link_sandbox_bridge::serve::serve_streams_telling(
        listener,
        keys,
        limits,
        &stop,
        &unproved,
        |who, action, stream| {
            let in_flight = InFlight::new(calls.clone(), last.clone());
            proved
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .insert(who.agent.clone());
            let call = handle(who, action, stream);
            async move {
                let _in_flight = in_flight;
                call.await
            }
        },
    );
    let watched = async {
        loop {
            // Sooner once someone looked whether it's still here, as the
            // last agent's stop does: a moment after, so nobody makes it
            // look more often.
            tokio::select! {
                () = tokio::time::sleep(LOOK_EVERY.min(idle)) => {}
                () = async {
                    unproved.notified().await;
                    tokio::time::sleep(LOOKED_AT).await;
                } => {}
            }
            let replaced = program
                .as_ref()
                .is_some_and(|(was, exe)| identity_of(exe).ok() != Some(*was));
            let bound = binds_any(&keyring, &proved.lock().unwrap_or_else(|e| e.into_inner()));
            let in_flight = calls.load(Ordering::SeqCst);
            let quiet = ends(
                in_flight,
                bound,
                last.lock().unwrap_or_else(|e| e.into_inner()).elapsed(),
                idle,
                replaced,
            );
            if quiet && in_flight > 0 {
                note(&format!(
                    "the bridge at {} ends its {in_flight} calls in flight: no agent it served is bound",
                    socket.display()
                ));
            }
            if quiet || identity_of(socket).ok() != Some(ours) {
                return;
            }
        }
    };
    tokio::select! {
        () = served => {}
        () = watched => {}
    }
    if identity_of(socket).ok() == Some(ours) {
        link_format::aside_unless_missing(socket, std::fs::remove_file(socket));
    }
    Ok(())
}

/// A call in flight, counted until it's dropped, however it ended: its
/// answer given, or cut short with its caller unbound.
struct InFlight {
    calls: Arc<AtomicUsize>,
    last: Arc<std::sync::Mutex<Instant>>,
}

impl InFlight {
    fn new(calls: Arc<AtomicUsize>, last: Arc<std::sync::Mutex<Instant>>) -> Self {
        calls.fetch_add(1, Ordering::SeqCst);
        Self { calls, last }
    }
}

impl Drop for InFlight {
    fn drop(&mut self) {
        self.calls.fetch_sub(1, Ordering::SeqCst);
        *self.last.lock().unwrap_or_else(|e| e.into_inner()) = Instant::now();
    }
}

/// Whether `keyring` binds anyone a bridge serves: one of the agents
/// whose calls it `proved`, each read from its own file; before any, the
/// keyring's listing, which a keyring it may pass but not list never
/// gives.
fn binds_any(keyring: &Keyring, proved: &std::collections::BTreeSet<String>) -> bool {
    match proved.is_empty() {
        true => !keyring.binds_no_one(),
        // One whose binding can't be read may be bound: each of its calls
        // looks itself, and ends once that lasts.
        false => proved
            .iter()
            .any(|agent| !matches!(keyring.read_bound(agent), Ok(None))),
    }
}

/// One line in the bridge's log ([`link_format::daemon`]), on its error
/// output, its log beside its socket ([`log`]): why it ended a call
/// without its answer. Never a secret, a
/// token or a call's body. A bridge whose program set up no log writes
/// nothing.
pub fn note(line: &str) {
    link_format::daemon::warn!("{}", link_format::clean(line));
}

/// Whether a bridge with `calls` in flight, anyone `bound` in its
/// keyring and its last call `quiet_for` ago ends, its idle `idle`: at
/// once with no one bound, its calls in flight ended with it, so a call
/// held open (a long poll's) never keeps a stopped agent's secret on the
/// wire; once its program is `replaced` and none is in flight, so an
/// upgrade's new build answers the next call; else once idle with none
/// in flight.
fn ends(calls: usize, bound: bool, quiet_for: Duration, idle: Duration, replaced: bool) -> bool {
    !bound || (calls == 0 && (replaced || quiet_for >= idle))
}

/// A file's device and inode: its identity, which another file at its
/// path doesn't share.
fn identity_of(path: &Path) -> std::io::Result<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    let meta = std::fs::symlink_metadata(path)?;
    Ok((meta.dev(), meta.ino()))
}

/// A lock beside a bridge's socket, held while it serves.
struct Lock {
    _held: std::fs::File,
}

impl Lock {
    /// The lock at `path`, if no one holds it.
    fn take(path: &Path) -> anyhow::Result<Option<Self>> {
        use std::os::fd::AsRawFd;
        use std::os::unix::fs::OpenOptionsExt;
        let file = std::fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW)
            .open(path)
            .with_context(|| format!("opening {}", path.display()))?;
        // SAFETY: flock on a descriptor this owns; no memory is touched.
        let taken = unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } == 0;
        Ok(taken.then_some(Self { _held: file }))
    }
}

/// A connection to `bridge`, started first when nothing listens there
/// (and it says how): its socket answered within [`START_WAIT`] of it.
pub async fn reach(bridge: &Bridge) -> anyhow::Result<tokio::net::UnixStream> {
    reach_by(bridge, START_WAIT, unit, &run_in_session).await
}

/// How [`reach`] runs `systemd-run` and `systemctl`: the program and its
/// arguments, or what it said instead of doing it.
type Run<'a> = dyn Fn(&str, &[String]) -> Result<(), String> + Sync + 'a;

/// [`reach`], waiting `wait` for the socket, its unit `unit`'s and run by
/// `run`.
#[expect(clippy::disallowed_methods, reason = "polls a starting bridge")]
async fn reach_by(
    bridge: &Bridge,
    wait: Duration,
    unit: impl Fn(&Bridge, &[(String, std::ffi::OsString)]) -> Option<Vec<String>>,
    run: &Run<'_>,
) -> anyhow::Result<tokio::net::UnixStream> {
    let first = tokio::net::UnixStream::connect(&bridge.socket).await;
    let err = match first {
        Ok(stream) => return Ok(stream),
        Err(err) => err,
    };
    use std::io::ErrorKind::{ConnectionRefused, NotFound};
    if !matches!(err.kind(), NotFound | ConnectionRefused) {
        return Err(err).with_context(|| format!("reaching {}", bridge.socket.display()));
    }
    if bridge.start.is_empty() {
        bail!(
            "nothing serves {}, and nothing starts it: is the module that serves it installed?",
            bridge.socket.display()
        );
    }
    let mut held = start(bridge, &unit, run)?;
    let mut until = Instant::now() + wait;
    loop {
        tokio::time::sleep(Duration::from_millis(50)).await;
        match tokio::net::UnixStream::connect(&bridge.socket).await {
            Ok(stream) => return Ok(stream),
            Err(_) if Instant::now() < until => {}
            Err(err) => {
                // Its unit was there already and serves nothing here:
                // stopped, and the bridge started afresh, once.
                let Some(name) = held.take() else {
                    return Err(err).with_context(|| {
                        format!(
                            "starting the bridge at {}: it didn't listen within {} seconds",
                            bridge.socket.display(),
                            wait.as_secs()
                        )
                    });
                };
                let stop = ["--user", "stop", &name].map(String::from);
                if let Err(why) = run("systemctl", &stop) {
                    link_format::aside_failed("stop a unit that serves nothing", &why);
                }
                // Still taken, as by a unit file of its own: apart from it.
                if start(bridge, &unit, run)?.is_some() {
                    start(bridge, &|_: &Bridge, _: &[_]| None, run)?;
                }
                until = Instant::now() + wait;
            }
        }
    }
}

/// Runs `program` of this user's systemd, with nothing of this process's
/// environment but what reaches it.
fn run_in_session(program: &str, args: &[String]) -> Result<(), String> {
    link_secretive::process::command(program)
        .args(args)
        .env_clear()
        .env("PATH", crate::desktop::SYSTEM_PATH)
        .envs(
            ["XDG_RUNTIME_DIR", "DBUS_SESSION_BUS_ADDRESS"]
                .iter()
                .filter_map(|name| Some((*name, std::env::var_os(name)?))),
        )
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .output()
        .map_err(|err| err.to_string())
        .and_then(|output| match output.status.success() {
            true => Ok(()),
            false => Err(format!(
                "{program} ended with {}: {}",
                output.status,
                String::from_utf8_lossy(&output.stderr).trim()
            )),
        })
}

/// Starts `bridge` apart from whoever starts it: in a systemd user unit
/// of its own where systemd runs Link's services ([`unit`]), else in a
/// session a run's end leaves alone ([`link_service::apart`]). Either way its error output is its log beside its socket
/// ([`note`], [`log`]), never the proxy's own: a bridge serves on after
/// the proxy that started it ends, and a stream it held would keep
/// whatever reads that proxy waiting for its end. Nothing else is on its
/// standard streams, and its environment is its
/// own: the system's `PATH`, Link's settings as [`Bridge::start`] hands
/// them and the owner's network, and so is its working folder ([`folder`]).
///
/// The unit's name, where it was there already: another caller's start of
/// it, a moment ago, or one left that serves nothing.
fn start(
    bridge: &Bridge,
    unit: &impl Fn(&Bridge, &[(String, std::ffi::OsString)]) -> Option<Vec<String>>,
    run: &Run<'_>,
) -> anyhow::Result<Option<String>> {
    let Some((program, args)) = bridge.start.split_first() else {
        bail!("nothing starts the bridge at {}", bridge.socket.display());
    };
    let dir = folder(bridge)?;
    link_files::create_private_dir(dir).with_context(|| format!("creating {}", dir.display()))?;
    let owner = OwnerNetwork::here();
    // A proxy with a login in its address is left out of a unit, whose
    // settings are written where others may read them.
    let in_unit = environment(args, &owner.clone().without_logins());
    if let Some(unit) = unit(bridge, &in_unit) {
        match run("systemd-run", &unit) {
            Ok(()) => return Ok(None),
            Err(why) if why.contains(ALREADY_LOADED) => {
                return Ok(unit
                    .iter()
                    .find_map(|arg| Some(format!("{}.service", arg.strip_prefix("--unit=")?))));
            }
            Err(why) => link_format::aside_failed("start it as a user service", &why),
        }
    }
    spawn(program, args, environment(args, &owner), dir, &log(bridge))?;
    Ok(None)
}

/// What `systemd-run` says of a unit's name already taken.
const ALREADY_LOADED: &str = "was already loaded";

/// Where `bridge` logs: `<module>.log` beside its socket, a log past
/// [`MAX_LOG`] kept once as `<module>.log.1` first.
fn log(bridge: &Bridge) -> PathBuf {
    let log = bridge.socket.with_extension("log");
    if std::fs::symlink_metadata(&log).is_ok_and(|m| m.len() > MAX_LOG) {
        link_format::Reported::reported(
            std::fs::rename(&log, log.with_extension("log.1")),
            "move a file",
        );
    }
    log
}

/// [`start`] where no unit runs it: `program` with `args`, in `dir`,
/// apart from this process, with `environment` alone, its error output
/// appended to `log` and nothing else on its standard streams.
fn spawn(
    program: &str,
    args: &[String],
    environment: Vec<(String, std::ffi::OsString)>,
    dir: &Path,
    log: &Path,
) -> anyhow::Result<()> {
    let log = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(log)
        .with_context(|| format!("opening {}", log.display()))?;
    let mut command = link_secretive::process::command(program);
    command
        .args(args)
        .env_clear()
        .envs(environment)
        .current_dir(dir)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        // Its log, which outlives the proxy ([`note`]).
        .stderr(log);
    link_service::apart::start(&mut command)?;
    Ok(())
}

/// The folder `bridge` runs in: its socket's, which is there as long as
/// it serves. Never its starter's: a proxy runs in its agent's files,
/// which may be removed while the bridge serves on, and every module the
/// bridge asks would inherit a working folder that's gone, failing each
/// grant it's asked.
fn folder(bridge: &Bridge) -> anyhow::Result<&Path> {
    bridge
        .socket
        .parent()
        .filter(|dir| !dir.as_os_str().is_empty())
        .with_context(|| format!("{} is no socket's path", bridge.socket.display()))
}

/// The environment a bridge started with `args` runs in: the system's
/// `PATH`, its settings as `installation_dir` reads them (`LNK_INSTALLATION_DIR`)
/// and the home they're in, the runtime folder of the proxy that starts
/// it (`XDG_RUNTIME_DIR`), so the files' locks and the owners present
/// that it reads are the ones every other program here uses, the owner's
/// network `owner` ([`OwnerNetwork`]), so what it starts (a shared tool's
/// hub, the browser's sandbox) leaves through the owner's proxy as every
/// other way out does, and in a debug build a test's own (a CA, names it
/// resolves).
fn environment(args: &[String], owner: &OwnerNetwork) -> Vec<(String, std::ffi::OsString)> {
    let mut environment = vec![("PATH".to_string(), crate::desktop::SYSTEM_PATH.into())];
    if let Some(runtime) = std::env::var_os("XDG_RUNTIME_DIR") {
        environment.push(("XDG_RUNTIME_DIR".into(), runtime));
    }
    if let Some(settings) = args
        .iter()
        .position(|a| a == "--settings")
        .and_then(|i| args.get(i + 1))
        .map(PathBuf::from)
    {
        if let Some(home) = settings
            .file_name()
            .filter(|n| *n == ".lnk")
            .and(settings.parent())
        {
            environment.push(("HOME".into(), home.as_os_str().to_owned()));
        }
        environment.push((
            link_files::INSTALLATION_DIR_VAR.into(),
            settings.into_os_string(),
        ));
    }
    environment.extend(
        owner
            .variables()
            .iter()
            .map(|(name, value)| (name.clone(), value.into())),
    );
    if cfg!(debug_assertions) {
        environment.extend(
            link_secretive::process::variables(|name| name.starts_with("LNK_TEST_"))
                .map(|(name, value)| (name, value.into())),
        );
    }
    environment
}

/// `systemd-run`'s arguments that start `bridge` in a user unit of its
/// own, `lnk-bridge-<module>`, its stderr appended to `<module>.log`
/// beside its socket, with `environment`: none on a machine where
/// systemd doesn't run Link's services, or a user manager isn't reached.
fn unit(bridge: &Bridge, environment: &[(String, std::ffi::OsString)]) -> Option<Vec<String>> {
    let reached = cfg!(target_os = "linux")
        && link_service::managed()
        && std::env::var_os("XDG_RUNTIME_DIR").is_some();
    reached.then(|| unit_args(bridge, environment))?
}

/// [`unit`]'s arguments, wherever it runs.
fn unit_args(bridge: &Bridge, environment: &[(String, std::ffi::OsString)]) -> Option<Vec<String>> {
    let module = bridge.socket.file_stem()?.to_str()?;
    let log = log(bridge);
    let mut args = vec![
        "--user".to_string(),
        "--collect".into(),
        "--quiet".into(),
        format!("--unit=lnk-bridge-{module}"),
        format!("--property=StandardError=append:{}", log.to_str()?),
        format!("--working-directory={}", folder(bridge).ok()?.to_str()?),
    ];
    for (name, value) in environment {
        args.push(format!("--setenv={name}={}", value.to_str()?));
    }
    args.push("--".into());
    args.extend(bridge.start.iter().cloned());
    Some(args)
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIMITS: Limits = Limits {
        name: "a test's bridge",
        calls: 4,
        per_agent: 4,
        per_owner: 4,
        action_max: 1 << 10,
        action_wait: Duration::from_secs(1),
        answer_wait: Duration::from_secs(1),
    };

    /// With no one bound it ends, a call in flight or not: a call held
    /// open, a long poll's, never keeps a stopped agent's bridge up. With
    /// someone bound, only idle and no call in flight ends it.
    #[test]
    fn no_one_bound_ends_it_whatever_calls_run() {
        let (idle, now, long) = (
            Duration::from_secs(60),
            Duration::ZERO,
            Duration::from_secs(61),
        );
        assert!(ends(0, false, now, idle, false));
        assert!(
            ends(1, false, now, idle, false),
            "a call held open kept it up"
        );
        assert!(!ends(1, true, long, idle, false));
        assert!(!ends(0, true, now, idle, false));
        assert!(ends(0, true, long, idle, false));
    }

    /// A bridge an upgrade replaced ends once no call is in flight, not
    /// at its idle: the next call starts the new build, with its grants.
    #[test]
    fn a_replaced_bridge_ends_once_its_calls_are_done() {
        let (idle, now) = (Duration::from_secs(60), Duration::ZERO);
        assert!(ends(0, true, now, idle, true));
        assert!(!ends(1, true, now, idle, true), "it cut a call off");
    }

    /// The unit is the bridge's own, named for its module, its stderr kept
    /// beside its socket, with the environment it's handed and nothing of
    /// the proxy that starts it.
    #[test]
    fn a_bridge_starts_in_a_unit_of_its_own() {
        let bridge = Bridge {
            socket: PathBuf::from("/run/u/sandbox/bridges/sandbox.sock"),
            start: vec!["/x/lnk-sandbox".into(), "bridge".into()],
        };
        let environment = vec![
            ("PATH".to_string(), "/usr/bin:/bin".into()),
            ("HOME".to_string(), "/home/me".into()),
        ];
        assert_eq!(
            unit_args(&bridge, &environment).unwrap(),
            [
                "--user",
                "--collect",
                "--quiet",
                "--unit=lnk-bridge-sandbox",
                "--property=StandardError=append:/run/u/sandbox/bridges/sandbox.log",
                "--working-directory=/run/u/sandbox/bridges",
                "--setenv=PATH=/usr/bin:/bin",
                "--setenv=HOME=/home/me",
                "--",
                "/x/lnk-sandbox",
                "bridge",
            ]
        );
    }

    /// Once it has served an agent, a bridge asks whether that agent is
    /// still bound by its own file, never the keyring's listing: a helper
    /// may open its agent's file in a keyring it can't list, and another
    /// agent bound there keeps nothing of a stopped one's.
    #[test]
    fn a_bridge_asks_after_the_agents_it_served() {
        let dir = link_test_kit::TempDir::new("brk");
        let keyring = Keyring::at(&dir.join("keys"));
        let identity = |agent: &str| Identity {
            agent: agent.into(),
            service: String::new(),
            owner: "acct-1".into(),
            teams: Vec::new(),
        };
        let key = link_secretive::Secret::from("k".repeat(32));
        let served = |agents: &[&str]| agents.iter().map(|a| a.to_string()).collect();
        assert!(
            !binds_any(&keyring, &served(&[])),
            "an empty keyring binds no one"
        );
        let first = keyring.bind(&identity("first"), &key).unwrap();
        assert!(binds_any(&keyring, &served(&[])));
        assert!(binds_any(&keyring, &served(&["first"])));
        keyring.bind(&identity("other"), &key).unwrap();
        struct Unrevoked;
        impl link_sandbox_binding::Revoker for Unrevoked {
            fn unbind(&self, _: &str, _: Option<&link_secretive::Secret>) {}
        }
        keyring.unbind_key(&first, &Unrevoked);
        assert!(
            !binds_any(&keyring, &served(&["first"])),
            "another agent bound kept a stopped one's calls"
        );
        // One whose binding can't be read may be bound still: its calls
        // end on their own once that lasts, never all of them at one look.
        std::fs::create_dir(keyring.dir().join("first.json")).unwrap();
        assert!(
            binds_any(&keyring, &served(&["first"])),
            "a binding that couldn't be read ended its calls"
        );
    }

    /// A bridge is handed the owner's network, which the proxy starting
    /// it reads and a shared tool's hub it starts inherits: the browser's
    /// sandbox then leaves through the owner's proxy. Only the network's
    /// variables, never another of the starter's.
    #[test]
    fn a_bridge_is_handed_the_owners_network() {
        let owner = OwnerNetwork::of([
            (
                "HTTPS_PROXY".to_string(),
                "http://127.0.0.1:3128".to_string(),
            ),
            ("SSL_CERT_FILE".to_string(), "/etc/ca.pem".to_string()),
            ("ANTHROPIC_API_KEY".to_string(), "sk-ant-x".to_string()),
        ]);
        let handed = environment(&[], &owner);
        let value = |name: &str| {
            handed
                .iter()
                .find(|(n, _)| n == name)
                .map(|(_, v)| v.to_str().unwrap().to_string())
        };
        assert_eq!(
            value("HTTPS_PROXY").as_deref(),
            Some("http://127.0.0.1:3128")
        );
        assert_eq!(value("SSL_CERT_FILE").as_deref(), Some("/etc/ca.pem"));
        assert_eq!(value("ANTHROPIC_API_KEY"), None);
        assert!(
            environment(&[], &OwnerNetwork::default())
                .iter()
                .all(|(name, _)| name != "HTTPS_PROXY")
        );
    }

    /// A bridge serves past its look while anyone is bound, however long
    /// its idle, and ends at its next look once no one is: nothing of a
    /// stopped agent's lasts until its idle.
    #[tokio::test(start_paused = true)]
    async fn a_bridge_ends_once_no_one_is_bound() {
        let dir = link_test_kit::TempDir::new("brb");
        let keys = dir.join("keys");
        std::fs::create_dir_all(&keys).unwrap();
        std::fs::write(keys.join("agent.json"), "{}").unwrap();
        let started = Started {
            socket: dir.join("b.sock"),
            keys: keys.clone(),
            settings: dir.join("settings"),
            runtime: dir.join("runtime"),
        };
        let serving = serve(
            &started,
            &LIMITS,
            Duration::from_secs(3600),
            |_, _, _| async { Ok(()) },
        );
        tokio::pin!(serving);
        let bound = tokio::time::timeout(LOOK_EVERY * 4, &mut serving).await;
        assert!(bound.is_err(), "it ended while one was bound");
        std::fs::remove_file(keys.join("agent.json")).unwrap();
        tokio::time::timeout(LOOK_EVERY * 2, serving)
            .await
            .expect("it served on with no one bound")
            .unwrap();
    }

    /// With no one bound, a bridge someone looks for ends at once, not at
    /// its own next look: the last agent's stop looks until it's gone.
    #[tokio::test]
    async fn a_bridge_looked_for_ends_at_once_with_no_one_bound() {
        let dir = link_test_kit::TempDir::new("brl");
        let keys = dir.join("keys");
        std::fs::create_dir_all(&keys).unwrap();
        std::fs::write(keys.join("agent.json"), "{}").unwrap();
        let started = Started {
            socket: dir.join("b.sock"),
            keys: keys.clone(),
            settings: dir.join("settings"),
            runtime: dir.join("runtime"),
        };
        let serving = serve(
            &started,
            &LIMITS,
            Duration::from_secs(3600),
            |_, _, _| async { Ok(()) },
        );
        tokio::pin!(serving);
        let look = || std::os::unix::net::UnixStream::connect(&started.socket).map(drop);
        // Looked for while one is bound, it serves on.
        let bound = tokio::time::timeout(LOOKED_AT * 5, async {
            tokio::join!(&mut serving, async {
                while look().is_err() {
                    tokio::task::yield_now().await
                }
            })
        });
        assert!(bound.await.is_err(), "it ended while one was bound");
        std::fs::remove_file(keys.join("agent.json")).unwrap();
        look().unwrap();
        tokio::time::timeout(LOOK_EVERY / 2, serving)
            .await
            .expect("it waited for its own look")
            .unwrap();
    }

    /// Started where no unit runs it, a bridge works in its socket's
    /// folder, never in its starter's: a proxy runs in its agent's files,
    /// which may be removed while the bridge serves on, and a bridge
    /// left in a folder that's gone fails every module it asks.
    #[test]
    fn a_bridge_works_in_its_sockets_folder() {
        let dir = link_test_kit::TempDir::new("brf");
        let (program, seen) = (dir.join("bridge"), dir.join("seen"));
        link_test_kit::write_program(
            &program,
            format!(
                "#!/bin/sh\npwd -P > {0}.part && mv {0}.part {0}\n",
                seen.display()
            ),
        )
        .unwrap();
        let bridge = Bridge {
            socket: dir.join("bridges/sandbox.sock"),
            start: vec![program.display().to_string()],
        };
        let folder = folder(&bridge).unwrap();
        std::fs::create_dir_all(folder).unwrap();
        spawn(
            &bridge.start[0],
            &[],
            environment(&[], &OwnerNetwork::default()),
            folder,
            &log(&bridge),
        )
        .unwrap();
        let worked_in = link_test_kit::eventually(
            "the bridge saying where it works",
            Duration::from_secs(10),
            || std::fs::read_to_string(&seen).ok(),
        );
        assert_eq!(
            Path::new(worked_in.trim()),
            folder.canonicalize().unwrap(),
            "it worked in its starter's folder"
        );
    }

    /// Started where no unit runs it, a bridge's error output is its log
    /// beside its socket, never its starter's: it serves on after the
    /// proxy that started it, and a stream it held would keep whatever
    /// reads that proxy (a pipe, `$(...)`) waiting for the bridge to end.
    #[test]
    fn a_bridge_logs_beside_its_socket() {
        let dir = link_test_kit::TempDir::new("brl");
        let program = dir.join("bridge");
        link_test_kit::write_program(&program, "#!/bin/sh\necho 'a call ended' >&2\n").unwrap();
        let bridge = Bridge {
            socket: dir.join("bridges/sandbox.sock"),
            start: vec![program.display().to_string()],
        };
        let folder = folder(&bridge).unwrap();
        std::fs::create_dir_all(folder).unwrap();
        let log = log(&bridge);
        spawn(
            &bridge.start[0],
            &[],
            environment(&[], &OwnerNetwork::default()),
            folder,
            &log,
        )
        .unwrap();
        assert_eq!(log, dir.join("bridges/sandbox.log"));
        link_test_kit::eventually(
            "the bridge's line in its log",
            Duration::from_secs(10),
            || {
                std::fs::read_to_string(&log)
                    .ok()
                    .filter(|said| said.contains("a call ended"))
            },
        );
    }

    /// A bridge's unit left running that serves nothing is stopped and
    /// started again, never a start that fails for good: a moved agent's
    /// box logged "Unit lnk-bridge-sandbox.service was already loaded" at
    /// each start on Dec 24 2026.
    #[tokio::test]
    async fn a_unit_left_serving_nothing_is_started_afresh() {
        let dir = link_test_kit::TempDir::new("bru");
        let socket = dir.join("sandbox.sock");
        let bridge = Bridge {
            socket: socket.clone(),
            start: vec!["/x/lnk-sandbox".into(), "bridge".into()],
        };
        let ran = std::sync::Mutex::new(Vec::new());
        let listening = std::sync::Mutex::new(None);
        let run = |program: &str, args: &[String]| {
            let mut ran = ran.lock().unwrap();
            ran.push(format!(
                "{program} {}",
                args.get(1).map_or("", String::as_str)
            ));
            if program != "systemd-run" {
                return Ok(());
            }
            if ran.len() == 1 {
                return Err("Unit lnk-bridge-sandbox.service was already loaded or \
                            has a fragment file."
                    .to_string());
            }
            let listener = std::os::unix::net::UnixListener::bind(&socket).unwrap();
            *listening.lock().unwrap() = Some(listener);
            Ok(())
        };
        let unit = |_: &Bridge, _: &[(String, std::ffi::OsString)]| {
            Some(vec!["--unit=lnk-bridge-sandbox".to_string()])
        };
        reach_by(&bridge, Duration::from_millis(200), unit, &run)
            .await
            .unwrap();
        assert_eq!(
            *ran.lock().unwrap(),
            ["systemd-run ", "systemctl stop", "systemd-run "]
        );
    }
}
