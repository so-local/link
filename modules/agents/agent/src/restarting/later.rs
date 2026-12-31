//! The restart an agent asked of itself while it answers: left to one that
//! waits for the answer to end, so it isn't cut off.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Instant, SystemTime};

use anyhow::Context;
use link_agent::settings::Settings;
use link_agent::{constants, idle, losses, service};
use link_format::{Name, Note, Out, Report, WithinExt, sentence};
use link_store_contract::storage::Collection;

/// Set for a restart that waits for a turn to end first: how many times
/// the agent had been stopped when it was asked for, and its name.
const AFTER_TURN: &str = "LNK_AFTER_TURN";

/// That count, set on the restart given once the turn ended.
const STOPS_SEEN: &str = "LNK_STOPS_SEEN";

/// What its log is called, among Link's.
const LOG: &str = "lnk-agent-after-turn.log";

/// What a turn's lease says of it.
#[derive(serde::Deserialize)]
struct Lease {
    holder: String,
    renewed_ms: u64,
}

/// How an agent's turns are seen: Link Harness and its drivers keep a
/// lease for each, renewed while it runs, and any other harness is asked
/// how many messages it works on.
struct Turns {
    conversations: PathBuf,
    /// How long a lease not renewed holds.
    lapse: std::time::Duration,
    /// The harness's port and sandbox sockets, where it has an endpoint.
    asked: Option<(u16, PathBuf)>,
}

impl Turns {
    fn of(settings: &Settings) -> anyhow::Result<Self> {
        let links = link_agent_spec::link().turns.and_then(|turns| turns.lapse);
        let own = settings.spec()?.spec.turns.and_then(|turns| turns.lapse);
        let lapse = own.or(links).map(|lapse| lapse.get());
        let endpoint = match link_agent::bridge::Plan::load(&settings.name) {
            Ok(plan) => plan.endpoint,
            Err(err) => {
                link_format::aside_failed("read the agent's plan", &err);
                String::new()
            }
        };
        let asked = match endpoint.is_empty() {
            true => None,
            false => Some((
                link_harness_contract::harness::endpoint_port(&endpoint)?,
                settings.net_dir(settings.harness().as_ref()),
            )),
        };
        Ok(Self {
            conversations: settings.folder().state(Collection::Conversations),
            lapse: lapse.unwrap_or(std::time::Duration::MAX),
            asked,
        })
    }

    /// The turns whose leases hold, each by its conversation and holder.
    fn leased(&self) -> Vec<(PathBuf, String)> {
        let now = SystemTime::UNIX_EPOCH
            .elapsed()
            .map_or(0, |d| d.as_millis());
        let held = |dir: PathBuf| {
            let bytes = std::fs::read(dir.join("turn.json")).ok()?; // silent: no lease, no turn
            let lease: Lease = serde_json::from_slice(&bytes).ok()?; // silent: unreadable, it's no one's
            let age = now.saturating_sub(u128::from(lease.renewed_ms));
            (age < self.lapse.as_millis()).then_some((dir, lease.holder))
        };
        std::fs::read_dir(&self.conversations)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|entry| held(entry.path()))
            .collect()
    }

    /// Whether its harness says it works on a message, or takes the
    /// question and doesn't answer it.
    fn said(&self) -> bool {
        (self.asked.as_ref()).is_some_and(|(port, net)| idle::open_turns(*port, net) != Some(0))
    }

    /// Waits until each turn leased now, and each a later grant added to
    /// `also`, lets its lease go or stops
    /// renewing it, however long that takes, and its harness works on no
    /// message. A harness's count can't tell a new message from an old
    /// one, so that wait alone ends after [`constants::TURN_ASKED`].
    #[expect(
        clippy::disallowed_methods,
        reason = "polls a lease another process removes"
    )]
    async fn end(&self, also: &Path, stopped: impl Fn() -> bool) {
        let running = self.leased();
        let since = Instant::now();
        let mut unread = false;
        while !stopped() {
            let added = std::fs::read_to_string(also).unwrap_or_else(|err| {
                // Said once, not at every look.
                if !std::mem::replace(&mut unread, true) {
                    link_format::aside_failed("read the later turns to wait for", &err);
                }
                String::new()
            });
            let leased = self.leased().iter().any(|turn| {
                running.contains(turn) || added.lines().any(|line| line == line_of(turn))
            });
            if !leased && (since.elapsed() >= constants::TURN_ASKED || !self.said()) {
                break;
            }
            tokio::time::sleep(constants::TURN_LOOKED).await;
        }
    }
}

/// A turn as a later grant's restart leaves it to the one that waits.
fn line_of((conversation, holder): &(PathBuf, String)) -> String {
    format!("{holder} {}", conversation.display())
}

