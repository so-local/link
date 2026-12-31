//! The supervisor: runs its command in the sandbox, gated, writes its
//! output, stops it at its timeout, and records how it ended.

use super::*;

/// Set by SIGTERM, SIGINT or SIGHUP: the agent's service is stopping.
static ENDING_NOW: AtomicBool = AtomicBool::new(false);

extern "C" fn on_signal(_: libc::c_int) {
    ENDING_NOW.store(true, Ordering::SeqCst);
}

/// Supervises command `id` of `state` to its end, then tells the agent;
/// its lock is its input, taken by the server that started it.
pub fn supervise(state: &Path, id: &str) -> anyhow::Result<()> {
    supervise_with(state, id, None)
}

#[expect(
    clippy::disallowed_methods,
    reason = "waits out the settle time its start may answer the ending in"
)]
pub fn supervise_with(
    state: &Path,
    id: &str,
    context: Option<&link_sandbox_client::RunWith>,
) -> anyhow::Result<()> {
    // SAFETY: the handler only stores to an atomic.
    unsafe {
        for signal in [libc::SIGTERM, libc::SIGINT, libc::SIGHUP] {
            libc::signal(signal, on_signal as *const () as libc::sighandler_t);
        }
    }
    // When it began, for the settle time a start may answer its ending in.
    let began = std::time::Instant::now();
    // Its lock: its input, held for its whole life.
    // SAFETY: descriptor 0, which it owns from here.
    let lock = unsafe { File::from_raw_fd(0) };
    let mut record = load(state, id)?;
    let ran = run_supervised(state, &mut record, context);
    if let Err(err) = &ran {
        record.state = State::Lost;
        record.why = Some(format!("{err:#}"));
        record.ended.get_or_insert(now());
    }
    save_end(state, &record)?;
    link_format::aside_unless_missing(
        AsRef::<std::path::Path>::as_ref(&stop_path(state, id)),
        std::fs::remove_file(stop_path(state, id)),
    );
    if record.state == State::Lost && ENDING_NOW.load(Ordering::SeqCst) {
        // The agent is stopping: told when it's back, by a sweep.
        return Ok(());
    }
    // One that ended within its start's settle time may be answered by the
    // start itself (`ended_within`), which marks it told: past that time,
    // and a tick more, the record is read again so it's told once.
    let limits = link_run_tool_contract::limits();
    let settled = limits.settle() + limits.tick();
    if let Some(left) = settled.checked_sub(began.elapsed()) {
        std::thread::sleep(left);
    }
    if gone(state, id) {
        return Ok(());
    }
    if let Ok(again) = load(state, id) {
        record.told = again.told;
    }
    if let Err(err) = tell(state, &mut record) {
        link_format::daemon::warn!("telling of {}: {err:#}", record.id);
        // Told once the agent's bridge takes it, by this or by a sweep:
        // its lock is let go, so whichever finds the bridge first tells it.
        drop(lock);
        for left in super::sweeping::tell_each(state, vec![record.id], &ENDING_NOW) {
            link_format::daemon::warn!("{left} is left untold, for a sweep to tell");
        }
        return Ok(());
    }
    drop(lock);
    Ok(())
}

/// Whether command `id` is gone, its lock file with its record, and its
/// agent's folder maybe too: nothing of it is written again.
fn gone(state: &Path, id: &str) -> bool {
    matches!(lock_path(state, id).symlink_metadata(),
        Err(err) if matches!(err.kind(), std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory))
}

/// How long a command's folder has been gone, looked at each tick.
#[derive(Default)]
struct Absence(Option<Instant>);

impl Absence {
    /// Whether its folder, `gone` or not at `now`, has been gone so long
    /// that the command, which nobody can list or stop, is ended.
    fn over(&mut self, gone: bool, now: Instant) -> bool {
        if !gone {
            self.0 = None;
            return false;
        }
        let since = *self.0.get_or_insert(now);
        now.saturating_duration_since(since) >= link_run_tool_contract::limits().gone()
    }
}

