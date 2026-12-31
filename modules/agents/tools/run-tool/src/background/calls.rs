//! Starting, listing and stopping: the calls.

use super::*;

/// A command to start in the background, as the call gave it.
pub struct Starting {
    pub context: Option<Arc<link_sandbox_client::RunWith>>,
    /// Its command, as the agent gave it.
    pub command: String,
    /// What runs: the sandbox, then the shell, `-c` and the command.
    pub argv: Vec<String>,
    /// The longest it runs: the call's timeout, at most the background's.
    pub timeout: Duration,
    /// The PATH it runs with.
    pub path: String,
    /// The files folder its output goes in.
    pub files: PathBuf,
    /// The conversation that started it, the standing and the number of the
    /// message it answered, and the call's hops.
    pub thread: String,
    pub standing: Standing,
    pub number: Number,
    pub hops: u32,
    /// How much of its output's end its ending says.
    pub tail: u64,
}

/// Starts `starting` under a supervisor, refused past the caps. Its id.
pub fn start(background: &Background, starting: Starting) -> anyhow::Result<String> {
    use std::os::unix::process::CommandExt;
    let Starting {
        context,
        command,
        argv,
        timeout,
        path,
        files,
        thread,
        standing,
        number,
        hops,
        tail,
    } = starting;
    ensure!(
        background.at_once > 0,
        "background commands are off for you ([tool.run] background is 0)"
    );
    ensure!(
        hops != link_harness_contract::connection::access::NO_TURN_HOPS,
        "this call is from no conversation you're answering, so nothing says who asked for it: \
         run it again while you answer a message: {}",
        link_harness_contract::connection::access::NO_TURN_NEXT
    );
    ensure!(
        hops < background.hops,
        "this conversation is {hops} messages down a chain, the most there may be \
         ([tool.scheduler] hops): no background command starts here"
    );
    link_files::create_private_dir(&background.state)
        .with_context(|| format!("making {}", background.state.display()))?;
    // One start at a time, so two turns can't both take the last place.
    let starting = open_lock(&background.state, "start")?;
    starting.lock().context("waiting for another start")?;
    sweep_quietly(&background.state);
    let running = records(&background.state)
        .iter()
        .filter(|r| r.state.running())
        .count();
    let free = link_measure_contract::client::machine::Snapshot::capture(&[])
        .memory
        .available_bytes;
    room(running as u32, background.at_once, free)?;
    // Each one's ending starts a turn: a day's, counted once it started,
    // all under the start's lock, so two starts never both take the last.
    let started = started_today(&background.state)?;
    ensure!(
        (started.len() as u32) < background.per_day,
        "{} background commands started in the last day, the most you may start in one \
         ([tool.run] background_per_day): no more until a day after the first of them",
        started.len()
    );
    let id = link_id::candidate()?;
    let record = Record {
        id: id.clone(),
        command,
        argv,
        path,
        files,
        thread,
        standing,
        number,
        hops,
        way_in: background.way_in.clone(),
        caller: background.caller.clone(),
        timeout_ms: timeout.min(background.timeout).as_millis() as u64,
        output_max: background.output,
        tail,
        keep_secs: background.keep.as_secs(),
        started: now(),
        ended: None,
        took_ms: None,
        state: State::Running,
        exit: None,
        signal: None,
        why: None,
        group: None,
        leader_start: None,
        boot: boot(),
        dropped: 0,
        output_file: 0,
        told: false,
        unkept: None,
        told_error: None,
    };
    // Counted before it starts, still under the start's lock: a start
    // whose count can't be written is refused, never left uncounted.
    note_started(&background.state, &started)?;
    save(&background.state, &record)?;
    // The lock, taken here and handed to the supervisor as its input, so
    // no sweep ever sees it free while it starts.
    let lock = open_lock(&background.state, &id)?;
    lock.try_lock().context("a new command's lock is held")?;
    let mut command = link_secretive::process::command(&background.program);
    command
        .args(
            link_run_tool_contract::cli::RunToolSuperviseArgs {
                with_fd: context
                    .as_ref()
                    .and_then(|_| u32::try_from(crate::CONTEXT_FD).ok()),
                id: id.clone(),
                state: background.state.clone(),
            }
            .argv(),
        )
        // In a group of its own: ending its server's ends whatever the
        // server started, and this outlives the server. An agent's stop
        // finds it by its record ([`stop_all`]).
        .process_group(0)
        .stdin(lock)
        .stdout(std::process::Stdio::null())
        // Its warnings are the tool server's, in its log.
        .stderr(std::process::Stdio::inherit());
    let handoff = match context
        .as_ref()
        .map(|context| context.hand_to(&mut command, crate::CONTEXT_FD))
        .transpose()
    {
        Ok(handoff) => handoff,
        Err(error) => {
            link_format::aside_unless_missing(
                AsRef::<std::path::Path>::as_ref(&record_path(&background.state, &id)),
                std::fs::remove_file(record_path(&background.state, &id)),
            );
            link_format::aside_unless_missing(
                AsRef::<std::path::Path>::as_ref(&lock_path(&background.state, &id)),
                std::fs::remove_file(lock_path(&background.state, &id)),
            );
            return Err(error);
        }
    };
    let child = command.spawn();
    let mut child = match child {
        Ok(child) => child,
        Err(err) => {
            link_format::aside_unless_missing(
                AsRef::<std::path::Path>::as_ref(&record_path(&background.state, &id)),
                std::fs::remove_file(record_path(&background.state, &id)),
            );
            link_format::aside_unless_missing(
                AsRef::<std::path::Path>::as_ref(&lock_path(&background.state, &id)),
                std::fs::remove_file(lock_path(&background.state, &id)),
            );
            bail!("starting its supervisor: {err}");
        }
    };
    if let Some(handoff) = handoff
        && let Err(error) = handoff.send()
    {
        link_format::Reported::reported(child.kill(), "stop a child program");
        link_format::Reported::reported(child.wait(), "wait for a child program");
        link_format::aside_unless_missing(
            AsRef::<std::path::Path>::as_ref(&record_path(&background.state, &id)),
            std::fs::remove_file(record_path(&background.state, &id)),
        );
        link_format::aside_unless_missing(
            AsRef::<std::path::Path>::as_ref(&lock_path(&background.state, &id)),
            std::fs::remove_file(lock_path(&background.state, &id)),
        );
        return Err(error);
    }
    // Waited on, so it's never left a zombie while this server runs.
    std::thread::spawn(move || child.wait());
    drop(starting);
    Ok(id)
}

