//! One firing: handed to the agent, and what becomes of its job by how
//! it ended.

use link_connection_contract::acp::NotStarted;
use link_sandbox_binding::Why;

use super::*;
use crate::constants;
use crate::runner::moved_on;

/// What becomes of a job whose firing ended.
struct After {
    /// The job as it waits again: none, once it's gone.
    then: Option<Job>,
    /// How it ended, where it did.
    how: Option<How>,
}

/// Fires `job` through `driver`, and keeps what became of it.
pub(super) fn fire_and_settle(
    store: &Store,
    driver: &std::sync::Arc<dyn Driver>,
    job: &Job,
    caps: &Caps,
    at: u64,
) {
    // Told as its time passes: it may never end.
    let mut told = false;
    let passed = |timeout| {
        // Its call waits still, and may give up before it ends.
        if job.kind == Kind::Schedule {
            told = tell_owner(driver, job, &no_answer(timeout));
        } else if !store.is_awaited(&job.id) {
            say_late(store, job, caps.hops, timeout);
            told = true;
        }
    };
    let after = match fire(driver, job, job.firing(), caps.timeout, passed) {
        Ended::NotStarted(why) => not_started(store, job, why, caps.hops, at),
        Ended::Held(err) => unheard(store, job, &err, caps.late_runs, at),
        Ended::Unreached(err) => unreached(store, job, &err, caps.hops, at, driver.resident()),
        Ended::TimedOut(timeout, late) => {
            let mut then = None;
            let answered = late.filter(|fired| !fired.answer.trim().is_empty());
            // What waits on it is cancelled, never run on nothing.
            let mut how = How::Failed {
                why: no_answer(timeout),
            };
            match answered {
                Some(fired) if job.kind == Kind::Send => {
                    how = How::done(&fired.answer);
                    send_back(store, job, caps.hops, &fired.answer, "answer");
                }
                // A subagent's or a schedule's, its bridge sent already.
                Some(_) => {}
                None if !told && job.kind == Kind::Schedule => {
                    then = give_up(driver, job, &no_answer(timeout), at);
                }
                None if !told => say_late(store, job, caps.hops, timeout),
                None => {}
            }
            After {
                then: then.or_else(|| moved_on(job, at)),
                how: Some(how),
            }
        }
        ended => started(store, driver, job, ended, caps.hops, at),
    };
    settle(store, job, after);
}

/// Why a job whose firing gave no answer in `timeout` failed.
fn no_answer(timeout: Duration) -> String {
    sentence!(
        "It got no answer in {}, so it was given up on.",
        Elapsed(timeout)
    )
    .to_string()
}

/// Tells whoever asked for `job` that no answer came in `timeout`, apart
/// from the answer that may still come.
fn say_late(store: &Store, job: &Job, hops: u32, timeout: Duration) {
    let text = constants::late(&asked(job), &no_answer(timeout));
    send(store, job, hops, ("notice", "late"), |id| {
        job.notice(id, &text, now())
    });
}

/// Ends `job`, claimed, whose runner stopped at each of its tries
/// ([`Store::recover`]), and tells whoever asked for it. So ends a schedule
/// whose owner is still to be told ([`give_up`]).
pub(super) fn cut_off(
    store: &Store,
    driver: &std::sync::Arc<dyn Driver>,
    job: &Job,
    hops: u32,
    at: u64,
) {
    let times = || Count::new(job.tries.into(), "time", "times");
    warn(sentence!(
        "The job from {} was cut off {} and is given up on.",
        Foreign::new(&job.from()),
        times()
    ));
    let why = sentence!("It was cut off {}, as the scheduler stopped.", times());
    let why = why.to_string();
    tell_asker(store, job, hops, &constants::gave_up(&asked(job), &why));
    let after = After {
        then: give_up(driver, job, constants::NEVER_FINISHED, at),
        how: Some(How::Failed { why }),
    };
    settle(store, job, after);
}

