//! Telling the agent how a command ended, and the sweeps that find one
//! whose supervisor is gone.

use link_connection_contract::acp::NotStarted;

use super::*;

/// Tells the agent how `record` ended, through its bridge's way in, once:
/// marked told before it's handed over, unmarked only when the way in
/// can't be reached, with why kept in its record. The caller holds its
/// lock.
pub fn tell(state: &Path, record: &mut Record) -> anyhow::Result<()> {
    if record.told || record.state.running() {
        return Ok(());
    }
    let Err(err) = hand_over(state, record) else {
        return Ok(());
    };
    // Never taken in: told again later.
    record.told = false;
    record.told_error = Some(format!("{err:#}"));
    save(state, record)?;
    Err(err)
}

/// Hands the ending of `record` to its agent's bridge: an error is one
/// the bridge never took, so it may be handed over again.
fn hand_over(state: &Path, record: &mut Record) -> anyhow::Result<()> {
    let firing = link_connection_contract::Firing {
        parent: None,
        delivery: None,
        occurrence: None,
        model: None,
        thread: record.thread.clone(),
        from: format!("run:{}", record.id),
        text: record.ending(),
        answer: link_connection_contract::AnswerTo::Chat,
        hops: record.hops.saturating_add(1),
        tools: None,
        // As its sender stands, at most as whoever started it did.
        standing: link_connection_contract::access::standing_from(Some(&format!(
            "run:{}",
            record.id
        )))
        .at_most(record.standing),
        number: record.number,
        made: None,
    };
    let socket = match std::os::unix::net::UnixStream::connect(&record.way_in) {
        Ok(socket) => socket,
        Err(err) => {
            return Err(err).with_context(|| {
                format!("reaching the agent's bridge at {}", record.way_in.display())
            });
        }
    };
    let binding = record.caller.binding()?;
    // Set before anything's sent: macOS refuses it once the bridge hangs up.
    socket.set_read_timeout(Some(link_run_tool_contract::limits().tell_answer()))?;
    record.told = true;
    record.told_error = None;
    save(state, record)?;
    link_sandbox_binding::call(&socket, &binding, &firing)
        .context("handing the ending to the agent's bridge")?;
    match socket.shutdown(std::net::Shutdown::Write) {
        Ok(()) => {}
        // macOS says so of a bridge that answered and hung up already: its
        // answer is still there to read.
        Err(err) if err.kind() == std::io::ErrorKind::NotConnected => {}
        Err(err) => return Err(err).context("handing the ending to the agent's bridge"),
    }
    // The bridge answers once the agent's turn on it is done, or at once
    // if it won't take it: what it answers is read, so a refusal is never
    // lost unseen.
    match link_sandbox_binding::read_answer::<link_connection_contract::Fired>(
        &socket,
        link_sandbox_binding::CALL_MAX,
    ) {
        // Held, and nobody keeps it: told again later.
        Ok(fired) if fired.not_started.as_ref().is_some_and(NotStarted::again) => {
            record.told = false;
            save(state, record)?;
            bail!("the agent's conversation takes nothing now")
        }
        Ok(_) => Ok(()),
        // Busy: nothing was done, and it may be told again.
        Err(err)
            if err
                .downcast_ref::<link_sandbox_binding::Failure>()
                .is_some_and(|failure| failure.why == link_sandbox_binding::Why::Busy) =>
        {
            Err(err).context("the agent's bridge was busy")
        }
        // Not told again: it may have taken it before it failed, and a
        // second telling would start a second turn.
        Err(err) => {
            let why = format!("{err:#}");
            link_format::daemon::warn!(
                "the agent's bridge didn't take the end of {}: {why}",
                record.id
            );
            record.told_error = Some(why);
            if let Err(err) = save(state, record) {
                // Handed over all the same: never an error, which tells it again.
                link_format::daemon::warn!("keeping why of {}: {err:#}", record.id);
            }
            Ok(())
        }
    }
}

/// What a sweep did.
#[derive(Debug, Default, PartialEq)]
pub struct Swept {
    /// Commands found without their supervisor, now lost.
    pub lost: Vec<String>,
    /// Commands ended and not yet told.
    pub untold: Vec<String>,
    /// Commands removed, past their keep.
    pub removed: Vec<String>,
}

/// Looks at every record in `state`: a command whose supervisor is gone
/// is marked lost, what's left of it killed; one ended and told past its
/// keep is removed with its output. Tells nobody.
pub fn sweep_quietly(state: &Path) -> Swept {
    let ids: Vec<String> = records(state).into_iter().map(|r| r.id).collect();
    sweep_ids(state, &ids)
}

