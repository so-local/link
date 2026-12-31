//! What's over: one file for each question, the oldest leaving.

use super::*;

impl Open {
    /// Settles it. Its file first, synced, then the question, then the
    /// rest, so a program or a machine that stops between leaves something
    /// that tells the truth.
    pub(super) fn settle(&self, ending: Ending, outcome: Outcome) -> anyhow::Result<Settled> {
        let places = self.places().unwrap_or_else(|err| {
            // Its chats aren't told, and the rest still is.
            link_format::aside_failed("read where a question was asked", &format!("{err:#}"));
            Vec::new()
        });
        let call = self.asked.call.as_ref();
        let given_up = match call {
            Some(call) => self.questions.is_given_up(call)?,
            None => false,
        };
        let settled = Settled {
            code: self.code.clone(),
            title: self.asked.question.title.clone(),
            requester: self.asked.question.requester.clone(),
            recipient: self.asked.question.recipient.clone(),
            conversation: self.asked.conversation.clone(),
            places,
            ending,
            outcome: short(outcome),
            given_up,
            expires_at: self.asked.question.expires_at,
            at: now(),
        };
        let folder = asker(&self.asked.question.requester);
        let kept = self.questions.make_settled_folder(&folder)?;
        let name = self.settled_name()?;
        let settled = match put(&kept, &name, &settled, Lasts::Always)? {
            Published::Mine(_) => settled,
            // Another settled it first, and theirs says how.
            Published::Taken => self
                .settled()?
                .context("this question's settled file is another's")?,
        };
        self.clear()?;
        if let Err(err) = prune(
            &kept,
            most(&folder, self.questions.limits.per_day),
            now(),
            Some(&name),
        ) {
            link_format::aside_failed("clear old settled questions", &format!("{err:#}"));
        }
        // This file says it now, so the mark leaves room for another.
        if let Some(call) = call.filter(|_| settled.given_up)
            && let Err(err) = self.questions.let_go(call)
        {
            link_format::aside_failed("let go of a call given up", &format!("{err:#}"));
        }
        Ok(settled)
    }

    /// Removes a settled question's files, the question first. Where it
    /// was asked stays until those chats are told ([`Questions::owed`]).
    fn clear(&self) -> anyhow::Result<()> {
        self.questions.clear(&Name::of(&self.code, &self.asked)?)
    }

    /// Settles it if nobody else will: its asker is gone, or it has none
    /// and is over.
    fn sweep(&self) -> anyhow::Result<Option<Settled>> {
        match self.settled() {
            Ok(None) => {}
            // Its program died before it cleared the question.
            Ok(Some(settled)) => {
                self.clear()?;
                return Ok(Some(settled));
            }
            // It says nothing any more, and the question is still here to
            // say it again.
            Err(err) if is_unreadable(&err) => {
                let folder = asker(&self.asked.question.requester);
                let kept = self.questions.make_settled_folder(&folder)?;
                remove(&kept, &self.settled_name()?).context("removing a damaged file")?;
            }
            Err(err) => return Err(err),
        }
        let how = match self.asked.held {
            true if self.is_held()? => return Ok(None),
            true => How::AskerGone,
            false if now() >= self.asked.question.expires_at => How::TimedOut,
            false => {
                let name = format!("{}{END}", self.code);
                match read::<Ending>(&self.questions.open, &name) {
                    Ok(None) => return Ok(None),
                    Ok(Some(ending)) => ending.how,
                    Err(err) if is_unreadable(&err) => How::AskerGone,
                    Err(err) => return Err(err),
                }
            }
        };
        let ending = match self.end(how.clone()) {
            Ok(tried) => tried.ending(),
            // Whoever ended it first can't be known. Nobody waits for it
            // any more, so it's over all the same.
            Err(err) if is_unreadable(&err) => Ending {
                question: self.asked.question.id.clone(),
                how,
                at: now(),
            },
            Err(err) => return Err(err),
        };
        let outcome = if self.asked.question.effect == approval::Effect::ReplyOnly {
            Outcome::NoCall
        } else if self.started()? {
            Outcome::NotKnown
        } else {
            Outcome::NeverMade {
                why: "The program that asked ended first".into(),
            }
        };
        self.settle(ending, outcome).map(Some)
    }
}

