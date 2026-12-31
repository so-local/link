use super::*;
use std::sync::{Arc, Mutex};

use crate::tests::{CAPS, EVERY_DRIVER, fire_at, job, recording, store};
use link_agent_state_protocol::schedules::WhenEvery;
use link_agent_state_protocol::schedules::{Origin, ScheduleId};

fn definition(id: &str, when: When) -> Schedule {
    Schedule {
        id: ScheduleId(id.into()),
        name: "Morning inbox".into(),
        when,
        message: "Summarise new client mail.".into(),
        to: Destination::Thread(DestinationThread {
            thread: "telegram:-42.7".into(),
        }),
        enabled: true,
        revision: 1,
        origin: Some(Origin {
            adapter: "openclaw".into(),
            job: id.into(),
        }),
    }
}

#[test]
fn imported_occurrences_fire_once_per_due_instant_on_every_driver_and_restart() {
    for wakes in EVERY_DRIVER {
        let (_dir, store) = store("portable-fire");
        let definitions = vec![definition(
            "inbox",
            When::Every(WhenEvery {
                seconds: 600,
                anchor: 617,
            }),
        )];
        install(&store, &definitions, 600).unwrap();
        install(&store, &definitions, 601).unwrap();
        assert_eq!(store.waiting(), 1);
        assert_eq!(store.jobs()[0].due, 617);
        let (driver, seen) = recording();
        assert!(fire_at(wakes, &store, &driver, &CAPS, 616).fired.is_empty());
        assert_eq!(fire_at(wakes, &store, &driver, &CAPS, 617).fired.len(), 1);
        assert!(fire_at(wakes, &store, &driver, &CAPS, 617).fired.is_empty());
        install(&store, &definitions, 618).unwrap();
        assert_eq!(store.jobs()[0].due, 1217);
        assert_eq!(fire_at(wakes, &store, &driver, &CAPS, 1217).fired.len(), 1);
        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), 2);
        assert!(seen[0].thread.starts_with("schedule-"));
        assert_ne!(seen[0].thread, seen[1].thread);
        assert_eq!(
            seen[0].answer,
            link_connection_contract::AnswerTo::OwnerThread("telegram:-42.7".into())
        );
        assert!(seen[0].from.starts_with("schedule:"));
        assert_eq!(seen[0].occurrence.as_ref().unwrap().scheduled_at, 617);
        assert_eq!(seen[1].occurrence.as_ref().unwrap().scheduled_at, 1217);
        assert_ne!(seen[0].occurrence, seen[1].occurrence);
    }
}

/// A schedule in no chat is its agent's own: each firing starts a chat of
/// the owner's, which a chat list shows, and a retry goes on in it.
#[test]
fn a_schedule_in_no_chat_starts_a_new_chat_each_time() {
    use link_connection_contract::{AnswerTo, COMMAND_LINE, check_chat};
    let every = When::Every(WhenEvery {
        seconds: 600,
        anchor: 617,
    });
    let owners = |connection: Option<&str>| Schedule {
        to: Destination::Owner(DestinationOwner {
            connection: connection.map(str::to_string),
        }),
        ..definition("inbox", every.clone())
    };
    let (_dir, store) = store("portable-chat");
    install(&store, &[owners(None)], 600).unwrap();
    let asked = Arc::new(Mutex::new(Vec::<link_connection_contract::Firing>::new()));
    let kept = asked.clone();
    let driver: Arc<dyn crate::Driver> = Arc::new(crate::drivers::InProcess(
        move |firing: &link_connection_contract::Firing| {
            let mut asked = kept.lock().unwrap();
            asked.push(firing.clone());
            anyhow::ensure!(asked.len() > 1, "reaching the agent's bridge: no such file");
            Ok(link_connection_contract::Fired::default())
        },
    ));
    for _ in 0..3 {
        let due = store.jobs()[0].due;
        fire_at(crate::tests::Wakes::Here, &store, &driver, &CAPS, due);
    }
    let asked = asked.lock().unwrap();
    let threads: Vec<&str> = asked.iter().map(|f| f.thread.as_str()).collect();
    assert_eq!(threads.len(), 3, "{threads:?}");
    for firing in asked.iter() {
        check_chat(&firing.thread).unwrap();
        assert_eq!(firing.answer, AnswerTo::Connection(COMMAND_LINE.into()));
    }
    assert_eq!(threads[0], threads[1], "a retry");
    assert_ne!(threads[1], threads[2], "the next firing");

    // One for a service's chat answers there, and starts none.
    let (_dir, store) = crate::tests::store("portable-chat-named");
    install(&store, &[owners(Some("telegram"))], 600).unwrap();
    assert!(store.jobs()[0].firing().thread.starts_with("schedule-"));
}

