//! Whoever gives a call up: a harness, for a steer or after a crash.

use std::time::Instant;

use super::*;

/// What became of a call that was given up. From here on, no yes runs it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Fate {
    /// It was never made, and never will be.
    NeverMade,
    /// It asked nothing, or nobody can say.
    NotKnown,
    /// It ended, as this says.
    Ended(Outcome),
    /// It was allowed, and is still being made.
    StillGoing,
}

impl Fate {
    /// Of a call asked about more than once, what says the most counts:
    /// one that ran was made, whatever came of its other questions.
    fn with(self, other: Self) -> Self {
        let says = |fate: &Self| match fate {
            Self::NeverMade => 0,
            Self::NotKnown => 1,
            Self::Ended(_) => 2,
            Self::StillGoing => 3,
        };
        match says(&other) > says(&self) {
            true => other,
            false => self,
        }
    }
}

impl Questions {
    /// Gives `call` up, and says what became of it. One that was allowed
    /// is waited for until `until`.
    pub fn give_up(&self, call: &Call, until: Instant) -> anyhow::Result<Fate> {
        // The mark first: each of its questions looks for it once it's
        // written, and again before the call is made. So any this doesn't
        // find makes no call. Where there's no room for one, those it has
        // now end all the same.
        let left = self.leave(call);
        let key = call.key()?;
        let mut fates = vec![];
        let mut ended = vec![];
        // All of them end before any is waited for.
        for name in self.waiting()?.into_iter().filter(|name| name.call == key) {
            match self.load(name).and_then(|open| {
                open.map(|open| open.end(How::GivenUp).map(|tried| (open, tried)))
                    .transpose()
            }) {
                Ok(one) => ended.extend(one),
                Err(err) if says_nothing(&err) => fates.push(unknown(&err)),
                Err(err) => return Err(err),
            }
        }
        for (open, tried) in ended {
            fates.push(open.fate(tried, until)?);
        }
        // Looked for last: one settled meanwhile is found here.
        for at in self.settled_of(&key)? {
            match self.settled_at(&at) {
                Ok(settled) => fates.extend(settled.map(|settled| of(settled.outcome))),
                Err(err) if says_nothing(&err) => fates.push(unknown(&err)),
                Err(err) => return Err(err),
            }
        }
        // One of its own settled so says it in the mark's place.
        if left.is_err() && !self.is_given_up(call)? {
            left?;
        }
        Ok(fates
            .into_iter()
            .reduce(Fate::with)
            .unwrap_or(Fate::NotKnown))
    }

    fn settled_of(&self, key: &str) -> anyhow::Result<Vec<(String, String)>> {
        let start = format!("{key}.");
        self.settled_where(|asker| !is_webhooks(asker), |name| name.starts_with(&start))
    }

    /// Whether its owner was asked about `call` before, by a question of
    /// this `title`: one that waits, or one that's
    /// settled. A call is asked about once for each thing it does, so
    /// whoever made it hears what came of the first and never makes it
    /// again.
    pub(super) fn was_asked(&self, call: &Call, title: &str) -> anyhow::Result<bool> {
        let key = call.key()?;
        for name in self.waiting()? {
            if name.call == key
                && let Some(open) = self.load(name)?
                && open.asked.question.title == title
            {
                return Ok(true);
            }
        }
        // Looked for last: one settled meanwhile is found here.
        for at in self.settled_of(&key)? {
            match self.settled_at(&at) {
                Ok(Some(settled)) if settled.title == title => return Ok(true),
                Ok(_) => {}
                // It may have been this one.
                Err(err) if says_nothing(&err) => return Ok(true),
                Err(err) => return Err(err),
            }
        }
        Ok(false)
    }

    /// Whether `call` was given up: its mark is there, or a question of
    /// its own was settled since and says so.
    pub fn is_given_up(&self, call: &Call) -> anyhow::Result<bool> {
        if is_there(&self.left, &left_name(call)?)? {
            return Ok(true);
        }
        for at in self.settled_of(&call.key()?)? {
            match self.settled_at(&at) {
                Ok(settled) if settled.as_ref().is_some_and(|one| one.given_up) => return Ok(true),
                Ok(_) => {}
                // It may have said so.
                Err(err) if says_nothing(&err) => return Ok(true),
                Err(err) => return Err(err),
            }
        }
        Ok(false)
    }