/// Ends `job`, claimed and never started, as `how`. A recurring one waits
/// for its next time.
pub(super) fn end_unstarted(store: &Store, job: &Job, how: How, at: u64) {
    let (How::Cancelled { why } | How::Failed { why }) = &how else {
        unreachable!("a job never started has no answer")
    };
    warn(sentence!(
        "The job from {} didn't start: {}.",
        Foreign::new(&job.from()),
        Foreign::new(why)
    ));
    if matches!(how, How::Failed { .. })
        && let Err(err) = holding::tell_refused(store, job)
    {
        warn_why(sentence!("Its owner couldn't be told."), &err);
    }
    let after = After {
        then: moved_on(job, at),
        how: Some(how),
    };
    settle(store, job, after);
}

/// A delegation's outcome is kept, for what waits on it and whoever reads
/// it; a schedule's next time, or nothing, is not.
fn settle(store: &Store, job: &Job, After { then, how }: After) {
    let settled = match (&then, how) {
        (None, Some(how)) if job.keeps_outcome() => store.finish(&job.id, how),
        _ => store.settle(&job.id, then.as_ref()),
    };
    if let Err(err) = settled {
        warn_why(
            sentence!(
                "The job from {} couldn't be updated.",
                Foreign::new(&job.from())
            ),
            &err,
        );
    }
}

/// What becomes of `job`, whose harness started nothing and said why. None
/// of these is a failed try, and none spends one of the day's messages.
fn not_started(store: &Store, job: &Job, why: NotStarted, hops: u32, at: u64) -> After {
    if job.tries == 0 && job.counts() {
        link_format::Reported::reported(store.uncount(at), "give back the count of a job");
    }
    let kept = matches!(why, NotStarted::Kept(_) | NotStarted::Unsettled);
    let again = |secs: u64| After {
        then: Some(Job {
            due: at.max(now()).saturating_add(secs),
            // One it keeps is answered later, whatever failed it before.
            // Held, it keeps none, and that failure is still how it stands.
            failed: job.failed.clone().filter(|_| !kept),
            ..job.clone()
        }),
        how: None,
    };
    let why = match why {
        NotStarted::NotYet => return again(limits().ask_again_secs),
        NotStarted::Held(holds) if !holds.for_good() => return again(limits().held_look_secs),
        // Its harness has it, and answers it by itself. Handed over again
        // in a while, it says whether it did.
        NotStarted::Kept(_) | NotStarted::Unsettled => return again(limits().held_wake_secs),
        NotStarted::Held(_) => constants::stopped(&job.firing().thread),
        NotStarted::NeverMade => constants::NEVER_MADE.into(),
    };
    warn(sentence!(
        "The job from {} didn't start: {}.",
        Foreign::new(&job.from()),
        Foreign::new(&why)
    ));
    let what = match job.kind {
        Kind::Task => "Your subagent never started",
        _ => "Your message isn't tried again",
    };
    let text = format!("{what}: {why}.");
    tell_asker(store, job, hops, &text);
    After {
        then: moved_on(job, at),
        how: Some(How::Cancelled { why }),
    }
}

/// What becomes of `job`, which its bridge holds as nobody would hear its
/// answer: nothing ran, so it spends no try and none of the day's.
fn unheard(store: &Store, job: &Job, err: &anyhow::Error, late_runs: bool, at: u64) -> After {
    warn_why(
        sentence!("The job from {} is held.", Foreign::new(&job.from())),
        err,
    );
    if job.tries == 0 && job.counts() {
        link_format::Reported::reported(store.uncount(at), "give back the count of a job held");
    }
    let waits = Job {
        due: at.max(now()).saturating_add(limits().unheard_look_secs),
        ..job.clone()
    };
    After {
        then: match late_runs {
            true => Some(waits),
            // Never run late, it's asked again at its next time.
            false => moved_on(job, at).or(Some(waits)),
        },
        how: None,
    }
}