/// [`sweep_quietly`] of the records `ids` names, each read again once its
/// lock is held: a record read before could be one its supervisor has
/// since ended and told, which a sweep would mark lost over and tell
/// again.
fn sweep_ids(state: &Path, ids: &[String]) -> Swept {
    let mut swept = Swept::default();
    for id in ids {
        let Some(lock) = take_lock(state, id) else {
            // Its supervisor holds it, or another sweep: alive.
            continue;
        };
        let Ok(mut record) = load(state, id) else {
            // Removed meanwhile.
            continue;
        };
        if record.state.running() {
            kill_left(&record);
            record.state = State::Lost;
            record.why = Some(why_lost(state, id));
            record.ended = Some(now());
            if save(state, &record).is_ok() {
                swept.lost.push(record.id.clone());
            }
        }
        if !record.told {
            swept.untold.push(record.id.clone());
        } else if record
            .ended
            .is_some_and(|ended| now().saturating_sub(ended) >= record.keep_secs)
        {
            remove_output(&record.files, &record.id);
            link_format::aside_unless_missing(
                AsRef::<std::path::Path>::as_ref(&record_path(state, &record.id)),
                std::fs::remove_file(record_path(state, &record.id)),
            );
            link_format::aside_unless_missing(
                AsRef::<std::path::Path>::as_ref(&stop_path(state, &record.id)),
                std::fs::remove_file(stop_path(state, &record.id)),
            );
            link_format::aside_unless_missing(
                AsRef::<std::path::Path>::as_ref(&lock_path(state, &record.id)),
                std::fs::remove_file(lock_path(state, &record.id)),
            );
            swept.removed.push(record.id.clone());
        }
        drop(lock);
    }
    swept
}

/// Why command `id`, whose supervisor is gone, was lost: what it was asked
/// to stop for, whose end then couldn't be saved, or no one asked.
fn why_lost(state: &Path, id: &str) -> String {
    match std::fs::read_to_string(stop_path(state, id)) {
        Ok(why) if why.trim().is_empty() => UNSAVED.into(),
        Ok(why) => why.trim().into(),
        Err(err) => {
            link_format::aside_unless_missing(&stop_path(state, id), Err::<(), _>(err));
            "its supervisor ended: the agent or the machine stopped, or its folder was gone".into()
        }
    }
}

/// [`sweep_quietly`], then tells the agent of each command ended and
/// untold, trying again while its bridge can't be reached, for a while.
pub fn sweep(state: &Path) -> Swept {
    let mut swept = sweep_quietly(state);
    swept.untold = tell_each(state, swept.untold, &AtomicBool::new(false));
    swept
}

/// Tells the agent of each command `ids` names, trying again while its
/// bridge can't be reached, for a while or until `stopping`: those left
/// untold. Each one's lock is held only for its try, so a sweep that
/// finds the bridge there tells it first.
#[expect(clippy::disallowed_methods, reason = "the period of its tries")]
pub(super) fn tell_each(state: &Path, ids: Vec<String>, stopping: &AtomicBool) -> Vec<String> {
    let limits = link_run_tool_contract::limits();
    let mut untold = ids;
    let mut wait = Duration::from_secs(2);
    let until = Instant::now() + limits.tell_for();
    loop {
        let mut left = Vec::new();
        for id in &untold {
            let Some(lock) = take_lock(state, id) else {
                // Another looks at it, and may not be telling it.
                left.push(id.clone());
                continue;
            };
            if let Ok(mut record) = load(state, id)
                && tell(state, &mut record).is_err()
            {
                left.push(id.clone());
            }
            drop(lock);
        }
        untold = left;
        let next = Instant::now() + wait;
        if untold.is_empty() || next >= until {
            return untold;
        }
        while Instant::now() < next {
            if stopping.load(Ordering::SeqCst) {
                return untold;
            }
            std::thread::sleep(limits.tick());
        }
        wait = (wait * 2).min(Duration::from_secs(60));
    }
}

/// Whether a sweep would have someone to tell: a command ended and
/// untold, its lock free.
pub fn has_untold(state: &Path) -> bool {
    records(state)
        .iter()
        .any(|r| !r.told && !r.state.running() && take_lock(state, &r.id).is_some())
}

/// Stops every background command in `state` and removes them all, their
/// output with them: for an agent deleted, or moving away. Each running
/// or not yet told, in words.
pub fn forget(state: &Path) -> Vec<String> {
    let said = stop_all(state, "the agent moved away or was deleted");
    for record in records(state) {
        remove_output(&record.files, &record.id);
        link_format::aside_unless_missing(
            AsRef::<std::path::Path>::as_ref(&record.files.join(FOLDER)),
            std::fs::remove_dir(record.files.join(FOLDER)),
        );
    }
    link_format::aside_unless_missing(state, std::fs::remove_dir_all(state));
    said
}

