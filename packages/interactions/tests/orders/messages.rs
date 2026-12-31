//! The messages on their way to the log, and what a steer does.

use super::*;

impl Model {
    pub(super) fn messages(&self, s: &State, out: &mut Vec<State>) {
        // A connection reads its next message once a stop before it is
        // written. One sent from elsewhere waits for nothing.
        let busy = !self.scene.elsewhere
            && self.rules.written_at_receipt
            && s.commands.iter().any(|c| !c.written() && !c.over());
        for (at, kind) in s.to_come.iter().enumerate() {
            let caused = matches!(kind, Kind::Child | Kind::Goal);
            if !caused && busy || !Self::readable(s) {
                continue;
            }
            let mut n = s.clone();
            n.to_come.remove(at);
            self.notice(&mut n);
            // What comes back is from the first turn's work.
            let forged = *kind == Kind::Forged;
            let begun = Self::mask(s, |_| true);
            let written = Self::mask(s, |c| c.written());
            let first = caused && self.rules.stamp_by_cause;
            n.coming.push((
                Message {
                    id: n.ids,
                    kind: *kind,
                    made: if caused || forged { 0 } else { begun },
                    after: match self.scene.elsewhere || *kind == Kind::Firing {
                        _ if caused => 0,
                        true => written,
                        false => begun,
                    },
                    carries: match n.number.unwrap_or(0) {
                        _ if first => 0,
                        number if forged => number + 9,
                        number => number,
                    },
                    member: false,
                    stopped: false,
                },
                Way::Received,
            ));
            n.ids += 1;
            out.push(n);
        }
        let running = s
            .turns
            .iter()
            .any(|t| !matches!(t.at, At::Unborn | At::Over));
        for (at, (message, way)) in s.coming.iter().copied().enumerate() {
            let mut n = s.clone();
            // The turn it would start at once.
            let starts =
                s.lease.is_none() && s.known.is_some_and(|known| self.lets(known, message));
            let turn = starts
                .then(|| s.turns.iter().position(|t| t.at == At::Unborn))
                .flatten();
            match way {
                Way::Received => {
                    // The connection keeps a plain one behind the turn. A
                    // harness that hasn't begun to ask isn't up.
                    let up = s.known.is_some() || s.heard.is_some();
                    let deleting = s.stops.deleting && self.rules.deletion_waits;
                    if !up || message.kind == Kind::Ask && running || deleting {
                        continue;
                    }
                    if !Self::readable(s) {
                        continue;
                    }
                    self.notice(&mut n);
                    let caused = matches!(message.kind, Kind::Child | Kind::Goal | Kind::Forged);
                    let mut carries = message.carries;
                    if !self.rules.number_at_receipt && !caused {
                        carries = n.number.unwrap_or(0);
                        n.coming[at].0.carries = carries;
                    }
                    let above = carries > n.number.unwrap_or(0);
                    if above && !self.rules.lost_is_missing {
                        n.faults.push(Fault::HeldForNothing);
                    }
                    if carries < n.stops.stopped || above && self.rules.refuses_above {
                        n.coming.remove(at);
                        if Self::owed(s, message) {
                            n.faults.push(Fault::Stranded);
                        }
                        out.push(n);
                        continue;
                    }
                    if self.rules.hand_brings_news {
                        n.known = Some(match s.known {
                            Some(known) => known.newest(n.stops),
                            None => n.stops,
                        });
                    }
                    n.coming[at].1 = Way::Handed;
                }
                Way::Handed if turn.is_some() && self.rules.lease_first => {
                    let turn = turn.unwrap_or_default();
                    n.coming[at].1 = Way::Leased(turn as u8);
                    n.turns[turn].at = At::Landing;
                    n.turns[turn].read = s.log.len() as u8;
                    n.lease = Some((turn as u8, true));
                }
                Way::Leased(turn) => {
                    let turn = usize::from(turn);
                    let since = &s.log[usize::from(s.turns[turn].read)..];
                    // Its lease lapsed and another turn had it since, so
                    // it may be let go already: it starts over.
                    if since.iter().any(|l| matches!(l, Line::Began(_)))
                        && self.rules.fence_every_write
                    {
                        n.coming[at].1 = Way::Handed;
                        n.turns[turn].at = At::Over;
                        Self::let_go(&mut n, turn);
                    } else {
                        n.coming.remove(at);
                        n.log.push(self.lands(s, message));
                        n.turns[turn].at = At::Begin;
                    }
                }
                Way::Handed if turn.is_none() && self.rules.mark_first => {
                    n.coming[at].1 = Way::Marked;
                    if self.rules.mark_waiting {
                        n.marks.push(message.id);
                        n.marks.sort_unstable();
                        n.marks.dedup();
                    }
                }
                Way::Handed | Way::Marked => {
                    n.log.push(self.lands(s, message));
                    n.senders.push(message.id);
                    n.senders.sort_unstable();
                    if self.steers(message) && s.steer == Steer::Not {
                        n.steer = Steer::Ending;
                        self.cut_off(&mut n);
                    }
                    match way {
                        Way::Handed if turn.is_some() => _ = n.coming.remove(at),
                        Way::Handed => n.coming[at].1 = Way::Unmarked,
                        _ => _ = n.coming.remove(at),
                    }
                }
                Way::Unmarked => {
                    n.coming.remove(at);
                    if self.rules.mark_waiting {
                        n.marks.push(message.id);
                        n.marks.sort_unstable();
                    }
                }
            }
            out.push(n);
        }
    }