/// Saves how a command ended. Where it can't be, as on a full disk or with
/// its folder gone, it's tried again as long as a sweep tries to tell of
/// an end, or until it's asked to stop: unsaved, the command would be told
/// as lost. A folder gone is never made again.
#[expect(clippy::disallowed_methods, reason = "waits for room on the disk")]
fn save_end(state: &Path, record: &Record) -> anyhow::Result<()> {
    let limits = link_run_tool_contract::limits();
    let until = Instant::now() + limits.tell_for();
    let mut warned = false;
    loop {
        let saved = match gone(state, &record.id) {
            true => Err(anyhow::anyhow!("{}'s folder is gone", record.id)),
            false => save(state, record),
        };
        match saved {
            // Whoever asked it to stop waits on it.
            Err(err)
                if Instant::now() < until
                    && !ENDING_NOW.load(Ordering::SeqCst)
                    && going(state, &record.id).is_none() =>
            {
                if !warned {
                    link_format::daemon::warn!("saving how {} ended: {err:#}", record.id);
                    warned = true;
                }
                std::thread::sleep(limits.settle());
            }
            saved => return saved,
        }
    }
}

/// Whether command `id` is asked to stop, and why where the agent is
/// going, which ends this supervisor too ([`ENDING_NOW`]).
fn going(state: &Path, id: &str) -> Option<String> {
    let why = std::fs::read_to_string(stop_path(state, id)).ok()?; // none asked
    let why = why.trim().to_string();
    if !why.is_empty() {
        ENDING_NOW.store(true, Ordering::SeqCst);
    }
    Some(why)
}

/// Whether running command `id` is ended at `now`, before its own end: as
/// what, and why where it's lost for something other than its agent
/// stopping. Looked at each tick.
fn ended_early(
    state: &Path,
    id: &str,
    deadline: Instant,
    absence: &mut Absence,
    now: Instant,
) -> Option<(State, Option<String>)> {
    if ENDING_NOW.load(Ordering::SeqCst) {
        return Some((State::Lost, None));
    }
    if let Some(why) = going(state, id) {
        return Some(match why.is_empty() {
            true => (State::Stopped, None),
            // The agent going: lost for that, and not told.
            false => (State::Lost, Some(why)),
        });
    }
    if now >= deadline {
        return Some((State::TimedOut, None));
    }
    absence
        .over(gone(state, id), now)
        .then(|| (State::Lost, Some("its folder was gone too long".into())))
}

/// What changed in what's kept of a command's output, for its record.
struct Kept {
    dropped: u64,
    file: u64,
    unkept: Option<String>,
}

impl Kept {
    fn note(self, record: &mut Record) {
        (record.dropped, record.output_file) = (self.dropped, self.file);
        record.unkept = self.unkept;
    }
}

/// The descriptor a command's gate is on, as [`run_supervised`] starts it.
const GATE_FD: libc::c_int = 3;

/// `gate -- <argv>`, as its supervisor starts a command: waits on its
/// gate for the word that its record names this process's group, then
/// becomes `argv`, the same process. Without the word (its supervisor
/// ended first) it runs nothing.
pub fn gate(argv: &[String]) -> anyhow::Result<()> {
    use std::io::Read;
    use std::os::unix::process::CommandExt;
    let (program, args) = argv.split_first().context("no command")?;
    // SAFETY: the gate, its own from here; closed before it becomes
    // `argv`, so nothing it runs holds it.
    let mut gate = unsafe { File::from_raw_fd(GATE_FD) };
    let mut word = [0u8; 1];
    let opened = matches!(gate.read(&mut word), Ok(1));
    drop(gate);
    ensure!(opened, "its supervisor ended before it started");
    let err = link_secretive::process::command(program).args(args).exec();
    Err(err).with_context(|| format!("starting {program}"))
}

