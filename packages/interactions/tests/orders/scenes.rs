//! What each scene lets happen, and how often.

use super::rules::{EARLIER, KEPT, Rules};
use super::*;
use Act::{Delete, Pause, Resume, Stop};
use Kind::{Ask, Child, Firing, Forged, Goal, Queued, Steer as Steers};

#[derive(Clone, Copy)]
pub(super) struct Scene {
    pub turns: usize,
    /// How many calls a step makes, and whether they run side by side.
    pub calls: usize,
    pub beside: bool,
    pub asks: bool,
    /// The bridge asks about each call twice, at once or in turn.
    pub twice: bool,
    /// How many answer each question with a yes.
    pub yeses: usize,
    /// The first message is someone else's.
    pub member: bool,
    pub says: &'static [Kind],
    pub acts: &'static [Act],
    /// Whether its commands may run at once, and whether they come from
    /// somewhere else than its messages.
    pub at_once: bool,
    pub elsewhere: bool,
    pub lapses: u8,
    pub crashes: u8,
    pub bridge_crashes: u8,
    pub owner_dies: u8,
    pub loses: u8,
    /// Whether only the number goes then, and each chat's file stays.
    pub keeps_chats: bool,
    /// How often what was deleted long ago is forgotten.
    pub sweeps: u8,
}

const PLAIN: Scene = Scene {
    turns: 2,
    calls: 1,
    beside: false,
    asks: false,
    twice: false,
    yeses: 1,
    member: false,
    says: &[],
    acts: &[],
    at_once: false,
    elsewhere: false,
    lapses: 0,
    crashes: 0,
    bridge_crashes: 0,
    owner_dies: 0,
    loses: 0,
    keeps_chats: false,
    sweeps: 0,
};

const ASKS: Scene = Scene {
    asks: true,
    ..PLAIN
};

/// Two turns, asleep past their lease and crashing.
const TURNS: Scene = Scene {
    lapses: 2,
    crashes: 1,
    ..PLAIN
};

/// A question, whose harness and bridge each crash once.
const QUESTION: Scene = Scene {
    crashes: 1,
    bridge_crashes: 1,
    ..ASKS
};

/// A call asked about twice, whose harness crashes once.
const TWICE: Scene = Scene {
    twice: true,
    bridge_crashes: 0,
    ..QUESTION
};

/// A stop, as a question waits.
const STOP: Scene = Scene {
    acts: &[Stop],
    crashes: 1,
    ..ASKS
};

/// A stop beside another message, whose command may die.
const STOP_DIES: Scene = Scene {
    acts: &[Stop],
    says: &[Ask],
    crashes: 1,
    owner_dies: 1,
    ..PLAIN
};

/// A stop, as an answer from its first turn's work comes back.
const STOP_CHILD: Scene = Scene {
    acts: &[Stop],
    says: &[Child],
    crashes: 1,
    ..PLAIN
};

const PAUSE: Scene = Scene {
    acts: &[Pause, Resume],
    crashes: 1,
    ..PLAIN
};

const PAUSE_ASK: Scene = Scene {
    acts: &[Pause, Resume],
    says: &[Ask],
    crashes: 1,
    ..PLAIN
};

/// A deletion, with a new message and an old answer after it.
const DELETE: Scene = Scene {
    acts: &[Delete],
    says: &[Ask, Child],
    ..PLAIN
};

const QUEUED: Scene = Scene {
    says: &[Queued],
    lapses: 1,
    crashes: 1,
    ..PLAIN
};

/// Someone else's turn, with the owner's message queued.
const MEMBER: Scene = Scene {
    says: &[Queued],
    member: true,
    ..PLAIN
};

const STEER: Scene = Scene {
    says: &[Steers],
    crashes: 1,
    ..ASKS
};

/// A steer that nothing goes wrong beside.
const STEER_ONLY: Scene = Scene {
    crashes: 0,
    ..STEER
};

const GOAL: Scene = Scene {
    says: &[Goal],
    ..ASKS
};

