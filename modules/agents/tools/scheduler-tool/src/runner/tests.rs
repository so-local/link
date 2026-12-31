//! The runner's looks, on every driver.

use super::*;
use crate::tests::*;
use std::sync::{Arc, Mutex};

#[test]
fn a_job_fires_once_when_due() {
    for wakes in EVERY_DRIVER {
        let (_dir, store) = store(&format!("once-{wakes:?}"));
        let (driver, seen) = recording();
        store.put(&job("aaaaaaaaaaa1", 1000)).unwrap();
        let early = fire_at(wakes, &store, &driver, &CAPS, 999);
        assert!(early.fired.is_empty());
        // What the runner waits for next.
        assert_eq!(early.next, Some(1000));
        assert_eq!(
            fire_at(wakes, &store, &driver, &CAPS, 1000).fired,
            ["aaaaaaaaaaa1"]
        );
        assert!(
            fire_at(wakes, &store, &driver, &CAPS, 1001)
                .fired
                .is_empty()
        );
        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), 1);
        assert_eq!(seen[0].from, "schedule:aaaaaaaaaaa1");
        assert!(store.jobs().is_empty());
        assert!(store.firing().is_empty());
    }
}

#[test]
fn a_recurring_job_moves_on() {
    for wakes in EVERY_DRIVER {
        let (_dir, store) = store(&format!("cron-{wakes:?}"));
        let (driver, seen) = recording();
        let every = Job {
            cron: Some("* * * * *".into()),
            zone: None,
            ..job("aaaaaaaaaaa2", 600)
        };
        store.put(&every).unwrap();
        for at in [600, 660, 720] {
            assert_eq!(fire_at(wakes, &store, &driver, &CAPS, at).fired.len(), 1);
        }
        assert_eq!(seen.lock().unwrap().len(), 3);
        assert_eq!(store.jobs()[0].due, 780);
    }
}

/// A recurring schedule whose next time can't be worked out here (an
/// agent moved to a machine without its zone) is kept, tried again
/// later, never taken for one that ended.
#[test]
fn a_schedule_in_a_zone_unknown_here_is_kept() {
    for wakes in EVERY_DRIVER {
        let (_dir, store) = store(&format!("no-zone-{wakes:?}"));
        let (driver, seen) = recording();
        store
            .put(&Job {
                cron: Some("0 9 * * *".into()),
                zone: Some("Nowhere/Else".into()),
                ..job("aaaaaaaaaaz1", 600)
            })
            .unwrap();
        fire_at(wakes, &store, &driver, &CAPS, 600);
        let kept = store.get("aaaaaaaaaaz1").expect("the schedule is kept");
        assert!(kept.due > 600, "tried again later, not at every look");
        assert_eq!(kept.cron.as_deref(), Some("0 9 * * *"));
        fire_at(wakes, &store, &driver, &CAPS, kept.due);
        assert!(store.get("aaaaaaaaaaz1").is_some());
        assert!(seen.lock().unwrap().is_empty(), "it isn't due till then");
    }
}

#[test]
fn a_missed_firing_runs_once_or_is_skipped() {
    for wakes in EVERY_DRIVER {
        let (_dir, store) = store(&format!("late-{wakes:?}"));
        let (driver, seen) = recording();
        let every = Job {
            cron: Some("* * * * *".into()),
            zone: None,
            ..job("aaaaaaaaaaa3", 600)
        };
        store.put(&every).unwrap();
        // Asleep for an hour: once, on waking, not sixty times.
        assert_eq!(fire_at(wakes, &store, &driver, &CAPS, 4200).fired.len(), 1);
        assert_eq!(seen.lock().unwrap().len(), 1);
        assert_eq!(store.jobs()[0].due, 4260);
        let skip = Caps {
            late_runs: false,
            ..CAPS
        };
        let looked = fire_at(wakes, &store, &driver, &skip, 9000);
        assert_eq!(looked.skipped, ["aaaaaaaaaaa3"]);
        assert_eq!(seen.lock().unwrap().len(), 1);
        // Skipped, it moved on to its next time.
        assert_eq!(store.jobs()[0].due, 9060);
    }
}

