//! Jobs beside the stops of the agent they're for, in a folder of the
//! test's: what waits, what's over and what's deleted.

use std::path::Path;
use std::sync::{Arc, Mutex};

use link_connection_contract::access::Standing;
use link_connection_contract::acp::{Made, NotStarted};
use link_interactions::stops::Change;
use link_interactions::{Ingress, InputKind};

use super::*;
use crate::tests::{CAPS, EVERY_DRIVER, fire_at, job, recording};

const AGENT: &str = "mainmainmain";
const CHAT: &str = "telegram:42";

struct World {
    _root: link_test_kit::TempDir,
    store: Store,
    stops: Stops,
}

fn opened(root: &Path) -> Store {
    Store::new(&root.join("schedule"))
        .unwrap()
        .with_approvals(Some(Approvals::Folder {
            approvals: root.join("approvals"),
            agent: AGENT.into(),
        }))
}

fn world(name: &str) -> World {
    let root = link_test_kit::TempDir::new(&format!("sched-holding-{name}"));
    let stops = Stops::of(&root.join("approvals"), AGENT).unwrap();
    stops.make().unwrap();
    World {
        store: opened(&root),
        stops,
        _root: root,
    }
}

impl World {
    fn change(&self, thread: &str, change: Change) -> News {
        let by = Ingress {
            actor: link_interactions::sources::owner(),
            route: CHAT.into(),
            surface: "telegram".into(),
            input_kind: InputKind::Typed,
        };
        self.stops.change(thread, change, by).unwrap()
    }

    fn number(&self) -> Number {
        self.stops.agents().unwrap().number
    }

    /// A subagent `parent` started, made now and kept.
    fn task(&self, id: &str, parent: &str) -> Job {
        let task = Job {
            number: self.number(),
            owners: true,
            made: Some(Made {
                thread: parent.into(),
                call: "3".into(),
                job: id.into(),
            }),
            kind: Kind::Task,
            thread: format!("task-{id}"),
            answer: AnswerTo::Thread(parent.into()),
            parent: parent.strip_prefix("task-").map(str::to_string),
            ..job(id, 0)
        };
        self.store.put(&task).unwrap();
        task
    }

    fn why(&self, id: &str) -> String {
        match self
            .store
            .ended(id)
            .expect("kept ended")
            .outcome
            .unwrap()
            .how
        {
            How::Cancelled { why } | How::Failed { why } | How::Stopped { why } => why,
            How::Done { answer } => panic!("it ran: {answer}"),
        }
    }
}

/// A driver whose harness answers each firing as `said` lists in turn, and
/// then does it: what it was handed.
fn answering(said: Vec<NotStarted>) -> (Arc<dyn Driver>, Arc<Mutex<Vec<Firing>>>) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let kept = seen.clone();
    let said = Mutex::new(said.into_iter());
    let driver = InProcess(move |firing: &Firing| {
        kept.lock().unwrap().push(firing.clone());
        Ok(Fired {
            not_started: said.lock().unwrap().next(),
            ..Fired::default()
        })
    });
    (Arc::new(driver), seen)
}

/// A subagent brings its number and the call that made it, to its first firing and to one after a failure.
#[test]
fn a_subagent_brings_its_number_and_its_call() {
    let w = world("brings");
    let task = w.task("aaaaaaaaaaa1", CHAT);
    // Something changes elsewhere: its number stays the call's.
    w.change("telegram:43", Change::Stop);
    let (driver, seen) = recording();
    assert_eq!(look_at(&w.store, &driver, 10).fired, ["aaaaaaaaaaa1"]);
    let seen = seen.lock().unwrap();
    assert_eq!(seen[0].number, task.number);
    assert_eq!(seen[0].made, task.made);
    assert_eq!(seen[0].parent.as_deref(), Some(CHAT));
}

fn look_at(store: &Store, driver: &Arc<dyn Driver>, at: u64) -> Looked {
    crate::look(store, driver, &CAPS, at, true)
}