/// What becomes of `job`, a message to a teammate that isn't running:
/// nobody had it, so it spends no try and none of the day's, and waits for
/// the teammate to start, [`Limits::unreached_most_secs`] at most. Its call,
/// waiting for the answer, says so at the second look: a teammate that's
/// only restarting is up by then. A runner that isn't `resident` has its
/// machine woken for each look, so it looks as seldom as at a held job.
fn unreached(
    store: &Store,
    job: &Job,
    err: &anyhow::Error,
    hops: u32,
    at: u64,
    resident: bool,
) -> After {
    if job.tries == 0 && job.counts() {
        link_format::Reported::reported(store.uncount(at), "give back the count of a message");
    }
    let at = at.max(now());
    let most = limits().unreached_most_secs;
    let time = link_format::time::elapsed(Duration::from_secs(most));
    if at.saturating_sub(job.created) >= most {
        let why = constants::never_ran(&time);
        warn(sentence!(
            "The message from {} is given up on: {}.",
            Foreign::new(&job.from()),
            Foreign::new(&why)
        ));
        tell_asker(store, job, hops, &constants::gave_up(&asked(job), &why));
        return After {
            then: None,
            how: Some(How::Failed { why }),
        };
    }
    let first = limits().unreached_first_secs;
    if resident && at.saturating_sub(job.created) < first {
        return After {
            then: Some(Job {
                due: at.saturating_add(first),
                ..job.clone()
            }),
            how: None,
        };
    }
    let look = match resident {
        true => limits().unreached_look_secs,
        false => limits().held_wake_secs,
    };
    let delayed = constants::unreached(&time);
    // Said once, not at each look.
    if job.delayed.as_ref() != Some(&delayed) {
        warn_why(
            sentence!(
                "The message from {} waits for its teammate to start.",
                Foreign::new(&job.from())
            ),
            err,
        );
    }
    After {
        then: Some(Job {
            due: at.saturating_add(look),
            delayed: Some(delayed),
            ..job.clone()
        }),
        how: None,
    }
}