#[test]
fn failed_delivery_retries_the_same_occurrence_instead_of_changing_authority() {
    let (_dir, store) = store("portable-retry");
    let definitions = vec![definition(
        "inbox",
        When::Every(WhenEvery {
            seconds: 600,
            anchor: 617,
        }),
    )];
    install(&store, &definitions, 600).unwrap();
    let (driver, asked) = crate::tests::failing(1);
    fire_at(crate::tests::Wakes::Here, &store, &driver, &CAPS, 617);
    let job = store.jobs()[0].clone();
    assert_eq!(job.tries, 1);
    assert_eq!(job.portable.as_ref().unwrap().occurrence.scheduled_at, 617);
    fire_at(crate::tests::Wakes::Here, &store, &driver, &CAPS, job.due);
    assert_eq!(*asked.lock().unwrap(), 2);
}

#[test]
fn a_completed_or_cancelled_import_is_not_recreated_on_another_start() {
    let (_dir, store) = store("portable-once");
    let definitions = vec![definition("once", When::At(WhenAt { at: 617 }))];
    install(&store, &definitions, 600).unwrap();
    let (driver, _) = recording();
    fire_at(crate::tests::Wakes::Here, &store, &driver, &CAPS, 617);
    install(&store, &definitions, 618).unwrap();
    assert!(store.jobs().is_empty());
    let mut later = definitions.clone();
    later[0].revision += 1;
    later[0].when = When::At(WhenAt { at: 900 });
    install(&store, &later, 700).unwrap();
    let id = store.jobs()[0].id.clone();
    store.cancel(&id).unwrap();
    install(&store, &later, 701).unwrap();
    assert!(store.jobs().is_empty());
}

#[test]
fn pending_activation_does_not_fire_and_a_retry_recovers_it() {
    let (_dir, store) = store("portable-pending");
    let definition = definition(
        "inbox",
        When::Every(WhenEvery {
            seconds: 600,
            anchor: 617,
        }),
    );
    install(&store, std::slice::from_ref(&definition), 600).unwrap();
    let job = store.jobs()[0].clone();
    let pending = Activation {
        definition: definition.clone(),
        ready: false,
    };
    link_files::write_private(
        &path(&store, &job.id),
        &link_files::saved::print_json(&pending).unwrap(),
    )
    .unwrap();
    let (driver, seen) = recording();
    assert!(
        fire_at(crate::tests::Wakes::Here, &store, &driver, &CAPS, 617)
            .fired
            .is_empty()
    );
    install(&store, &[definition], 600).unwrap();
    assert_eq!(
        fire_at(crate::tests::Wakes::Here, &store, &driver, &CAPS, 617)
            .fired
            .len(),
        1
    );
    assert_eq!(seen.lock().unwrap().len(), 1);
}