    fn leave(&self, call: &Call) -> anyhow::Result<()> {
        // One there already says the same.
        if self.is_given_up(call)? {
            return Ok(());
        }
        let mut left = self.marks()?.len();
        if left >= MAX_LEFT {
            self.forget_left()?;
            left = self.marks()?.len();
        }
        ensure!(
            left < MAX_LEFT,
            "{left} calls are given up and not yet let go, the most Link keeps for one agent"
        );
        let mark = Left { at: now() };
        match put(&self.left, &left_name(call)?, &mark, Lasts::Whole)? {
            Published::Mine(_) | Published::Taken => Ok(()),
        }
    }

    /// The marks' files, and nothing else that's there.
    fn marks(&self) -> anyhow::Result<Vec<String>> {
        let mut marks = names(&self.left)?;
        marks.retain(|name| name.strip_suffix(JSON).is_some_and(crate::is_key));
        Ok(marks)
    }

    /// Removes the mark `name`. One that can't be is said, and keeps no
    /// other from being removed: no later call has its name.
    fn forget_mark(&self, name: &str) {
        if let Err(err) = remove(&self.left, name) {
            link_format::aside_failed(&format!("let go of the call given up in {name}"), &err);
        }
    }

    /// Forgets the calls given up so long ago that none can still ask.
    pub(super) fn forget_left(&self) -> anyhow::Result<()> {
        self.let_go_of_all(LEFT_SECS)
    }

    /// Lets go of every call given up `secs` ago or longer. As their bridge
    /// starts it has none of them, but one given up a moment before may
    /// still be on its way there.
    pub fn let_go_of_all(&self, secs: u64) -> anyhow::Result<()> {
        for name in self.marks()? {
            let old = match self.left.stat(OsStr::new(&name)) {
                Ok(stat) => now().saturating_sub(stat.mtime) >= secs,
                Err(err) if err.kind() == ErrorKind::NotFound => false,
                Err(err) => return Err(err).with_context(|| format!("looking at {name}")),
            };
            if old {
                self.forget_mark(&name);
            }
        }
        Ok(())
    }

    /// Lets go of `call`, which its bridge will never make now.
    pub fn let_go(&self, call: &Call) -> anyhow::Result<()> {
        remove(&self.left, &left_name(call)?).context("letting go of a call")
    }
}

/// Whether a file of a call's says nothing here: it's damaged, or a newer
/// release wrote it.
fn says_nothing(err: &anyhow::Error) -> bool {
    is_unreadable(err) || link_files::schema::is_newer(err)
}

fn left_name(call: &Call) -> anyhow::Result<String> {
    Ok(format!("{}{JSON}", call.key()?))
}

fn of(outcome: Outcome) -> Fate {
    match outcome {
        Outcome::NeverMade { .. } | Outcome::NoCall => Fate::NeverMade,
        Outcome::NotKnown => Fate::NotKnown,
        ended => Fate::Ended(ended),
    }
}

/// A file of a call's says nothing, so nobody can say what became of it.
fn unknown(err: &anyhow::Error) -> Fate {
    link_format::aside_failed("find out what became of a call", &format!("{err:#}"));
    Fate::NotKnown
}

impl Open {
    /// What became of this question's call, once giving it up came to
    /// `tried`.
    fn fate(&self, tried: answering::Tried, until: Instant) -> anyhow::Result<Fate> {
        // Watched before the lock is looked at, so its settling isn't
        // missed.
        let mut watch = self.questions.watch();
        let ending = match tried {
            answering::Tried::Won(_) => return Ok(Fate::NeverMade),
            answering::Tried::Lost(ending) => ending,
            answering::Tried::Unsure(_, why) => return Ok(unknown(&anyhow::anyhow!(why))),
        };
        if !ending.is_yes(&self.asked.question) {
            return Ok(Fate::NeverMade);
        }
        // Allowed: its asker may be making it now, or be about to, and
        // the mark stops it in that case. It settles the call, which this
        // is woken for, a moment before it lets go.
        while self.is_held()? {
            if let Some(settled) = self.settled()? {
                return Ok(of(settled.outcome));
            }
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Ok(Fate::StillGoing);
            }
            watch.wait(Some(left.min(LOCK_LOOK)));
        }
        // In this order: settling writes its file before `started` goes.
        let started = self.started()?;
        Ok(match self.settled()? {
            Some(settled) => of(settled.outcome),
            None if started => Fate::NotKnown,
            None => Fate::NeverMade,
        })
    }

    /// Whether its call was handed over, and isn't settled.
    pub(super) fn started(&self) -> anyhow::Result<bool> {
        let name = format!("{}{STARTED}", self.code);
        match read::<Started>(&self.questions.open, &name) {
            // Something was handed over, so it may have been this.
            Err(err) if is_unreadable(&err) => Ok(true),
            started => {
                Ok(started?.is_some_and(|started| started.question == self.asked.question.id))
            }
        }
    }
}
