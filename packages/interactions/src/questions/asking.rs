//! Whoever asks: it writes the question, waits for its ending, and hands
//! the call over on a yes.

use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use link_files::nofollow::Locked;

use super::*;
use crate::stops::Out;
#[cfg(doc)]
use crate::stops::Stops;
use crate::watch::{Waker, Watch, Woke};

/// A question asked and not settled, held by the program that asked it.
/// Dropped unsettled, as when its program dies, nobody waits on it any
/// more, and the next [`Questions::sweep`] settles it.
pub struct Waiting {
    /// Its file holds the question's lock, for as long as this is.
    open: Open,
    pub(super) watch: Watch,
    /// How often it looks for its ending itself.
    pub(super) look: Duration,
    /// When its time is over, however the wall clock is set.
    pub(super) over: Instant,
}

impl Questions {
    /// Asks `asked`, and holds it until it's settled.
    pub fn ask(&self, asked: Asked) -> anyhow::Result<Waiting> {
        self.asking(asked, false)
    }

    /// Asks as [`ask`](Self::ask) does, refused if this title was asked
    /// about its call before. Of programs that ask at once, one does.
    pub fn ask_once(&self, asked: Asked) -> anyhow::Result<Waiting> {
        self.asking(asked, true)
    }

    fn asking(&self, asked: Asked, once: bool) -> anyhow::Result<Waiting> {
        validation::question(&asked.question)?;
        let left = until(asked.question.expires_at)?;
        // Watched first, so an ending just after the question isn't missed.
        let watch = self.watch();
        let over = Instant::now() + left;
        let (code, lock) = self.write_question(&asked, once)?;
        let waiting = Waiting {
            open: Open::new(self, code, asked, lock),
            watch,
            look: ENDING_LOOK,
            over,
        };
        // Whoever gives up a call leaves its mark, then looks for the
        // question. This looks for the mark once the question is there,
        // so one of the two sees the other.
        if waiting.given_up()? {
            waiting.open.end(How::GivenUp)?;
        }
        Ok(waiting)
    }

    /// Writes `question`, which nobody waits on, for its owner to answer
    /// until its time. It allows nothing. Gives its code.
    pub fn post(&self, question: QuestionSet) -> anyhow::Result<String> {
        validation::question(&question)?;
        until(question.expires_at)?;
        let asked = Asked {
            held: false,
            ..Asked::to_reply(question, None)?
        };
        Ok(self.write_question(&asked, false)?.0)
    }

    fn write_question(&self, asked: &Asked, once: bool) -> anyhow::Result<(String, std::fs::File)> {
        let called = asked
            .call
            .as_ref()
            .and_then(|call| call.conversation.as_ref());
        ensure!(
            [called, asked.conversation.as_ref()]
                .into_iter()
                .flatten()
                .all(|name| name.len() <= MAX_CONVERSATION_BYTES),
            "this question's conversation has a name longer than {MAX_CONVERSATION_BYTES} bytes"
        );
        let bytes = print_json(asked)?;
        // Its asker's alone, from looking for this one and counting what
        // waits until it's there to be found and counted.
        let _room = self.lock_asker(
            &asker(&asked.question.requester),
            Instant::now() + LOCK_WAIT,
        )?;
        if once && let Some(call) = &asked.call {
            ensure!(
                !self.was_asked(call, &asked.question.title)?,
                "this call asked its question already. It's asked once and isn't asked again"
            );
        }
        self.room(&asked.question.requester, bytes.len())?;
        for _ in 0..CODE_ATTEMPTS {
            let code = new_code()?;
            // Also one whose question is gone and whose files aren't yet.
            let taken = names(&self.open)?.iter().any(|name| {
                name.strip_prefix(&code)
                    .is_some_and(|rest| rest.starts_with('.'))
            });
            if taken || self.is_settled(&code)? {
                continue;
            }
            let name = Name::of(&code, asked)?.file();
            let Published::Mine(lock) =
                publish(&self.open, &name, &bytes, Lasts::Whole).context("writing a question")?
            else {
                continue;
            };
            // Another asker may have taken the same code just then.
            if self.codes()?.iter().filter(|one| **one == code).count() == 1 {
                return Ok((code, lock));
            }
            remove(&self.open, &name).context("taking back a question whose code is in use")?;
        }
        anyhow::bail!("every response code tried is in use")
    }