/// Stops every background command in `state` still running, each
/// recorded lost for `why` and told when the agent's back (by a sweep);
/// each running, or ended and not yet told, in words.
pub fn stop_all(state: &Path, why: &str) -> Vec<String> {
    let mut said = Vec::new();
    for record in records(state) {
        let record = match record.state.running() {
            true => stop_for(state, &record.id, why).unwrap_or_else(|_| {
                // Its supervisor didn't answer: what's left is killed.
                kill_left(&record);
                record
            }),
            false => record,
        };
        if !record.told {
            said.push(format!(
                "{} ({}): {}",
                record.id,
                record.line(),
                record.how()
            ));
        }
    }
    said
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// An agent whose ending a way in refuses: the refusal, as the bridge
    /// answered it, is kept in its record (the ending isn't told again,
    /// the bridge may have taken it), never dropped unread.
    #[test]
    fn a_bridge_that_refuses_an_ending_has_its_reason_kept() {
        const AGENT: &str = "aaaaaaaaaaaa";
        let dir = link_test_kit::TempDir::new("run-tell-refused");
        let state = dir.join("state");
        std::fs::create_dir_all(&state).unwrap();
        let keys = dir.join("keys");
        link_store_contract::testing::bound(&keys, AGENT);
        let socket = dir.join("way-in.sock");
        let listener = std::os::unix::net::UnixListener::bind(&socket).unwrap();
        let limits = link_sandbox_binding::Limits {
            name: "a refusing way in",
            calls: 8,
            per_agent: 8,
            per_owner: 8,
            action_max: link_sandbox_binding::CALL_MAX,
            action_wait: Duration::from_secs(30),
            answer_wait: Duration::from_secs(30),
        };
        let bridge_keys: Arc<dyn link_sandbox_binding::Keys> =
            Arc::new(link_sandbox_binding::Keyring::at(&keys));
        std::thread::spawn(move || {
            let never = std::sync::atomic::AtomicBool::new(false);
            link_sandbox_binding::serve(
                listener,
                bridge_keys,
                &limits,
                &never,
                |_who, _firing: link_connection_contract::Firing| -> anyhow::Result<Value> {
                    Err(link_sandbox_binding::Failure::new(
                        link_sandbox_binding::Why::Refused,
                        "a chain capped at 3 messages",
                    )
                    .into())
                },
            )
        });
        let id = link_id::candidate().unwrap();
        let files = dir.to_path_buf();
        let mut record: Record = serde_json::from_value(json!({
            "id": id, "command": "sh", "argv": ["sh"], "path": "",
            "files": files, "thread": "link:main", "hops": 0, "way_in": socket,
            "caller": {"agent": AGENT, "keyring": keys},
            "timeout_ms": 0, "output_max": 8, "tail": 8, "keep_secs": 3600,
            "started": 0, "ended": 1, "state": "exited", "exit": 0}))
        .unwrap();
        save(&state, &record).unwrap();
        tell(&state, &mut record).unwrap();
        assert!(record.told);
        let kept = load(&state, &id).unwrap();
        assert!(
            kept.told_error
                .as_deref()
                .is_some_and(|why| why.contains("a chain capped at 3 messages")),
            "{:?}",
            kept.told_error
        );
    }

    /// What a call keeps of who it answers: the standing it names, a
    /// member's when it names none, and nothing when it names no standing.
    /// A record that kept none is a member's too.
    #[test]
    fn a_command_no_one_is_named_for_is_a_members() {
        let named = |said: Value| standing_of(&json!({ STANDING_META: said }));
        assert_eq!(named(json!("owner")).unwrap(), Standing::Owner);
        assert_eq!(named(json!("stranger")).unwrap(), Standing::Stranger);
        assert_eq!(named(Value::Null).unwrap(), Standing::Member);
        assert_eq!(standing_of(&json!({})).unwrap(), Standing::Member);
        for wrong in [json!("admin"), json!(""), json!(2)] {
            let refused = format!("{:#}", named(wrong).unwrap_err());
            assert!(refused.contains("owner, member or stranger"), "{refused}");
        }
        let record: Record = serde_json::from_value(json!({
            "id": "a1b2c3d4e5f6", "command": "sh", "argv": ["sh"], "path": "", "files": "/",
            "thread": "t", "hops": 0, "way_in": "/", "timeout_ms": 0, "output_max": 8,
            "tail": 8, "keep_secs": 1, "started": 0, "state": "running"}))
        .unwrap();
        assert_eq!(record.standing, Standing::Member);
    }

    /// A record its supervisor ended and told after a sweep listed it, and
    /// before the sweep took its lock, is read again: never marked lost,
    /// nor told twice.
    #[test]
    fn a_sweep_reads_a_record_again_once_it_holds_its_lock() {
        let dir = link_test_kit::TempDir::new("run-sweep-again");
        let state = dir.join("state");
        std::fs::create_dir_all(&state).unwrap();
        let files = dir.to_path_buf();
        let id = link_id::candidate().unwrap();
        let record: Record = serde_json::from_value(json!({
            "id": id, "command": "sh", "argv": ["sh"], "path": "",
            "files": files, "thread": "t", "hops": 0, "way_in": files, "timeout_ms": 0,
            "output_max": 8, "tail": 8, "keep_secs": 3600, "started": 0, "state": "running"}))
        .unwrap();
        save(&state, &record).unwrap();
        // Listed while it runs.
        let ids: Vec<String> = records(&state).into_iter().map(|r| r.id).collect();
        // Then its supervisor ends it and tells the agent.
        let mut ended = record.clone();
        ended.state = State::Exited;
        ended.exit = Some(0);
        ended.ended = Some(now());
        ended.told = true;
        save(&state, &ended).unwrap();
        let swept = sweep_ids(&state, &ids);
        assert_eq!(swept, Swept::default());
        let kept = load(&state, &id).unwrap();
        assert_eq!((kept.state, kept.told), (State::Exited, true));
    }
}