/// What becomes of `job`, whose firing reached its agent, failed or was
/// refused.
fn started(
    store: &Store,
    driver: &std::sync::Arc<dyn Driver>,
    job: &Job,
    ended: Ended,
    hops: u32,
    at: u64,
) -> After {
    let mut how = None;
    let then = match ended {
        Ended::NotStarted(_) | Ended::Held(_) | Ended::Unreached(_) | Ended::TimedOut(..) => {
            unreachable!("it's settled apart")
        }
        // Its harness failed it before and has nothing more to say of it:
        // what failed it is how it ended.
        Ended::Done(Fired { repeated: true, .. }) if job.failed.is_some() => {
            let why = job.failed.clone().unwrap_or_default();
            tell_asker(store, job, hops, &constants::gave_up(&asked(job), &why));
            let then = give_up(driver, job, &why, at);
            how = Some(How::Failed { why });
            then
        }
        // Half an answer is none to whatever waits on it. A subagent's went
        // to its parent already, as its bridge sent it.
        Ended::Done(fired) if fired.stopped && job.keeps_outcome() => {
            let ended = How::stopped(&fired.answer, &constants::cut_short(&asked(job)));
            if let How::Stopped { why } = &ended
                && job.kind == Kind::Send
            {
                send_back(store, job, hops, why, "answer");
            }
            how = Some(ended);
            moved_on(job, at)
        }
        Ended::Done(fired) => {
            how = Some(How::done(&fired.answer));
            // A teammate's answer, back to where its message was
            // sent from; an empty one is a notice instead, so the
            // asker never waits on silence. A teammate this machine
            // doesn't reach answers with a message of its own, so
            // its empty return here says nothing.
            match fired.answer.trim().is_empty() {
                false => send_back(store, job, hops, &fired.answer, "answer"),
                true => {
                    if let Some(peers) = job.to.as_ref().filter(|p| driver.reaches(&p.to)) {
                        let notice = crate::constants::no_answer(&peers.to);
                        send_back(store, job, hops, &notice, "notice");
                    }
                }
            }
            moved_on(job, at)
        }
        Ended::Refused(err) => {
            // Refused by the way in's terms or a cap: trying it again
            // changes nothing, so it ends, and a teammate's sender is
            // told why, in the conversation it sent from.
            warn_why(
                sentence!(
                    "The job from {} was refused, so it isn't tried again.",
                    Foreign::new(&job.from())
                ),
                &err,
            );
            // Refused as its harness had it before: what failed it then.
            let why = (job.failed.clone()).unwrap_or_else(|| said(job, &err));
            tell_asker(
                store,
                job,
                hops,
                &format!("Your message isn't tried again: {why}."),
            );
            let then = give_up(driver, job, &why, at);
            how = Some(How::Failed { why });
            then
        }
        Ended::Failed(err) if job.tries < limits().retries => {
            let after = limits().retry_after_secs << job.tries;
            warn_why(
                sentence!(
                    "The job from {} failed; it is tried again in {}.",
                    Foreign::new(&job.from()),
                    Elapsed(Duration::from_secs(after))
                ),
                &err,
            );
            let failed = reached(&err).then(|| said(job, &err));
            let time = link_format::time::elapsed(Duration::from_secs(after));
            Some(Job {
                due: at.max(now()) + after,
                tries: job.tries + 1,
                delayed: Some(constants::tried_again(failed.as_deref(), &time)),
                failed,
                ..job.clone()
            })
        }
        Ended::Failed(err) => {
            warn_why(
                sentence!(
                    "The job from {} failed {} and is given up on.",
                    Foreign::new(&job.from()),
                    Count::new(u64::from(job.tries) + 1, "time", "times")
                ),
                &err,
            );
            let why = said(job, &err);
            tell_asker(store, job, hops, &constants::gave_up(&asked(job), &why));
            let then = give_up(driver, job, &why, at);
            how = Some(How::Failed { why });
            then
        }
    };
    After { then, how }
}

/// Ends `job`, which failed for good for the reason `why`: how it waits
/// next. A schedule's owner is told, where its answer would have gone. One
/// who couldn't be is told later: it waits past its tries, never fired
/// again, for as many tries as it had, or until its next time.
fn give_up(driver: &std::sync::Arc<dyn Driver>, job: &Job, why: &str, at: u64) -> Option<Job> {
    let retries = limits().retries;
    if job.kind != Kind::Schedule || tell_owner(driver, job, why) || job.tries >= 2 * retries {
        return moved_on(job, at);
    }
    let after = limits().retry_after_secs << job.tries.saturating_sub(retries);
    let due = at.max(now()).saturating_add(after);
    match moved_on(job, at) {
        Some(next) if next.due <= due => Some(next),
        _ => Some(Job {
            due,
            tries: job.tries.max(retries) + 1,
            ..job.clone()
        }),
    }
}

/// Tells the owner of schedule `job` that it's given up on for the reason
/// `why`: whether that's done, as they were told or never can be.
fn tell_owner(driver: &std::sync::Arc<dyn Driver>, job: &Job, why: &str) -> bool {
    let firing = job.firing();
    let told = driver.give_up(&link_connection_contract::GivenUp {
        thread: firing.thread,
        from: firing.from,
        text: job.text.clone(),
        answer: firing.answer,
        why: why.into(),
    });
    if let Err(err) = &told {
        warn_why(
            sentence!(
                "The owner couldn't be told that the job from {} is given up on.",
                Foreign::new(&job.from())
            ),
            err,
        );
    }
    match told {
        Ok(()) => true,
        Err(err) => says(&err, Why::Refused),
    }
}

