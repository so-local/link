//! What the owner stops, pauses, resumes and deletes, how the harness
//! hears of it, and what goes wrong.

use super::*;

impl Model {
    /// The number, one above `from`.
    fn rise(&self, n: &mut State, from: Option<u8>) -> u8 {
        n.top += 1;
        let number = match self.rules.one_number {
            true => n.top,
            false => from.unwrap_or(0) + 1,
        };
        n.number = Some(number);
        number
    }

    /// Whether a program may read the number: one that finds it lost
    /// makes it again, and waits for the lock to.
    pub(super) fn readable(s: &State) -> bool {
        s.number.is_some() || s.writer.is_none()
    }

    /// A program that reads the number finds it lost: it's made again,
    /// above every one given, and all that's older is held.
    pub(super) fn notice(&self, n: &mut State) {
        if n.number.is_some() {
            return;
        }
        match self.rules.loss_holds {
            true => {
                let floor = self.rise(n, None);
                n.stops = News {
                    changed: floor,
                    floor,
                    told: false,
                    ..n.stops
                };
            }
            false => n.number = Some(0),
        }
    }

    pub(super) fn mask(s: &State, which: impl Fn(&Command) -> bool) -> u8 {
        let bits = s.commands.iter().enumerate();
        bits.filter(|(_, c)| which(c)).map(|(at, _)| 1 << at).sum()
    }

    /// Whether every stop so far came before `message`, so that it's owed
    /// an answer.
    pub(super) fn owed(s: &State, message: Message) -> bool {
        message.kind != Kind::Forged && s.ever_cut & !message.after == 0
    }

    /// Whether the owner has read "Paused" and lifted nothing since.
    pub(super) fn paused(s: &State) -> bool {
        let of = |act: Act| s.commands.iter().filter(move |c| c.act == act);
        // A chat that's deleted takes its pause along.
        let lifts = || of(Act::Resume).chain(of(Act::Delete));
        of(Act::Pause)
            .filter(|c| c.phase == Phase::Told)
            .any(|pause| lifts().all(|c| c.written() && c.number < pause.number))
    }

    pub(super) fn owner(&self, s: &State, out: &mut Vec<State>) {
        let free = s.commands.iter().all(|c| c.over());
        // One chat's next command is read once its last is written.
        let read = self.scene.elsewhere
            || !self.rules.written_at_receipt
            || s.commands.iter().all(|c| c.written() || c.over());
        let next = match self.scene.acts.get(usize::from(s.acts)) {
            // Told that the stops were lost, the owner looks and resumes.
            _ if free && s.stops.told => Some((Act::Resume, 0)),
            Some(act) if free || self.scene.at_once && read => Some((*act, 1)),
            _ => None,
        };
        if let Some((act, taken)) = next {
            let mut n = s.clone();
            n.acts += taken;
            n.commands.push(Command {
                act,
                phase: Phase::Received,
                number: 0,
                wrote: News::default(),
            });
            out.push(n);
        }
        for at in 0..s.commands.len() {
            self.command(s, at, out);
        }
        // Whoever found the loss may be another program than the one that
        // tells its owner, and any time may pass between.
        if s.stops.floor > 0 && !s.stops.told && s.writer.is_none() {
            let mut n = s.clone();
            n.stops.told = true;
            // Its harness hears what holds in all of the agent.
            let hears = |known: News| News {
                floor: s.stops.floor,
                told: true,
                ..match self.rules.agents_news_apart {
                    true => known,
                    false => News {
                        changed: s.stops.floor,
                        ..News::default()
                    },
                }
            };
            n.known = s.known.map(hears);
            let paused = |known: Option<News>| known.is_some_and(|known| known.paused);
            if s.stops.paused && paused(s.known) && !paused(n.known) {
                n.faults.push(Fault::Forgot);
            }
            out.push(n);
        }
    }

