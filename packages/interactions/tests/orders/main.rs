//! Every order of the steps of two or more turns, the files of a
//! question, what the owner stops and says, and a crash between any two,
//! tried on a small model of the rules that keep them apart. Each rule
//! can be left out, and then the fault it's for must show, so none is
//! kept for nothing.
//!
//! The model holds one conversation: its log, its lease, the calls of
//! each turn's one step, their questions, the messages on their way, and
//! the owner. A step is what one program does at once. A rule is about
//! what's between two steps.

mod log;
mod messages;
mod owner;
mod questions;
mod rules;
mod scenes;
mod turns;

use std::collections::hash_map::RandomState;
use std::collections::{HashMap, HashSet};
use std::hash::BuildHasher;

use rules::Rules;
use scenes::Scene;

#[cfg(test)]
link_test_kit::program!(unit);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
enum Fault {
    /// A call ran again though nobody had been told of the first.
    Repeated,
    /// One call has two results in the log.
    FinishedTwice,
    /// The model heard "never made" of a call that ran.
    MadeAfterAll,
    /// Work made ahead of a stop was put to the model after it.
    StoppedWorkBegan,
    /// A call went out after its owner read "Stopped" or "Paused".
    RanAfterStopped,
    /// A yes given after a steer was taken ran a call decided before it.
    SteeredCallRan,
    /// A steer cut off a call that was running, so nobody knows its end.
    CutOff,
    /// The harness took a paused chat for one that isn't.
    Forgot,
    /// A message nobody steered with ended the owner's question.
    Interrupted,
    /// A call made for someone else stood as the owner's.
    WrongStanding,
    /// The owner was told a yes counted when it hadn't, or the reverse.
    Misled,
    /// A message waits and nothing will ever start its turn, or it's gone.
    Stranded,
    /// A command ended a turn begun for what the owner said after it.
    EndedLater,
    /// Honest work was held as if the stops were lost, and they weren't.
    HeldForNothing,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Kind {
    /// The first message, or one the connection keeps until no turn runs.
    Ask,
    Steer,
    Queued,
    /// An answer that comes back from work the first turn started.
    Child,
    /// A goal going on by itself.
    Goal,
    /// A schedule's firing.
    Firing,
    /// A job a tool wrote itself, with a number no command gave.
    Forged,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct Message {
    id: u8,
    kind: Kind,
    /// Which of the owner's acts it may have come after, and which it
    /// surely did, in truth: a bit for each.
    made: u8,
    after: u8,
    /// The number written on it.
    carries: u8,
    /// Someone else in a shared chat sent it.
    member: bool,
    /// Its line says that it was stopped before it came.
    stopped: bool,
}

/// How far a message is from its sender to the log.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Way {
    /// Its connection has it.
    Received,
    /// The harness has it, in memory.
    Handed,
    /// Its turn has the lease, and its line is still to come.
    Leased(u8),
    Marked,
    /// In the log, its mark still to be made.
    Unmarked,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Outcome {
    Ran,
    Refused,
    Unknown,
    Never,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Line {
    Said(Message),
    Began(u8),
    Proposed(u8),
    Sent(u8),
    Finished(u8, Outcome),
    Answered { turn: u8, seen: u8 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum At {
    Unborn,
    /// It has the lease, and waits for its message's line.
    Landing,
    Begin,
    Recover,
    Tell(u8, Outcome),
    Request,
    Propose,
    /// The step's calls are under way, as its legs say.
    Calls,
    Answer,
    Look,
    Release,
    LookAgain,
    Over,
}

/// The harness's side of one call of a step.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Leg {
    /// Over, or not to be made.
    Off,
    Send,
    Call,
    Wait,
    Finish(Outcome),
}

/// One answer on its way: the question looked at, then the yes linked.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Answering {
    Not,
    Looked,
    Linked,
    /// Another's ending had the name first: whose.
    Lost(u8),
    Told,
}

/// Who linked an ending: one of the answers, or anything else.
const OTHER: u8 = 9;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct Turn {
    at: At,
    legs: [Leg; 2],
    /// How much of the log it has read, and how much the model was shown.
    read: u8,
    shown: u8,
    /// The number of the newest message it answers, and in truth.
    number: u8,
    made: u8,
    /// It answers someone who isn't the owner.
    member: bool,
    /// All it answers is the owner's own words.
    owners: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Ending {
    Yes,
    Other,
}

/// The bridge's side of one call.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Holder {
    None,
    Open,
    Wait,
    /// It has read a yes, or needs none.
    Check,
    Start,
    Run,
    Settle,
    /// The question goes first, so nobody ends one that's settled.
    Remove,
    Clear,
    Done(Outcome),
    Crashed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct Asked {
    holder: Holder,
    question: bool,
    ending: Option<Ending>,
    started: bool,
    settled: Option<Outcome>,
    /// Who linked the ending, and whose ending it was settled by.
    by: u8,
    settled_by: u8,
    given_up: bool,
    /// Its caller's connection closed.
    hung_up: bool,
    /// A steer's harness has done with it.
    let_go: bool,
    answering: [Answering; 2],
    /// Its yes came after a steer the call hadn't read was taken.
    late_yes: bool,
    /// Its chat was deleted since.
    old: bool,
    /// How many acts there were as it was refused.
    refused: u8,
    ran: bool,
}

/// Finding out what came of a call, a step at a time.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Asking {
    Look,
    LookAgain,
    End,
    Won,
    Lost,
    /// The lock is free: what the first of the last two looks found.
    Free,
    Started(bool),
    Settled(Option<Outcome>),
    StartedFirst,
}

/// What the owner does to the conversation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Act {
    Stop,
    Pause,
    Resume,
    Delete,
}

/// How far the command for it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Phase {
    /// Nothing is written yet.
    Received,
    /// It has read both files with no lock, and will write this number.
    Copied(u8, News),
    /// The number is written, and the stop isn't.
    Raised(News),
    Ending,
    Barrier,
    Telling,
    Told,
    /// It was killed, so its owner was told nothing.
    Died,
}

/// One of the owner's commands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct Command {
    act: Act,
    phase: Phase,
    number: u8,
    /// What it wrote, and so tells the harness.
    wrote: News,
}