#[expect(clippy::disallowed_methods, reason = "the supervisor's own period")]
fn run_supervised(
    state: &Path,
    record: &mut Record,
    context: Option<&link_sandbox_client::RunWith>,
) -> anyhow::Result<()> {
    use std::os::unix::process::CommandExt;
    let mut output = Output::create(&record.files, &record.id, record.output_max)?;
    let (reader, writer) = std::io::pipe().context("a pipe for its output")?;
    let errors = writer.try_clone().context("a pipe for its output")?;
    // The command runs through this program's gate ([`gate`]), opened
    // once its record names its group: a supervisor killed before that
    // leaves nothing of it running that a sweep wouldn't find.
    let (gate_out, mut gate_in) = std::io::pipe().context("a pipe for its gate")?;
    let gate_fd = gate_out.as_raw_fd();
    // The files folder, opened; it starts there by its descriptor, not
    // its path.
    let folder = Dir::open(&record.files)
        .with_context(|| format!("opening the files folder {}", record.files.display()))?;
    let folder_fd = std::os::fd::AsFd::as_fd(&folder).as_raw_fd();
    let mut command = link_secretive::process::command(
        link_secretive::process::program().context("this program")?,
    );
    command
        .args(
            link_run_tool_contract::cli::RunToolGateArgs {
                command: record.argv.clone(),
            }
            .argv(),
        )
        .env("PATH", &record.path)
        .stdin(std::process::Stdio::null())
        .stdout(writer)
        .stderr(errors)
        .process_group(0);
    // It and its sandbox die with this supervisor, however it ends.
    link_secretive::process::ends_with_parent(&mut command, libc::SIGKILL);
    // SAFETY: only fchdir, fcntl and dup2 between fork and exec.
    unsafe {
        command.pre_exec(move || {
            if libc::fchdir(folder_fd) != 0 {
                return Err(std::io::Error::last_os_error());
            }
            // Its gate, where it waits: past stderr, never inherited past
            // the gate, which closes it.
            let moved = match gate_fd == GATE_FD {
                // Already there: only kept past exec.
                true => libc::fcntl(GATE_FD, libc::F_SETFD, 0),
                false => libc::dup2(gate_fd, GATE_FD),
            };
            if moved < 0 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
    let handoff = context
        .map(|context| context.hand_to(&mut command, crate::CONTEXT_FD))
        .transpose()?;
    let started = Instant::now();
    let mut child = command
        .spawn()
        .with_context(|| format!("starting {}", record.argv[0]))?;
    // The pipes' other ends are the child's alone now.
    drop(command);
    drop(gate_out);
    drop(folder);
    let group = child.id() as i32;
    record.group = Some(group);
    record.leader_start = started_at(group);
    record.output_file = output.file_id();
    save(state, record)?;
    // Its group named: it runs.
    gate_in
        .write_all(b"1")
        .context("opening its gate: it ended")?;
    drop(gate_in);
    if let Some(handoff) = handoff
        && let Err(error) = handoff.send()
    {
        link_format::Reported::reported(child.kill(), "stop a child program");
        link_format::Reported::reported(child.wait(), "wait for a child program");
        return Err(error);
    }
    // Its output, read on a thread of its own; past its most, the
    // record says what was dropped.
    let (kept_tx, kept_rx) = std::sync::mpsc::channel::<Kept>();
    let (done_tx, done_rx) = std::sync::mpsc::channel::<()>();
    std::thread::spawn(move || {
        let mut reader = reader;
        let mut buffer = [0u8; 65536];
        let mut unkept = false;
        // Read to its end even once none of it can be kept: a command
        // whose output nobody reads would be ended by its next line.
        while let Ok(n @ 1..) = std::io::Read::read(&mut reader, &mut buffer) {
            if unkept {
                continue;
            }
            let why = match output.push(&buffer[..n]) {
                Ok(true) => None,
                Ok(false) => continue,
                Err(err) => {
                    link_format::daemon::warn!("keeping a command's output: {err:#}");
                    unkept = true;
                    Some(format!("{err:#}"))
                }
            };
            let kept = Kept {
                dropped: output.dropped,
                file: output.file_id(),
                unkept: why,
            };
            if kept_tx.send(kept).is_err() {
                link_format::aside_failed("send to a listener", &"nothing is listening");
            }
        }
        if done_tx.send(()).is_err() {
            link_format::aside_failed("send to a listener", &"nothing is listening");
        }
    });
    let kill = || crate::kill_group(group);
    let deadline = started + Duration::from_millis(record.timeout_ms);
    let mut lost_for = None;
    let mut absence = Absence::default();
    // Its leader is reaped only once its group is killed: till then its
    // ID, the group's, can't be another's.
    let ended_as = loop {
        if crate::exited(group) {
            break None;
        }
        let ended = ended_early(state, &record.id, deadline, &mut absence, Instant::now());
        if let Some((state, why)) = ended {
            lost_for = why;
            kill();
            break Some(state);
        }
        while let Ok(kept) = kept_rx.try_recv() {
            kept.note(record);
            // Its record is for whoever reads it meanwhile: unsaved, the
            // command goes on, and its end saves it whole.
            if !gone(state, &record.id)
                && let Err(err) = save(state, record)
            {
                link_format::daemon::warn!("saving what's kept of {}: {err:#}", record.id);
            }
        }
        std::thread::sleep(link_run_tool_contract::limits().tick());
    };
    link_format::Reported::reported(
        done_rx.recv_timeout(link_run_tool_contract::limits().drain()),
        "wait for the call's output to drain",
    );
    // What it left running goes with it, then its leader is reaped.
    kill();
    let status = child.wait().ok();
    while let Ok(kept) = kept_rx.try_recv() {
        kept.note(record);
    }
    record.took_ms = Some(started.elapsed().as_millis() as u64);
    record.ended = Some(now());
    // The agent stopping ends it whatever its status says: SIGTERM
    // reaches its whole service at once.
    let ended_as = match ENDING_NOW.load(Ordering::SeqCst) {
        true => Some(State::Lost),
        false => ended_as,
    };
    match ended_as {
        Some(state) => {
            record.state = state;
            if state == State::Lost {
                record.why = Some(lost_for.unwrap_or_else(|| "the agent stopped".into()));
            }
        }
        None => {
            use std::os::unix::process::ExitStatusExt;
            let status = status.context("its status")?;
            match status.code() {
                Some(code) => {
                    record.state = State::Exited;
                    record.exit = Some(code);
                }
                None => {
                    record.state = State::Signalled;
                    record.signal = status.signal();
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A command goes on while its folder is away a minute, as on a network
    /// drive after sleep, and as long again after it's back. Gone past the
    /// limit, it's ended, lost for that.
    #[test]
    fn a_command_is_ended_only_once_its_folder_is_gone_for_good() {
        let dir = link_test_kit::TempDir::new("supervised-gone");
        let (state, away) = (dir.join("state"), dir.join("away"));
        std::fs::create_dir(&state).unwrap();
        std::fs::write(lock_path(&state, "one"), "").unwrap();
        let began = Instant::now();
        let limit = link_run_tool_contract::limits().gone();
        let mut absence = Absence::default();
        let mut at = |after: Duration| {
            let deadline = began + 10 * limit;
            ended_early(&state, "one", deadline, &mut absence, began + after)
        };
        let second = Duration::from_secs(1);
        assert_eq!(at(Duration::ZERO), None);
        std::fs::rename(&state, &away).unwrap();
        assert_eq!(at(second), None);
        assert_eq!(at(60 * second), None);
        std::fs::rename(&away, &state).unwrap();
        assert_eq!(at(61 * second), None);
        std::fs::rename(&state, &away).unwrap();
        assert_eq!(at(62 * second), None);
        assert_eq!(at(61 * second + limit), None);
        let (ended, why) = at(62 * second + limit).unwrap();
        assert_eq!(ended, State::Lost);
        assert_eq!(why.unwrap(), "its folder was gone too long");
        // One that runs out of time meanwhile timed out.
        assert_eq!(at(10 * limit), Some((State::TimedOut, None)));
    }
}