    /// The line of a message. A stop that came first may be forgotten
    /// one day, and its line never is.
    fn lands(&self, s: &State, message: Message) -> Line {
        let below = message.carries < s.known.unwrap_or_default().stopped;
        Line::Said(Message {
            stopped: below && self.rules.line_says_stopped,
            ..message
        })
    }

    /// Whether what's `known` lets `message` start.
    pub(super) fn lets(&self, known: News, message: Message) -> bool {
        let owners =
            matches!(message.kind, Kind::Ask | Kind::Steer | Kind::Queued) && !message.member;
        let held = known.floor > 0 && self.rules.loss_starts_owners && !owners;
        known.lets(message.carries) && !held && !message.stopped
    }

    /// The harness hangs up on its calls: one that's running ends with
    /// nobody knowing how.
    fn cut_off(&self, n: &mut State) {
        if self.rules.steer_lets_run {
            return;
        }
        for turn in 0..n.turns.len() {
            for (leg, call) in self.calls(turn).enumerate() {
                let running = matches!(n.asked[call].holder, Holder::Start | Holder::Run);
                if n.turns[turn].legs[leg] == Leg::Wait && running {
                    n.turns[turn].legs[leg] = Leg::Finish(Outcome::Unknown);
                    n.asked[call].hung_up = true;
                }
            }
        }
    }

    /// The harness ends the questions of the calls a steer voids. The
    /// bridge then answers each call, and nothing hangs up.
    pub(super) fn steer(&self, s: &State, out: &mut Vec<State>) {
        let harness = s.turns.len();
        if s.steer != Steer::Ending {
            return;
        }
        if s.routes[harness].is_some() {
            self.route(s, harness, out, |n, call, _| {
                n.asked[usize::from(call)].let_go = true;
            });
            return;
        }
        let waiting = (0..s.turns.len() * self.scene.calls).find(|&call| {
            let t = s.turns[self.turn_of(call)];
            let done = |l: &Line| matches!(l, Line::Finished(c, _) if usize::from(*c) == call);
            let rule = match t.at == At::Over {
                true => self.rules.steer_ends_left_calls,
                false => self.rules.steer_ends_calls,
            };
            rule && self.scene.asks
                && s.log.contains(&Line::Sent(call as u8))
                && !s.log.iter().any(done)
                && !s.asked[call].let_go
        });
        let mut n = s.clone();
        match waiting {
            Some(call) => n.routes[harness] = Some((call as u8, Asking::Look)),
            None => n.steer = Steer::Told,
        }
        out.push(n);
    }
}