#[test]
fn invalid_revision_or_corrupt_activation_fails_without_overwriting_jobs() {
    let (_dir, store) = store("portable-invalid");
    let definition = definition(
        "inbox",
        When::Every(WhenEvery {
            seconds: 600,
            anchor: 617,
        }),
    );
    install(&store, std::slice::from_ref(&definition), 600).unwrap();
    let jobs = store.jobs();
    let mut changed = definition.clone();
    changed.message = "a changed message".into();
    assert!(install(&store, &[changed], 600).is_err());
    assert_eq!(store.jobs(), jobs);
    std::fs::write(path(&store, &jobs[0].id), b"{broken").unwrap();
    assert!(install(&store, &[definition], 600).is_err());
    let (driver, seen) = recording();
    fire_at(crate::tests::Wakes::Here, &store, &driver, &CAPS, 617);
    assert!(seen.lock().unwrap().is_empty());
}

#[test]
fn deleting_a_definition_cancels_only_its_projected_jobs() {
    let (_dir, store) = store("portable-delete");
    install(
        &store,
        &[definition(
            "inbox",
            When::Every(WhenEvery {
                seconds: 600,
                anchor: 617,
            }),
        )],
        600,
    )
    .unwrap();
    store.put(&job("aaaaaaaaaaxx", 700)).unwrap();
    install(&store, &[], 600).unwrap();
    assert_eq!(store.jobs().len(), 1);
    assert!(store.jobs()[0].portable.is_none());
}

/// Moved with its activations, an agent's finished and cancelled schedules
/// stay so where it lands.
#[test]
fn a_schedule_over_before_a_move_stays_over_after_it() {
    use link_scheduler_tool_contract::definitions::{activations, put_activations};
    let (_dir, here) = store("portable-here");
    let every = WhenEvery {
        seconds: 600,
        anchor: 617,
    };
    let definitions = [
        definition("once", When::At(WhenAt { at: 617 })),
        definition("cancelled", When::Every(every.clone())),
        definition("on", When::Every(every)),
    ];
    install(&here, &definitions, 600).unwrap();
    here.cancel(&job_id(&definitions[1].id)).unwrap();
    let (driver, _) = recording();
    fire_at(crate::tests::Wakes::Here, &here, &driver, &CAPS, 617);
    let (_dir, there) = store("portable-there");
    for job in here.jobs() {
        there.put(&job).unwrap();
    }
    put_activations(there.dir(), &activations(here.dir()).unwrap()).unwrap();
    install(&there, &definitions, 700).unwrap();
    let on = job_id(&definitions[2].id);
    let waiting: Vec<String> = there.jobs().into_iter().map(|job| job.id).collect();
    assert_eq!(waiting, [on]);
}

/// A recurring firing due while its agent moves runs once where it lands,
/// as the same delivery: whether nothing took it meanwhile, its agent was
/// paused as it was tried, or it was cut off as its runner stopped.
#[test]
fn a_recurring_firing_due_during_a_move_runs_once_where_it_lands() {
    use link_scheduler_tool_contract::definitions::{activations, put_activations};
    for during in ["untaken", "paused", "cut off"] {
        let (_dir, here) = store(&format!("due-here-{}", during.len()));
        let every = WhenEvery {
            seconds: 600,
            anchor: 617,
        };
        let definitions = [definition("inbox", When::Every(every))];
        install(&here, &definitions, 600).unwrap();
        let id = job_id(&definitions[0].id);
        let tried: Arc<Mutex<Vec<String>>> = Arc::default();
        let kept = tried.clone();
        let paused: Arc<dyn crate::Driver> = Arc::new(crate::InProcess(
            move |firing: &link_connection_contract::Firing| {
                let delivery = firing.delivery.as_ref().unwrap().as_str().to_string();
                kept.lock().unwrap().push(delivery);
                anyhow::bail!("the agent is paused")
            },
        ));
        match during {
            "paused" => {
                fire_at(crate::tests::Wakes::Here, &here, &paused, &CAPS, 617);
            }
            "cut off" => assert!(here.claim(&id)),
            _ => {}
        }
        // Its jobs whole, as a move carries them, whatever their place.
        let (_dir, there) = store(&format!("due-there-{}", during.len()));
        for job in here.jobs() {
            there.put(&job).unwrap();
        }
        for job in here.firing() {
            there.put(&job).unwrap();
            assert!(there.claim(&job.id));
        }
        put_activations(there.dir(), &activations(here.dir()).unwrap()).unwrap();
        drop(there.runner().unwrap());
        install(&there, &definitions, 700).unwrap();
        let (driver, seen) = recording();
        // Any wait it was left with is over, and its next time isn't here.
        let due = there.get(&id).unwrap().due.max(700);
        for at in [due, 1216] {
            fire_at(crate::tests::Wakes::Here, &there, &driver, &CAPS, at);
        }
        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), 1, "{during}");
        assert_eq!(seen[0].occurrence.as_ref().unwrap().scheduled_at, 617);
        for tried in tried.lock().unwrap().iter() {
            assert_eq!(seen[0].delivery.as_ref().unwrap().as_str(), tried);
        }
    }
}