/// A stop of any conversation above a subagent, however far, ends it
/// unstarted and says so. One made after the stop starts, and so does one
/// of another chat.
#[test]
fn a_stop_above_a_subagent_ends_it_unstarted() {
    for wakes in EVERY_DRIVER {
        let w = world(&format!("above-{wakes:?}"));
        w.task("aaaaaaaaaaa1", CHAT);
        let (driver, seen) = recording();
        // The first ran, and started another, which started a third.
        assert_eq!(fire_at(wakes, &w.store, &driver, &CAPS, 10).fired.len(), 1);
        w.task("aaaaaaaaaaa2", "task-aaaaaaaaaaa1");
        w.task("aaaaaaaaaaa3", "task-aaaaaaaaaaa2");
        w.task("aaaaaaaaaaa4", "telegram:43");
        w.change(CHAT, Change::Stop);
        w.task("aaaaaaaaaaa5", CHAT);
        let looked = fire_at(wakes, &w.store, &driver, &CAPS, 20);
        assert_eq!(looked.fired, ["aaaaaaaaaaa4", "aaaaaaaaaaa5"]);
        assert_eq!(seen.lock().unwrap().len(), 3);
        for id in ["aaaaaaaaaaa2", "aaaaaaaaaaa3"] {
            assert!(!w.why(id).is_empty());
        }
        assert!(w.why("aaaaaaaaaaa2").contains(CHAT));
        assert_eq!(w.store.subagents(), 0);
    }
}

/// A subagent its harness won't start tells the conversation that asked
/// for it, once.
#[test]
fn a_subagent_ended_unstarted_tells_its_asker() {
    for wakes in EVERY_DRIVER {
        let w = world(&format!("tells-{wakes:?}"));
        w.task("aaaaaaaaaaa1", CHAT);
        let (driver, seen) = answering(vec![NotStarted::NeverMade]);
        for at in [10, u64::from(u32::MAX), u64::from(u32::MAX) + 10] {
            fire_at(wakes, &w.store, &driver, &CAPS, at);
        }
        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), 2, "{seen:?}");
        assert_eq!(seen[1].thread, CHAT);
        assert!(
            seen[1].text.contains("Your subagent never started"),
            "{seen:?}"
        );
    }
}

/// What's paused, archived or being deleted waits as it is, no failed try
/// and none of the day's messages, through a restart, and starts once
/// nothing holds it.
#[test]
fn what_is_held_waits_without_a_try() {
    for (hold, lift) in [
        (Change::Pause, Change::Resume),
        (Change::Archive, Change::Unarchive),
    ] {
        for thread in [CHAT, "task-aaaaaaaaaaa1"] {
            let w = world("held");
            w.change(thread, hold);
            let task = w.task("aaaaaaaaaaa1", CHAT);
            let (driver, seen) = recording();
            for at in [10, 1000] {
                let looked = look_at(&w.store, &driver, at);
                assert!(looked.fired.is_empty(), "{hold:?} of {thread}");
                assert_eq!(looked.held, ["aaaaaaaaaaa1"]);
                assert_eq!(looked.next, Some(at + limits().held_look_secs));
                w.store.recover();
                assert_eq!(w.store.get(&task.id), Some(task.clone()));
            }
            assert_eq!(w.store.subagents(), 1, "it still counts");
            w.change(thread, lift);
            assert_eq!(look_at(&w.store, &driver, 1001).fired, ["aaaaaaaaaaa1"]);
            assert_eq!(seen.lock().unwrap().len(), 1);
        }
    }
}

/// Lost stops hold all that isn't the owner's own since, until they
/// resume.
#[test]
fn lost_stops_hold_older_work_and_schedules() {
    let w = world("lost");
    w.change("telegram:43", Change::Stop);
    w.task("aaaaaaaaaaa1", CHAT);
    w.store.put(&job("aaaaaaaaaaa2", 5)).unwrap();
    let number = w
        ._root
        .join("approvals")
        .join(AGENT)
        .join("stops/number.json");
    std::fs::remove_file(number).unwrap();
    let (driver, _seen) = recording();
    let looked = look_at(&w.store, &driver, 10);
    assert_eq!(looked.held, ["aaaaaaaaaaa1", "aaaaaaaaaaa2"]);
    w.task("aaaaaaaaaaa3", CHAT);
    assert_eq!(look_at(&w.store, &driver, 11).fired, ["aaaaaaaaaaa3"]);
    let lost = w.stops.agents().unwrap().lost.expect("said as lost");
    w.stops.told(lost).unwrap();
    w.change(CHAT, Change::Resume);
    assert_eq!(look_at(&w.store, &driver, 12).fired.len(), 2);
}