/// The stops are lost, before or after one is written.
const LOST: Scene = Scene {
    acts: &[Stop],
    says: &[Ask],
    loses: 1,
    ..PLAIN
};

/// The owner resumes for a reason of their own, as the stops are lost.
const LOST_RESUME: Scene = Scene {
    acts: &[Stop, Resume],
    says: &[],
    ..LOST
};

/// The number is lost, and the chat's pause isn't.
const NUMBER_LOST: Scene = Scene {
    acts: &[Pause],
    says: &[Ask],
    loses: 1,
    keeps_chats: true,
    ..PLAIN
};

/// A chat is deleted again as its first deletion is under way.
const DELETE_TWICE: Scene = Scene {
    acts: &[Delete, Delete],
    says: &[Ask],
    at_once: true,
    ..PLAIN
};

/// A chat is paused as it's deleted, and used again long after.
const DELETE_PAUSE: Scene = Scene {
    acts: &[Delete, Pause],
    says: &[Ask],
    at_once: true,
    crashes: 1,
    sweeps: 1,
    ..PLAIN
};

/// A steered call is given up, and then its chat is deleted and used again.
const NAMED_AGAIN: Scene = Scene {
    acts: &[Delete],
    says: &[Steers, Ask],
    ..ASKS
};

/// Two answer one question at once, from two chats.
const YESES: Scene = Scene {
    yeses: 2,
    bridge_crashes: 1,
    ..ASKS
};

/// Two calls a step, side by side, in turns that sleep and crash.
const TWO: Scene = Scene {
    calls: 2,
    beside: true,
    ..TURNS
};

/// Two calls that ask, one after the other.
const TWO_ASK: Scene = Scene {
    calls: 2,
    crashes: 1,
    ..ASKS
};

const TWO_STOP: Scene = Scene {
    turns: 1,
    calls: 2,
    beside: true,
    acts: &[Stop],
    ..ASKS
};

const TWO_STEER: Scene = Scene {
    turns: 1,
    calls: 2,
    beside: true,
    says: &[Steers],
    ..ASKS
};

/// What the owner says right after a stop.
const STOP_THEN: Scene = Scene {
    acts: &[Stop],
    says: &[Ask],
    ..PLAIN
};

/// Two commands at once, from anywhere, and a message.
const AT_ONCE: Scene = Scene {
    acts: &[Stop, Stop],
    at_once: true,
    elsewhere: true,
    ..STOP_THEN
};

const PAUSE_AT_ONCE: Scene = Scene {
    acts: &[Pause, Stop],
    ..AT_ONCE
};

const RESUME_AT_ONCE: Scene = Scene {
    acts: &[Pause, Resume],
    ..AT_ONCE
};

const RESUME_CRASH: Scene = Scene {
    crashes: 1,
    says: &[],
    ..RESUME_AT_ONCE
};

/// Two commands of one chat, the second read as the first runs.
const CHAT_AT_ONCE: Scene = Scene {
    elsewhere: false,
    ..AT_ONCE
};

/// A deletion whose command may die.
const DELETE_DIES: Scene = Scene {
    acts: &[Delete],
    owner_dies: 1,
    ..STOP_THEN
};

/// A schedule fires once a pause was lost.
const FIRING: Scene = Scene {
    acts: &[Pause],
    says: &[Firing],
    loses: 1,
    ..PLAIN
};

const FORGED: Scene = Scene {
    says: &[Forged],
    ..STOP_THEN
};

/// A message after the first is answered.
const NEXT: Scene = Scene {
    says: &[Ask],
    crashes: 1,
    ..PLAIN
};

