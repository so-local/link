//! Whoever ends a question: a person's answer, a stop, or its time.

use super::*;

/// A question as another program finds it.
pub struct Open {
    pub(super) questions: Questions,
    pub code: String,
    pub asked: Asked,
    /// The file it was read from, whose lock its asker holds.
    file: std::fs::File,
}

/// A question that waits, or one that's over.
pub enum Found {
    Open(Box<Open>),
    Settled(Box<Settled>),
}

/// Whether the person who answers has seen the question.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shown {
    /// This program has just shown them all of it.
    Here,
    /// It was asked in the chat they answer from.
    InChat,
}

/// What came of an answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Said {
    /// It's the one that counts.
    Counted,
    /// The question had ended, as this says.
    Ended(Box<Ending>),
    /// It's saved, and most likely counts. Whether the question had ended
    /// just before couldn't be read, as this says.
    Unconfirmed(String),
    /// It's neither a yes nor a no to something to allow, so it allows
    /// nothing and ends nothing: the question still waits.
    Unclear,
}

/// What came of trying to end a question.
pub(super) enum Tried {
    Won(Ending),
    Lost(Ending),
    /// This one's ending has the name. Whether the question was settled
    /// before it couldn't be read, for this reason.
    Unsure(Ending, String),
}

impl Tried {
    /// The ending found, or this one's.
    pub(super) fn ending(self) -> Ending {
        match self {
            Self::Won(ending) | Self::Lost(ending) | Self::Unsure(ending, _) => ending,
        }
    }
}

impl Questions {
    /// Every question that waits. One that can't be read is said on this
    /// program's log and left out.
    pub fn list(&self) -> anyhow::Result<Vec<Open>> {
        let mut found = Vec::new();
        for name in self.waiting()? {
            match self.load(name) {
                Ok(Some(open)) => found.push(open),
                Ok(None) => {}
                Err(err) => link_format::aside_failed("read a question", &format!("{err:#}")),
            }
        }
        Ok(found)
    }

    /// The question that waits as `code`, as a person types it.
    pub fn find(&self, code: &str) -> anyhow::Result<Option<Open>> {
        let code = code.to_ascii_lowercase();
        match self.waiting()?.into_iter().find(|name| name.code == code) {
            Some(name) => self.load(name),
            None => Ok(None),
        }
    }

    /// Answers the question `code` as [`Open::answer`] does, and tells an
    /// answer to one that's settled how it ended: that it counted, if it's
    /// the one that did, delivered again. `None` if there's no such
    /// question.
    pub fn answer(
        &self,
        code: &str,
        by: Ingress,
        value: ResponseValue,
        event: TransportEventId,
        shown: Shown,
    ) -> anyhow::Result<Option<Said>> {
        if let Some(open) = self.find(code)? {
            return open.answer(by, value, event, shown).map(Some);
        }
        let Some(settled) = self.settled(&code.to_ascii_lowercase())? else {
            return Ok(None);
        };
        may_answer(&settled.recipient, &by, shown, || Ok(settled.places))?;
        let mine = How::Answered { by, value, event };
        Ok(Some(said(settled.ending, &mine)))
    }

    /// The question `id` that `requester` asked, for whoever asks what came
    /// of it.
    pub fn requested(
        &self,
        requester: &Requester,
        id: &RequestId,
    ) -> anyhow::Result<Option<Found>> {
        let by = asker(requester);
        for name in self.waiting()?.into_iter().filter(|name| name.asker == by) {
            if let Some(open) = self
                .load(name)?
                .filter(|open| open.asked.question.id == *id)
            {
                return Ok(Some(Found::Open(Box::new(open))));
            }
        }
        // Looked for second: a question is settled before it goes.
        self.settled_as(|one| one == by, |settled| settled.ending.question == *id)
    }

    /// The question that `message` on the chat `route` asks, for a reply to
    /// it.
    pub fn asked_by(&self, route: &str, message: &str) -> anyhow::Result<Option<Found>> {
        let there = |places: &[Place]| {
            let mut places = places.iter().filter(|place| place.route == route);
            places.any(|place| place.messages.iter().any(|one| one == message))
        };
        for open in self.list()? {
            match open.places() {
                Ok(places) if there(&places) => return Ok(Some(Found::Open(Box::new(open)))),
                Ok(_) => {}
                Err(err) => {
                    let what = format!("read where the question {} was asked", open.code);
                    link_format::aside_failed(&what, &format!("{err:#}"));
                }
            }
        }
        self.settled_as(|_| true, |settled| there(&settled.places))
    }