fn zoned(id: &str, zone: &str) -> Schedule {
    definition(
        id,
        When::Cron(link_agent_state_protocol::schedules::WhenCron {
            cron: "0 9 * * *".into(),
            zone: zone.into(),
        }),
    )
}

/// A schedule whose zone this machine lacks waits alone: the agent's
/// others are taken up, and fire.
#[test]
fn a_zone_unknown_here_holds_back_only_its_own_schedule() {
    let (_dir, store) = store("portable-zone");
    let inbox = definition("inbox", When::At(WhenAt { at: 617 }));
    let definitions = [zoned("lost", "Mars/Olympus"), inbox.clone()];
    install(&store, &definitions, 600).unwrap();
    let (driver, seen) = recording();
    let looked = fire_at(crate::tests::Wakes::Here, &store, &driver, &CAPS, 617);
    assert_eq!(looked.fired, [job_id(&inbox.id)]);
    assert_eq!(seen.lock().unwrap().len(), 1);
    // Kept, for when its zone is there, and never fired meanwhile.
    let lost = store.get(&job_id(&definitions[0].id)).unwrap();
    let looked = fire_at(crate::tests::Wakes::Here, &store, &driver, &CAPS, lost.due);
    assert!(looked.fired.is_empty());
    assert!(store.get(&lost.id).unwrap().due > lost.due);
}

/// Once its zone is there, a schedule goes to its next real time: the
/// look that finds it isn't one of its times, so nothing fires at it.
#[test]
fn a_zone_that_came_back_fires_at_its_next_real_time() {
    let (_dir, store) = store("portable-zone-back");
    let at = 1_700_000_000;
    // What a machine without the zone left waiting.
    install(&store, &[zoned("inbox", "Mars/Olympus")], at).unwrap();
    let mut job = store.jobs().remove(0);
    let known = zoned("inbox", "Europe/Paris");
    job.portable.as_mut().unwrap().definition = known.clone();
    link_files::write_private(
        &path(&store, &job.id),
        &link_files::saved::print_json(&Activation {
            definition: known.clone(),
            ready: true,
        })
        .unwrap(),
    )
    .unwrap();
    store.put(&job).unwrap();
    let (driver, _) = recording();
    let real = next(&known.when, job.due).unwrap().unwrap();
    for late_runs in [true, false] {
        let caps = crate::Caps { late_runs, ..CAPS };
        store.put(&job).unwrap();
        let looked = fire_at(crate::tests::Wakes::Here, &store, &driver, &caps, job.due);
        assert!(
            looked.fired.is_empty(),
            "late {late_runs}: it fired at the look"
        );
        assert_eq!(store.get(&job.id).unwrap().due, real);
        let looked = fire_at(crate::tests::Wakes::Here, &store, &driver, &caps, real);
        assert_eq!(looked.fired.len(), 1);
    }
}

