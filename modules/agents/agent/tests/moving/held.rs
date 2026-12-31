//! Messages a cloud held for an agent while it was paused there: none lost,
//! and none given twice, wherever the agent goes next.

use std::os::unix::process::CommandExt;

use super::*;

/// The held messages kept for the agent on the machine at `home`.
fn kept(home: &Path) -> String {
    std::fs::read_to_string(home.join(".lnk/safe/agents/main/held.jsonl")).unwrap_or_default()
}

/// The agent moved to the cloud and home again, not started here, with
/// `held` come for it meanwhile.
fn home_with(world: &World, held: &str) -> String {
    an_agent_here(world);
    ok(&world.lnk_agent(&["move", "--cloud", "host", "--yes"]));
    write(&world.root.join("host/held.json"), held);
    ok(&world.lnk_agent(&["move", "--here", "--agent", "main", "--no-start", "--yes"]))
}

/// A message not given yet as the agent moves on goes with it, for the
/// generation it arrives as: to a box, and home again.
#[test]
fn a_message_that_waits_goes_with_the_next_move() {
    let world = World::new("held-on");
    let home = home_with(
        &world,
        r#"[{"connection": "telegram", "chat": "42", "from": "42", "text": "held words"}]"#,
    );
    assert!(home.contains("1 message(s) wait"), "{home}");
    let arrived = |at: &Path, standing: &str| {
        let generation =
            std::fs::read_to_string(at.join(".lnk/safe/agents/main/generation")).unwrap();
        let held = kept(at);
        assert_eq!(held.matches(r#""text":"held words""#).count(), 1, "{held}");
        assert!(
            held.contains(&format!(r#""generation":"{generation}""#)),
            "{held}"
        );
        assert!(
            held.contains(&format!(r#""standing":"{standing}""#)),
            "{held}"
        );
        generation
    };
    let first = arrived(&world.here, "owner");
    ok(&world.lnk_agent(&[
        "move",
        "--on",
        "b1",
        "--agent",
        "main",
        "--no-start",
        "--yes",
    ]));
    let there = arrived(&world.there, "owner");
    assert_ne!(first, there);
    assert_eq!(kept(&world.here), "");
    ok(&world.lnk_agent(&["move", "--here", "--agent", "main", "--no-start", "--yes"]));
    // Only the box says whose it is by now: a member's at most.
    assert_ne!(there, arrived(&world.here, "member"));
    assert_eq!(kept(&world.there), "");
}

/// What waits as the agent goes to a cloud that hosts agents isn't sent or
/// given there: the move says so, and it all waits here again once it's
/// home.
#[test]
fn what_waits_as_it_goes_to_a_cloud_is_said_and_comes_home() {
    let world = World::new("waits-cloud");
    home_with(
        &world,
        r#"[{"connection": "telegram", "chat": "42", "from": "42", "text": "held words"}]"#,
    );
    // Named by its thread's digest and its ID.
    let answer = world.here.join(
        ".lnk/safe/agents/main/owed/pending/65d845547d3df3f13741413da574f3a2c5b3395bc0a57f4cb0e985af5e394d17\
         -0123456789abcdef0123456789abcdef.json",
    );
    write(
        &answer,
        "{\"schema\":1,\"id\":\"0123456789abcdef0123456789abcdef\",\"thread\":\"telegram:42\",\
         \"owed\":{\"from\":\"schedule:a1b2c3d4e5f6\",\"hops\":0,\"answer\":\"chat\",\
         \"standing\":\"owner\"},\"text\":\"The report.\",\"kept\":7}",
    );
    let went = ok(&world.lnk_agent(&["move", "--cloud", "host", "--yes"]));
    let said = went.split_whitespace().collect::<Vec<_>>().join(" ");
    for waits in [
        "1 answer(s) of its wait to be sent. The cloud keeps them",
        "1 message(s) held for it wait. The cloud keeps them",
    ] {
        assert!(said.contains(waits), "{waits}: {went}");
    }
    assert!(!answer.exists() && kept(&world.here).is_empty());
    ok(&world.lnk_agent(&["move", "--here", "--agent", "main", "--no-start", "--yes"]));
    assert!(
        std::fs::read_to_string(&answer)
            .unwrap()
            .contains("The report.")
    );
    assert!(kept(&world.here).contains("held words"));
}

/// A held line this `lnk` can't read isn't carried, and isn't dropped: it
/// stays where the agent was, and the move says where.
#[test]
fn a_held_message_that_cant_go_stays() {
    let world = World::new("held-unread");
    an_agent_here(&world);
    write(
        &world.here.join(".lnk/safe/agents/main/held.jsonl"),
        "{\"schema\":1,\"later\":\"words of a later lnk\"}\n",
    );
    let said = ok(&world.lnk_agent(&["move", "--on", "b1", "--no-start"]));
    assert!(
        said.contains("1 message(s) held for it can't be read by this lnk"),
        "{said}"
    );
    assert!(!said.contains("The rest of its Home stays"), "{said}");
    assert_eq!(kept(&world.there), "");
    let stays: Vec<_> = every_file(&world.here)
        .into_iter()
        .filter(|(_, text)| text.contains("words of a later lnk"))
        .collect();
    assert_eq!(stays.len(), 1, "{stays:?}");
}

/// A message a cloud held is given once, though the computer went off just
/// after it was given.
#[test]
fn a_message_held_there_is_given_once() {
    let world = World::new("held-once");
    an_agent_here(&world);
    ok(&world.lnk_agent(&["move", "--cloud", "host", "--yes"]));
    write(
        &world.root.join("host/held.json"),
        r#"[{"connection": "telegram", "chat": "42", "from": "42", "text": "held"}]"#,
    );
    std::fs::rename(world.bin.join("lnk"), world.bin.join("lnk.world")).unwrap();
    executable(
        &world.bin.join("lnk"),
        &format!(
            "#!/bin/sh\nroot='{}'\n\"$root/bin/lnk.world\" \"$@\"; ended=$?\n\
             case \" $* \" in *\" deliver \"*) [ -e \"$root/cut-once\" ] && \
             {{ rm \"$root/cut-once\"; kill -KILL 0; }} ;; esac\nexit $ended\n",
            world.root.display()
        ),
    );
    write(&world.root.join("cut-once"), "");
    let mut home = world.command_by(
        &world.bin.join("lnk"),
        &[
            "agent",
            "move",
            "--here",
            "--agent",
            "main",
            "--no-start",
            "--yes",
        ],
    );
    let cut = home.process_group(0).output().unwrap();
    assert!(!cut.status.success(), "{}", text(&cut));
    assert!(!world.root.join("cut-once").exists(), "{}", text(&cut));
    let kept = world.here.join(".lnk/safe/agents/main/held.jsonl");
    let count = || {
        std::fs::read_to_string(&kept)
            .unwrap_or_default()
            .matches(r#""text":"held""#)
            .count()
    };
    assert_eq!(count(), 1, "{}", text(&cut));
    let next =
        text(&world.lnk_agent(&["move", "--here", "--agent", "main", "--no-start", "--yes"]));
    assert_eq!(count(), 1, "{next}");
}
