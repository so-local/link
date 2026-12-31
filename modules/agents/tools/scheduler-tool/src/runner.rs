//! The runner: each look at the store fires what's due ([`look`]), runs
//! for good ([`run`]) or wakes once ([`wake`]).

use super::*;

/// What came of one look at the store.
#[derive(Debug, Default, PartialEq)]
pub struct Looked {
    /// The jobs fired, by id.
    pub fired: Vec<String>,
    /// The jobs whose firing was skipped: missed while asleep, or past
    /// the day's cap.
    pub skipped: Vec<String>,
    /// The jobs due that the owner's stops hold, by id: each waits as it
    /// is, and is looked at again ([`Limits::held_look_secs`]).
    pub held: Vec<String>,
    /// When to look next: the soonest job not due yet is due, or a held
    /// one is looked at again. What to wait for, unless the jobs change.
    pub next: Option<u64>,
}

/// Fires every job due at `at` through `driver`, each on a thread of its
/// own (a subagent's answer can take a while); `wait` waits for them.
///
/// A job is taken first, moved aside, so a cancel meanwhile wins and no
/// other runner fires it too. It waits again only once its firing ended:
/// a recurring one at its next time, a failed one to be tried again
/// later ([`Limits::retries`]), one past the day's cap the next day; one due once
/// and fired, or missed asleep with `late = "skip"`, is gone.
pub fn look(
    store: &Store,
    driver: &std::sync::Arc<dyn Driver>,
    caps: &Caps,
    at: u64,
    wait: bool,
) -> Looked {
    let (looked, threads) = look_firing(store, driver, caps, at);
    if wait {
        for thread in threads {
            if thread.join().is_err() {
                link_format::aside_failed("wait for a thread in look", &"it panicked");
            }
        }
    }
    looked
}