    /// The lock of whoever asks as `asker`, waited for until `until`. A
    /// sweep may remove its folder meanwhile.
    pub(super) fn lock_asker(&self, asker: &str, until: Instant) -> anyhow::Result<Locked> {
        crate::whole::lock(
            libc::LOCK_EX,
            until,
            || self.make_settled_folder(asker),
            || self.settled_folder(asker),
        )
        .with_context(|| format!("waiting for another question of {asker}"))?
        .with_context(|| {
            format!("another program has been asking as {asker} for too long. Try again")
        })
    }

    /// Whether `requester` may ask one more question, of `size` bytes.
    fn room(&self, requester: &Requester, size: usize) -> anyhow::Result<()> {
        let label = &requester.label;
        let agents = requester.source.as_str() == AGENT_SOURCE;
        let most = match agents {
            true => MAX_PROPOSAL_BYTES,
            false => MAX_QUESTION_BYTES,
        };
        ensure!(
            size <= most,
            "this question is too large: {size} bytes, of at most {most}. Ask about less at once"
        );
        let by = asker(requester);
        let now = now();
        let recent = |at: u64| now.saturating_sub(at) < DAY_SECS;
        let (mut waiting, mut bytes, mut today) = (0, size as u64, 0);
        for name in self.waiting()?.iter().filter(|name| name.asker == by) {
            match self.open.stat(OsStr::new(&name.file())) {
                Ok(stat) => {
                    waiting += 1;
                    bytes += stat.size;
                    today += usize::from(recent(stat.mtime));
                }
                Err(err) if err.kind() == ErrorKind::NotFound => {}
                Err(err) => return Err(err).context("counting the questions that wait"),
            }
        }
        ensure!(
            waiting < self.limits.waiting,
            "{label} has {waiting} questions waiting, the most Link keeps for it{}. \
             Answer one, then ask again",
            if agents {
                " ([connections] ask_waiting)"
            } else {
                ""
            }
        );
        // A question larger than its asker's part waits alone.
        ensure!(
            waiting == 0 || bytes <= MAX_ASKER_BYTES,
            "{label}'s {waiting} waiting questions fill what Link keeps for it. \
             Answer one, then ask again"
        );
        if agents && let Some(folder) = self.settled_folder(&by)? {
            for name in names(&folder)? {
                match folder.stat(OsStr::new(&name)) {
                    Ok(stat) => today += usize::from(recent(stat.mtime)),
                    Err(err) if err.kind() == ErrorKind::NotFound => {}
                    Err(err) => return Err(err).context("counting today's questions"),
                }
            }
        }
        ensure!(
            !agents || today < self.limits.per_day,
            "{label} asked its owner {today} questions in the last day, the most Link passes \
             on ([connections] ask_per_day). Go on without an answer, and ask again tomorrow"
        );
        Ok(())
    }
}

impl Waiting {
    pub fn code(&self) -> &str {
        &self.open.code
    }

    pub fn asked(&self) -> &Asked {
        &self.open.asked
    }

    /// Why its folder is looked at each second instead of watched, if it
    /// is.
    pub fn unwatched(&self) -> Option<String> {
        self.watch.unwatched()
    }

    /// Ends a [`wait`](Self::wait) from another thread, as its caller
    /// leaves.
    pub fn waker(&self) -> Waker {
        self.watch.waker()
    }

    /// Sleeps until the question ends, by an answer, at its time or
    /// otherwise. `None` if it was woken first.
    pub fn wait(&mut self) -> anyhow::Result<Option<Ending>> {
        loop {
            if let Some(ending) = self.ending()? {
                return Ok(Some(ending));
            }
            let sleeps = self.sleeps()?;
            if sleeps.is_zero() {
                self.open.end(How::TimedOut)?;
                continue;
            }
            if self.watch.wait(Some(sleeps)) == Woke::Called {
                return self.ending();
            }
        }
    }

    /// How long it sleeps before it looks again: none once its time is
    /// over.
    pub(super) fn sleeps(&self) -> anyhow::Result<Duration> {
        // Whichever comes first: the wall clock may be set back, and the
        // other may stand still as the machine sleeps.
        let left = until(self.open.asked.question.expires_at)?
            .min(self.over.saturating_duration_since(Instant::now()));
        Ok(left.min(self.look))
    }

