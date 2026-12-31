//! The log: what a turn reads in it, and how it writes the next line.

use super::*;

impl Model {
    pub(super) fn began(s: &State, turn: u8) -> Option<usize> {
        s.log.iter().position(|l| *l == Line::Began(turn))
    }

    pub(super) fn said(s: &State, id: u8) -> Option<(usize, Message)> {
        s.log.iter().enumerate().find_map(|(at, l)| match l {
            Line::Said(message) if message.id == id => Some((at, *message)),
            _ => None,
        })
    }

    /// Whether the message at `at` was answered, as the rules read it.
    pub(super) fn answered(&self, s: &State, at: usize) -> bool {
        let Line::Said(message) = s.log[at] else {
            return true;
        };
        if message.kind == Kind::Queued && self.rules.queued_apart {
            return Self::truly_answered(s, at);
        }
        s.log
            .iter()
            .any(|l| matches!(l, Line::Answered { seen, .. } if usize::from(*seen) > at))
    }

    pub(super) fn truly_answered(s: &State, at: usize) -> bool {
        let queued = matches!(s.log[at], Line::Said(m) if m.kind == Kind::Queued);
        s.log.iter().any(|l| match l {
            Line::Answered { turn, seen } => {
                usize::from(*seen) > at
                    && (!queued || Self::began(s, *turn).is_some_and(|began| began > at))
            }
            _ => false,
        })
    }

    /// The messages `turn` has read that it's to answer, by their place.
    pub(super) fn work(&self, s: &State, turn: usize) -> Vec<(usize, Message)> {
        let t = &s.turns[turn];
        let began = Self::began(s, turn as u8).unwrap_or(s.log.len());
        let known = s.known.unwrap_or_default();
        s.log[..usize::from(t.read)]
            .iter()
            .enumerate()
            .filter_map(|(at, l)| match l {
                Line::Said(message) => Some((at, *message)),
                _ => None,
            })
            .filter(|(at, message)| {
                self.lets(known, *message)
                    && !self.answered(s, *at)
                    && (message.kind != Kind::Queued || *at < began)
            })
            .collect()
    }

    /// Whether the harness takes `message` as the owner's steer.
    pub(super) fn steers(&self, message: Message) -> bool {
        message.kind == Kind::Steer || message.kind == Kind::Goal && !self.rules.goal_named
    }

    /// A steer `turn`'s model hadn't read, in what the turn has.
    pub(super) fn steered(&self, s: &State, turn: usize) -> bool {
        let t = &s.turns[turn];
        s.log[usize::from(t.shown)..usize::from(t.read)]
            .iter()
            .any(|l| matches!(l, Line::Said(message) if self.steers(*message)))
    }

    /// One try at adding `line` as `turn`'s next. When the number is
    /// taken, what came is read, and the turn tries again or ends.
    pub(super) fn write(
        &self,
        s: &State,
        turn: usize,
        line: Line,
        then: impl FnOnce(&mut Turn),
        out: &mut Vec<State>,
    ) {
        let mut n = s.clone();
        let read = usize::from(s.turns[turn].read);
        if read < s.log.len() {
            n.turns[turn].read = s.log.len() as u8;
            let fenced = s.log[read..]
                .iter()
                .any(|l| matches!(l, Line::Began(other) if usize::from(*other) != turn));
            if fenced && (self.rules.fence_every_write || matches!(line, Line::Sent(_))) {
                self.fenced(&mut n, turn);
            }
        } else {
            if let Line::Finished(call, came) = line {
                let again = |l: &Line| matches!(l, Line::Finished(other, _) if *other == call);
                if s.log.iter().any(again) {
                    n.faults.push(Fault::FinishedTwice);
                }
                if came == Outcome::Never && s.asked[usize::from(call)].ran {
                    n.faults.push(Fault::MadeAfterAll);
                }
                let crashed = self.scene.crashes + self.scene.bridge_crashes + self.scene.lapses
                    > 0
                    || !self.scene.acts.is_empty();
                if came == Outcome::Unknown && !crashed {
                    n.faults.push(Fault::CutOff);
                }
            }
            n.log.push(line);
            n.turns[turn].read += 1;
            then(&mut n.turns[turn]);
        }
        out.push(n);
    }

    pub(super) fn fenced(&self, n: &mut State, turn: usize) {
        n.turns[turn].at = At::Over;
        self.hang_up(n, turn);
        let holds = n
            .lease
            .is_some_and(|(holder, _)| usize::from(holder) == turn);
        if holds && self.rules.leaves_mark {
            self.leave_marks(n);
        }
        Self::let_go(n, turn);
    }

    pub(super) fn hang_up(&self, n: &mut State, turn: usize) {
        n.turns[turn].legs = [Leg::Off; 2];
        for call in self.calls(turn) {
            n.asked[call].hung_up = true;
        }
    }

    pub(super) fn let_go(n: &mut State, turn: usize) {
        if n.lease
            .is_some_and(|(holder, _)| usize::from(holder) == turn)
        {
            n.lease = None;
        }
    }
}