/// Stops that can't be read hold everything: nobody knows what's stopped.
#[test]
fn stops_that_cant_be_read_hold_everything() {
    let w = world("unread");
    w.task("aaaaaaaaaaa1", CHAT);
    let approvals = w._root.join("approvals");
    std::fs::remove_dir_all(&approvals).unwrap();
    std::fs::write(&approvals, "not a folder").unwrap();
    let (driver, seen) = recording();
    let looked = look_at(&w.store, &driver, 10);
    assert_eq!(looked.held, ["aaaaaaaaaaa1"]);
    assert!(seen.lock().unwrap().is_empty());
    assert_eq!(w.store.get("aaaaaaaaaaa1").unwrap().tries, 0);
}

/// A number its agent was never given is refused alone, and the owner's
/// chat is told which job it was.
#[test]
fn a_number_never_given_is_refused_alone_and_told() {
    let w = world("not-given");
    let task = w.task("aaaaaaaaaaa1", CHAT);
    w.task("aaaaaaaaaaa2", CHAT);
    let number = Number(task.number.0 + 1_000_000);
    w.store.put(&Job { number, ..task }).unwrap();
    let (driver, seen) = recording();
    let looked = look_at(&w.store, &driver, 10);
    assert_eq!(looked.fired, ["aaaaaaaaaaa2"]);
    assert!(w.why("aaaaaaaaaaa1").contains("never given"));
    let told = w.store.jobs();
    assert_eq!(told.len(), 1);
    assert_eq!(look_at(&w.store, &driver, told[0].due).fired.len(), 1);
    let seen = seen.lock().unwrap();
    let told = seen.last().unwrap();
    assert_eq!(told.thread, CHAT);
    assert!(told.text.contains("aaaaaaaaaaa1"), "{}", told.text);
}

fn schedule(w: &World, id: &str) -> Job {
    let schedule = Job {
        number: w.number(),
        cron: Some("* * * * *".into()),
        occurrence: Some(link_agent_state_protocol::schedules::ScheduledOccurrence {
            schedule: link_agent_state_protocol::schedules::ScheduleId(format!("tool:{id}")),
            revision: 1,
            scheduled_at: 600,
        }),
        ..job(id, 600)
    };
    w.store.put(&schedule).unwrap();
    schedule
}

/// A firing takes its number as it comes due, whatever its schedule was
/// made under, and keeps it through a failure, a restart and a hold. The
/// next takes its own.
#[test]
fn a_firing_takes_its_number_as_it_comes_due_and_a_retry_keeps_it() {
    let w = world("firing");
    schedule(&w, "aaaaaaaaaaa1");
    // The chat was stopped since: a firing due later comes after that.
    w.change(CHAT, Change::Stop);
    let due = w.number();
    let (driver, seen) = recording();
    let inner = driver.clone();
    let failed = Mutex::new(false);
    let driver: Arc<dyn Driver> = Arc::new(InProcess(move |firing: &Firing| {
        let answer = inner.fire(firing);
        match std::mem::replace(&mut *failed.lock().unwrap(), true) {
            true => answer,
            false => bail!("reaching the agent's bridge: no such file"),
        }
    }));
    assert_eq!(look_at(&w.store, &driver, 600).fired.len(), 1);
    let kept = w.store.get("aaaaaaaaaaa1").unwrap();
    assert_eq!((kept.firing, kept.tries), (Some(due), 1));
    w.change("telegram:43", Change::Stop);
    w.store.recover();
    assert_eq!(look_at(&w.store, &driver, kept.due).fired.len(), 1);
    let next = w.store.get("aaaaaaaaaaa1").unwrap();
    assert_eq!((next.firing, next.tries), (None, 0));
    look_at(&w.store, &driver, next.due);
    let seen = seen.lock().unwrap();
    let numbers: Vec<Number> = seen.iter().map(|firing| firing.number).collect();
    assert_eq!(numbers, [due, due, w.number()]);
    assert_eq!(seen[0].delivery, seen[1].delivery);
    assert_ne!(seen[1].delivery, seen[2].delivery);
}

