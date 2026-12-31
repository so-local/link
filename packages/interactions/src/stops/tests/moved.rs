//! Stops that meet others where the agent arrives.

use super::*;

/// It was lost here once, after the last change of what's brought.
#[test]
fn what_a_move_brings_is_newer_than_what_was_heard_here() {
    let (root, stops) = stops("move-older");
    does(&stops, CHAT, Change::Pause);
    let there = arrives(&root);
    there.make().unwrap();
    std::fs::remove_file(root.join("there/a1/stops/number.json")).unwrap();
    std::fs::create_dir(root.join("there/a1/stops/number.json")).unwrap();
    let heard = there.news(CHAT).unwrap();
    assert!(heard.lost.is_some());
    there.take(stops.carried().unwrap()).unwrap();
    let now = there.news(CHAT).unwrap();
    assert_eq!(now.clone().newest(heard.clone()), now);
    assert_eq!(heard.newest(now.clone()), now);
    assert!(now.paused);
}

/// It was stopped here, and only paused there since.
#[test]
fn the_later_stop_of_two_machines_counts() {
    let (root, stops) = stops("move-later");
    let there = arrives(&root);
    there.take(stops.carried().unwrap()).unwrap();
    let before = work(&there);
    let stopped = does(&there, CHAT, Change::Stop).number;
    // The number it was made under goes on from there.
    set_top(&stops, Top::new(stopped));
    let paused = does(&stops, CHAT, Change::Pause).number;
    there.take(stops.carried().unwrap()).unwrap();
    let kept = there.stop_of(CHAT).unwrap().unwrap();
    assert_eq!((kept.stopped, kept.changed), (stopped, paused));
    assert_eq!(there.look(CHAT, before).unwrap().0, Some(Holds::Stopped));
}

/// Its owner hasn't resumed it since, here or there.
#[test]
fn a_loss_where_it_arrives_stays_until_a_resume() {
    for changes in 0.. {
        let mut cut = false;
        for damaged in [number_file, |root: &TempDir| chats_file(root, CHAT)] {
            let (root, stops) = stops("move-lost");
            let there = arrives(&root);
            there.make().unwrap();
            does(&there, CHAT, Change::Pause);
            let brings = stops.carried().unwrap();
            assert!(!brings.lost);
            let here = damaged(&root).strip_prefix(root.path()).unwrap().to_owned();
            std::fs::write(root.join("there").join(here), "").unwrap();
            // Noticed as it arrives, and killed at any point of that.
            let (_, killed) = killed_after(changes, || there.take(brings.clone()));
            there.take(brings.clone()).unwrap();
            there.take(brings).unwrap();
            let lost = |stops: &Stops| stops.news(OTHER).unwrap().lost.is_some();
            assert!(lost(&there), "killed after {changes}");
            // Resumed where it came from next.
            stops.take(there.carried().unwrap()).unwrap();
            assert!(lost(&stops));
            tells(&stops);
            does(&stops, OTHER, Change::Resume);
            there.take(stops.carried().unwrap()).unwrap();
            assert!(!lost(&there));
            cut |= killed;
        }
        if !cut {
            return;
        }
    }
}