/// Small enough for every run. [`FULL`] has the larger ones whole.
const SCENES: [(&str, Scene); 31] = [
    ("the next message", NEXT),
    ("a stop and what's said next", STOP_THEN),
    (
        "two stops at once",
        Scene {
            says: &[],
            ..AT_ONCE
        },
    ),
    (
        "a pause and a stop at once",
        Scene {
            says: &[],
            ..PAUSE_AT_ONCE
        },
    ),
    (
        "a pause and a resume at once",
        Scene {
            says: &[],
            ..RESUME_AT_ONCE
        },
    ),
    (
        "a pause, a resume and a crash",
        Scene {
            elsewhere: false,
            ..RESUME_CRASH
        },
    ),
    ("one chat's two stops", CHAT_AT_ONCE),
    ("a deletion whose command dies", DELETE_DIES),
    ("a forged number", FORGED),
    ("turns", TURNS),
    ("a question", QUESTION),
    ("a call asked about twice", TWICE),
    ("a stop", Scene { crashes: 0, ..STOP }),
    (
        "a stop whose command dies",
        Scene {
            crashes: 0,
            ..STOP_DIES
        },
    ),
    (
        "a stop and an answer",
        Scene {
            crashes: 0,
            ..STOP_CHILD
        },
    ),
    ("a pause", PAUSE),
    (
        "a pause and a message",
        Scene {
            crashes: 0,
            ..PAUSE_ASK
        },
    ),
    (
        "a deletion",
        Scene {
            says: &[Child],
            ..DELETE
        },
    ),
    (
        "a queued message",
        Scene {
            lapses: 0,
            ..QUEUED
        },
    ),
    ("someone else's turn", MEMBER),
    ("a steer alone", STEER_ONLY),
    ("a goal", GOAL),
    ("lost stops", Scene { says: &[], ..LOST }),
    ("a resume as the stops are lost", LOST_RESUME),
    ("a pause, and its number lost", NUMBER_LOST),
    ("a chat deleted twice at once", DELETE_TWICE),
    (
        "a pause as its chat is deleted",
        Scene {
            says: &[],
            ..DELETE_PAUSE
        },
    ),
    ("two answers", YESES),
    ("two calls", Scene { lapses: 0, ..TWO }),
    ("two questions", TWO_ASK),
    (
        "two questions and a stop",
        Scene {
            beside: false,
            ..TWO_STOP
        },
    ),
];

/// The scenes [`SCENES`] has only a part of.
const FULL: [(&str, Scene); 10] = [
    ("two stops at once", AT_ONCE),
    ("a pause and a stop at once", PAUSE_AT_ONCE),
    ("a pause and a resume at once", RESUME_AT_ONCE),
    ("a pause, a resume and a crash", RESUME_CRASH),
    ("a stop", STOP),
    ("a deletion", DELETE),
    ("a queued message", QUEUED),
    ("lost stops", LOST),
    ("two calls", Scene { lapses: 1, ..TWO }),
    ("two questions and a stop", TWO_STOP),
];

/// What a person needs of a state to follow how a fault came.
fn brief(s: &State) -> String {
    let turns: Vec<_> = s.turns.iter().map(|t| (t.at, t.legs)).collect();
    format!(
        "{:?} {turns:?} lease {:?} marks {:?} senders {:?} coming {:?} number {:?} {:?} \
         known {:?} {:?} heard {:?} calls {:?}",
        s.log,
        s.lease,
        s.marks,
        s.senders,
        s.coming,
        s.number,
        s.stops,
        s.known,
        s.commands,
        s.heard,
        s.asked
            .iter()
            .map(|a| (a.holder, a.ending))
            .collect::<Vec<_>>(),
    )
}

fn holds(scenes: &[(&str, Scene)]) {
    let mut tried = 0;
    for (name, scene) in scenes {
        let (states, found) = explore(KEPT, *scene, None);
        for (fault, way) in &found {
            println!("{name}: {fault:?}");
            way.iter().for_each(|state| println!("  {}", brief(state)));
        }
        assert!(found.is_empty(), "{name} breaks");
        println!("{states:>9} {name}");
        tried += states;
    }
    println!("{tried:>9} in all");
}

#[test]
fn no_order_breaks_the_rules_as_kept() {
    holds(&SCENES);
}