/// Whom `job` asked, as whoever asked reads it: a teammate by its agent's
/// ID, or a subagent.
fn asked(job: &Job) -> String {
    match &job.to {
        Some(peers) => peers.to.clone(),
        None => format!("The subagent {}", job.id),
    }
}

/// Tells the conversation that asked for `job`, a teammate's message or a
/// subagent, `text`: how it ended with no answer. As [`send_back`] sends
/// an answer back.
fn tell_asker(store: &Store, job: &Job, hops: u32, text: &str) {
    send(store, job, hops, ("notice", "reply"), |id| {
        job.notice(id, text, now())
    });
}

/// Sends `text` (its `what`: an answer or a notice) back from the
/// teammate `job` was sent to, to the conversation it was sent from: a
/// job of its own, so a failure to deliver it never sends the message
/// again; never past the `hops` a chain may have. Nothing for a job that
/// wasn't sent to a teammate, nor for one whose call still waits for it
/// ([`Store::left_to_call`]), which gives it back itself once it ends.
fn send_back(store: &Store, job: &Job, hops: u32, text: &str, what: &str) {
    send(store, job, hops, (what, "reply"), |id| {
        job.reply(id, text, now())
    });
}

/// Sends back what came of message `id` to a teammate, whose call gave it to
/// a harness that's gone: a message of its own, as though none had waited.
pub(crate) fn unheard_by_call(store: &Store, id: &str, hops: u32) {
    let Some(job) = store.ended(id) else {
        // Not ended: its mark was given back, and its runner sends it.
        return;
    };
    let teammate = job.to.as_ref().map_or("", |peers| peers.to.as_str());
    match job.outcome.as_ref().map(|outcome| &outcome.how) {
        Some(How::Done { answer }) if !answer.trim().is_empty() => {
            send_back(store, &job, hops, answer, "answer");
        }
        Some(How::Done { .. }) | None => {
            send_back(store, &job, hops, &constants::no_answer(teammate), "notice");
        }
        Some(How::Failed { why } | How::Cancelled { why }) => {
            tell_asker(store, &job, hops, &constants::gave_up(&asked(&job), why));
        }
        Some(How::Stopped { why }) => send_back(store, &job, hops, why, "answer"),
    }
}

/// Keeps what `back` makes of an ID, `job`'s `what`, to be sent back: the
/// `one` of its kind there is.
fn send(
    store: &Store,
    job: &Job,
    hops: u32,
    (what, one): (&str, &str),
    back: impl Fn(&str) -> Option<Job>,
) {
    if job.kind == Kind::Send && store.left_to_call(&job.id) {
        return;
    }
    // Its own for good, so what a restart sends back again is the same one.
    let id = &link_digest::sha256(format!("{one}:{}", job.id).as_bytes())[..12];
    let Some(reply) = back(id) else {
        return;
    };
    if reply.hops > hops {
        warn(sentence!(
            "The {} to {} isn't sent back: it would be {} down a chain, past the {} there may be.",
            what,
            Foreign::new(&job.from()),
            Count::new(reply.hops.into(), "message", "messages"),
            Count::new(hops.into(), "message", "messages")
        ));
    } else if let Err(err) = store.put(&reply) {
        warn_why(
            sentence!("The {} to {} wasn't kept.", what, Foreign::new(&job.from())),
            &err,
        );
    }
}

/// How a firing ended.
enum Ended {
    /// Its harness started nothing, and said why.
    NotStarted(NotStarted),
    /// Its answer went where it goes.
    Done(Fired),
    /// No answer came in its timeout, so it was given up on: failed, never
    /// sent again, since it may have reached the agent. And what it answered
    /// after, if it did.
    TimedOut(Duration, Option<Fired>),
    /// The agent's way in read it and refused it, by its terms or a cap
    /// ([`link_sandbox_binding::Why::Refused`]): final, never tried again.
    Refused(anyhow::Error),
    /// The way in holds it ([`Why::Held`]): nothing ran, and it's asked
    /// again later.
    Held(anyhow::Error),
    /// Nothing listens at the teammate's way in, so nobody had it: it isn't
    /// running.
    Unreached(anyhow::Error),
    /// It didn't reach the agent, or the agent didn't answer.
    Failed(anyhow::Error),
}