/// A schedule is paused by its own conversation, whichever one each firing
/// runs in, and keeps the time it's due for.
#[test]
fn a_schedules_pause_is_a_stop_on_its_own_conversation() {
    let w = world("paused-schedule");
    let made = schedule(&w, "aaaaaaaaaaa1");
    schedule(&w, "aaaaaaaaaaa2");
    w.change(&made.schedules_thread().unwrap(), Change::Pause);
    let (driver, seen) = recording();
    let looked = look_at(&w.store, &driver, 600);
    assert_eq!(looked.fired, ["aaaaaaaaaaa2"]);
    assert_eq!(looked.held, ["aaaaaaaaaaa1"]);
    let kept = w.store.get("aaaaaaaaaaa1").unwrap();
    assert_eq!((kept.due, kept.tries), (600, 0));
    w.change(&made.schedules_thread().unwrap(), Change::Resume);
    assert_eq!(look_at(&w.store, &driver, 601).fired, ["aaaaaaaaaaa1"]);
    let seen = seen.lock().unwrap();
    assert_eq!(seen[1].occurrence.as_ref().unwrap().scheduled_at, 600);
}

/// A harness that can't tell yet is asked again in a moment, no failed
/// try; one that holds the conversation is asked again as a held job is;
/// one that says its call never named it ends it unstarted.
#[test]
fn what_a_harness_doesnt_start_is_no_failed_try() {
    let w = world("not-started");
    w.task("aaaaaaaaaaa1", CHAT);
    let said = vec![
        NotStarted::NotYet,
        NotStarted::Held(Holds::Paused),
        NotStarted::NotYet,
    ];
    let (driver, seen) = answering(said);
    for wait in [
        limits().ask_again_secs,
        limits().held_look_secs,
        limits().ask_again_secs,
    ] {
        let due = w.store.jobs()[0].due;
        let at = due.max(now());
        assert_eq!(look_at(&w.store, &driver, at).fired.len(), 1);
        let kept = w.store.get("aaaaaaaaaaa1").expect("it waits");
        assert_eq!(kept.tries, 0);
        assert!(kept.due >= at + wait);
    }
    let due = w.store.jobs()[0].due;
    look_at(&w.store, &driver, due);
    assert!(w.store.jobs().is_empty());
    let ended = w.store.ended("aaaaaaaaaaa1").unwrap().outcome.unwrap();
    assert!(matches!(ended.how, How::Done { .. }));
    let seen = seen.lock().unwrap();
    assert!(
        seen.iter()
            .all(|firing| firing.delivery == seen[0].delivery)
    );

    for (why, says) in [
        (NotStarted::NeverMade, "nobody heard of it"),
        (NotStarted::Held(Holds::Stopped), "stopped"),
    ] {
        w.task("aaaaaaaaaaa2", CHAT);
        let (driver, _seen) = answering(vec![why]);
        look_at(&w.store, &driver, 10);
        assert!(w.why("aaaaaaaaaaa2").contains(says));
    }
}

/// A schedule its harness doesn't start yet spends one of the day's
/// messages once, when it starts.
#[test]
fn what_never_started_spends_none_of_the_days_messages() {
    let w = world("count");
    let at = now();
    w.store.put(&job("aaaaaaaaaaa1", at)).unwrap();
    let (driver, _seen) = answering(vec![NotStarted::NotYet]);
    look_at(&w.store, &driver, at);
    assert_eq!(w.store.sent_on(at), 0);
    let due = w.store.get("aaaaaaaaaaa1").unwrap().due;
    look_at(&w.store, &driver, due);
    assert_eq!(w.store.sent_on(due), 1);
}