/// Everything at once, and more turns: eight minutes and a few gigabytes.
#[test]
#[ignore = "run by hand, in release, when a rule changes"]
fn no_order_of_more_breaks_them() {
    holds(&FULL);
    let more = [
        (
            "the next message, asleep",
            Scene {
                turns: 4,
                lapses: 2,
                ..NEXT
            },
        ),
        ("a firing after a loss", FIRING),
        ("a pause and a message", PAUSE_ASK),
        (
            "two stops at once",
            Scene {
                crashes: 1,
                owner_dies: 1,
                ..AT_ONCE
            },
        ),
        (
            "a pause and a stop at once",
            Scene {
                crashes: 1,
                owner_dies: 1,
                ..PAUSE_AT_ONCE
            },
        ),
        (
            "a pause, a resume and a crash",
            Scene {
                says: &[Ask],
                owner_dies: 1,
                ..RESUME_CRASH
            },
        ),
        (
            "a deletion whose command dies",
            Scene {
                says: &[Ask, Child],
                crashes: 1,
                elsewhere: true,
                ..DELETE_DIES
            },
        ),
        (
            "a deletion and a stop at once",
            Scene {
                acts: &[Delete, Stop],
                owner_dies: 1,
                ..AT_ONCE
            },
        ),
        (
            "a forged number, lost stops",
            Scene {
                says: &[Forged, Ask],
                loses: 1,
                crashes: 1,
                ..FORGED
            },
        ),
        ("a pause as its chat is deleted", DELETE_PAUSE),
        ("a call's name used again", NAMED_AGAIN),
        (
            "a chat deleted twice, and stopped",
            Scene {
                acts: &[Delete, Delete, Stop],
                owner_dies: 1,
                ..DELETE_TWICE
            },
        ),
        ("a stop and an answer", STOP_CHILD),
        ("two calls", TWO),
        ("turns", Scene { turns: 4, ..TURNS }),
        (
            "a question",
            Scene {
                turns: 3,
                lapses: 1,
                ..QUESTION
            },
        ),
        (
            "a stop and a bridge",
            Scene {
                bridge_crashes: 1,
                ..STOP
            },
        ),
        (
            "a stop whose command dies",
            Scene {
                turns: 3,
                ..STOP_DIES
            },
        ),
        (
            "two stops",
            Scene {
                acts: &[Stop, Stop],
                ..STOP_DIES
            },
        ),
        (
            "a pause, resumed and stopped",
            Scene {
                acts: &[Pause, Resume, Stop],
                says: &[Ask],
                crashes: 1,
                ..PLAIN
            },
        ),
        (
            "a deletion",
            Scene {
                crashes: 1,
                ..DELETE
            },
        ),
        (
            "a queued message, stopped",
            Scene {
                turns: 3,
                acts: &[Stop],
                says: &[Queued, Ask],
                crashes: 1,
                ..PLAIN
            },
        ),
        (
            "a steer and a bridge",
            Scene {
                bridge_crashes: 1,
                ..STEER
            },
        ),
        (
            "a steer, stopped",
            Scene {
                acts: &[Stop],
                ..STEER
            },
        ),
        (
            "a goal, stopped",
            Scene {
                acts: &[Stop],
                crashes: 1,
                ..GOAL
            },
        ),
        ("lost stops", Scene { crashes: 1, ..LOST }),
        (
            "lost stops and an answer",
            Scene {
                says: &[Child],
                crashes: 1,
                ..LOST
            },
        ),
        (
            "two answers",
            Scene {
                crashes: 1,
                ..YESES
            },
        ),
        (
            "two questions and a bridge",
            Scene {
                bridge_crashes: 1,
                ..TWO_ASK
            },
        ),
        ("two questions and a steer", TWO_STEER),
        (
            "a call asked about twice, and a bridge",
            Scene {
                bridge_crashes: 1,
                ..TWICE
            },
        ),
    ];
    holds(&more);
}

/// Each way the earlier rules fail, and where.
#[test]
fn the_rules_as_they_were_break() {
    for (scene, fault) in [
        (STOP_DIES, Fault::RanAfterStopped),
        (STOP, Fault::StoppedWorkBegan),
        (PAUSE, Fault::Stranded),
        (DELETE, Fault::Stranded),
        (MEMBER, Fault::WrongStanding),
        (STEER_ONLY, Fault::CutOff),
        (GOAL, Fault::Interrupted),
        (LOST, Fault::RanAfterStopped),
    ] {
        let (_, found) = explore(EARLIER, scene, Some(fault));
        assert!(found.contains_key(&fault), "{fault:?} didn't show");
    }
}