/// A schedule changed while it fires waits for that firing, and the
/// others are taken up at once.
#[test]
fn a_change_to_one_being_fired_defers_it_alone() {
    let (_dir, store) = store("portable-firing");
    let mut definitions = vec![
        definition("slow", When::At(WhenAt { at: 617 })),
        definition("other", When::At(WhenAt { at: 900 })),
    ];
    definitions[1].name = "Other".into();
    install(&store, &definitions, 600).unwrap();
    let slow = job_id(&definitions[0].id);
    assert!(store.claim(&slow));
    for definition in &mut definitions {
        definition.revision += 1;
        definition.when = When::At(WhenAt { at: 1200 });
    }
    install(&store, &definitions, 700).unwrap();
    assert_eq!(store.get(&job_id(&definitions[1].id)).unwrap().due, 1200);
    assert!(store.get(&slow).is_none());
    store.settle(&slow, None).unwrap();
    install(&store, &definitions, 701).unwrap();
    assert_eq!(store.get(&slow).unwrap().due, 1200);
}

/// Schedules taken up as an agent lands on a machine whose runner is given
/// no definitions: each new one's job fires there with no record of it,
/// one that's over stays over, a message set for later is as it came, and
/// taking them up again changes nothing.
#[test]
fn schedules_taken_up_before_landing_fire_where_no_definitions_are_given() {
    let every = |id: &str| {
        definition(
            id,
            When::Every(WhenEvery {
                seconds: 600,
                anchor: 617,
            }),
        )
    };
    let over = definition("once", When::At(WhenAt { at: 500 }));
    let definitions = [every("inbox"), over.clone()];
    let later = job("later", 9_000);
    let later = crate::store::kept(&later).unwrap();
    let unread = link_store_contract::store::Job {
        id: "odd".into(),
        spec: serde_json::json!({"kind": "of another time"}),
        due: 1,
    };
    let carried = Carried {
        jobs: [later.clone(), unread.clone()]
            .into_iter()
            .map(|job| ((Place::Waiting, job.id.clone()), job))
            .collect(),
        activations: vec![Activation {
            definition: over.clone(),
            ready: true,
        }],
    };
    let landed = taken_up(carried, &definitions, 600).unwrap();
    assert_eq!(landed.jobs[&(Place::Waiting, "later".into())], later);
    assert_eq!(landed.jobs[&(Place::Waiting, "odd".into())], unread);
    let id = job_id(&definitions[0].id);
    assert_eq!(landed.jobs[&(Place::Waiting, id.clone())].due, 617);
    assert_eq!(landed.jobs.len(), 3, "{:?}", landed.jobs);
    assert_eq!(landed.activations.len(), 2);
    assert!(landed.activations.iter().all(|a| a.ready));
    assert_eq!(taken_up(landed.clone(), &definitions, 610).unwrap(), landed);

    for elsewhere in [false, true] {
        let (_dir, there) = store(&format!("landed-{elsewhere}"));
        let there = match elsewhere {
            true => there.taken_up_elsewhere(),
            false => there,
        };
        let job = landed.jobs[&(Place::Waiting, id.clone())].spec.clone();
        there.put(&serde_json::from_value(job).unwrap()).unwrap();
        let (driver, seen) = recording();
        fire_at(crate::tests::Wakes::Here, &there, &driver, &CAPS, 617);
        assert_eq!(seen.lock().unwrap().len(), usize::from(elsewhere));
    }
}

/// A job cut off as it fired, of a schedule that has changed since, is made
/// again as the schedule says now.
#[test]
fn a_changed_schedule_cut_off_as_it_fired_is_taken_up() {
    let was = definition(
        "inbox",
        When::Every(WhenEvery {
            seconds: 600,
            anchor: 617,
        }),
    );
    let mut landed = taken_up(Carried::default(), std::slice::from_ref(&was), 600).unwrap();
    let id = job_id(&was.id);
    let firing = landed.jobs.remove(&(Place::Waiting, id.clone())).unwrap();
    landed.jobs.insert((Place::Firing, id.clone()), firing);
    let now = Schedule {
        message: "Only the urgent mail.".into(),
        revision: 2,
        ..was
    };
    let landed = taken_up(landed, &[now], 700).unwrap();
    let job = &landed.jobs[&(Place::Waiting, id)];
    assert_eq!(job.spec["text"], "Only the urgent mail.");
}
