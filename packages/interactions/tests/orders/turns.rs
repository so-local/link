//! A turn, a step at a time, and what starts the next one.

use super::*;

impl Model {
    pub(super) fn turn(&self, s: &State, turn: usize, out: &mut Vec<State>) {
        let t = s.turns[turn];
        let id = turn as u8;
        let to = |at: At| {
            let mut n = s.clone();
            n.turns[turn].at = at;
            n
        };
        match t.at {
            At::Unborn | At::Over => return,
            // Its message has the next step.
            At::Landing => {}
            // Nothing is asked: each message brought its number, and the
            // harness was told of any stop, or asked as it started.
            At::Begin => {
                let mut n = to(At::Recover);
                n.log.push(Line::Began(id));
                n.turns[turn].read = n.log.len() as u8;
                out.push(n);
            }
            At::Recover => {
                let read = &s.log[..usize::from(t.read)];
                let done = |call: u8| {
                    read.iter()
                        .any(|l| matches!(l, Line::Finished(c, _) if *c == call))
                };
                let left = read.iter().find_map(|l| match l {
                    Line::Sent(call)
                        if !self.calls(turn).contains(&usize::from(*call)) && !done(*call) =>
                    {
                        Some(*call)
                    }
                    _ => None,
                });
                match (left, s.routes[turn]) {
                    (None, _) => out.push(to(At::Request)),
                    (Some(call), _) if !self.scene.asks => {
                        out.push(to(At::Tell(call, Outcome::Unknown)));
                    }
                    (Some(call), None) => {
                        let mut n = s.clone();
                        n.routes[turn] = Some((call, Asking::Look));
                        out.push(n);
                    }
                    (Some(_), Some(_)) => {
                        self.route(s, turn, out, |n, call, came| {
                            n.turns[turn].at = At::Tell(call, came);
                        });
                    }
                }
            }
            At::Tell(call, came) => {
                let then = |t: &mut Turn| t.at = At::Recover;
                self.write(s, turn, Line::Finished(call, came), then, out);
            }
            At::Request => self.request(s, turn, out),
            At::Propose => {
                let then = |t: &mut Turn| t.at = At::Calls;
                self.write(s, turn, Line::Proposed(id), then, out);
            }
            At::Calls if t.legs == [Leg::Off; 2] => out.push(to(At::Request)),
            At::Calls => {
                self.leg(s, turn, 0, out);
                if self.scene.beside || t.legs[0] == Leg::Off {
                    self.leg(s, turn, 1, out);
                }
            }
            At::Answer => {
                let line = Line::Answered {
                    turn: id,
                    seen: t.shown,
                };
                self.write(s, turn, line, |t| t.at = At::Look, out);
            }
            At::Look => {
                let mut n = to(At::Release);
                n.turns[turn].read = s.log.len() as u8;
                let other = s.log[usize::from(t.read)..]
                    .iter()
                    .any(|l| matches!(l, Line::Began(_)));
                if other && self.rules.fence_every_write {
                    self.fenced(&mut n, turn);
                } else if !self.work(&n, turn).is_empty() {
                    n.turns[turn].at = At::Request;
                }
                self.clear_marks(&mut n);
                if self.rules.leaves_mark && n.turns[turn].at == At::Release {
                    self.leave_marks(&mut n);
                }
                out.push(n);
            }
            At::Release => {
                let mut n = to(At::LookAgain);
                Self::let_go(&mut n, turn);
                out.push(n);
            }
            At::LookAgain => {
                // One that came as it let go: its sender may have left it
                // to this turn.
                let mut n = to(At::Over);
                n.turns[turn].read = s.log.len() as u8;
                if let Some((_, message)) = self.work(&n, turn).last()
                    && !n.senders.contains(&message.id)
                {
                    n.senders.push(message.id);
                    n.senders.sort_unstable();
                }
                out.push(n);
            }
        }
        if s.crashes > 0 {
            let mut n = s.clone();
            n.crashes -= 1;
            // Turns that share a lease's lapse are on two machines.
            for other in 0..s.turns.len() {
                let lives = !matches!(s.turns[other].at, At::Unborn | At::Over);
                if other == turn || lives && self.scene.lapses == 0 {
                    n.turns[other].at = At::Over;
                    n.routes[other] = None;
                    self.hang_up(&mut n, other);
                }
            }
            self.harness_died(&mut n);
            out.push(n);
        }
    }