/// `late = "skip"` skips only schedules: a subagent, a step waiting on
/// others, a message to a teammate and its answer, due while the
/// runner was off, still fire.
#[test]
fn late_skip_leaves_what_isnt_a_schedule() {
    let skip = Caps {
        late_runs: false,
        ..CAPS
    };
    for wakes in EVERY_DRIVER {
        let (_dir, store) = store(&format!("late-kinds-{wakes:?}"));
        let (driver, _seen) = recording();
        let kinds = [Kind::Task, Kind::Send, Kind::Reply, Kind::Schedule];
        for (n, kind) in kinds.into_iter().enumerate() {
            store
                .put(&Job {
                    kind,
                    to: matches!(kind, Kind::Send | Kind::Reply).then(|| Peers {
                        from: "aaaaaaaaaaf1".into(),
                        to: "aaaaaaaaaaf2".into(),
                    }),
                    ..job(&format!("aaaaaaaaaae{n}"), 600)
                })
                .unwrap();
        }
        let looked = fire_at(wakes, &store, &driver, &skip, 9000);
        assert_eq!(looked.skipped, ["aaaaaaaaaae3"], "only the schedule");
        assert_eq!(
            looked.fired,
            ["aaaaaaaaaae0", "aaaaaaaaaae1", "aaaaaaaaaae2"]
        );
    }
}

/// The day's cap is schedules' and teammates' messages: a subagent
/// still starts past it, and a recurring schedule past it waits for
/// its first time tomorrow, taken up once, not every minute.
#[test]
fn subagents_are_outside_the_days_cap() {
    for wakes in EVERY_DRIVER {
        let (_dir, store) = store(&format!("cap-kinds-{wakes:?}"));
        let (driver, seen) = recording();
        let caps = Caps { per_day: 1, ..CAPS };
        let at = local_at(now(), 0, 12, 0);
        store.put(&job("aaaaaaaaaac1", at)).unwrap();
        store
            .put(&Job {
                cron: Some("* * * * *".into()),
                zone: None,
                ..job("aaaaaaaaaac2", at)
            })
            .unwrap();
        store
            .put(&Job {
                kind: Kind::Task,
                thread: "task-aaaaaaaaaac3".into(),
                answer: AnswerTo::Thread("telegram:42".into()),
                ..job("aaaaaaaaaac3", at)
            })
            .unwrap();
        let looked = fire_at(wakes, &store, &driver, &caps, at);
        assert_eq!(looked.fired, ["aaaaaaaaaac1", "aaaaaaaaaac3"]);
        assert_eq!(looked.skipped, ["aaaaaaaaaac2"]);
        assert_eq!(seen.lock().unwrap().len(), 2);
        assert_eq!(store.sent_on(at), 1, "the subagent spent none");
        let every = store.get("aaaaaaaaaac2").unwrap();
        assert_eq!(every.due, local_at(at, 1, 0, 0), "tomorrow's first minute");
    }
}

/// Past the day's cap nothing fires, and a job due once waits for the
/// next day rather than being lost.
#[test]
fn past_the_days_cap_nothing_fires_till_the_next_day() {
    for wakes in EVERY_DRIVER {
        let (_dir, store) = store(&format!("cap-{wakes:?}"));
        let (driver, seen) = recording();
        let caps = Caps { per_day: 2, ..CAPS };
        // Noon: the day after is a while off.
        let at = local_at(now(), 0, 12, 0);
        for n in 1..=3 {
            store.put(&job(&format!("aaaaaaaaaab{n}"), at)).unwrap();
        }
        let looked = fire_at(wakes, &store, &driver, &caps, at);
        assert_eq!(looked.fired.len(), 2);
        assert_eq!(looked.skipped, ["aaaaaaaaaab3"]);
        assert_eq!(seen.lock().unwrap().len(), 2);
        assert_eq!(store.sent_on(at), 2);
        let kept = store.get("aaaaaaaaaab3").expect("kept for tomorrow");
        assert_eq!(kept.due, local_at(at, 1, 0, 0));
        assert_eq!(local_day(kept.due), local_day(at) + 1);
        // Still today: still past the cap.
        assert!(
            fire_at(wakes, &store, &driver, &caps, at + 1)
                .fired
                .is_empty()
        );
        let looked = fire_at(wakes, &store, &driver, &caps, kept.due);
        assert_eq!(looked.fired, ["aaaaaaaaaab3"]);
        assert!(store.jobs().is_empty());
    }
}

