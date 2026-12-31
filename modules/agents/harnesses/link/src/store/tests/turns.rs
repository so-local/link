//! A turn's lease: never swapped, and taken once when it lapses.

use super::*;

/// Optional interruption marks are absent during ordinary turns. Real
/// removal failures still reach stderr and leave the conflicting data.
#[test]
fn optional_interrupt_marks_are_quiet_and_other_errors_are_reported() {
    const FIXTURE: &str = "LNK_TEST_TURN_REMOVAL_FIXTURE";
    if let Ok(scenario) = std::env::var(FIXTURE) {
        let root = link_test_kit::TempDir::new("turn-marks");
        let main = Agent::new("main").unwrap();
        let thread = Thread::new("telegram:42").unwrap();
        let mut agents = Agents::default();
        agents.add(
            main.clone(),
            root.join("harness"),
            Folder {
                home: root.join("files"),
                agent: root.join("own"),
                data: root.join("data"),
            },
        );
        let store = Files::new(agents);
        assert_eq!(
            store.take_turn(&main, &thread, "first").unwrap(),
            Took::Took
        );
        let path = root.join("data/chats/telegram-42");
        let folder = Held::root(&path, false).unwrap().unwrap();
        if scenario == "blocked" {
            std::fs::create_dir(path.join(INTERRUPT)).unwrap();
            store.end_turn(&main, &thread, "first").unwrap();
            assert!(path.join(INTERRUPT).is_dir());
        } else {
            store.end_turn(&main, &thread, "first").unwrap();
            store.clear_interrupt(&main, &thread, Some(&folder));
            let crashed = Lease {
                holder: "crashed".into(),
                thread: thread.name().into(),
                started: 1,
                renewed: 1,
            };
            folder
                .write(TURN, &serde_json::to_vec(&crashed).unwrap())
                .unwrap();
            assert_eq!(
                store.take_turn(&main, &thread, "next").unwrap(),
                Took::Lapsed
            );
            store.end_turn(&main, &thread, "next").unwrap();
            folder.write(INTERRUPT, b"stop").unwrap();
            store.clear_interrupt(&main, &thread, Some(&folder));
            assert!(!path.join(INTERRUPT).exists());
        }
        return;
    }
    for scenario in ["quiet", "blocked"] {
        let home = link_test_kit::TempDir::new("turn-output");
        let log = home.join("fixture.log");
        let thread = std::thread::current();
        let test = thread.name().expect("libtest names its test thread");
        let mut command = link_test_kit::process::rerun(test, &home, &log).unwrap();
        command.env(FIXTURE, scenario);
        let child = link_test_kit::ChildGroup::spawn(&mut command).unwrap();
        let status = link_test_kit::eventually(
            "the isolated turn cleanup scenario",
            std::time::Duration::from_secs(30),
            || child.try_status().unwrap(),
        );
        let said = std::fs::read_to_string(&log).unwrap();
        let failure = || link_test_kit::process::rerun_said(&log);
        assert!(
            status.success() && said.contains("1 passed;"),
            "{status}\n{}",
            failure()
        );
        if scenario == "quiet" {
            assert!(!said.contains("Couldn't"), "{}", failure());
        } else {
            assert!(
                said.contains("Couldn't") && said.contains(INTERRUPT),
                "{}",
                failure()
            );
            assert!(
                said.to_ascii_lowercase().contains("directory"),
                "{}",
                failure()
            );
            assert!(!said.contains("No such file or directory"), "{}", failure());
        }
    }
}