/// Command `id`'s record once it ended, looked at every tick for at
/// most `within`, and marked told, since the start answers with it: none
/// while it still runs, or once its supervisor told its ending itself.
#[expect(
    clippy::disallowed_methods,
    reason = "polls its record, which its supervisor writes"
)]
pub fn ended_within(state: &Path, id: &str, within: Duration) -> Option<Record> {
    let tick = link_run_tool_contract::limits().tick();
    let deadline = Instant::now() + within;
    loop {
        match load(state, id) {
            Ok(mut record) if !record.state.running() => {
                if record.told {
                    return None;
                }
                record.told = true;
                return save(state, &record).ok().map(|()| record);
            }
            _ if Instant::now() >= deadline => return None,
            _ => std::thread::sleep(tick),
        }
    }
}

/// When each background command started in the last day did, oldest
/// first, from `state`'s `started` file: one second since 1970 a line.
/// None yet without the file; an error when it can't be read, so the cap
/// never opens on a count it couldn't see.
fn started_today(state: &Path) -> anyhow::Result<Vec<u64>> {
    let day_ago = now().saturating_sub(86_400);
    let text = match std::fs::read_to_string(state.join("started")) {
        Ok(text) => text,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(err) => {
            return Err(err).context("reading the day's count of background commands started");
        }
    };
    Ok(text
        .lines()
        .filter_map(|line| line.trim().parse::<u64>().ok())
        .filter(|at| *at > day_ago)
        .collect())
}

/// Notes a start in `state`'s `started` file, beside the last day's
/// (`started`).
fn note_started(state: &Path, started: &[u64]) -> anyhow::Result<()> {
    let mut started = started.to_vec();
    started.push(now());
    let text: String = started.iter().map(|at| format!("{at}\n")).collect();
    link_files::write_private(&state.join("started"), text.as_bytes())
        .context("counting its start, so it wasn't started")
}

/// Every background command conversation `thread` started, or with none
/// every conversation's, each as a value, and in words.
pub fn list(state: &Path, thread: Option<&str>) -> (Value, String) {
    sweep_quietly(state);
    let mut records = records(state);
    records.retain(|r| thread.is_none_or(|thread| r.thread == thread));
    let text = match records.is_empty() {
        true => "No background commands.".to_string(),
        false => records
            .iter()
            .map(|r| {
                format!(
                    "{}  {}  {}  {} bytes  {}",
                    r.id,
                    r.how(),
                    took(r.ran()),
                    r.bytes(),
                    r.line()
                )
            })
            .collect::<Vec<_>>()
            .join("\n"),
    };
    (
        json!({"commands": records.iter().map(Record::value).collect::<Vec<_>>()}),
        text,
    )
}

/// Why a command asked to stop is lost where its end couldn't be saved.
pub(super) const UNSAVED: &str = "how it ended couldn't be saved";

