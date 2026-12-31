//! One call's question, and finding out what came of it.

use super::*;

impl Model {
    pub(super) fn holder(&self, s: &State, call: usize, out: &mut Vec<State>) {
        let a = s.asked[call];
        let to = |holder: Holder| {
            let mut n = s.clone();
            n.asked[call].holder = holder;
            n
        };
        match a.holder {
            Holder::Crashed => return self.tidy(s, call, out),
            Holder::None => {
                let first = self.twin(call).filter(|first| *first < call);
                if first.is_some_and(|first| s.asked[first].holder != Holder::None) {
                    out.push(to(Holder::Open));
                }
                return;
            }
            Holder::Done(_) => return,
            // One that needs no yes goes straight to the check.
            Holder::Open if !self.scene.asks => {
                let mut n = to(Holder::Run);
                self.check(&mut n, call);
                out.push(n);
            }
            Holder::Open => {
                let mut n = to(Holder::Wait);
                n.asked[call].question = true;
                let named_so = (call % self.scene.calls..s.asked.len()).step_by(self.scene.calls);
                let old = |other: usize| s.asked[other].old && s.asked[other].given_up;
                if !self.rules.names_once && named_so.into_iter().any(old) {
                    n.faults.push(Fault::HeldForNothing);
                }
                out.push(n);
            }
            Holder::Wait => match a.ending {
                Some(Ending::Yes) => out.push(to(Holder::Check)),
                Some(Ending::Other) => {
                    let mut n = to(Holder::Settle);
                    n.asked[call].settled = Some(Outcome::Never);
                    out.push(n);
                }
                None if a.given_up || a.hung_up && self.rules.end_before_never => {
                    let mut n = s.clone();
                    n.asked[call].ending = Some(Ending::Other);
                    n.asked[call].by = OTHER;
                    out.push(n);
                }
                None => {}
            },
            Holder::Check => {
                let mut n = to(Holder::Start);
                match a.given_up {
                    true => {
                        n.asked[call].holder = Holder::Settle;
                        n.asked[call].settled = Some(Outcome::Never);
                    }
                    false => self.check(&mut n, call),
                }
                out.push(n);
            }
            Holder::Start => {
                let mut n = to(Holder::Run);
                n.asked[call].started = true;
                out.push(n);
            }
            Holder::Run => {
                let mut n = to(Holder::Settle);
                self.ran(&mut n, call);
                n.going -= 1;
                if !self.scene.asks {
                    n.asked[call].holder = Holder::Done(Outcome::Ran);
                }
                out.push(n);
            }
            Holder::Settle => {
                let mut n = to(Holder::Remove);
                n.asked[call].settled = a.settled.or(Some(Outcome::Ran));
                n.asked[call].settled_by = a.by;
                out.push(n);
            }
            Holder::Remove => {
                let mut n = to(Holder::Clear);
                n.asked[call].question = false;
                out.push(n);
            }
            Holder::Clear => {
                let came = a.settled.unwrap_or(Outcome::Ran);
                let mut n = to(Holder::Done(came));
                n.asked[call].ending = None;
                n.asked[call].started = false;
                out.push(n);
            }
        }
        if s.bridge_crashes > 0 {
            let mut n = to(Holder::Crashed);
            n.bridge_crashes -= 1;
            if matches!(a.holder, Holder::Start | Holder::Run) {
                n.going -= 1;
            }
            // A settling file is written whole, or not at all.
            if a.holder == Holder::Settle {
                n.asked[call].settled = None;
            }
            out.push(n);
        }
    }

    /// The bridge looks for a stop, and holds the lock until the call is
    /// out.
    fn check(&self, n: &mut State, call: usize) {
        self.notice(n);
        if n.stops.lets(n.turns[self.turn_of(call)].number) {
            n.going += 1;
            return;
        }
        n.asked[call].refused = Self::mask(n, |c| c.written());
        if self.rules.refusal_brings_news {
            n.known = n.known.map(|known| known.newest(n.stops));
        }
        n.asked[call].holder = match self.scene.asks {
            true => {
                n.asked[call].settled = Some(Outcome::Refused);
                Holder::Settle
            }
            false => Holder::Done(Outcome::Refused),
        };
    }