    /// The model is asked, with what the turn has read.
    fn request(&self, s: &State, turn: usize, out: &mut Vec<State>) {
        if s.known.is_none() {
            return;
        }
        let t = s.turns[turn];
        let mut n = s.clone();
        let work = self.work(s, turn);
        let Some((last, _)) = work.last().copied() else {
            n.turns[turn].at = At::Look;
            out.push(n);
            return;
        };
        // Told since the last message that a call ran, or may have, or
        // was refused, the model doesn't make it again.
        let told = |leg: usize| {
            s.log[last..usize::from(t.read)].iter().any(|l| {
                matches!(l, Line::Finished(call, came) if *came != Outcome::Never
                    && usize::from(*call) % self.scene.calls == leg)
            })
        };
        let mut legs = [Leg::Off; 2];
        for (leg, at) in legs.iter_mut().enumerate().take(self.scene.calls) {
            if !told(leg) {
                *at = Leg::Send;
            }
        }
        // One step of calls a turn: one that would make more answers.
        if s.log.contains(&Line::Proposed(turn as u8)) {
            legs = [Leg::Off; 2];
        }
        let next = &mut n.turns[turn];
        next.legs = legs;
        next.at = match legs == [Leg::Off; 2] {
            true => At::Answer,
            false => At::Propose,
        };
        next.shown = t.read;
        next.number = work.iter().map(|(_, m)| m.carries).max().unwrap_or(0);
        next.made = work.iter().fold(0, |made, (_, m)| made | m.made);
        next.owners = work
            .iter()
            .all(|(_, m)| matches!(m.kind, Kind::Ask | Kind::Steer | Kind::Queued) && !m.member);
        next.member = work.iter().any(|(_, m)| m.member);
        // The harness could know of the stop: its owner was told of it,
        // a later message is here, or a call was refused for it.
        let heard = s.log[..usize::from(t.read)].iter().any(|l| match l {
            Line::Said(message) => s.cuts & !message.after == 0,
            Line::Finished(call, Outcome::Refused) => {
                let refused = s.asked[usize::from(*call)].refused;
                self.calls(turn).contains(&usize::from(*call)) && s.cuts & !refused == 0
            }
            _ => false,
        });
        let cuts = if heard { s.cuts } else { s.cuts_told };
        if work.iter().any(|(_, m)| cuts & !m.made != 0) {
            n.faults.push(Fault::StoppedWorkBegan);
        }
        out.push(n);
    }

    /// A step of one of `turn`'s calls.
    fn leg(&self, s: &State, turn: usize, leg: usize, out: &mut Vec<State>) {
        let t = s.turns[turn];
        let call = turn * self.scene.calls + leg;
        let to = |at: Leg| {
            let mut n = s.clone();
            n.turns[turn].legs[leg] = at;
            n
        };
        match t.legs[leg] {
            Leg::Off => {}
            Leg::Send if self.steered(s, turn) => out.push(to(Leg::Off)),
            Leg::Send => {
                let last = s.log[..usize::from(t.read)].iter().rev();
                let member = match self.rules.unread_lends_nothing {
                    true => t.member,
                    false => last
                        .filter_map(|l| match l {
                            Line::Said(message) => Some(message.member),
                            _ => None,
                        })
                        .next()
                        .unwrap_or_default(),
                };
                let before = out.len();
                let then = |t: &mut Turn| t.legs[leg] = Leg::Call;
                self.write(s, turn, Line::Sent(call as u8), then, out);
                if t.member && !member && out[before].log.len() > s.log.len() {
                    out[before].faults.push(Fault::WrongStanding);
                }
            }
            Leg::Call => {
                let mut n = to(Leg::Wait);
                n.asked[call].holder = Holder::Open;
                out.push(n);
            }
            Leg::Wait => match (s.asked[call].holder, s.routes[turn]) {
                (Holder::Done(came), _) => out.push(to(Leg::Finish(came))),
                // Hung up on: what came of it is asked, as after a crash.
                (Holder::Crashed, None) => {
                    let mut n = s.clone();
                    n.routes[turn] = Some((call as u8, Asking::Look));
                    out.push(n);
                }
                (Holder::Crashed, Some((asked, _))) if usize::from(asked) == call => {
                    self.route(s, turn, out, |n, _, came| {
                        n.turns[turn].legs[leg] = Leg::Finish(came);
                    });
                }
                _ => {}
            },
            Leg::Finish(came) => {
                let then = |t: &mut Turn| t.legs[leg] = Leg::Off;
                self.write(s, turn, Line::Finished(call as u8, came), then, out);
            }
        }
    }

