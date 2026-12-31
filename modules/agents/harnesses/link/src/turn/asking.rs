//! A message asked: kept, and answered in a turn of its own or by the
//! one already running.

use link_connection_contract::acp::NotStarted;
use link_interactions::stops::Holds;

use super::messages::Waits;
use super::*;

impl Harness {
    /// [`Self::ask`], and `told` its turn's answer as soon as it's whole,
    /// when the turn goes on after it: it summarizes what left the
    /// window. What it returns comes later, once the turn ends. `asked`,
    /// what its sender asked a message sent while another turn runs to
    /// do, in place of the spec's `[turns] busy`: one of [`Self::takes`].
    #[expect(
        clippy::too_many_arguments,
        reason = "the message and each connection its sender hears the turn on"
    )]
    pub async fn ask_told(
        &self,
        agent: &Agent,
        thread: &Thread,
        message: Event,
        pieces: mpsc::Sender<String>,
        begun: Option<tokio::sync::oneshot::Sender<()>>,
        told: Option<Telling>,
        mut asked: Option<Busy>,
    ) -> anyhow::Result<Asked> {
        if Self::is_quiet(thread, &message) {
            return self.compact_quiet(agent, thread).await;
        }
        let config = self.config(agent)?;
        let mut message = message;
        let commands = crate::commands::list(&config);
        let skills = config.opinions().commands.and_then(|c| c.skills) == Some(true);
        // A skill of its name, as its precedence says: a turn of its own.
        if let Some(asked) = self.skill_asked(agent, &message, skills, &commands)? {
            message.text = asked.text;
            message.evidence = Some(asked.evidence.into());
        }
        match crate::commands::asked(&message, &commands) {
            // A turn of its own, asked with the skill.
            Some(run) if run.command.does == crate::commands::Does::Learn => {
                message.text = crate::commands::learn(&run.arguments);
            }
            // A goal set is a turn of its own; shown or cleared, a command.
            Some(run)
                if run.command.does == crate::commands::Does::Goal
                    && !matches!(run.arguments.as_str(), "" | "--clear" | "clear") =>
            {
                message.text = crate::goal::set(&run.arguments);
            }
            // Given a message, that's the one it's for.
            Some(run)
                if matches!(run.command.does, crate::commands::Does::Busy(_))
                    && !run.arguments.is_empty() =>
            {
                if let crate::commands::Does::Busy(busy) = run.command.does {
                    asked = Some(busy);
                }
                message.text = run.arguments;
            }
            Some(run) => return self.command(agent, thread, &message, run, &pieces).await,
            None => {}
        }
        // When it came, its connection and who's speaking, at its head as
        // the spec says: kept with it, so it reads the same at every turn.
        if message.role == event::USER && message.now.is_none() {
            let secs = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_secs());
            message.now = crate::prompt::now(&config, thread, message.from.as_deref(), secs);
        }
        message.name_message()?;
        // Its own asker answers it here, never a recovery beside it.
        let _asking = self.stops.asking(&message);
        if let Some(asked) = off_runtime(|| self.held(agent, thread, &message))? {
            return Ok(asked);
        }
        let told = std::sync::Mutex::new(told);
        self.turn_or_steer(
            agent,
            thread,
            &message,
            (&pieces, &told),
            begun,
            (asked, busy(&config), config.lease().0),
        )
        .await
    }

    /// `message`, which nothing holds, answered in a turn of its own once
    /// it has the lease, renewed every `every`, or read by the one that
    /// runs, as it was `asked` to be, or else as `usual`.
    async fn turn_or_steer(
        &self,
        agent: &Agent,
        thread: &Thread,
        message: &Event,
        (pieces, told): (&mpsc::Sender<String>, &running::Told),
        mut begun: Option<tokio::sync::oneshot::Sender<()>>,
        (asked, usual, every): (Option<Busy>, Busy, std::time::Duration),
    ) -> anyhow::Result<Asked> {
        let holder = holder()?;
        // Its place among those waiting, by its ID, while another turn runs.
        let mut sending: Option<Sending<'_>> = None;
        let mut said: Option<Event> = None;
        let mut interrupted = false;
        let mut busy = asked;
        // It waits for a turn of its own.
        let mut own = false;
        let mut wait = Wait::new();
        loop {
            let mut ended = std::pin::pin!(self.compacting.waiting());
            ended.as_mut().enable();
            if let Some(given) = sending.as_ref().and_then(Sending::given) {
                return self
                    .tell_sender((agent, thread), given, (pieces, told), begun)
                    .await;
            }
            // By the clock on the wall, which goes on as a machine sleeps.
            let taken = std::time::SystemTime::now();
            let took = off_runtime(|| self.store.take_turn(agent, thread, &holder))?;
            if took != Took::Held {
                // Written while another turn ran, which read it and
                // answered it: nothing more to ask.
                if let Some(given) = sending.take().and_then(Sending::leave) {
                    self.end_lease(agent, thread, &holder);
                    return self
                        .tell_sender((agent, thread), given, (pieces, told), begun)
                        .await;
                }
                // The goal it goes on toward was stopped before it began.
                match self.goal_ended(agent, thread, message) {
                    Ok(false) => {}
                    ended => {
                        self.end_lease(agent, thread, &holder);
                        return ended.map(|_| Asked::Steered);
                    }
                }
                let ready = off_runtime(|| self.ready(agent, thread, message, said.as_ref(), took));
                let (event, read) = match ready {
                    Ok(ready) => ready,
                    Err(err) => {
                        self.end_lease(agent, thread, &holder);
                        return Err(err);
                    }
                };
                let read = match read {
                    Ok(read) => read,
                    Err(asked) => {
                        // What came as this held the lease was left to it.
                        if self.let_go_after(agent, thread, &holder, event.seq) {
                            self.answer_left(agent, thread, &holder).await;
                        }
                        // Another process's turn gave it to nobody here.
                        let Asked::Answered(answer) = asked else {
                            return Ok(asked);
                        };
                        let given = Given {
                            answer: *answer,
                            shown: true,
                            held: true,
                            for_chat: false,
                            part: Part::Whole,
                        };
                        return self
                            .tell_sender((agent, thread), given, (pieces, told), begun)
                            .await;
                    }
                };
                said = Some(event);
                // Asleep since it took the lease, it may have lost it.
                let slept = taken.elapsed().map_or(true, |since| since >= every);
                if slept && off_runtime(|| self.store.renew_turn(agent, thread, &holder)).is_err() {
                    continue;
                }
                tell_begun(&mut begun);
                let hearing = Caller::new(pieces, told, message.from_person());
                return self
                    .run(agent, thread, &holder, Some(read), hearing, Work::Answer)
                    .await;
            }
            // The owner's message, after a `/chat:queue` or `/chat:steer`
            // alone, does as that asked.
            let busy = match busy {
                Some(busy) => busy,
                None => {
                    let last = match message.is_owners() {
                        true => off_runtime(|| self.store.last_events(agent, thread, 8))?,
                        false => Vec::new(),
                    };
                    *busy.insert(crate::commands::busy_asked(&last).unwrap_or(usual))
                }
            };
            own |= busy != Busy::Steer;
            // Written at once, whatever happens next.
            let waiting = sending.get_or_insert_with(|| {
                let named = message.id.clone().unwrap_or_default();
                self.sending(agent, thread, named, message.from_person())
            });
            let event = match said.take() {
                Some(event) => event,
                None => {
                    let waits = match own {
                        true => Waits::ForItsTurn,
                        false => Waits::ForARead,
                    };
                    let kept = off_runtime(|| {
                        let events = self.tail(agent, thread)?;
                        self.keep_message(agent, thread, message, waits, events)
                    })?;
                    if kept.event.stopped {
                        return Ok(Asked::NotStarted(NotStarted::Held(Holds::Stopped)));
                    }
                    if !kept.new && !off_runtime(|| self.waits(agent, thread, &kept.event))? {
                        return Ok(Asked::Repeated);
                    }
                    waiting.named(kept.event.id.as_ref());
                    kept.event
                }
            };
            // A turn summarizing after its answer has given it: what came
            // after its last look waits for a turn of its own, even once
            // that ends.
            let whose = self.compacting.whose(agent, thread, event.seq);
            own |= event.queued || whose == Whose::Own;
            let owners = event.is_owners();
            said = Some(event);
            match busy {
                // The running turn reads it at its next round, or, done,
                // finds it after it ends. One that's looking for it now
                // says which first. It leaves before it looks whether the
                // turn runs, and a turn looks for one left once it ended.
                Busy::Steer if !own && whose == Whose::Running => {
                    waiting.leaving(true);
                    if off_runtime(|| self.store.turn_running(agent, thread)) {
                        if owners {
                            off_runtime(|| self.give_up_out(agent, thread));
                        }
                        return match sending.take().and_then(Sending::leave) {
                            Some(given) => {
                                self.tell_sender((agent, thread), given, (pieces, told), begun)
                                    .await
                            }
                            None => Ok(Asked::Steered),
                        };
                    }
                    waiting.leaving(false);
                }
                Busy::Interrupt if !interrupted => {
                    off_runtime(|| self.store.interrupt_turn(agent, thread))?;
                    interrupted = true;
                }
                _ => {}
            }
            // It waits for a turn of its own: sure to be answered here.
            if own {
                tell_begun(&mut begun);
            }
            wait.next(ended).await;
        }
    }
}

/// Tells whoever sent the message, once, that it's answered here.
fn tell_begun(begun: &mut Option<tokio::sync::oneshot::Sender<()>>) {
    if let Some(begun) = begun.take()
        && begun.send(()).is_err()
    {
        link_format::aside_failed("send to a listener", &"nothing is listening");
    }
}