    /// The settled question `is` finds, in the folders of the askers `whose`
    /// takes. One that can't be read is said on this program's log.
    fn settled_as(
        &self,
        whose: impl Fn(&str) -> bool,
        is: impl Fn(&Settled) -> bool,
    ) -> anyhow::Result<Option<Found>> {
        for at in self.settled_where(whose, |_| true)? {
            match self.settled_at(&at) {
                Ok(Some(settled)) if is(&settled) => {
                    return Ok(Some(Found::Settled(Box::new(settled))));
                }
                Ok(_) => {}
                // Damaged, too large, or a newer Link's: it hides no other.
                Err(err) => {
                    link_format::aside_failed("read a settled question", &format!("{err:#}"));
                }
            }
        }
        Ok(None)
    }

    /// Whether a program waits on an answer, so its agent mustn't sleep.
    pub fn any_held(&self) -> anyhow::Result<bool> {
        for name in self.waiting()? {
            if let Some(file) = self.open_file(&name)?
                && is_held(&file)?
            {
                return Ok(true);
            }
        }
        Ok(false)
    }
}

impl Open {
    pub(super) fn ending_file(&self) -> String {
        format!("{}{END}", self.code)
    }

    /// The ending under its code. Another question's may be there, if its
    /// code came up again.
    pub(super) fn any_ending(&self) -> anyhow::Result<Option<Ending>> {
        read(&self.questions.open, &self.ending_file())
    }

    pub(super) fn is_mine(&self, ending: &Ending) -> bool {
        ending.question == self.asked.question.id
    }

    /// How it ended, if it has while its call is still made or settled: it
    /// takes no more answers.
    pub fn ending(&self) -> anyhow::Result<Option<Ending>> {
        Ok(self.any_ending()?.filter(|ending| self.is_mine(ending)))
    }

    pub(super) fn new(
        questions: &Questions,
        code: String,
        asked: Asked,
        file: std::fs::File,
    ) -> Self {
        Self {
            questions: questions.clone(),
            code,
            asked,
            file,
        }
    }

    /// Whether it still takes an answer. One that's been settled has no
    /// ending any more, and doesn't.
    pub fn waits(&self) -> anyhow::Result<bool> {
        // The ending first: it goes after the question does.
        Ok(self.ending()?.is_none() && self.questions.is_open(&self.code)?)
    }

    /// Whether the program that asked still holds it.
    pub fn is_held(&self) -> anyhow::Result<bool> {
        is_held(&self.file)
    }

    /// It as the chat `route` is shown it, refused where a surface that can
    /// do `caps` can't ask it.
    pub fn shown_on(
        &self,
        route: &str,
        surface: &str,
        caps: &delivery::SurfaceCapabilities,
    ) -> anyhow::Result<delivery::DeliveryEnvelope> {
        validation::delivery(&self.asked.question, caps)?;
        Ok(delivery::DeliveryEnvelope {
            question: self.asked.question.clone(),
            conversation: self.asked.conversation.clone(),
            delivery: delivery::Delivery {
                id: DeliveryId::new(self.code.clone()).expect("a response code"),
                request: self.asked.question.id.clone(),
                route: route.into(),
                surface: surface.into(),
            },
            response_code: self.code.clone(),
        })
    }

    /// Where it was asked.
    pub fn places(&self) -> anyhow::Result<Vec<Place>> {
        let name = format!("{}{SENT}", self.code);
        if let Some(sent) = read::<Sent>(&self.questions.open, &name)?
            && sent.question == self.asked.question.id
        {
            return Ok(sent.places);
        }
        // Settled just now, which took that file away.
        Ok(self
            .settled()?
            .map(|settled| settled.places)
            .unwrap_or_default())
    }

    /// Notes where it was asked. Only the agent's bridge does. Gives
    /// whether it still takes an answer: one that doesn't is owed to these
    /// chats once it's settled ([`Questions::owed`]).
    pub fn sent_to(&self, places: Vec<Place>) -> anyhow::Result<bool> {
        let sent = Sent {
            question: self.asked.question.id.clone(),
            places,
        };
        let name = format!("{}{SENT}", self.code);
        replace(&self.questions.open, &name, &print_json(&sent)?)
            .with_context(|| format!("writing {name}"))?;
        self.waits()
    }