/// A conversation's idle compaction fires when it's due, to its
/// conversation from its schedule, its answer nowhere, even past the
/// day's cap, and counts none of the day's messages; kept again, it
/// moves rather than adding a second.
#[test]
fn a_compaction_fires_when_due_past_the_cap_counting_nothing() {
    use link_scheduler_tool_contract::compaction;
    for wakes in EVERY_DRIVER {
        let (_dir, store) = store(&format!("compact-{wakes:?}"));
        let (driver, seen) = recording();
        let caps = Caps { per_day: 1, ..CAPS };
        let at = local_at(now(), 0, 12, 0);
        store.put(&job("aaaaaaaaaac1", at)).unwrap();
        let compact = |due| Job {
            id: compaction::job("telegram:42"),
            kind: Kind::Compact,
            thread: "telegram:42".into(),
            answer: AnswerTo::Nowhere,
            ..job("unused", due)
        };
        store.put(&compact(at + 100)).unwrap();
        store.put(&compact(at + 200)).unwrap();
        assert_eq!(store.jobs().len(), 2, "one compaction a conversation");
        assert_eq!(fire_at(wakes, &store, &driver, &caps, at).fired.len(), 1);
        assert!(
            fire_at(wakes, &store, &driver, &caps, at + 199)
                .fired
                .is_empty()
        );
        let looked = fire_at(wakes, &store, &driver, &caps, at + 200);
        assert_eq!(looked.fired, [compaction::job("telegram:42")]);
        assert_eq!(store.sent_on(at), 1);
        let seen = seen.lock().unwrap();
        let fired = seen.last().unwrap();
        assert_eq!(fired.from, compaction::from("telegram:42"));
        assert_eq!(fired.thread, "telegram:42");
        assert_eq!(fired.answer, AnswerTo::Nowhere);
        assert!(store.jobs().is_empty());
        drop(seen);

        // Missed while asleep, it's dropped, even where missed
        // firings run: its prompt cache is gone.
        store.put(&compact(at + 300)).unwrap();
        let looked = fire_at(
            wakes,
            &store,
            &driver,
            &caps,
            at + 300 + limits().late_after_secs + 1,
        );
        assert_eq!(looked.skipped, [compaction::job("telegram:42")]);
        assert!(looked.fired.is_empty());
        assert!(store.jobs().is_empty());
    }
}

/// A firing that fails (the bridge not up yet, the model provider
/// unreachable) keeps its job, tried again later, and given up only
/// after [`Limits::retries`].
#[test]
fn a_failed_firing_is_kept_and_tried_again() {
    for wakes in EVERY_DRIVER {
        let (_dir, store) = store(&format!("retry-{wakes:?}"));
        let (driver, asked) = failing(2);
        store.put(&job("aaaaaaaaaae1", 1000)).unwrap();
        assert_eq!(fire_at(wakes, &store, &driver, &CAPS, 1000).fired.len(), 1);
        let kept = store.get("aaaaaaaaaae1").expect("kept after a failure");
        assert_eq!(kept.tries, 1);
        assert!(kept.due >= 1000 + limits().retry_after_secs);
        assert!(
            fire_at(wakes, &store, &driver, &CAPS, kept.due - 1)
                .fired
                .is_empty()
        );
        fire_at(wakes, &store, &driver, &CAPS, kept.due);
        let kept = store.get("aaaaaaaaaae1").expect("kept after two");
        assert_eq!(kept.tries, 2);
        assert_eq!(
            fire_at(wakes, &store, &driver, &CAPS, kept.due).fired.len(),
            1
        );
        assert_eq!(*asked.lock().unwrap(), 3);
        // Tried three times, it counts once toward the day's cap.
        assert_eq!(store.sent_on(1000), 1);
        assert!(store.jobs().is_empty() && store.firing().is_empty());

        // One that never goes is given up, not tried for ever.
        let (driver, asked) = failing(usize::MAX);
        store.put(&job("aaaaaaaaaae2", 1000)).unwrap();
        while let Some(kept) = store.get("aaaaaaaaaae2") {
            fire_at(wakes, &store, &driver, &CAPS, kept.due);
        }
        assert_eq!(*asked.lock().unwrap(), limits().retries as usize + 1);
    }
}