impl Questions {
    /// Settles every question nobody else will, and clears what a crash
    /// left. Gives those it settled; their chats are told as any other's
    /// are ([`Self::owed`]). One that fails is said on this program's log,
    /// and the rest go on.
    pub fn sweep(&self) -> anyhow::Result<Vec<Settled>> {
        let mut settled = Vec::new();
        for name in self.waiting()? {
            let code = name.code.clone();
            match self.sweep_one(name) {
                Ok(one) => settled.extend(one),
                Err(err) => {
                    let what = format!("settle the question {code}");
                    link_format::aside_failed(&what, &format!("{err:#}"));
                }
            }
        }
        // What was settled is given whatever comes of the rest.
        if let Err(err) = self.tidy() {
            link_format::aside_failed("clear what old questions left", &format!("{err:#}"));
        }
        Ok(settled)
    }

    fn tidy(&self) -> anyhow::Result<()> {
        // A question comes before its other files and goes before them, so
        // one of those with no question is over. They're listed first.
        let there = names(&self.open)?;
        let codes = self.codes()?;
        // Where one was asked stays while it can still be said what came
        // of it.
        for (code, name) in self.sent_and_over()? {
            if !self.is_settled(&code)? {
                self.forget_sent(&name);
            }
        }
        let clears = |name: &&String| !name.ends_with(QUESTION) && !name.ends_with(SENT);
        for name in there.iter().filter(clears) {
            if let Some((code, _)) = name.split_once('.')
                && is_code(code)
                && !codes.iter().any(|open| open == code)
            {
                remove(&self.open, name).with_context(|| format!("removing {name}"))?;
            }
        }
        for asker in names(&self.settled)? {
            if let Some(folder) = self.settled_folder(&asker)? {
                prune(&folder, most(&asker, self.limits.per_day), now(), None)?;
                self.remove_empty(&asker, &folder)?;
            }
        }
        self.forget_left()
    }

    /// Removes the `folder` of `asker` once it holds nothing: webhooks
    /// come and go, and each has one.
    fn remove_empty(&self, asker: &str, folder: &Dir) -> anyhow::Result<()> {
        if !names(folder)?.is_empty() {
            return Ok(());
        }
        // Whoever asks has its lock until the question is there, and one
        // that's settled has its file here before the question goes.
        let _lock = match folder.lock(libc::LOCK_EX | libc::LOCK_NB) {
            Ok(lock) => lock,
            Err(err) if err.kind() == ErrorKind::WouldBlock => return Ok(()),
            Err(err) => return Err(err).with_context(|| format!("holding {asker}")),
        };
        if self.waiting()?.iter().any(|name| name.asker == asker) {
            return Ok(());
        }
        match self.settled.remove_folder(OsStr::new(asker)) {
            Err(err)
                if !matches!(
                    err.kind(),
                    ErrorKind::DirectoryNotEmpty | ErrorKind::NotFound
                ) =>
            {
                Err(err).with_context(|| format!("removing {asker}'s empty folder"))
            }
            _ => Ok(()),
        }
    }

    fn sweep_one(&self, name: Name) -> anyhow::Result<Option<Settled>> {
        // One that's held is its asker's, and needn't be read.
        match self.open_file(&name)? {
            Some(file) if !answering::is_held(&file)? => {}
            _ => return Ok(None),
        }
        match self.load(name.clone()) {
            Ok(None) => Ok(None),
            Ok(Some(open)) => open.sweep(),
            // Nobody waits on it and nobody can answer it. Its call, if
            // asked about, isn't known.
            Err(err) if is_unreadable(&err) => {
                let settled = self.settle_damaged(&name)?;
                self.clear(&name)?;
                link_format::aside_failed(
                    &format!("read the question {}, so it's over", name.code),
                    &format!("{err:#}"),
                );
                Ok(settled)
            }
            Err(err) => Err(err),
        }
    }