    /// Answers it with `value`, as `by`. The same `event` delivered
    /// again is told what it was the first time. One that's neither a yes
    /// nor a no leaves it waiting for its time.
    pub fn answer(
        &self,
        by: Ingress,
        value: ResponseValue,
        event: TransportEventId,
        shown: Shown,
    ) -> anyhow::Result<Said> {
        let question = &self.asked.question;
        may_answer(&question.recipient, &by, shown, || self.places())?;
        validation::response(question, &value)?;
        let mine = How::Answered { by, value, event };
        let how = if now() >= question.expires_at {
            How::TimedOut
        } else if self.asked.held && !self.is_held()? {
            How::AskerGone
        } else {
            mine.clone()
        };
        if how == mine && self.is_unclear(&mine) {
            let ended = match self.ending()? {
                Some(ending) => Some(ending),
                None => self.settled()?.map(|settled| settled.ending),
            };
            return Ok(match ended {
                Some(ending) => Said::Ended(Box::new(ending)),
                None => Said::Unclear,
            });
        }
        let tried = self.end(how)?;
        // From here the answer is saved, so nothing that fails is told as
        // if it weren't.
        let unsure = match &tried {
            Tried::Unsure(ending, why) if ending.how == mine => Some(why.clone()),
            _ => None,
        };
        let ending = tried.ending();
        // Nobody else settles a question nobody holds, until a sweep.
        if !self.asked.held && unsure.is_none() {
            let open = self.questions.is_open(&self.code);
            if let Err(err) = open.and_then(|open| match open {
                true => self.settle(ending.clone(), Outcome::NoCall).map(drop),
                false => Ok(()),
            }) {
                let what = format!(
                    "settle the question {}, which the next sweep does",
                    self.code
                );
                link_format::aside_failed(&what, &format!("{err:#}"));
            }
        }
        Ok(match unsure {
            Some(why) => Said::Unconfirmed(why),
            None => said(ending, &mine),
        })
    }

    /// Whether `how` answers something to allow with neither a yes nor a no.
    fn is_unclear(&self, how: &How) -> bool {
        let How::Answered { value, .. } = how else {
            return false;
        };
        let decided = link_approvals::decision(&self.asked.question, value);
        decided == approval::EffectState::RequiresClarification
    }

    /// Ends it because the owner stopped the work it was for.
    pub fn stop(&self) -> anyhow::Result<Ending> {
        self.end(How::Stopped).map(Tried::ending)
    }

    /// Tries to end it as `how`. Of all who try, one wins, and each is
    /// told the ending that counts.
    pub(super) fn end(&self, how: How) -> anyhow::Result<Tried> {
        let open = &self.questions.open;
        let name = format!("{}{END}", self.code);
        let mine = Ending {
            question: self.asked.question.id.clone(),
            how,
            at: now(),
        };
        let won = matches!(put(open, &name, &mine, Lasts::Whole)?, Published::Mine(_));
        let first = match won {
            true => None,
            false => read::<Ending>(open, &name)?.filter(|first| first.question == mine.question),
        };
        // It may have been settled and cleared just before, so that the
        // name was free again, for this one or for the one found there.
        // Then the ending it was settled by is the one that counts.
        match self.settled() {
            Ok(Some(settled)) => {
                // Left there it means nothing, and a sweep removes it.
                if won && let Err(err) = remove(open, &name) {
                    link_format::aside_failed("remove a late ending", &err);
                }
                return Ok(Tried::Lost(settled.ending));
            }
            Err(err) if won => return Ok(Tried::Unsure(mine, format!("{err:#}"))),
            Err(err) => return Err(err),
            Ok(None) => {}
        }
        match first {
            None if won => Ok(Tried::Won(mine)),
            Some(first) => Ok(Tried::Lost(first)),
            None => anyhow::bail!("this question is changing. Try again"),
        }
    }

    /// How this question, and not another of its code, was settled.
    pub(super) fn settled(&self) -> anyhow::Result<Option<Settled>> {
        let at = (asker(&self.asked.question.requester), self.settled_name()?);
        Ok(self
            .questions
            .settled_at(&at)?
            .filter(|settled| settled.ending.question == self.asked.question.id))
    }

    pub(super) fn settled_name(&self) -> anyhow::Result<String> {
        let name = Name::of(&self.code, &self.asked)?;
        Ok(format!("{}.{}{JSON}", name.call, name.code))
    }
}

/// Refuses `by` where the question is for another than its `recipient`, or
/// they answer from a chat it wasn't asked in.
fn may_answer(
    recipient: &Actor,
    by: &Ingress,
    shown: Shown,
    places: impl FnOnce() -> anyhow::Result<Vec<Place>>,
) -> anyhow::Result<()> {
    ensure!(
        *recipient == by.actor,
        "this question is for someone else to answer"
    );
    ensure!(
        shown == Shown::Here
            || places()?
                .iter()
                .any(|place| place.route == by.route && place.surface == by.surface),
        "this question wasn't asked here"
    );
    Ok(())
}

/// What an answer that tried to end a question as `mine` is told of the
/// `ending` that counts.
fn said(ending: Ending, mine: &How) -> Said {
    match ending.how == *mine {
        true => Said::Counted,
        false => Said::Ended(Box::new(ending)),
    }
}

/// Whether a program holds the question in `file`. A shared lock is
/// tried, so two who look at once don't take each other for it.
pub(super) fn is_held(file: &std::fs::File) -> anyhow::Result<bool> {
    match file.try_lock_shared() {
        Ok(()) => {
            file.unlock()?;
            Ok(false)
        }
        Err(std::fs::TryLockError::WouldBlock) => Ok(true),
        Err(std::fs::TryLockError::Error(err)) => {
            Err(err).context("looking whether anyone waits on a question")
        }
    }
}