/// An agent whose firings fail, or never answer in time, and whose owner is
/// told of what's given up once `unreachable` tries at it have failed.
struct Failing {
    slow: bool,
    unreachable: Mutex<usize>,
    told: Mutex<Vec<link_connection_contract::GivenUp>>,
}

impl Driver for Failing {
    fn fire(&self, _: &Firing) -> anyhow::Result<Fired> {
        anyhow::ensure!(self.slow, "out of credit");
        Ok(Fired::default())
    }

    fn give_up(&self, given: &link_connection_contract::GivenUp) -> anyhow::Result<()> {
        let mut left = self.unreachable.lock().unwrap();
        if *left > 0 {
            *left -= 1;
            bail!("the bridge isn't up");
        }
        self.told.lock().unwrap().push(given.clone());
        Ok(())
    }
}

/// The owner is told of a schedule given up on, a one-time reminder that
/// would be gone unsaid among them: one that failed at each try, was cut
/// off at each, or gave no answer in time. Told once, and again later
/// where they couldn't be, with nothing fired again.
#[test]
fn the_owner_is_told_of_a_schedule_given_up_on() {
    for wakes in EVERY_DRIVER {
        for (what, slow, tries, unreachable) in [
            ("failed", false, 0, 0),
            ("told later", false, 0, 2),
            ("cut off", false, limits().retries + 1, 0),
            ("late", true, 0, 0),
            ("late, told later", true, 0, 2),
        ] {
            let (_dir, store) = store(&format!("told-{wakes:?}"));
            let failing = Arc::new(Failing {
                slow,
                unreachable: Mutex::new(unreachable),
                told: Mutex::default(),
            });
            let driver: Arc<dyn Driver> = failing.clone();
            // No time at all: every firing is late.
            let caps = Caps {
                timeout: slow.then_some(Duration::ZERO),
                ..CAPS
            };
            let reminder = Job {
                tries,
                ..job("aaaaaaaaaaf9", 1000)
            };
            store.put(&reminder).unwrap();
            while let Some(kept) = store.get("aaaaaaaaaaf9") {
                fire_at(wakes, &store, &driver, &caps, kept.due);
            }
            assert!(store.firing().is_empty(), "{what}");
            let told = failing.told.lock().unwrap();
            assert_eq!(told.len(), 1, "{what}: {told:?}");
            assert_eq!(told[0].from, "schedule:aaaaaaaaaaf9");
            assert_eq!(told[0].text, reminder.text);
            assert!(!told[0].why.is_empty(), "{what}");
        }
    }
}

/// Telling an owner who can't be told never costs a schedule its times, and
/// one refused for good isn't tried again.
#[test]
fn an_owner_who_cant_be_told_holds_up_no_schedule() {
    struct Untold {
        refused: bool,
        tries: Mutex<usize>,
    }
    impl Driver for Untold {
        fn fire(&self, _: &Firing) -> anyhow::Result<Fired> {
            bail!("out of credit")
        }
        fn give_up(&self, _: &link_connection_contract::GivenUp) -> anyhow::Result<()> {
            *self.tries.lock().unwrap() += 1;
            let why = match self.refused {
                true => link_sandbox_binding::Why::Refused,
                false => link_sandbox_binding::Why::Failed,
            };
            Err(link_sandbox_binding::Failure::new(why, "no chat of its owner's").into())
        }
    }
    for wakes in EVERY_DRIVER {
        for (refused, cron) in [
            (true, None),
            (true, Some("*/2 * * * *")),
            (false, Some("*/2 * * * *")),
        ] {
            let (_dir, store) = store(&format!("untold-{wakes:?}"));
            let untold = Arc::new(Untold {
                refused,
                tries: Mutex::new(0),
            });
            let driver: Arc<dyn Driver> = untold.clone();
            // Its last try.
            let last = Job {
                tries: limits().retries,
                cron: cron.map(str::to_string),
                zone: None,
                ..job("aaaaaaaaaaf8", 1000)
            };
            store.put(&last).unwrap();
            fire_at(wakes, &store, &driver, &CAPS, 1000);
            let next = store.get("aaaaaaaaaaf8");
            assert_eq!(next.is_some(), cron.is_some(), "{refused}");
            assert!(next.is_none_or(|next| next.tries == 0), "{refused}");
            assert_eq!(*untold.tries.lock().unwrap(), 1, "{refused}");
        }
    }
}