    /// Settles the question `name`, whose own file can't be read, for the
    /// chats it was asked in. One that names none has nobody to tell.
    fn settle_damaged(&self, name: &Name) -> anyhow::Result<Option<Settled>> {
        let sent = match read::<Sent>(&self.open, &format!("{}{SENT}", name.code)) {
            Ok(Some(sent)) if !sent.places.is_empty() => sent,
            Ok(_) => return Ok(None),
            Err(err) if is_unreadable(&err) => return Ok(None),
            Err(err) => return Err(err),
        };
        let source = source_of(&name.asker);
        let settled = Settled {
            code: name.code.clone(),
            title: "A question whose file was damaged".into(),
            requester: crate::sources::requester(source, identity::OWNER, &name.asker)?,
            recipient: Actor::Owner,
            conversation: None,
            places: sent.places,
            ending: Ending {
                question: sent.question,
                how: How::AskerGone,
                at: now(),
            },
            outcome: match name.call == NO_CALL {
                true => Outcome::NoCall,
                false => Outcome::NotKnown,
            },
            given_up: is_there(&self.left, &format!("{}{JSON}", name.call))?,
            expires_at: now(),
            at: now(),
        };
        let kept = self.make_settled_folder(&name.asker)?;
        let file = format!("{}.{}{JSON}", name.call, name.code);
        match put(&kept, &file, &settled, Lasts::Always)? {
            Published::Mine(_) => Ok(Some(settled)),
            // It was settled, and only its clearing was left.
            Published::Taken => Ok(None),
        }
    }

    /// Removes the files of `question`, its own first. It fails only while
    /// that is there, for a sweep to try again.
    fn clear(&self, question: &Name) -> anyhow::Result<()> {
        let file = question.file();
        remove(&self.open, &file).with_context(|| format!("removing {file}"))?;
        for end in [STARTED, END] {
            let name = format!("{}{end}", question.code);
            if let Err(err) = remove(&self.open, &name) {
                link_format::aside_failed(&format!("remove {name}"), &err);
            }
        }
        Ok(())
    }
}

/// How many settled questions `asker`'s folder keeps: no fewer than the
/// day's limit, so a day's count of them holds.
fn most(asker: &str, per_day: usize) -> usize {
    match is_webhooks(asker) {
        true => MAX_WEBHOOK_SETTLED,
        false => MAX_ASKER_SETTLED.max(per_day),
    }
}

/// Removes the settled questions in `folder` past their time, then the
/// oldest until `most` are left and fit. `new`, just written, stays however the
/// clock was set.
pub(super) fn prune(folder: &Dir, most: usize, now: u64, new: Option<&str>) -> anyhow::Result<()> {
    let mut kept = Vec::new();
    for name in names(folder)?
        .into_iter()
        .filter(|name| name.ends_with(JSON))
    {
        match folder.stat(OsStr::new(&name)) {
            Ok(stat) => kept.push((stat.mtime, name, stat.size)),
            Err(err) if err.kind() == ErrorKind::NotFound => {}
            Err(err) => return Err(err).with_context(|| format!("looking at {name}")),
        }
    }
    kept.sort();
    let mut count = kept.len();
    let mut bytes: u64 = kept.iter().map(|(_, _, size)| size).sum();
    for (at, name, size) in kept {
        if Some(name.as_str()) == new {
            continue;
        }
        let old = now.saturating_sub(at) >= SETTLED_SECS;
        // The newest stays, however large.
        let over = count > most || (bytes > MAX_SETTLED_BYTES && count > 1);
        if !old && !over {
            break;
        }
        remove(folder, &name).with_context(|| format!("removing {name}"))?;
        count -= 1;
        bytes -= size;
    }
    Ok(())
}

/// `outcome` with its text no longer than is kept.
fn short(outcome: Outcome) -> Outcome {
    let cut = |why: String| match why.len() > MAX_OUTCOME_BYTES {
        true => why[..why.floor_char_boundary(MAX_OUTCOME_BYTES)].to_string(),
        false => why,
    };
    match outcome {
        Outcome::Failed { why } => Outcome::Failed { why: cut(why) },
        Outcome::NeverMade { why } => Outcome::NeverMade { why: cut(why) },
        outcome => outcome,
    }
}