/// Where this command came from an agent's own tool while agent `settings`
/// answers, its restart is left to one that waits for that answer to end,
/// and that's said: whether it was. Only for what gives it something; what
/// takes away never waits.
pub(crate) fn after_its_turn(out: &mut Out, settings: &Settings) -> Result<bool, Report> {
    if !link_service::apart::is_apart()? {
        return Ok(false);
    }
    let turns = Turns::of(settings)?;
    if turns.leased().is_empty() && !turns.said() {
        return Ok(false);
    }
    let program = link_secretive::process::program().within("finding lnk-agent")?;
    let path = link_files::layout::Hidden::Logs.try_path()?.join(LOG);
    let log = std::fs::File::options()
        .create(true)
        .append(true)
        .open(&path)
        .within(format!("opening {}", path.display()))?;
    let mut later = link_secretive::process::ours(&program);
    let asked = format!("{} {}", losses::stops(&settings.name), settings.name);
    later
        .args(["restart", "--agent", &settings.name])
        .env(AFTER_TURN, asked)
        .stdin(std::process::Stdio::null())
        .stdout(log.try_clone().within("sharing the log")?)
        .stderr(log);
    link_service::apart::start(&mut later).within("starting the restart for later")?;
    out.block(Note(sentence!(
        "Saved. {} has it once this answer ends: it restarts with it then. If it can't, {} says why.",
        Name::new("agent", &settings.name),
        link_format::Path::new(&path)
    )));
    Ok(true)
}

/// Where the one restart waiting for `settings`'s turns holds its lock,
/// and finds the turns a later grant adds.
fn waiting_at(settings: &Settings) -> anyhow::Result<PathBuf> {
    let conversations = settings.folder().state(Collection::Conversations);
    let path = conversations.with_file_name("after-turn.lock");
    link_files::create_private_dir(path.parent().unwrap_or(Path::new("/")))?;
    Ok(path)
}

/// The lock at `path`, or None where another holds it: `turns` are then
/// added for it to wait for.
fn only_waiter(path: &Path, turns: &Turns) -> anyhow::Result<Option<std::fs::File>> {
    let mut lock = std::fs::File::options()
        .create(true)
        .append(true)
        .open(path)
        .with_context(|| format!("opening {}", path.display()))?;
    match lock.try_lock() {
        Ok(()) => Ok(Some(lock)),
        Err(std::fs::TryLockError::WouldBlock) => {
            for turn in turns.leased() {
                writeln!(lock, "{}", line_of(&turn)).context("adding a turn to wait for")?;
            }
            Ok(None)
        }
        Err(std::fs::TryLockError::Error(err)) => {
            Err(err).with_context(|| format!("locking {}", path.display()))
        }
    }
}

/// Whether the restart asked of `settings` when it had been stopped
/// `asked` times starts nothing now, its owner having stopped it since or
/// it serving no more, and that's said.
fn called_off(agent: &str, asked: u64) -> bool {
    let off = losses::stops(agent) != asked
        || !(losses::serves(agent) || service::foreground_running(agent));
    if off {
        link_format::aside_failed(
            &format!("restart {agent}"),
            &"it was stopped since: what it was given is saved for its next start",
        );
    }
    off
}

/// Where this is the restart [`after_its_turn`] left, waits for the turn
/// to end, then gives the command again, so nothing it starts is told to
/// wait: that one's exit code. Only one waits for an agent, and none
/// outlives a stop of it.
#[expect(
    clippy::disallowed_methods,
    reason = "leaves the answer to be read, and gives this command again"
)]
pub(crate) async fn waited_for_turn() -> anyhow::Result<Option<i32>> {
    let Some(asked) = std::env::var_os(AFTER_TURN) else {
        return Ok(None);
    };
    let asked = asked.to_string_lossy().into_owned();
    let (stops, agent) = asked
        .split_once(' ')
        .with_context(|| format!("{AFTER_TURN} isn't a count and a name"))?;
    let stops: u64 = stops.parse().context("reading the agent's stop count")?;
    let settings = Settings::load(agent)?;
    let turns = Turns::of(&settings)?;
    let path = waiting_at(&settings)?;
    let Some(waiting) = only_waiter(&path, &turns)? else {
        return Ok(Some(0));
    };
    turns.end(&path, || losses::stops(agent) != stops).await;
    // Its answer's last words reach whoever waits for them.
    tokio::time::sleep(constants::TURN_SAID).await;
    // Forgotten while the lock is held, so none added after is lost. What's
    // saved from here on waits anew.
    waiting
        .set_len(0)
        .context("forgetting the turns waited for")?;
    drop(waiting);
    if called_off(agent, stops) {
        return Ok(Some(0));
    }
    let program = link_secretive::process::program().context("finding lnk-agent")?;
    let ended = link_secretive::process::ours(&program)
        .args(std::env::args_os().skip(1))
        .env_remove(AFTER_TURN)
        .env(STOPS_SEEN, stops.to_string())
        .status()
        .context("restarting once the turn ended")?;
    Ok(Some(ended.code().unwrap_or(1)))
}

/// Holds agent `settings`'s restart to the stops counted when it was asked
/// for, where it's one given once a turn ended: whether it starts nothing,
/// one having come since.
pub(crate) fn stopped_since_asked(settings: &mut Settings) -> anyhow::Result<bool> {
    let Some(seen) = std::env::var_os(STOPS_SEEN) else {
        return Ok(false);
    };
    let seen = seen.to_string_lossy();
    let seen: u64 = seen.parse().context("reading the agent's stop count")?;
    settings.asked_at(seen);
    Ok(called_off(&settings.name, seen))
}