#[test]
fn each_rule_left_out_lets_its_fault_in() {
    let mut kept = vec![];
    macro_rules! without {
        ($rule:ident, $scene:expr, $fault:ident) => {
            let rules = Rules {
                $rule: false,
                ..KEPT
            };
            let (_, found) = explore(rules, $scene, Some(Fault::$fault));
            if !found.contains_key(&Fault::$fault) {
                kept.push((stringify!($rule), Fault::$fault));
            }
        };
    }
    without!(fence_every_write, TURNS, Repeated);
    without!(stamp_by_cause, STOP_CHILD, StoppedWorkBegan);
    without!(queued_apart, QUEUED, Stranded);
    without!(lease_first, NEXT, Stranded);
    without!(mark_waiting, PAUSE_ASK, Stranded);
    without!(leaves_mark, PAUSE, Stranded);
    without!(one_writer, AT_ONCE, Stranded);
    without!(one_hold, RESUME_CRASH, Stranded);
    without!(written_at_receipt, STOP_THEN, Stranded);
    without!(ends_older, STOP_THEN, EndedLater);
    without!(deletion_waits, DELETE_DIES, Stranded);
    without!(deletion_raises, DELETE_DIES, Stranded);
    without!(loss_starts_owners, FIRING, RanAfterStopped);
    without!(refuses_above, FORGED, StoppedWorkBegan);
    without!(lost_is_missing, FORGED, HeldForNothing);
    without!(mark_first, QUEUED, Stranded);
    without!(end_before_never, QUESTION, MadeAfterAll);
    without!(lock_before_started, QUESTION, MadeAfterAll);
    without!(started_read_first, QUESTION, MadeAfterAll);
    without!(settled_after_win, QUESTION, MadeAfterAll);
    without!(yes_looks_again, YESES, Misled);
    without!(loser_looks_again, YESES, Misled);
    without!(settled_names_ending, YESES, Misled);
    without!(steer_ends_calls, STEER_ONLY, SteeredCallRan);
    without!(steer_ends_left_calls, STEER, SteeredCallRan);
    without!(steer_lets_run, STEER_ONLY, CutOff);
    without!(mark_given_up, STEER_ONLY, SteeredCallRan);
    without!(mark_first_always, TWICE, MadeAfterAll);
    without!(start_asks, STOP, StoppedWorkBegan);
    without!(listens_first, STOP, StoppedWorkBegan);
    without!(command_tells, STOP, StoppedWorkBegan);
    without!(command_waits, STOP_DIES, RanAfterStopped);
    without!(one_number, DELETE, Stranded);
    without!(number_at_receipt, STOP_DIES, RanAfterStopped);
    without!(pause_is_state, PAUSE, Stranded);
    without!(hand_brings_news, STOP_DIES, StoppedWorkBegan);
    without!(refusal_brings_news, STOP_DIES, StoppedWorkBegan);
    without!(loss_holds, LOST, RanAfterStopped);
    without!(resume_lifts_told, LOST_RESUME, RanAfterStopped);
    without!(sweep_keeps_pauses, DELETE_PAUSE, RanAfterStopped);
    without!(agents_news_apart, NUMBER_LOST, Forgot);
    without!(deletion_numbered, DELETE_TWICE, Stranded);
    without!(deletion_ends_steer, NAMED_AGAIN, Interrupted);
    without!(line_says_stopped, DELETE_PAUSE, StoppedWorkBegan);
    without!(names_once, NAMED_AGAIN, HeldForNothing);
    without!(unread_lends_nothing, MEMBER, WrongStanding);
    without!(goal_named, GOAL, Interrupted);
    assert!(kept.is_empty(), "left out, these show no fault: {kept:?}");
}