    /// The ending, if the question has one yet.
    pub fn ending(&self) -> anyhow::Result<Option<Ending>> {
        let ending = self.open.any_ending()?;
        if ending
            .as_ref()
            .is_some_and(|ending| !self.open.is_mine(ending))
        {
            // Its own asker is done with it.
            remove(&self.open.questions.open, &self.open.ending_file())?;
            return Ok(None);
        }
        Ok(ending)
    }

    fn given_up(&self) -> anyhow::Result<bool> {
        match &self.open.asked.call {
            None => Ok(false),
            Some(call) => self.open.questions.is_given_up(call),
        }
    }

    /// Ends the question as `how`, unless it has ended. Gives how it did.
    pub fn end(&self, how: How) -> anyhow::Result<Ending> {
        self.open.end(how)?;
        self.ending()?
            .context("the question's ending can't be found")
    }

    /// Notes that the call is handed over now, so nobody ever says it
    /// wasn't. Refused unless the question ended with a yes to exactly
    /// `payload`, and only once. `out` says that no stop holds the call,
    /// and is kept until it's handed over. A call that names no
    /// conversation has only the lock ([`Stops::go_out_unnamed`]). The caller has checked that
    /// the grant and the tool are as they were. One that's refused is
    /// settled with [`Refused::outcome`], which its chats are told.
    pub fn start(&self, payload: &[u8], out: &Out) -> Result<(), Refused> {
        let question = &self.open.asked.question;
        let made_in = self.open.asked.call.as_ref();
        let made_in = made_in.and_then(|call| call.conversation.as_deref());
        let agent = &self.open.questions.agent;
        if agent != out.agent() || made_in != out.conversation() {
            let why = "the stops of another conversation were looked at";
            return Err(Refused::Failed(anyhow::anyhow!(why)));
        }
        let approval::Effect::Authorize(operation) = &question.effect else {
            return Err(Refused::NotAllowed);
        };
        if !self.ending()?.is_some_and(|ending| ending.is_yes(question)) {
            return Err(Refused::NotAllowed);
        }
        if link_digest::sha256(payload) != operation.payload_digest {
            return Err(Refused::AnotherCall);
        }
        if self.given_up()? {
            return Err(Refused::GivenUp);
        }
        let started = Started {
            question: question.id.clone(),
            at: now(),
        };
        let name = format!("{}{STARTED}", self.open.code);
        match put(&self.open.questions.open, &name, &started, Lasts::Always)? {
            Published::Mine(_) => Ok(()),
            Published::Taken => Err(Refused::HandedOver),
        }
    }

    /// Settles the question: it's over, and `outcome` came of it.
    pub fn settle(self, outcome: Outcome) -> anyhow::Result<Settled> {
        let ending = self
            .ending()?
            .context("a question is settled once it has ended")?;
        self.open.settle(ending, outcome)
    }
}

/// Why a call isn't handed over now.
#[derive(Debug)]
pub enum Refused {
    /// Its question has no yes.
    NotAllowed,
    /// The yes was to something else.
    AnotherCall,
    /// Its harness gave it up.
    GivenUp,
    /// It was handed over before.
    HandedOver,
    /// What it takes couldn't be read or written, for this reason, so it
    /// isn't.
    Failed(anyhow::Error),
}

impl Refused {
    /// What came of the call, to settle its question with.
    pub fn outcome(&self) -> Outcome {
        match self {
            Self::HandedOver => Outcome::NotKnown,
            _ => Outcome::NeverMade {
                why: self.to_string(),
            },
        }
    }
}

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotAllowed => f.write_str("This call wasn't allowed"),
            Self::AnotherCall => f.write_str("This isn't the call that was allowed"),
            Self::GivenUp => f.write_str("This call was given up"),
            Self::HandedOver => f.write_str("This call was handed over already"),
            Self::Failed(err) => {
                write!(f, "This call couldn't be handed over: {err:#}")
            }
        }
    }
}

impl std::error::Error for Refused {}

impl From<anyhow::Error> for Refused {
    fn from(err: anyhow::Error) -> Self {
        Self::Failed(err)
    }
}

/// How long it is until `at`, by the wall clock.
fn until(at: u64) -> anyhow::Result<Duration> {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .context("this machine's clock is before 1970")?;
    let left = Duration::from_secs(at).saturating_sub(now);
    // A second more, as `at` was counted from a whole one.
    ensure!(
        left.as_secs() <= MAX_WAIT_SECS + 1,
        "this question's time is further away than any may wait"
    );
    Ok(left)
}