/// A cancel while a job is being fired holds: its firing ending,
/// failed or not, never brings it back.
#[test]
fn a_cancel_during_a_firing_is_not_undone() {
    for wakes in EVERY_DRIVER {
        let (_dir, store) = store(&format!("cancel-{wakes:?}"));
        for (id, cron, fails) in [
            ("aaaaaaaaaaf1", Some("* * * * *"), false),
            ("aaaaaaaaaaf2", None, true),
        ] {
            let cancelling = store.clone();
            let driver: Arc<dyn Driver> = Arc::new(InProcess(move |firing: &Firing| {
                let id = firing.from.trim_start_matches("schedule:");
                assert!(cancelling.cancel(id).unwrap());
                match fails {
                    true => bail!("the model provider is unreachable"),
                    false => Ok(link_connection_contract::Fired::default()),
                }
            }));
            let every = Job {
                cron: cron.map(str::to_string),
                zone: None,
                ..job(id, 600)
            };
            store.put(&every).unwrap();
            assert_eq!(fire_at(wakes, &store, &driver, &CAPS, 600).fired, [id]);
            assert!(store.get(id).is_none(), "{id} came back");
        }
        assert!(store.firing().is_empty());
    }
}

/// A recurring job whose next time can't be written is kept aside,
/// not fired again and again until the runner restarts.
#[test]
fn a_job_that_cant_move_on_doesnt_fire_again() {
    let (dir, store) = store("stuck");
    let (driver, seen) = recording();
    let every = Job {
        cron: Some("* * * * *".into()),
        zone: None,
        ..job("aaaaaaaaaai1", 600)
    };
    store.put(&every).unwrap();
    // The next waiting job cannot replace a directory. This blocks the
    // write independently of the driver's temporary-file naming.
    let aside = dir.join("schedule/jobs/aaaaaaaaaai1.json");
    let blocking = aside.clone();
    let wrapped = driver.clone();
    let driver: Arc<dyn Driver> = Arc::new(InProcess(move |firing: &Firing| {
        std::fs::create_dir(&blocking).unwrap();
        wrapped.fire(firing)
    }));
    look(&store, &driver, &CAPS, 600, true);
    for at in [601, 602, 660] {
        assert!(look(&store, &driver, &CAPS, at, true).fired.is_empty());
    }
    assert_eq!(seen.lock().unwrap().len(), 1);
    assert_eq!(store.firing().len(), 1);
    std::fs::remove_dir(&aside).unwrap();
    store.recover();
    assert_eq!(store.get("aaaaaaaaaai1").unwrap().tries, 1);
}

/// What a runner stopped mid-firing was firing waits again when it
/// restarts, counted as a try.
#[test]
fn a_restart_loses_nothing() {
    let (_dir, store) = store("restart");
    store.put(&job("aaaaaaaaaag1", 5)).unwrap();
    assert!(store.claim("aaaaaaaaaag1"));
    assert!(store.get("aaaaaaaaaag1").is_none());
    store.recover();
    assert_eq!(store.get("aaaaaaaaaag1").unwrap().tries, 1);
    assert!(store.firing().is_empty());
}

/// A job cut off by its runner's end past its tries is given up on as
/// one that failed as often is: a recurring schedule moves to its next
/// time, a subagent's end is kept, failed, and none fires again now.
#[test]
fn a_job_cut_off_too_often_is_given_up_and_never_lost() {
    for wakes in EVERY_DRIVER {
        let (_dir, store) = store(&format!("cut-off-{wakes:?}"));
        let (driver, seen) = recording();
        let every = Job {
            cron: Some("0 9 * * *".into()),
            zone: Some("UTC".into()),
            ..job("aaaaaaaaaag2", 5)
        };
        let task = Job {
            kind: Kind::Task,
            thread: "task-aaaaaaaaaag3".into(),
            answer: AnswerTo::Thread("telegram:42".into()),
            ..job("aaaaaaaaaag3", 5)
        };
        for job in [&every, &task, &job("aaaaaaaaaag4", 5)] {
            store
                .put(&Job {
                    tries: limits().retries,
                    ..job.clone()
                })
                .unwrap();
            assert!(store.claim(&job.id));
        }
        store.recover();
        fire_at(wakes, &store, &driver, &CAPS, now());
        assert!(seen.lock().unwrap().is_empty(), "fired again");
        assert!(store.firing().is_empty());
        let next = store.get("aaaaaaaaaag2").expect("the schedule goes on");
        assert_eq!(next.tries, 0);
        assert!(next.due > now());
        let ended = store.ended("aaaaaaaaaag3").expect("its end is kept");
        assert!(
            matches!(ended.outcome.map(|o| o.how), Some(How::Failed { why }) if why.contains("cut off")),
        );
        // Due once, with nothing waiting on it.
        assert!(store.get("aaaaaaaaaag4").is_none());
    }
}