    /// The owner's yes: a look at the question, the yes linked, and
    /// what they're told.
    pub(super) fn answer(&self, s: &State, call: usize, out: &mut Vec<State>) {
        let a = s.asked[call];
        // Settling is one file, seen once it's whole.
        let settled = a.settled.is_some() && a.holder != Holder::Settle;
        for who in 0..self.scene.yeses {
            let mut n = s.clone();
            let asked = &mut n.asked[call];
            match a.answering[who] {
                // With one answer in the scene, it looks and links at once.
                Answering::Not if a.question && self.scene.yeses == 1 => {
                    asked.answering[who] = Answering::Told;
                    let held = !matches!(a.holder, Holder::Crashed);
                    if a.ending.is_none() && !settled && held {
                        self.link_yes(s, asked, call, who);
                    }
                }
                Answering::Not if a.question => {
                    let held = !matches!(a.holder, Holder::Crashed);
                    asked.answering[who] = match a.ending.is_none() && !settled && held {
                        true => Answering::Looked,
                        false => Answering::Told,
                    };
                }
                Answering::Looked if a.ending.is_some() => {
                    asked.answering[who] = Answering::Lost(a.by);
                }
                Answering::Lost(by) => {
                    asked.answering[who] = Answering::Told;
                    let looks = self.rules.loser_looks_again;
                    if settled && !looks && by != a.settled_by {
                        n.faults.push(Fault::Misled);
                    }
                }
                Answering::Looked => {
                    asked.answering[who] = Answering::Linked;
                    self.link_yes(s, asked, call, who);
                }
                Answering::Linked => {
                    asked.answering[who] = Answering::Told;
                    let mine = a.settled_by == who as u8;
                    let over = settled && !(mine && self.rules.settled_names_ending);
                    let counted = !(over && self.rules.yes_looks_again);
                    if !counted && a.by == who as u8 {
                        asked.ending = None;
                    }
                    if counted != (!settled || mine) {
                        n.faults.push(Fault::Misled);
                    }
                }
                _ => continue,
            }
            out.push(n);
        }
    }

    fn link_yes(&self, s: &State, asked: &mut Asked, call: usize, who: usize) {
        asked.ending = Some(Ending::Yes);
        if self.scene.yeses > 1 {
            asked.by = who as u8;
        }
        let steer = |l: &Line| matches!(l, Line::Said(m) if m.kind == Kind::Steer);
        let shown = usize::from(s.turns[self.turn_of(call)].shown);
        asked.late_yes =
            s.steer == Steer::Told && s.log.iter().position(steer).is_some_and(|at| at >= shown);
    }

    /// The agent's bridge settling what a crashed one left. Ending it
    /// first, it settles only what can't run any more.
    pub(super) fn tidy(&self, s: &State, call: usize, out: &mut Vec<State>) {
        let a = s.asked[call];
        if !a.question && a.ending.is_none() && !a.started {
            return;
        }
        let mut n = s.clone();
        let asked = &mut n.asked[call];
        match (a.settled, a.ending) {
            (Some(_), _) => {
                asked.question = false;
                asked.ending = None;
                asked.started = false;
            }
            (None, None) => {
                asked.ending = Some(Ending::Other);
                asked.by = OTHER;
            }
            (None, Some(_)) => {
                asked.settled_by = a.by;
                asked.settled = Some(match a.started {
                    true => Outcome::Unknown,
                    false => Outcome::Never,
                });
            }
        }
        out.push(n);
    }

    /// The mark, which each question of `call` looks for.
    fn give_up(&self, n: &mut State, call: u8) {
        let call = usize::from(call);
        n.asked[call].given_up = true;
        if let Some(twin) = self.twin(call) {
            n.asked[twin].given_up = true;
        }
    }