/// A deleted conversation's jobs end with it, with all they started, and
/// so do those of one whose log was erased before the runner looked. What
/// was made there since stays, and other conversations' do.
#[test]
fn a_deleted_conversations_jobs_end_with_it() {
    for erased in [false, true] {
        let w = world(&format!("deleted-{erased}"));
        w.task("aaaaaaaaaaa1", CHAT);
        let (driver, seen) = recording();
        look_at(&w.store, &driver, 10);
        w.task("aaaaaaaaaaa2", "task-aaaaaaaaaaa1");
        schedule(&w, "aaaaaaaaaaa3");
        w.task("aaaaaaaaaaa4", "telegram:43");
        w.change("task-aaaaaaaaaaa1", Change::Pause);
        let news = w.change(CHAT, Change::Delete);
        if erased {
            w.stops.deleted(CHAT, news.deleting.unwrap()).unwrap();
        }
        schedule(&w, "aaaaaaaaaaa5");
        let looked = look_at(&w.store, &driver, 20);
        assert_eq!(looked.fired, ["aaaaaaaaaaa4"]);
        let left: Vec<String> = w.store.jobs().into_iter().map(|job| job.id).collect();
        assert_eq!(left, ["aaaaaaaaaaa5"]);
        for id in ["aaaaaaaaaaa1", "aaaaaaaaaaa2"] {
            assert!(w.store.ended(id).is_none(), "{id} is still listed");
        }
        assert_eq!(seen.lock().unwrap().len(), 2);
    }
}

/// A job made for work already stopped is refused as it's made, and one
/// that's only paused is kept.
#[test]
fn work_already_stopped_makes_no_job() {
    let w = world("making");
    let task = w.task("aaaaaaaaaaa1", CHAT);
    w.change(CHAT, Change::Pause);
    ensure_not_over(&w.store, &task).unwrap();
    w.change(CHAT, Change::Stop);
    let refused = ensure_not_over(&w.store, &task).unwrap_err();
    assert!(refused.to_string().contains(CHAT), "{refused:#}");
}

/// A runner stopped between the two writes that end a firing neither
/// loses the job nor fires it again: a schedule waits for its next time,
/// and a subagent stays ended, what it left waiting cancelled if it
/// failed.
/// An `@every` schedule keeps its phase: its next time is counted from
/// when it was due, however late it fired.
#[test]
fn an_interval_keeps_its_phase_however_late_it_fires() {
    let w = world("phase");
    let every = Job {
        cron: Some("@every 7m".into()),
        due: 1000,
        ..schedule(&w, "aaaaaaaaaaa1")
    };
    assert_eq!(every.moved_on(1030).unwrap().unwrap().due, 1420);
    assert_eq!(every.moved_on(1900).unwrap().unwrap().due, 2260);
}

#[test]
fn a_crash_between_two_writes_fires_nothing_twice() {
    let w = world("crash");
    let every = schedule(&w, "aaaaaaaaaaa1");
    let failed = w.task("aaaaaaaaaaa2", CHAT);
    w.task("aaaaaaaaaaa3", "task-aaaaaaaaaaa2");
    let jobs = store::Stored::file(w.store.dir()).unwrap();
    for job in [&every, &failed] {
        assert!(jobs.shift(&job.id, Place::Waiting, Place::Firing));
        assert!(jobs.shift(&job.id, Place::Firing, Place::Ending));
    }
    // Written as each is left, the last removal not made.
    let moved = every.moved_on(600).unwrap().unwrap();
    jobs.put(&moved).unwrap();
    let outcome = Some(Outcome {
        at: now(),
        how: How::Failed {
            why: "the model provider is unreachable".into(),
        },
    });
    jobs.put_ended(&Job { outcome, ..failed }).unwrap();

    let store = opened(&w._root);
    store.recover();
    assert_eq!(store.jobs(), [moved]);
    assert!(store.firing().is_empty());
    assert!(store.ended("aaaaaaaaaaa3").is_some(), "it still waited");
}