/// A schedule its bridge holds, its answer's chat out of reach, waits as it
/// is: no failed try, none of the day's messages, and never given up, until
/// the bridge takes it.
#[test]
fn a_held_schedule_waits_and_spends_nothing() {
    use link_sandbox_binding::{Failure, Why};
    for wakes in EVERY_DRIVER {
        let (_dir, store) = store(&format!("held-{wakes:?}"));
        let back = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let reached = back.clone();
        let driver: Arc<dyn Driver> = Arc::new(InProcess(move |_: &Firing| {
            match reached.load(std::sync::atomic::Ordering::Relaxed) {
                true => Ok(Fired::default()),
                false => Err(anyhow::Error::new(Failure::new(Why::Held, "no chat"))
                    .context("handing it over")),
            }
        }));
        // Tomorrow's: held by the hour from now, it could pass midnight.
        let start = local_at(now(), 1, 12, 0);
        store
            .put(&Job {
                cron: Some("0 12 * * *".into()),
                ..job("aaaaaaaaaag5", start)
            })
            .unwrap();
        let mut at = start;
        for _ in 0..limits().retries + 2 {
            fire_at(wakes, &store, &driver, &CAPS, at);
            let kept = store.get("aaaaaaaaaag5").expect("kept");
            assert_eq!(kept.tries, 0);
            assert!(kept.due > at);
            assert_eq!(store.sent_on(at), 0, "none of the day's spent");
            at = kept.due;
        }
        back.store(true, std::sync::atomic::Ordering::Relaxed);
        fire_at(wakes, &store, &driver, &CAPS, at);
        assert_eq!(store.sent_on(at), 1);
        let next = store.get("aaaaaaaaaag5").expect("it goes on");
        // Its waits may have gone past midnight, with that day's noon to come.
        let noon = [0, 1].map(|days| local_at(at, days, 12, 0));
        assert_eq!(Some(next.due), noon.into_iter().find(|noon| *noon > at));
    }
}

#[test]
fn a_subagent_counts_until_its_answer_lands() {
    let (_dir, store) = store("subagents");
    let task = Job {
        kind: Kind::Task,
        thread: "task-aaaaaaaaaac1".into(),
        answer: AnswerTo::Thread("telegram:42".into()),
        ..job("aaaaaaaaaac1", 0)
    };
    store.put(&task).unwrap();
    assert_eq!(store.subagents(), 1);
    let (go, wait) = std::sync::mpsc::channel::<()>();
    let wait = Mutex::new(wait);
    let driver: Arc<dyn Driver> = Arc::new(InProcess(move |_: &Firing| {
        let _ = wait.lock().unwrap().recv();
        Ok(link_connection_contract::Fired::default())
    }));
    // Given up on at once: its driver can't answer before `go`, so a
    // timeout of nothing has passed whatever the machine's load. It
    // still counts while it works.
    let caps = Caps {
        timeout: Some(Duration::ZERO),
        ..CAPS
    };
    let looked = look(&store, &driver, &caps, 10, false);
    assert_eq!(looked.fired.len(), 1);
    // Fired, its answer not back: still at work.
    assert_eq!(store.subagents(), 1);
    go.send(()).unwrap();
    link_test_kit::eventually(
        "the subagent's answer to land",
        Duration::from_secs(10),
        || store.subagents() == 0,
    );
    // Its parent is told, once.
    let told = store.jobs();
    assert_eq!(told.len(), 1, "{told:?}");
    assert_eq!(told[0].kind, Kind::Reply);
    // Its outcome, kept: given up waiting on, never sent again, and
    // failed, so what waits on it is cancelled rather than run on an
    // answer it never had.
    let ended = store.ended("aaaaaaaaaac1").expect("kept ended");
    match ended.outcome.map(|o| o.how) {
        Some(How::Failed { why }) => assert!(why.contains("no answer"), "{why}"),
        other => panic!("{other:?}"),
    }
}