    fn command(&self, s: &State, at: usize, out: &mut Vec<State>) {
        let Command {
            act, phase, wrote, ..
        } = s.commands[at];
        let mut n = s.clone();
        let locks = self.rules.one_writer;
        let me = Some(at as u8);
        match phase {
            Phase::Told => return,
            Phase::Died => {
                // The bridge goes on with a deletion that nobody finished.
                let its = s.stops.deletion == s.commands[at].number;
                let its = its || !self.rules.deletion_numbered;
                if act == Act::Delete && s.stops.deleting && its {
                    n.commands[at].phase = Phase::Ending;
                    out.push(n);
                }
                return;
            }
            Phase::Received if !locks => {
                self.notice(&mut n);
                // The clock, or one more than what it read.
                n.top += 1;
                n.commands[at].phase = Phase::Copied(n.top, n.stops);
                out.push(n);
            }
            Phase::Received if s.writer.is_some() => {}
            Phase::Received => {
                self.notice(&mut n);
                let number = n.number;
                n.commands[at].number = self.rise(&mut n, number);
                n.commands[at].phase = Phase::Raised(n.stops);
                n.writer = me.filter(|_| self.rules.one_hold);
                out.push(n);
            }
            Phase::Copied(number, copy) => {
                n.number = Some(number);
                n.commands[at].number = number;
                n.commands[at].phase = Phase::Raised(copy);
                out.push(n);
            }
            Phase::Raised(_) if locks && s.writer.is_some() && s.writer != me => {}
            Phase::Raised(copy) => {
                // In one hold it writes what it read, though that was lost
                // meanwhile.
                if !locks {
                    n.stops = copy;
                } else if self.rules.one_hold {
                    n.stops = News {
                        floor: s.stops.floor,
                        told: s.stops.told,
                        ..copy
                    };
                }
                self.stop(&mut n, at);
                n.writer = None;
                out.push(n);
            }
            Phase::Ending => {
                // One question at a time: another may open meanwhile.
                match n
                    .asked
                    .iter_mut()
                    .find(|a| a.question && a.ending.is_none())
                {
                    Some(asked) => {
                        asked.ending = Some(Ending::Other);
                        asked.by = OTHER;
                    }
                    None => n.commands[at].phase = Phase::Barrier,
                }
                out.push(n);
            }
            Phase::Barrier if s.going > 0 && self.rules.command_waits => {}
            Phase::Barrier => {
                n.commands[at].phase = Phase::Telling;
                out.push(n);
            }
            // A deletion waits for the harness, which has the log.
            Phase::Telling if act == Act::Delete && s.known.is_none() => {}
            Phase::Telling => {
                // One that's down isn't told: it asks as it starts.
                if self.rules.command_tells {
                    n.known = s.known.map(|known| known.newest(wrote));
                    if self.rules.listens_first {
                        n.heard = s.heard.map(|heard| heard.newest(wrote));
                    }
                    if act != Act::Resume && s.known.is_some() {
                        self.end_turns(&mut n, at);
                    }
                }
                if matches!(act, Act::Stop | Act::Delete) {
                    n.cuts_told |= n.cuts & 1 << at;
                }
                if act == Act::Delete {
                    if self.rules.deletion_raises && s.writer.is_some() {
                        return;
                    }
                    let its = |news: News| {
                        let one = news.deleting && news.deletion == n.commands[at].number;
                        one || !self.rules.deletion_numbered
                    };
                    let (erases, finishes) = (n.known.is_some_and(its), its(n.stops));
                    if erases {
                        self.erase(&mut n);
                    }
                    n.stops.deleting &= !finishes;
                    n.stops.gone |= finishes;
                    if finishes && self.rules.deletion_raises {
                        let from = n.number;
                        n.stops.changed = self.rise(&mut n, from);
                        n.known = n.known.map(|known| known.newest(n.stops));
                    }
                }
                n.commands[at].phase = Phase::Told;
                out.push(n);
            }
        }
        if s.owner_dies > 0 {
            let mut n = s.clone();
            n.owner_dies -= 1;
            n.commands[at].phase = Phase::Died;
            if n.writer == me {
                n.writer = None;
            }
            out.push(n);
        }
    }

    /// A command writes its conversation's stop.
    fn stop(&self, n: &mut State, at: usize) {
        let Command { act, number, .. } = n.commands[at];
        n.stops.changed = number;
        n.stops.gone = false;
        match act {
            Act::Stop | Act::Delete => {
                n.stops.stopped = number;
                n.stops.deleting |= act == Act::Delete;
                n.stops.paused &= act != Act::Delete;
                if act == Act::Delete {
                    n.stops.deletion = number;
                }
                n.cuts |= 1 << at;
                n.ever_cut |= 1 << at;
            }
            Act::Pause => {
                n.stops.paused = true;
                if !self.rules.pause_is_state {
                    n.stops.stopped = number;
                }
            }
            Act::Resume => {
                // What was stopped and lost goes on, as they were told.
                if n.stops.told && n.stops.stopped == 0 {
                    (n.cuts, n.cuts_told) = (0, 0);
                }
                n.stops.paused = false;
                if n.stops.told || !self.rules.resume_lifts_told {
                    n.stops.floor = 0;
                    n.stops.told = false;
                }
            }
        }
        n.commands[at].phase = match act {
            Act::Resume => Phase::Telling,
            _ => Phase::Ending,
        };
        n.commands[at].wrote = n.stops;
    }

    /// The harness ends the turns a command is for. One that hasn't asked
    /// its model yet looks at what the harness knows before it does.
    fn end_turns(&self, n: &mut State, at: usize) {
        for turn in 0..n.turns.len() {
            let t = n.turns[turn];
            if !matches!(t.at, At::Propose | At::Calls | At::Answer) {
                continue;
            }
            if t.number >= n.commands[at].number {
                if self.rules.ends_older {
                    continue;
                }
                n.faults.push(Fault::EndedLater);
            }
            n.turns[turn].at = At::Look;
            n.routes[turn] = None;
            self.hang_up(n, turn);
        }
    }