    /// A step of `who` finding out what came of a call, given it up.
    pub(super) fn route(
        &self,
        s: &State,
        who: usize,
        out: &mut Vec<State>,
        then: impl Fn(&mut State, u8, Outcome),
    ) {
        let Some((call, at)) = s.routes[who] else {
            return;
        };
        let a = s.asked[usize::from(call)];
        // Settling is one file, seen once it's whole.
        let settled = match a.holder {
            Holder::Settle => None,
            _ => a.settled,
        };
        let held = !matches!(a.holder, Holder::Crashed | Holder::Done(_) | Holder::None);
        let mut n = s.clone();
        let first = call % (self.scene.turns * self.scene.calls) as u8;
        // Of a call asked about twice, "never" is said once it's so of
        // both.
        let next = self.twin(usize::from(call)).filter(|_| call == first);
        let say = |mut n: State, came: Outcome| {
            n.routes[who] = None;
            match next {
                Some(next) if came == Outcome::Never && self.rules.end_before_never => {
                    n.routes[who] = Some((next as u8, Asking::Look));
                }
                _ => then(&mut n, first, came),
            }
            n
        };
        let mut go = |mut n: State, at: Asking| {
            n.routes[who] = Some((call, at));
            out.push(n);
        };
        if !self.rules.end_before_never {
            let came = match (settled, a.question, a.started) {
                (Some(came), _, _) => came,
                (None, true, false) => Outcome::Never,
                _ => Outcome::Unknown,
            };
            out.push(say(n, came));
            return;
        }
        match at {
            Asking::Look
                if self.rules.mark_given_up && self.rules.mark_first_always && !a.given_up =>
            {
                self.give_up(&mut n, call);
                go(n, Asking::Look);
            }
            Asking::Look | Asking::LookAgain => match (settled, a.question) {
                (Some(came), _) => out.push(say(n, came)),
                (None, true) => go(n, Asking::End),
                (None, false) if call != first => out.push(say(n, Outcome::Never)),
                (None, false) if at == Asking::Look && self.rules.mark_given_up && !a.given_up => {
                    self.give_up(&mut n, call);
                    go(n, Asking::LookAgain);
                }
                (None, false) => out.push(say(n, Outcome::Unknown)),
            },
            Asking::End => match a.ending {
                None => {
                    n.asked[usize::from(call)].ending = Some(Ending::Other);
                    n.asked[usize::from(call)].by = OTHER;
                    let steered = |l: &Line| matches!(l, Line::Said(m) if m.kind == Kind::Steer);
                    if who == s.turns.len() && !s.log.iter().any(steered) {
                        n.faults.push(Fault::Interrupted);
                    }
                    go(n, Asking::Won);
                }
                Some(_) => {
                    // Allowed and not made yet, it isn't made from here.
                    if self.rules.mark_given_up {
                        self.give_up(&mut n, call);
                    }
                    go(n, Asking::Lost);
                }
            },
            Asking::Won => match settled {
                Some(came) if self.rules.settled_after_win => {
                    n.asked[usize::from(call)].ending = None;
                    out.push(say(n, came));
                }
                _ => out.push(say(n, Outcome::Never)),
            },
            // A steer needs the question ended, not what came of it.
            Asking::Lost if who == s.turns.len() => {
                out.push(say(n, Outcome::Unknown));
            }
            Asking::Lost => match a.ending {
                Some(Ending::Other) => out.push(say(n, settled.unwrap_or(Outcome::Never))),
                Some(Ending::Yes) if self.rules.lock_before_started => {
                    // It waits while the bridge may still send it.
                    if !held {
                        go(n, Asking::Free);
                    }
                }
                Some(Ending::Yes) => match a.started {
                    true => out.push(say(n, Outcome::Unknown)),
                    false => go(n, Asking::StartedFirst),
                },
                None => go(n, Asking::Look),
            },
            Asking::Free => match self.rules.started_read_first {
                true => go(n, Asking::Started(a.started)),
                false => go(n, Asking::Settled(settled)),
            },
            Asking::Started(started) => out.push(say(n, last(started, settled))),
            Asking::Settled(settled) => out.push(say(n, last(a.started, settled))),
            Asking::StartedFirst => {
                if !held {
                    out.push(say(n, Outcome::Never));
                }
            }
        }
    }
}

/// What came of a call that can't run any more, from its two files.
fn last(started: bool, settled: Option<Outcome>) -> Outcome {
    settled.unwrap_or(match started {
        true => Outcome::Unknown,
        false => Outcome::Never,
    })
}