/// [`look`], with a thread for each firing it started, still running.
pub(super) fn look_firing(
    store: &Store,
    driver: &std::sync::Arc<dyn Driver>,
    caps: &Caps,
    at: u64,
) -> (Looked, Vec<std::thread::JoinHandle<()>>) {
    if let Err(err) = crate::holding::delete_tasks(store) {
        warn_why(
            sentence!("The jobs of a deleted conversation couldn't be deleted."),
            &err,
        );
    }
    let mut looked = Looked::default();
    let _definitions = match crate::portable::lock(store) {
        Ok(lock) => lock,
        Err(err) => {
            warn_why(sentence!("Schedule definitions could not be locked."), &err);
            return (looked, Vec::new());
        }
    };
    let mut threads = Vec::new();
    let (due, waiting): (Vec<Job>, Vec<Job>) =
        store.jobs().into_iter().partition(|job| job.due <= at);
    looked.next = waiting.first().map(|job| job.due);
    for job in due {
        match crate::portable::ready(store, &job) {
            Ok(true) => {}
            Ok(false) => continue,
            Err(err) => {
                warn_why(sentence!("A schedule activation could not be read."), &err);
                continue;
            }
        }
        match store.dependencies(&job) {
            Dependencies::Ready => {}
            // Fired once what it waits on ends done.
            Dependencies::Waiting => continue,
            Dependencies::Broken(why) => {
                if let Err(err) = store.break_off(&job.id, &why) {
                    warn_why(
                        sentence!(
                            "The job from {} couldn't be cancelled.",
                            Foreign::new(&job.from())
                        ),
                        &err,
                    );
                }
                looked.skipped.push(job.id.clone());
                continue;
            }
        }
        // Its next time unknown here (a zone this machine lacks), it isn't
        // fired: it's kept, and tried again later. Known again, it goes to
        // that time, and isn't fired at this look, which is none of its.
        if job.untimed || job.moved_on(at).is_err() {
            if store.claim(&job.id)
                && let Err(err) = store.settle(&job.id, moved_on(&job, at).as_ref())
            {
                warn_why(
                    sentence!(
                        "The job from {} couldn't be updated.",
                        Foreign::new(&job.from())
                    ),
                    &err,
                );
            }
            continue;
        }
        // Held, it's left where it is: taking it and putting it back would
        // change the store's mark, and so end the wait after this look.
        let job = match held(store, job) {
            Ok(Held::Starts(job)) => *job,
            Ok(Held::Waits(id)) => {
                looked.held.push(id);
                continue;
            }
            Ok(Held::Over(id)) => {
                looked.skipped.push(id);
                continue;
            }
            Ok(Held::Gone) => continue,
            // Nobody knows what its owner stopped: it waits.
            Err((id, err)) => {
                warn_why(
                    sentence!(
                        "Job {} waits: what's stopped couldn't be read.",
                        Name::new("job", &id)
                    ),
                    &err,
                );
                looked.held.push(id);
                continue;
            }
        };
        if !store.claim(&job.id) {
            // Cancelled, or another runner took it.
            continue;
        }
        if job.tries > limits().retries {
            // Cut off at its last try too ([`Store::recover`]).
            let (store, driver, hops) = (store.clone(), driver.clone(), caps.hops);
            threads.push(std::thread::spawn(move || {
                firing::cut_off(&store, &driver, &job, hops, at);
            }));
            continue;
        }
        let late = at.saturating_sub(job.due) > limits().late_after_secs;
        // `late = "skip"` is a schedule's: a step waiting on others, a
        // message to a teammate or its answer is late only because what it
        // waited on was, and still fires. A compaction late is one past
        // its prompt cache: never run.
        let skips = match job.kind {
            Kind::Schedule => !caps.late_runs,
            Kind::Compact => true,
            Kind::Task | Kind::ChildMessage | Kind::Send | Kind::Reply => false,
        };
        let skipped = if late && skips {
            Some(moved_on(&job, at))
        } else if job.counts() && store.sent_on(at) >= caps.per_day {
            // Kept for tomorrow: a recurring one at its first time then,
            // so a busy one isn't taken up and skipped again all day.
            let tomorrow = local_at(at, 1, 0, 0);
            Some(moved_on(&job, tomorrow.saturating_sub(1)).or_else(|| {
                Some(Job {
                    due: tomorrow,
                    firing: None,
                    ..job.clone()
                })
            }))
        } else {
            None
        };
        if let Some(then) = skipped {
            if let Err(err) = store.settle(&job.id, then.as_ref()) {
                warn_why(
                    sentence!(
                        "The job from {} couldn't be updated.",
                        Foreign::new(&job.from())
                    ),
                    &err,
                );
            }
            looked.skipped.push(job.id.clone());
            continue;
        }
        // A message counts once, at its first try: trying it again after a
        // failure spends none of the day's, as `retries` bounds the tries.
        if job.tries == 0 && job.counts() {
            link_format::Reported::reported(store.count(at), "count the jobs due");
        }
        looked.fired.push(job.id.clone());
        let (store, driver, caps) = (store.clone(), driver.clone(), *caps);
        threads.push(std::thread::spawn(move || {
            firing::fire_and_settle(&store, &driver, &job, &caps, at);
        }));
    }
    if !looked.held.is_empty() {
        let again = at.saturating_add(limits().held_look_secs);
        looked.next = Some(looked.next.map_or(again, |next| next.min(again)));
    }
    (looked, threads)
}

/// `job` at its next time after `at`; none if it was due once. One whose
/// next time can't be worked out here is said and kept, to be tried again
/// in [`Limits::unknown_time_retry_secs`].
pub(super) fn moved_on(job: &Job, at: u64) -> Option<Job> {
    job.moved_on(at).unwrap_or_else(|err| {
        warn_why(
            sentence!(
                "The next time of the job from {} can't be worked out, so it waits; it is tried again in {}.",
                Foreign::new(&job.from()),
                Elapsed(Duration::from_secs(limits().unknown_time_retry_secs))
            ),
            &err,
        );
        Some(job.untimed_at(at))
    })
}