/// A cancel cut off before it's kept leaves its job to run, since nobody
/// was told it was cancelled. One cut off once it's kept is finished, and
/// takes what the job started with it.
#[test]
fn a_cancel_cut_off_is_finished_or_never_was() {
    let w = world("cancel-crash");
    let task = w.task("aaaaaaaaaaa1", CHAT);
    w.task("aaaaaaaaaaa2", "task-aaaaaaaaaaa1");
    let jobs = store::Stored::file(w.store.dir()).unwrap();
    assert!(jobs.shift(&task.id, Place::Waiting, Place::Ending));
    w.store.recover();
    assert_eq!(w.store.jobs().len(), 2);

    assert!(jobs.shift(&task.id, Place::Waiting, Place::Ending));
    let how = How::Cancelled {
        why: "cancelled".into(),
    };
    let outcome = Some(Outcome { at: now(), how });
    jobs.put_ended(&Job { outcome, ..task }).unwrap();
    w.store.recover();
    assert!(w.store.jobs().is_empty() && w.store.firing().is_empty());
    assert!(w.store.ended("aaaaaaaaaaa2").is_some());
}

/// The subagents above one still waiting are kept, however many ended
/// since, so its owner's stop of the first still reaches it.
#[test]
fn what_is_above_a_waiting_job_is_kept() {
    let w = world("prune");
    let first = w.task("aaaaaaaaaaa1", CHAT);
    assert!(w.store.cancel(&first.id).unwrap());
    w.task("aaaaaaaaaaa2", "task-aaaaaaaaaaa1");
    let forgotten = now() + limits().ended_keep_secs + 1;
    w.store.prune(forgotten);
    assert!(w.store.ended(&first.id).is_some());
    assert!(w.store.cancel("aaaaaaaaaaa2").unwrap());
    w.store.prune(forgotten);
    assert!(w.store.ended(&first.id).is_none());
}

/// A member's subagent at work as its chat's share ends is stopped as its
/// owner stops one, and its job ends with it. The owner's goes on.
#[test]
fn a_subagent_at_work_is_stopped_as_its_chats_share_ends() {
    let w = world("unshared");
    for (id, standing) in [
        ("aaaaaaaaaaa1", Standing::Member),
        ("aaaaaaaaaaa2", Standing::Owner),
    ] {
        let task = Job {
            standing,
            origin: Some(CHAT.into()),
            ..w.task(id, CHAT)
        };
        w.store.put(&task).unwrap();
        assert!(w.store.claim(id));
    }
    let gone = crate::chats::unshare(&w.store, CHAT).unwrap();
    assert_eq!(gone, ["aaaaaaaaaaa1"]);
    assert_eq!(w.why("aaaaaaaaaaa1"), "its chat isn't shared any more");
    assert_eq!(w.store.firing().len(), 1);
    for (id, stopped) in [("aaaaaaaaaaa1", true), ("aaaaaaaaaaa2", false)] {
        let news = w.stops.news(&format!("task-{id}")).unwrap();
        assert_eq!(news.stopped != Number::default(), stopped, "{id}");
    }
}

/// What a member's subagent scheduled ends with its chat's share, even
/// once nothing is kept of the subagent.
#[test]
fn a_forgotten_subagents_schedule_ends_with_its_chats_share() {
    let w = world("forgotten");
    let made = Job {
        thread: "schedule-aaaaaaaaaaa4".into(),
        origin: Some("slack:C0TEAM.7".into()),
        standing: Standing::Member,
        ..schedule(&w, "aaaaaaaaaaa4")
    };
    w.store.put(&made).unwrap();
    let ended = crate::chats::unshare(&w.store, "slack:C0TEAM").unwrap();
    assert_eq!(ended, ["aaaaaaaaaaa4"]);
    assert!(w.store.jobs().is_empty() && w.store.ended("aaaaaaaaaaa4").is_none());
}
