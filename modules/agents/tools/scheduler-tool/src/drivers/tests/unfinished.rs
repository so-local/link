//! What an asker is told of a teammate that didn't finish its answer.

use super::*;

/// A teammate whose harness failed the message, and asked again says it had
/// it before: the asker is told what failed it.
#[test]
fn an_asker_is_told_the_failure_a_retry_hides() {
    use link_sandbox_binding::{Failure, Why};
    for refused in [false, true] {
        let (_dir, store) = store(&format!("told-first-{refused}"));
        let tries = Arc::new(Mutex::new(0));
        let answer = move || {
            let mut tries = tries.lock().unwrap();
            *tries += 1;
            match (*tries, refused) {
                (1, _) => Err(Failure::new(Why::Failed, "its key was refused").into()),
                (_, false) => Ok(Fired {
                    repeated: true,
                    ..Fired::default()
                }),
                (_, true) => Err(Failure::new(Why::Refused, "it took this before").into()),
            }
        };
        let driver: Arc<dyn Driver> = Arc::new(Pair(
            |_: &Firing| bail!("nothing of its own"),
            move |_: &str, _: &Firing| answer(),
        ));
        store.put(&sent("aaaaaaaaaak6")).unwrap();
        while let Some(kept) = store.get("aaaaaaaaaak6") {
            fire_at(EVERY_DRIVER[0], &store, &driver, &CAPS, kept.due);
        }
        let ended = store.ended("aaaaaaaaaak6").unwrap().outcome.unwrap().how;
        let why = "its key was refused".to_string();
        assert_eq!(ended, How::Failed { why });
        told_once(&store, &format!("agent:{WRITER}"), "its key was refused");
    }
}

/// A message failed, then held by a stop that isn't for good, then had
/// before: its harness never took it up again, so the failure is told.
#[test]
fn a_failure_is_told_past_a_hold() {
    use link_connection_contract::acp::NotStarted;
    use link_interactions::stops::Holds;
    use link_sandbox_binding::{Failure, Why};
    let (_dir, store) = store("told-held");
    let tries = Arc::new(Mutex::new(0));
    let driver: Arc<dyn Driver> = Arc::new(Pair(
        |_: &Firing| bail!("nothing of its own"),
        move |_: &str, _: &Firing| {
            let mut tries = tries.lock().unwrap();
            *tries += 1;
            match *tries {
                1 => Err(Failure::new(Why::Failed, "its key was refused").into()),
                2 => Ok(Fired {
                    not_started: Some(NotStarted::Held(Holds::Paused)),
                    ..Fired::default()
                }),
                _ => Ok(Fired {
                    repeated: true,
                    ..Fired::default()
                }),
            }
        },
    ));
    store.put(&sent("aaaaaaaaaal2")).unwrap();
    while let Some(kept) = store.get("aaaaaaaaaal2") {
        fire_at(EVERY_DRIVER[0], &store, &driver, &CAPS, kept.due);
    }
    let ended = store.ended("aaaaaaaaaal2").unwrap().outcome.unwrap().how;
    let why = "its key was refused".to_string();
    assert_eq!(ended, How::Failed { why });
}

/// A retry that's taken, and answers nothing as it joined a running turn or
/// had nothing to say, isn't the failure before it.
#[test]
fn a_retry_with_nothing_to_say_is_no_failure() {
    use link_sandbox_binding::{Failure, Why};
    let gave_up = Arc::new(Mutex::new(0));
    let tries = Arc::new(Mutex::new(0));
    let answer = move || {
        let mut tries = tries.lock().unwrap();
        *tries += 1;
        match *tries % 2 {
            1 => Err(Failure::new(Why::Failed, "its harness is starting").into()),
            _ => Ok(Fired::default()),
        }
    };
    let (_dir, store) = store("told-retried");
    let driver: Arc<dyn Driver> = Arc::new(Counting {
        answer,
        gave_up: gave_up.clone(),
    });
    let schedule = Job {
        kind: Kind::Schedule,
        to: None,
        ..sent("aaaaaaaaaak8")
    };
    for job in [sent("aaaaaaaaaak9"), schedule] {
        store.put(&job).unwrap();
        while let Some(kept) = store.get(&job.id) {
            fire_at(EVERY_DRIVER[0], &store, &driver, &CAPS, kept.due);
        }
    }
    let ended = store.ended("aaaaaaaaaak9").unwrap().outcome.unwrap().how;
    assert_eq!(ended, How::done(""));
    assert_eq!(*gave_up.lock().unwrap(), 0);
}

/// Fires as `answer` says, and counts the schedules given up on.
struct Counting<A> {
    answer: A,
    gave_up: Arc<Mutex<usize>>,
}

impl<A: Fn() -> anyhow::Result<Fired> + Send + Sync> Driver for Counting<A> {
    fn fire(&self, _firing: &Firing) -> anyhow::Result<Fired> {
        (self.answer)()
    }

    fn fire_to(&self, _agent: &str, _firing: &Firing) -> anyhow::Result<Fired> {
        (self.answer)()
    }

    fn give_up(&self, _given: &GivenUp) -> anyhow::Result<()> {
        *self.gave_up.lock().unwrap() += 1;
        Ok(())
    }
}

/// A teammate stopped before it finished: its asker is told that, after
/// what it said until then.
#[test]
fn an_asker_is_told_its_teammate_was_stopped() {
    for (said, starts) in [("", WRITER), ("Half a draft.", "Half a draft.")] {
        let (_dir, store) = store(&format!("told-stopped-{}", said.len()));
        let driver: Arc<dyn Driver> = Arc::new(Pair(
            |_: &Firing| Ok(Fired::default()),
            move |_: &str, _: &Firing| {
                Ok(Fired {
                    answer: said.into(),
                    stopped: true,
                    ..Fired::default()
                })
            },
        ));
        store.put(&sent("aaaaaaaaaak7")).unwrap();
        fire_at(EVERY_DRIVER[0], &store, &driver, &CAPS, 5);
        let ended = store.ended("aaaaaaaaaak7").unwrap().outcome.unwrap().how;
        assert!(matches!(ended, How::Stopped { .. }), "{ended:?}");
        let waits = Job {
            after: vec!["aaaaaaaaaak7".into()],
            ..sent("aaaaaaaaaal1")
        };
        let crate::Dependencies::Broken(why) = store.dependencies(&waits) else {
            panic!("it waits on half an answer");
        };
        assert!(why.ends_with("was stopped"), "{why}");
        let told = store.jobs()[0].text.clone();
        assert!(told.starts_with(starts), "{told}");
        told_once(
            &store,
            &format!("agent:{WRITER}"),
            "stopped before it finished",
        );
    }
}