    /// What goes with the harness's memory.
    pub(super) fn harness_died(&self, n: &mut State) {
        n.senders.clear();
        // Its sender hears nothing and hands it over again, unless its
        // line is there, and then it's known and refused.
        n.coming.retain(|(_, way)| *way != Way::Unmarked);
        for (_, way) in &mut n.coming {
            *way = Way::Received;
        }
        if n.steer == Steer::Ending {
            n.steer = Steer::Unsaid;
            *n.routes.last_mut().unwrap() = None;
        }
        // With nothing to stop, there's nothing it could miss.
        if !self.scene.acts.is_empty() || self.scene.loses > 0 {
            n.known = None;
            n.heard = None;
        }
    }

    /// Marks and senders go once their message is answered, or stopped.
    pub(super) fn clear_marks(&self, n: &mut State) {
        let stopped = n.known.unwrap_or_default().stopped;
        let waits = |n: &State, id: u8| match Self::said(n, id) {
            Some((at, message)) => message.carries >= stopped && !self.answered(n, at),
            None => n.coming.iter().any(|(message, _)| message.id == id),
        };
        let (mut marks, mut senders) = (n.marks.clone(), n.senders.clone());
        marks.retain(|id| waits(n, *id));
        senders.retain(|id| waits(n, *id));
        (n.marks, n.senders) = (marks, senders);
    }

    /// What a turn leaves unanswered, as one a pause cut short.
    pub(super) fn leave_marks(&self, n: &mut State) {
        let stopped = n.known.unwrap_or_default().stopped;
        for at in 0..n.log.len() {
            if let Line::Said(message) = n.log[at]
                && message.carries >= stopped
                && !self.answered(n, at)
                && !n.marks.contains(&message.id)
            {
                n.marks.push(message.id);
            }
        }
        n.marks.sort_unstable();
    }

    /// Whether message `id` is one a turn may start for now.
    pub(super) fn wanted(&self, s: &State, id: u8) -> bool {
        Self::said(s, id).is_some_and(|(at, message)| {
            s.known.is_some_and(|known| self.lets(known, message)) && !self.answered(s, at)
        })
    }

    /// A new turn: for a sender still there, a lapsed lease or a mark.
    pub(super) fn start(&self, s: &State, out: &mut Vec<State>) {
        let may = match s.lease {
            Some((_, fresh)) => !fresh,
            None => s
                .senders
                .iter()
                .chain(&s.marks)
                .any(|id| self.wanted(s, *id)),
        };
        let Some(turn) = s.turns.iter().position(|t| t.at == At::Unborn) else {
            return;
        };
        if may && s.known.is_some() {
            let mut n = s.clone();
            n.lease = Some((turn as u8, true));
            n.turns[turn].at = At::Begin;
            out.push(n);
        }
    }

    /// A call goes out.
    pub(super) fn ran(&self, n: &mut State, call: usize) {
        let turn = self.turn_of(call);
        let all = self.scene.turns * self.scene.calls;
        // Its line in the log is the call's, whichever question it had.
        let first = call % all;
        let t = n.turns[turn];
        let line = |want: Line| n.log.iter().position(|l| *l == want);
        let told = |call: usize| {
            n.log.iter().position(|l| {
                matches!(l, Line::Finished(c, Outcome::Ran | Outcome::Unknown)
                    if usize::from(*c) == call)
            })
        };
        let before = |call: usize, other: usize| {
            let proposed = line(Line::Proposed((other / self.scene.calls) as u8));
            told(call).is_some_and(|told| proposed.is_some_and(|at| told < at))
        };
        // The same call of another turn's step, for the same words.
        let repeated = (call % self.scene.calls..all)
            .step_by(self.scene.calls)
            .filter(|other| *other != first && n.asked[*other].ran)
            .filter(|other| n.turns[*other / self.scene.calls].made == t.made)
            .any(|other| !before(other, first) && !before(first, other));
        let never = n.log.contains(&Line::Finished(first as u8, Outcome::Never));
        // The owner's own new message goes on while the stops are lost.
        let lost = n.stops.floor > 0 && t.owners;
        let stopped = n.cuts_told & !t.made != 0 || Self::paused(n) && !lost;
        // A steer asks for something else, so another call is meant.
        let steered = n
            .log
            .iter()
            .any(|l| matches!(l, Line::Said(m) if self.steers(*m)));
        if repeated && !steered {
            n.faults.push(Fault::Repeated);
        }
        if never {
            n.faults.push(Fault::MadeAfterAll);
        }
        if stopped {
            n.faults.push(Fault::RanAfterStopped);
        }
        if n.asked[call].late_yes {
            n.faults.push(Fault::SteeredCallRan);
        }
        n.asked[call].ran = true;
    }
}