impl Command {
    fn written(self) -> bool {
        !matches!(
            self.phase,
            Phase::Received | Phase::Copied(..) | Phase::Raised(_)
        )
    }

    fn over(self) -> bool {
        matches!(self.phase, Phase::Told | Phase::Died)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Steer {
    Not,
    /// It's in, and the calls it voids are being ended.
    Ending,
    Told,
    /// The harness died before it said the steer was taken.
    Unsaid,
}

/// What a conversation's stop file says, and what the harness knows of
/// it. The newest wins.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
struct News {
    changed: u8,
    /// Work with a lower number never starts.
    stopped: u8,
    paused: bool,
    deleting: bool,
    /// The number of its last deletion.
    deletion: u8,
    /// Its deletion is done, and nothing was changed since.
    gone: bool,
    /// Work with a lower number waits for the owner: the stops were lost.
    floor: u8,
    /// The owner was told so.
    told: bool,
}

impl News {
    fn newest(self, other: Self) -> Self {
        match other.changed > self.changed {
            true => other,
            false => self,
        }
    }

    fn lets(self, number: u8) -> bool {
        !self.paused && !self.deleting && number >= self.stopped && number >= self.floor
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct State {
    log: Vec<Line>,
    turns: Vec<Turn>,
    asked: Vec<Asked>,
    /// Who asks what came of whose call: a turn, or the steer's harness.
    routes: Vec<Option<(u8, Asking)>>,
    lease: Option<(u8, bool)>,
    /// Which of the scene's messages is still to come, and those on
    /// their way.
    to_come: Vec<Kind>,
    coming: Vec<(Message, Way)>,
    /// Messages whose sender still waits to start their turn, and those
    /// marked as unanswered.
    senders: Vec<u8>,
    marks: Vec<u8>,
    ids: u8,

    /// The number, none once it's lost, and the highest ever given.
    number: Option<u8>,
    top: u8,
    stops: News,
    /// What the harness knows, in memory: none before it has heard.
    known: Option<News>,
    /// What the host said as it started, not yet taken in.
    heard: Option<News>,

    /// The owner's commands so far, how many are the scene's, and which
    /// holds the lock on the number and the stops.
    commands: Vec<Command>,
    acts: u8,
    writer: Option<u8>,
    /// In truth, a bit for each command: the stops written, those whose
    /// owner was told, and every one, though its file was lost since.
    cuts: u8,
    cuts_told: u8,
    ever_cut: u8,
    steer: Steer,
    /// Calls between the bridge's check and their going out.
    going: u8,

    lapses: u8,
    crashes: u8,
    bridge_crashes: u8,
    owner_dies: u8,
    loses: u8,
    sweeps: u8,
    faults: Vec<Fault>,
}

struct Model {
    rules: Rules,
    scene: Scene,
}

impl Model {
    fn first(&self) -> State {
        let turn = Turn {
            at: At::Unborn,
            legs: [Leg::Off; 2],
            read: 0,
            shown: 0,
            number: 0,
            made: 0,
            member: false,
            owners: false,
        };
        let asked = Asked {
            holder: Holder::None,
            question: false,
            ending: None,
            started: false,
            settled: None,
            by: OTHER,
            settled_by: OTHER,
            given_up: false,
            hung_up: false,
            let_go: false,
            answering: [Answering::Not; 2],
            late_yes: false,
            old: false,
            refused: 0,
            ran: false,
        };
        let count = self.scene.turns;
        let mut state = State {
            log: vec![Line::Said(Message {
                id: 0,
                kind: Kind::Ask,
                made: 0,
                after: 0,
                carries: 0,
                member: self.scene.member,
                stopped: false,
            })],
            turns: vec![turn; count],
            asked: vec![asked; count * self.scene.calls * (1 + usize::from(self.scene.twice))],
            routes: vec![None; count + 1],
            lease: Some((0, true)),
            to_come: self.scene.says.to_vec(),
            coming: vec![],
            senders: vec![],
            marks: vec![],
            ids: 1,
            number: Some(0),
            top: 0,
            stops: News::default(),
            known: Some(News::default()),
            heard: None,
            commands: vec![],
            acts: 0,
            writer: None,
            cuts: 0,
            cuts_told: 0,
            ever_cut: 0,
            steer: Steer::Not,
            going: 0,
            lapses: self.scene.lapses,
            crashes: self.scene.crashes,
            bridge_crashes: self.scene.bridge_crashes,
            owner_dies: self.scene.owner_dies,
            loses: self.scene.loses,
            sweeps: self.scene.sweeps,
            faults: vec![],
        };
        state.turns[0].at = At::Begin;
        state
    }

    /// The calls of `turn`, by their place among all.
    fn calls(&self, turn: usize) -> std::ops::Range<usize> {
        turn * self.scene.calls..(turn + 1) * self.scene.calls
    }

    /// The turn `call` is of, though its question is the second.
    fn turn_of(&self, call: usize) -> usize {
        call % (self.scene.turns * self.scene.calls) / self.scene.calls
    }

    /// The other question of `call`, where each is asked about twice.
    fn twin(&self, call: usize) -> Option<usize> {
        let all = self.scene.turns * self.scene.calls;
        self.scene.twice.then(|| (call + all) % (2 * all))
    }

    /// Every state one step from `s`.
    fn next(&self, s: &State) -> Vec<State> {
        let mut out = Vec::new();
        for turn in 0..s.turns.len() {
            self.turn(s, turn, &mut out);
        }
        for call in 0..s.asked.len() {
            self.holder(s, call, &mut out);
            self.answer(s, call, &mut out);
        }
        self.start(s, &mut out);
        self.messages(s, &mut out);
        self.steer(s, &mut out);
        self.owner(s, &mut out);
        self.wrong(s, &mut out);
        out
    }
}

/// The states tried, and the shortest way to each fault, as what the log
/// and the files held at each step.
/// Given a fault, it stops as soon as that shows. A state tried is known
/// by its 64-bit hash, so two of a million share one once in 30 million
/// runs.
fn explore(
    rules: Rules,
    scene: Scene,
    until: Option<Fault>,
) -> (usize, HashMap<Fault, Vec<State>>) {
    let model = Model { rules, scene };
    let first = model.first();
    let hasher = RandomState::new();
    let mut known = HashSet::from([hasher.hash_one(&first)]);
    let mut states = vec![(first, 0)];
    let mut found = HashMap::new();
    let mut at = 0;
    while at < states.len() {
        for next in model.next(&states[at].0) {
            if let Some(fault) = next.faults.first() {
                found.entry(*fault).or_insert_with(|| {
                    let mut way = vec![next.clone()];
                    let mut back = at;
                    while back != 0 {
                        way.push(states[back].0.clone());
                        back = states[back].1;
                    }
                    way.reverse();
                    way
                });
                if until == Some(*fault) {
                    return (states.len(), found);
                }
                continue;
            }
            if known.insert(hasher.hash_one(&next)) {
                states.push((next, at));
            }
        }
        at += 1;
    }
    (states.len(), found)
}