/// Two writers of one process at once, of one event's number or of
/// the lease, each write their own bytes: the event's winner is the
/// one the file holds, and a renewal never puts a waiter's lease in
/// place of its own.
#[test]
fn two_writers_of_one_process_never_swap() {
    let (root, agents) = world("swap");
    let store = Files::new(agents);
    let main = Agent::new("main").unwrap();
    let thread = Thread::new("telegram:42").unwrap();
    for seq in 1..=200 {
        let barrier = std::sync::Barrier::new(8);
        let won: Vec<String> = std::thread::scope(|s| {
            let tries: Vec<_> = (0..8)
                .map(|n| {
                    let (store, main, thread, barrier) = (&store, &main, &thread, &barrier);
                    s.spawn(move || {
                        let text = format!("{seq}-{n}");
                        barrier.wait();
                        let wrote = store.append(main, thread, &said(seq, &text), &[]);
                        wrote.is_ok().then_some(text)
                    })
                })
                .collect();
            tries
                .into_iter()
                .filter_map(|t| t.join().unwrap())
                .collect()
        });
        assert_eq!(won.len(), 1, "{seq}: {won:?}");
        let kept = store.read_from(&main, &thread, seq).unwrap();
        assert_eq!(kept[0].text, won[0], "{seq}");
    }
    let thread = Thread::new("telegram:43").unwrap();
    assert_eq!(
        store.take_turn(&main, &thread, "running").unwrap(),
        Took::Took
    );
    let stop = std::sync::atomic::AtomicBool::new(false);
    std::thread::scope(|s| {
        for n in 0..3 {
            let (store, main, thread, stop) = (&store, &main, &thread, &stop);
            s.spawn(move || {
                while !stop.load(std::sync::atomic::Ordering::Relaxed) {
                    let took = store.take_turn(main, thread, &format!("waiting-{n}"));
                    assert_eq!(took.unwrap(), Took::Held);
                }
            });
        }
        for _ in 0..2000 {
            store.renew_turn(&main, &thread, "running").unwrap();
        }
        stop.store(true, std::sync::atomic::Ordering::Relaxed);
    });
    let folder = root.join("main/data/chats/telegram-43");
    assert_eq!(
        store
            .lease(&Held::root(&folder, false).unwrap().unwrap())
            .unwrap()
            .holder,
        "running"
    );
    let _ = std::fs::remove_dir_all(&root);
}

/// A lapsed lease is taken by one taker only, however many try at
/// once: one finishes the crashed turn, the rest wait for it.
#[test]
fn a_lapsed_lease_is_taken_once() {
    let (root, agents) = world("lapsed");
    let store = Files::new(agents);
    let main = Agent::new("main").unwrap();
    let thread = Thread::new("telegram:42").unwrap();
    let folder = root.join("main/data/chats/telegram-42");
    for round in 0..100 {
        std::fs::create_dir_all(&folder).unwrap();
        let crashed = Lease {
            holder: "crashed".into(),
            thread: thread.name().into(),
            started: 1,
            renewed: 1,
        };
        std::fs::write(folder.join(TURN), serde_json::to_vec(&crashed).unwrap()).unwrap();
        let barrier = std::sync::Barrier::new(4);
        let took: Vec<Took> = std::thread::scope(|s| {
            let takers: Vec<_> = (0..4)
                .map(|n| {
                    let (store, main, thread, barrier) = (&store, &main, &thread, &barrier);
                    s.spawn(move || {
                        barrier.wait();
                        store
                            .take_turn(main, thread, &format!("taker-{n}"))
                            .unwrap()
                    })
                })
                .collect();
            takers.into_iter().map(|t| t.join().unwrap()).collect()
        });
        let lapsed = took.iter().filter(|t| **t == Took::Lapsed).count();
        let fresh = took.iter().filter(|t| **t == Took::Took).count();
        assert_eq!((lapsed, fresh), (1, 0), "{round}: {took:?}");
        let holder = store
            .lease(&Held::root(&folder, false).unwrap().unwrap())
            .unwrap()
            .holder;
        assert!(holder.starts_with("taker-"), "{round}: {holder}");
        std::fs::remove_file(folder.join(TURN)).unwrap();
    }
    let _ = std::fs::remove_dir_all(&root);
}

/// A lease whose process ended is the next taker's at once, however lately
/// it was renewed, and one whose process lives is held.
#[test]
fn a_lease_of_a_process_that_ended_has_lapsed() {
    let (root, agents) = world("ended");
    let main = Agent::new("main").unwrap();
    let thread = Thread::new("telegram:42").unwrap();
    std::fs::create_dir_all(root.join("main/data/chats/telegram-42")).unwrap();
    // What it held goes with it, as a process's locks do.
    let killed = Files::new(agents.clone());
    let next = Files::new(agents);
    assert_eq!(
        killed.take_turn(&main, &thread, "1-first").unwrap(),
        Took::Took
    );
    assert_eq!(
        next.take_turn(&main, &thread, "2-second").unwrap(),
        Took::Held
    );
    assert!(next.turn_running(&main, &thread));
    drop(killed);
    assert!(!next.turn_running(&main, &thread));
    assert_eq!(next.lapsed_turns(&main), std::slice::from_ref(&thread));
    assert_eq!(
        next.take_turn(&main, &thread, "2-second").unwrap(),
        Took::Lapsed
    );
    assert!(next.turn_running(&main, &thread));
    // Nothing is left beside the conversation once it ends.
    next.end_turn(&main, &thread, "2-second").unwrap();
    let left = std::fs::read_dir(root.join("main/data/chats/telegram-42")).unwrap();
    assert_eq!(left.count(), 0);
    let _ = std::fs::remove_dir_all(&root);
}