/// Fires `job`, waiting `timeout` at most for it before it's given up on,
/// which `passed` is told at once;
/// returns only once it ended, so a subagent counts until then, even one
/// given up on, which ends failed whatever it answers later.
fn fire(
    driver: &std::sync::Arc<dyn Driver>,
    job: &Job,
    firing: Firing,
    timeout: Option<Duration>,
    passed: impl FnOnce(Duration),
) -> Ended {
    let (done, ended) = std::sync::mpsc::channel();
    let driver = driver.clone();
    // One the machine takes messages for may run, whatever failed here.
    let reaches = job.kind == Kind::Send
        && job
            .to
            .as_ref()
            .is_some_and(|peers| driver.reaches(&peers.to));
    let teammate = match (job.kind, &job.to) {
        (Kind::Send, Some(peers)) => Some(peers.to.clone()),
        _ => None,
    };
    std::thread::spawn(move || {
        link_format::Reported::reported(
            done.send(match teammate {
                Some(agent) => driver.fire_to(&agent, &firing),
                None => driver.fire(&firing),
            }),
            "report how the firing ended",
        );
    });
    let ended = match timeout {
        // A timeout of nothing gives up at once, whatever has answered.
        Some(timeout) => match (!timeout.is_zero())
            .then(|| ended.recv_timeout(timeout).ok())
            .flatten()
        {
            Some(ended) => ended,
            None => {
                warn(sentence!(
                    "The job from {} got no answer in {}, so it is given up on and never sent again.",
                    Foreign::new(&job.from()),
                    Elapsed(timeout)
                ));
                passed(timeout);
                let late = ended.recv().map_err(anyhow::Error::from).flatten();
                if let Err(err) = &late {
                    link_format::aside_failed("wait for the firing to end", err);
                }
                return Ended::TimedOut(timeout, late.ok());
            }
        },
        None => ended
            .recv()
            .unwrap_or_else(|_| Err(anyhow::anyhow!("its firing stopped"))),
    };
    match ended {
        Ok(Fired {
            not_started: Some(why),
            ..
        }) => Ended::NotStarted(why),
        Ok(fired) => Ended::Done(fired),
        Err(err) if says(&err, Why::Refused) => Ended::Refused(err),
        Err(err) if says(&err, Why::Held) => Ended::Held(err),
        Err(err) if reaches && link_connection_contract::unanswered(&err) => Ended::Unreached(err),
        Err(err) => Ended::Failed(err),
    }
}

/// Whether `err` is the way in's own word: it had the message.
fn reached(err: &anyhow::Error) -> bool {
    err.chain()
        .any(|cause| cause.is::<link_sandbox_binding::Failure>())
}

/// Why `job` failed with `err`, as whoever sent it is told: the way in's own
/// words where it gave some, and to a teammate's asker what went wrong alone,
/// never where on this machine it listens.
fn said(job: &Job, err: &anyhow::Error) -> String {
    let own = err
        .chain()
        .find_map(|cause| cause.downcast_ref::<link_sandbox_binding::Failure>());
    match own {
        Some(failure) => failure.to_string(),
        None if job.to.is_some() => err.root_cause().to_string(),
        None => format!("{err:#}"),
    }
}

/// Whether the way in failed as `why` says, however `err` wraps it.
fn says(err: &anyhow::Error, why: Why) -> bool {
    err.chain().any(|cause| {
        cause
            .downcast_ref::<link_sandbox_binding::Failure>()
            .is_some_and(|failure| failure.why == why)
    })
}