/// Asks command `id`'s supervisor to stop it, and waits until it's
/// recorded ended. Its record.
pub fn stop(state: &Path, id: &str) -> anyhow::Result<Record> {
    stop_for(state, id, "")
}

/// [`stop`]; with a reason (`why`), it's recorded lost for it and not
/// told: the agent itself is stopping, moving or being deleted.
#[expect(
    clippy::disallowed_methods,
    reason = "polls a stopping program until it ends"
)]
pub(super) fn stop_for(state: &Path, id: &str, why: &str) -> anyhow::Result<Record> {
    let record = load(state, id)?;
    if !record.state.running() {
        return Ok(record);
    }
    std::fs::write(stop_path(state, id), why.as_bytes())
        .with_context(|| format!("asking {id} to stop"))?;
    let deadline = Instant::now() + link_run_tool_contract::limits().stop_wait();
    loop {
        sweep_quietly(state);
        let record = load(state, id)?;
        if !record.state.running() {
            return Ok(record);
        }
        if let Some(_lock) = take_lock(state, id) {
            // Its supervisor is gone, and how it ended couldn't be saved,
            // as on a full disk: a sweep saves it once it can be.
            let mut record = load(state, id)?;
            if record.state.running() {
                record.state = State::Lost;
                record.why = Some(UNSAVED.into());
                record.ended = Some(now());
            }
            return Ok(record);
        }
        ensure!(
            Instant::now() < deadline,
            "{id} didn't stop within {}s",
            link_run_tool_contract::limits().stop_wait().as_secs()
        );
        std::thread::sleep(link_run_tool_contract::limits().tick());
    }
}

/// Whether another background command may start beside `running`: within
/// `at_once`, and past the first few only while the machine has memory
/// `free` for it.
fn room(running: u32, at_once: u32, free: Option<u64>) -> anyhow::Result<()> {
    ensure!(
        running < at_once,
        "{running} background commands run already, the most you may run at once \
         ([tool.run] background): wait for one to end, or stop one (task__stop)"
    );
    let limits = link_run_tool_contract::limits();
    ensure!(
        running < limits.background_roomy || free.is_none_or(|free| free >= limits.background_free),
        "{running} background commands run already, and this machine has under {} MB of \
         memory free: wait for one to end, or stop one (task__stop)",
        limits.background_free >> 20
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Past the first few, a command starts only where the machine has
    /// memory for it, and each refusal names what would let it.
    #[test]
    fn a_background_command_starts_where_there_is_room() {
        let free = link_run_tool_contract::limits().background_free;
        room(4, 16, Some(free)).unwrap();
        room(15, 16, None).unwrap();
        room(3, 16, Some(0)).unwrap();
        let crowded = format!("{}", room(4, 16, Some(free - 1)).unwrap_err());
        assert!(crowded.contains("memory free"), "{crowded}");
        let most = format!("{}", room(16, 16, None).unwrap_err());
        assert!(most.contains("[tool.run] background"), "{most}");
    }

    /// A start whose count can't be read or written is refused, before
    /// anything starts: the day's cap never fails open.
    #[test]
    fn a_start_it_cannot_count_is_refused() {
        let place = link_test_kit::TempDir::new("run-uncounted");
        let state = place.join("state");
        // The count is a folder: neither read nor written.
        std::fs::create_dir_all(state.join("started")).unwrap();
        // A supervisor that starts and ends at once, were it started.
        let supervisor = place.join("supervisor");
        link_test_kit::write_program(&supervisor, "#!/bin/sh\nexit 0\n").unwrap();
        let background = Background {
            program: supervisor,
            state: state.clone(),
            way_in: place.join("way-in"),
            caller: Caller::default(),
            at_once: 2,
            timeout: Duration::from_secs(60),
            output: 1024,
            keep: Duration::from_secs(60),
            per_day: 10,
            hops: 4,
        };
        let starting = |hops| Starting {
            context: None,
            command: "true".into(),
            argv: vec!["true".into()],
            timeout: Duration::from_secs(60),
            path: String::new(),
            files: place.to_path_buf(),
            thread: "test:1".into(),
            standing: Standing::Owner,
            number: Number::default(),
            hops,
            tail: 512,
        };
        let refused = start(&background, starting(0)).unwrap_err();
        assert!(format!("{refused:#}").contains("started"), "{refused:#}");
        // From no turn, it's refused as that, not as a chain's length.
        let none = link_harness_contract::connection::access::NO_TURN_HOPS;
        let refused = format!("{:#}", start(&background, starting(none)).unwrap_err());
        assert!(refused.contains("no conversation"), "{refused}");
        let next = link_harness_contract::connection::access::NO_TURN_NEXT;
        assert!(refused.contains(next), "{refused}");
        assert!(records(&state).is_empty(), "a record of an uncounted start");
    }
}