/// The runner sleeps till the soonest job, but wakes as soon as one
/// is put.
#[test]
#[expect(clippy::disallowed_methods, reason = "moves onto the testing kit")]
fn the_runner_wakes_when_a_job_is_put() {
    let (_dir, store) = store("wake");
    let putting = store.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(200));
        putting.put(&job("aaaaaaaaaah1", 5)).unwrap();
    });
    let started = std::time::Instant::now();
    store.wait(None, store.changed());
    assert!(started.elapsed() < Duration::from_secs(5));
    // One put after the runner read the jobs, before it waits: it
    // wakes at once, not a minute later.
    let changed = store.changed();
    std::thread::sleep(Duration::from_millis(20));
    store.put(&job("aaaaaaaaaah2", 5)).unwrap();
    let started = std::time::Instant::now();
    store.wait(None, changed);
    assert!(started.elapsed() < Duration::from_secs(5));
}

/// The calendar wakes a runner each minute, and one may still wait on
/// a firing when the next starts: that one fires what fell due since,
/// and never moves back, nor fires again, what the first is firing.
/// What a runner cut off left is moved back by the next one alone,
/// counted as a try.
#[test]
#[expect(clippy::disallowed_methods, reason = "moves onto the testing kit")]
fn a_wake_leaves_another_runners_firing_alone() {
    const ISOLATED: &str = "LNK_TEST_SCHEDULER_WAKE";
    if std::env::var_os(ISOLATED).is_none() {
        // Other unit tests fork commands, which can briefly inherit
        // a live flock before exec closes it. Keep this runner-owner
        // test in a process whose threads don't fork unrelated work.
        let output = link_secretive::process::command(link_secretive::process::program().unwrap())
            .args([
                "--exact",
                "runner::tests::a_wake_leaves_another_runners_firing_alone",
            ])
            .env(ISOLATED, "1")
            .output()
            .unwrap();
        assert!(
            output.status.success()
                && String::from_utf8_lossy(&output.stdout).contains("1 passed;"),
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        return;
    }
    let (_dir, store) = store("wakes");
    let (go, wait) = std::sync::mpsc::channel::<()>();
    let wait = Mutex::new(wait);
    let seen = Arc::new(Mutex::new(Vec::<String>::new()));
    let kept = seen.clone();
    let driver: Arc<dyn Driver> = Arc::new(Cron(Arc::new(InProcess(move |firing: &Firing| {
        kept.lock().unwrap().push(firing.from.clone());
        if firing.from == "schedule:aaaaaaaaaam1" {
            let _ = wait.lock().unwrap().recv();
        }
        Ok(link_connection_contract::Fired::default())
    }))));
    assert!(!driver.resident());
    store.put(&job("aaaaaaaaaam1", 600)).unwrap();
    let (first_store, first_driver) = (store.clone(), driver.clone());
    let first = std::thread::spawn(move || wake(&first_store, &first_driver, &CAPS, 600));
    // The first in its driver, its firing claimed and `m1` seen.
    while seen.lock().unwrap().is_empty() {
        std::thread::sleep(Duration::from_millis(5));
    }
    store.put(&job("aaaaaaaaaam2", 660)).unwrap();
    let looked = wake(&store, &driver, &CAPS, 660).unwrap();
    assert_eq!(looked.fired, ["aaaaaaaaaam2"]);
    assert_eq!(store.firing().len(), 1, "the first's firing was moved");
    go.send(()).unwrap();
    assert_eq!(first.join().unwrap().unwrap().fired, ["aaaaaaaaaam1"]);
    assert_eq!(
        *seen.lock().unwrap(),
        ["schedule:aaaaaaaaaam1", "schedule:aaaaaaaaaam2"]
    );
    assert!(store.jobs().is_empty() && store.firing().is_empty());
    // A runner cut off as it fired: the next wake, alone, fires it
    // again.
    store.put(&job("aaaaaaaaaam3", 720)).unwrap();
    assert!(store.claim("aaaaaaaaaam3"));
    let looked = wake(&store, &driver, &CAPS, 780).unwrap();
    assert_eq!(looked.fired, ["aaaaaaaaaam3"]);
    assert!(store.jobs().is_empty() && store.firing().is_empty());
}

/// Jobs kept by another store than the folder ([`store::Memory`])
/// fire, move on, are cancelled and come back after a restart as in
/// the folder.
#[test]
fn jobs_kept_elsewhere_fire_as_in_the_folder() {
    let (dir, _) = store("memory");
    let store = Store::with(&dir, Arc::new(store::Memory::default())).unwrap();
    let (driver, seen) = recording();
    let every = Job {
        cron: Some("* * * * *".into()),
        zone: None,
        ..job("aaaaaaaaaar1", 600)
    };
    store.put(&every).unwrap();
    store.put(&job("aaaaaaaaaar2", 600)).unwrap();
    let task = Job {
        kind: Kind::Task,
        ..job("aaaaaaaaaar3", 5000)
    };
    store.put(&task).unwrap();
    assert_eq!((store.waiting(), store.subagents()), (3, 1));
    assert_eq!(store.next().unwrap(), Some(600));
    let changed = store.changed();
    let looked = look(&store, &driver, &CAPS, 600, true);
    assert_eq!(looked.fired, ["aaaaaaaaaar1", "aaaaaaaaaar2"]);
    assert_ne!(store.changed(), changed);
    assert_eq!(seen.lock().unwrap().len(), 2);
    assert_eq!(store.get("aaaaaaaaaar1").unwrap().due, 660);
    assert!(store.get("aaaaaaaaaar2").is_none());
    assert_eq!(store.sent_on(600), 2);
    assert!(store.cancel("aaaaaaaaaar1").unwrap());
    assert!(!store.cancel("aaaaaaaaaar1").unwrap());
    // Cut off as it fired: back, counted as a try.
    assert!(store.claim("aaaaaaaaaar3"));
    assert_eq!(store.subagents(), 1);
    store.recover();
    assert_eq!(store.get("aaaaaaaaaar3").unwrap().tries, 1);
    assert!(store.firing().is_empty());
    // Nothing of the jobs in the folder.
    assert!(!dir.join("schedule/jobs").join("aaaaaaaaaar3.json").exists());
}

/// Each firing of a recurring schedule is a delivery of its own, and one
/// tried again is the delivery it was: a harness that took it knows it.
#[test]
fn a_firing_tried_again_is_the_same_delivery_and_the_next_is_another() {
    use link_agent_state_protocol::schedules::{ScheduleId, ScheduledOccurrence};
    let (_dir, store) = store("deliveries");
    let every = Job {
        cron: Some("* * * * *".into()),
        zone: None,
        occurrence: Some(ScheduledOccurrence {
            schedule: ScheduleId("tool:aaaaaaaaaad1".into()),
            revision: 1,
            scheduled_at: 600,
        }),
        ..job("aaaaaaaaaad1", 600)
    };
    store.put(&every).unwrap();
    let seen: Arc<Mutex<Vec<(String, String)>>> = Arc::default();
    let kept = seen.clone();
    let driver: Arc<dyn Driver> = Arc::new(InProcess(move |firing: &Firing| {
        let mut seen = kept.lock().unwrap();
        let delivery = firing.delivery.as_ref().unwrap().as_str().to_string();
        seen.push((delivery, firing.thread.clone()));
        match seen.len() {
            1 => bail!("the model provider is unreachable"),
            _ => Ok(link_connection_contract::Fired::default()),
        }
    }));
    for _ in 0..3 {
        let due = store.jobs()[0].due;
        fire_at(Wakes::Here, &store, &driver, &CAPS, due);
    }
    let seen = seen.lock().unwrap();
    assert_eq!(seen.len(), 3);
    assert_eq!(seen[0], seen[1], "tried again, it's another delivery");
    assert_ne!(seen[1].0, seen[2].0, "the next is the same delivery");
}