/// What the owner's stops say of a job that's due.
enum Held {
    /// It starts.
    Starts(Box<Job>),
    Waits(String),
    /// It never started, and is kept so.
    Over(String),
    /// It was cancelled, or another runner took it.
    Gone,
}

/// Looks at the stops `job` comes under ([`holding`]), and ends it where
/// it's over. An error names the job.
fn held(store: &Store, job: Job) -> Result<Held, (String, anyhow::Error)> {
    let id = job.id.clone();
    let looked = || {
        let Some(job) = holding::numbered(store, job)? else {
            return Ok(Held::Gone);
        };
        let how = match holding::look(store, &job)? {
            holding::Look::Starts => return Ok(Held::Starts(Box::new(job))),
            holding::Look::Waits => return Ok(Held::Waits(job.id)),
            holding::Look::Over(how) => how,
        };
        if !store.claim(&job.id) {
            return Ok(Held::Gone);
        }
        firing::end_unstarted(store, &job, how, now());
        Ok(Held::Over(job.id))
    };
    looked().map_err(|err| (id, err))
}

/// Says each job skipped: missed while asleep, past the day's cap, or over.
fn say_skipped(looked: &Looked) {
    for id in &looked.skipped {
        warn(sentence!(
            "Job {} was skipped: it was missed while asleep, is past the day's cap or was stopped.",
            Name::new("job", id)
        ));
    }
}

/// Runs for good on a resident driver: fires each job as it falls due
/// ([`look`]), sleeping until the soonest is due, or a job changes
/// ([`Store::wait`]). On one that isn't ([`Cron`], [`Addressed`]), wakes once
/// ([`wake`]) and returns.
pub fn run(store: &Store, driver: std::sync::Arc<dyn Driver>, caps: &Caps) -> anyhow::Result<()> {
    if !driver.resident() {
        say_skipped(&wake(store, &driver, caps, now())?);
        return Ok(());
    }
    run_while(store, driver, caps, &|| true)
}

/// [`run`] on a resident driver while `keep` says so, looked at once a
/// second at least: once it says no, it returns when the firings it
/// started have ended. Its mark on the store ([`Store::runner`]) is let
/// go only then, so a runner after it never fires one of them again.
pub fn run_while(
    store: &Store,
    driver: std::sync::Arc<dyn Driver>,
    caps: &Caps,
    keep: &dyn Fn() -> bool,
) -> anyhow::Result<()> {
    let _runner = store.runner()?;
    let mut firing = Vec::new();
    while keep() {
        // The folder's time before the jobs are read: a job put while
        // they're looked at wakes the wait at once.
        let changed = store.changed();
        let (looked, threads) = look_firing(store, &driver, caps, now());
        say_skipped(&looked);
        firing.retain(|thread: &std::thread::JoinHandle<()>| !thread.is_finished());
        firing.extend(threads);
        store.wait_while(looked.next, changed, keep);
    }
    for thread in firing {
        if thread.join().is_err() {
            link_format::aside_failed("wait for a thread in run while", &"it panicked");
        }
    }
    Ok(())
}

/// One wake of a runner something else starts ([`Cron`], [`Addressed`]):
/// every job due at `at` fired, and its firing ended, before it returns,
/// and the driver told how the jobs are left ([`Driver::woken`]); what a
/// stopped runner was firing is moved back first if no other runner is
/// at work ([`Store::runner`]).
pub fn wake(
    store: &Store,
    driver: &std::sync::Arc<dyn Driver>,
    caps: &Caps,
    at: u64,
) -> anyhow::Result<Looked> {
    let _runner = store.runner()?;
    let looked = look(store, driver, caps, at, true);
    driver.woken(store, &looked)?;
    Ok(looked)
}

#[cfg(test)]
mod tests;