    fn erase(&self, n: &mut State) {
        let lost = (0..n.log.len()).any(|at| match n.log[at] {
            Line::Said(message) => Self::owed(n, message) && !Self::truly_answered(n, at),
            _ => false,
        });
        if lost {
            n.faults.push(Fault::Stranded);
        }
        for (_, way) in &mut n.coming {
            if matches!(way, Way::Leased(_)) {
                *way = Way::Handed;
            }
        }
        for turn in 0..n.turns.len() {
            if n.turns[turn].at != At::Unborn {
                n.turns[turn].at = At::Over;
                n.routes[turn] = None;
                self.hang_up(n, turn);
            }
            (n.turns[turn].read, n.turns[turn].shown) = (0, 0);
        }
        for asked in n.asked.iter_mut().filter(|a| a.holder != Holder::None) {
            asked.old = true;
        }
        if n.steer == Steer::Ending && self.rules.deletion_ends_steer {
            n.steer = Steer::Unsaid;
            *n.routes.last_mut().unwrap() = None;
        }
        n.log.clear();
        n.senders.clear();
        n.marks.clear();
        n.lease = None;
        if !self.rules.one_number {
            n.number = Some(0);
            n.stops = News::default();
        }
    }

    pub(super) fn wrong(&self, s: &State, out: &mut Vec<State>) {
        if let Some((holder, true)) = s.lease {
            let dead = s.turns[usize::from(holder)].at == At::Over;
            if dead || s.lapses > 0 {
                let mut n = s.clone();
                n.lease = Some((holder, false));
                n.lapses -= u8::from(!dead);
                out.push(n);
            }
        }
        if s.loses > 0 {
            let mut n = s.clone();
            n.loses -= 1;
            n.number = None;
            if !self.scene.keeps_chats {
                n.stops = News::default();
            }
            out.push(n);
        }
        let rests = |t: &Turn| matches!(t.at, At::Unborn | At::Over);
        // Long after a chat was deleted, nothing of it is on its way.
        let late = |kind: &Kind| matches!(kind, Kind::Child | Kind::Goal);
        let past = s.coming.is_empty()
            && !s.to_come.iter().any(late)
            && s.turns.iter().all(rests)
            && s.commands.iter().all(|c| c.over())
            && !s
                .asked
                .iter()
                .any(|a| !matches!(a.holder, Holder::None | Holder::Done(_) | Holder::Crashed));
        let over = s.stops.gone && !(s.stops.paused && self.rules.sweep_keeps_pauses);
        if s.sweeps > 0 && past && over && s.writer.is_none() {
            let mut n = s.clone();
            n.sweeps -= 1;
            n.stops = News {
                changed: s.stops.floor,
                floor: s.stops.floor,
                told: s.stops.told,
                ..News::default()
            };
            out.push(n);
        }
        if s.crashes > 0 && s.turns.iter().all(rests) && (s.known.is_some() || s.heard.is_some()) {
            let mut n = s.clone();
            n.crashes -= 1;
            self.harness_died(&mut n);
            out.push(n);
        }
        self.starts(s, out);
        self.stranded(s, out);
    }

    /// A harness that starts asks what's stopped, and then takes it in.
    fn starts(&self, s: &State, out: &mut Vec<State>) {
        let mut n = s.clone();
        match (s.known, s.heard) {
            (_, Some(heard)) => {
                n.known = Some(match s.known {
                    Some(known) => known.newest(heard),
                    None => heard,
                });
                n.heard = None;
            }
            (None, None) if self.rules.start_asks => {
                if !Self::readable(s) {
                    return;
                }
                self.notice(&mut n);
                n.heard = Some(n.stops);
            }
            (None, None) => n.known = Some(News::default()),
            (Some(_), None) => return,
        }
        out.push(n);
    }

    /// Nothing runs, nothing is on its way, the owner has nothing to lift,
    /// and a message still waits with nothing to start it.
    fn stranded(&self, s: &State, out: &mut Vec<State>) {
        let resting = s
            .turns
            .iter()
            .all(|t| matches!(t.at, At::Unborn | At::Over))
            && s.lease.is_none()
            && s.coming.is_empty()
            && s.known.is_some()
            && s.heard.is_none()
            && s.number.is_some();
        let told = s.commands.iter().all(|c| c.phase == Phase::Told);
        if !resting || !told || Self::paused(s) || s.stops.floor > 0 {
            return;
        }
        let waits = (0..s.log.len()).any(|at| {
            let Line::Said(message) = s.log[at] else {
                return false;
            };
            let starts = self.wanted(s, message.id)
                && (s.senders.contains(&message.id) || s.marks.contains(&message.id));
            Self::owed(s, message) && !Self::truly_answered(s, at) && !starts
        });
        if waits {
            let mut n = s.clone();
            n.faults.push(Fault::Stranded);
            out.push(n);
        }
    }
}
