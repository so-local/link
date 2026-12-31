//! Final responses stay durable until their original destination accepted them,
//! and wait there while their conversation is held.
use super::*;
use link_connection_contract::Failing;
use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsStr;

pub(super) const PENDING: &str = "pending";
pub(super) const DELIVERY_LOCKS: &str = "delivery-locks";
/// What ends the name of an answer that can't be read, put aside.
pub(super) const UNREADABLE: &str = ".unreadable";

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Answer {
    id: link_connection_contract::TransportEventId,
    pub(super) thread: String,
    pub(super) owed: Owed,
    text: String,
    /// What its conversation's chat is still to be shown of it, where
    /// `owed` is elsewhere.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    for_chat: Option<String>,
    /// What lets go of each answer the harness keeps that it holds.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    receipts: Vec<String>,
    /// The message it answers, where one named its delivery.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    delivery: Option<link_connection_contract::TransportEventId>,
    /// When it was kept ([`kept_now`]), which orders those of one chat.
    kept: u64,
    /// Whether it went, and only its harness is still to be told.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(super) sent: bool,
    /// How much of its text is in each chat already, and of `for_chat`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    gone: BTreeMap<String, Gone>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    gone_for_chat: BTreeMap<String, Gone>,
    /// How long it couldn't go, which it's let go of past.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    unsent: Option<Failing>,
}

/// How much of an answer is in one chat.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Gone {
    /// How many of its messages, from the first.
    pub(super) parts: usize,
    /// Whether that's over there: all of it went, or none ever will.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    over: bool,
}

/// How far a text's sending got in each chat before, and what's told when
/// it gets further.
pub(super) struct Sends<'a> {
    gone: BTreeMap<String, Gone>,
    note: &'a (dyn Fn(&str, Gone) + Sync),
}

impl Sends<'_> {
    /// Of a text sent at once, which nobody sends again.
    pub(super) fn once() -> Sends<'static> {
        Sends {
            gone: BTreeMap::new(),
            note: &|_, _| {},
        }
    }

    /// Of a text sent to `thread` alone, on from its first `parts`: `note`
    /// is told how many are there as it gets further.
    pub(super) fn on_from<'a>(
        thread: &str,
        parts: usize,
        note: &'a (dyn Fn(&str, Gone) + Sync),
    ) -> Sends<'a> {
        Sends {
            gone: BTreeMap::from([(thread.into(), Gone { parts, over: false })]),
            note,
        }
    }

    /// How many of its messages are in `thread`.
    pub(super) fn parts(&self, thread: &str) -> usize {
        self.gone.get(thread).map_or(0, |gone| gone.parts)
    }

    pub(super) fn sent(&self, thread: &str, parts: usize) {
        (self.note)(thread, Gone { parts, over: false });
    }

    /// Whether it's over in `thread`, one of several it goes to.
    pub(super) fn is_over(&self, thread: &str) -> bool {
        self.gone.get(thread).is_some_and(|gone| gone.over)
    }

    pub(super) fn over(&self, thread: &str) {
        let parts = self.parts(thread);
        (self.note)(thread, Gone { parts, over: true });
    }
}

/// How many answers were left waiting in this process, of any agent's: what
/// [`WayIn::send_waiting`] looks at, reading no file while nothing waits.
static LEFT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

link_files::specification!(Answer, include_str!("owed.schema.toml"));

/// Each owed answer, which an upgrade converts.
pub(crate) fn saved() -> link_files::upgrade::Saved {
    link_files::upgrade::Saved::of::<Answer>()
}

impl WayIn {
    /// Sends `text`, the answer in `thread` to the message `delivery`, where
    /// `owed` says, and `for_chat`, if any, to the thread's chat too where
    /// that's elsewhere. It's over once it's kept: one that can't be sent
    /// yet waits, for [`Self::send_waiting`].
    pub(super) async fn answer_kept(
        &self,
        thread: &str,
        owed: &Owed,
        text: &str,
        receipts: &[String],
        for_chat: Option<&str>,
        delivery: Option<&link_connection_contract::TransportEventId>,
    ) -> anyhow::Result<()> {
        let kept = self.keep_received(thread, owed, text, receipts, for_chat, delivery)?;
        if let Err(err) = self.send_pending(&kept).await {
            LEFT.fetch_add(1, Ordering::Relaxed);
            link_format::daemon::warn!(
                "an answer remains queued for its original destination: {err:#}"
            );
        }
        Ok(())
    }

    /// Sends the answers that wait until `stop`: those here as it starts,
    /// then each left waiting since, again after growing waits while one
    /// does. One its harness keeps too goes as that's asked for it
    /// ([`Self::recover`]), where this one can be ([`Plan::recover`]).
    /// While none waits, nothing is read.
    #[expect(
        clippy::disallowed_methods,
        reason = "looks for an answer left waiting, and for its stop"
    )]
    pub(super) fn send_waiting(&self, stop: &AtomicBool) {
        let mut wait = RETRY_FIRST;
        // Said once each, not at every try.
        let mut said = BTreeSet::new();
        while !stop.load(Ordering::Relaxed) {
            // Before they're read, so one left meanwhile is seen.
            let left = LEFT.load(Ordering::Relaxed);
            let ours = self.retry_where(|a| a.receipts.is_empty() || !self.recovers, &mut said);
            let waits = match link_runtime::block_on(ours) {
                Ok(waits) => waits,
                Err(err) => {
                    link_format::daemon::warn!("sending the answers that wait: {err:#}");
                    true
                }
            };
            if waits {
                if sleep_unless(wait, stop) {
                    return;
                }
                wait = (wait * 2).min(RETRY_MOST);
                continue;
            }
            wait = RETRY_FIRST;
            said.clear();
            while LEFT.load(Ordering::Relaxed) == left {
                if stop.load(Ordering::Relaxed) {
                    return;
                }
                std::thread::sleep(super::carrying::PAUSE_LOOK);
            }
        }
    }

    /// The answer kept for `firing`, which waits to be sent. A schedule's
    /// firing has a conversation of its own, so there an answer found after
    /// a crash, naming no delivery, is that firing's too.
    pub(super) fn answer_waits(
        &self,
        thread: &str,
        from: &str,
        delivery: Option<&link_connection_contract::TransportEventId>,
    ) -> anyhow::Result<Option<String>> {
        let _lock = self.delivery_lock()?;
        let waits = |answer: &Answer| match &answer.delivery {
            Some(answered) => Some(answered) == delivery,
            None => {
                from.starts_with("schedule:") && answer.owed.from == from && answer.thread == thread
            }
        };
        let mut waiting = self.pending_answers()?.into_iter();
        Ok(waiting.find(waits).map(|answer| answer.text))
    }

    /// Keeps `text` and `for_chat` with where each goes, to send
    /// ([`Self::send_pending`]): from here on, a retry sends what isn't sent.
    /// One file holds both, so a crash keeps both or neither.
    pub(super) fn keep_received(
        &self,
        thread: &str,
        owed: &Owed,
        text: &str,
        receipts: &[String],
        for_chat: Option<&str>,
        delivery: Option<&link_connection_contract::TransportEventId>,
    ) -> anyhow::Result<Answer> {
        let id = match receipts {
            [] => link_files::random_token()?,
            _ => link_digest::sha256(&serde_json::to_vec(&(thread, receipts))?),
        };
        let elsewhere = owed.answer != Self::owed_to_chat(thread).answer;
        let mut answer = Answer {
            id: link_connection_contract::TransportEventId::new(id).map_err(anyhow::Error::msg)?,
            thread: thread.into(),
            owed: owed.clone(),
            text: text.into(),
            for_chat: for_chat.filter(|_| elsewhere).map(Into::into),
            receipts: receipts.to_vec(),
            delivery: delivery.cloned(),
            kept: kept_now(),
            sent: false,
            gone: BTreeMap::new(),
            gone_for_chat: BTreeMap::new(),
            unsent: None,
        };
        let _lock = self.delivery_lock()?;
        if let Some(retained) = self.pending_answer(&answer)? {
            anyhow::ensure!(
                retained.id == answer.id
                    && retained.thread == answer.thread
                    && retained.text == answer.text
                    && retained.receipts == answer.receipts,
                "a result receipt was reused with another answer"
            );
            // A retry keeps the original destination, even after a later turn changed it.
            answer = retained;
        } else {
            self.write_pending(&answer)?;
        }
        Ok(answer)
    }

    /// The receipts of the answers waiting to go where they're owed.
    pub(super) fn waiting_receipts(&self) -> anyhow::Result<BTreeSet<String>> {
        let _lock = self.delivery_lock()?;
        let answers = self.pending_answers()?;
        Ok(answers.into_iter().flat_map(|a| a.receipts).collect())
    }

    /// `answer` as it's kept now; none once it went.
    fn pending_answer(&self, answer: &Answer) -> anyhow::Result<Option<Answer>> {
        let dir = link_files::nofollow::Dir::open_unlinked(&self.owed.join(PENDING))?;
        match dir.read(OsStr::new(&file_of(answer)), WAY_IN.action_max) {
            Ok(bytes) => Ok(Some(link_files::saved::parse_json(&bytes)?)),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(err) => Err(err.into()),
        }
    }

    fn write_pending(&self, answer: &Answer) -> anyhow::Result<()> {
        let path = self.owed.join(PENDING).join(file_of(answer));
        link_files::write_private(&path, &link_files::saved::print_json(answer)?)?;
        Ok(())
    }

    /// Notes in what's kept of `answer` what `change` does to it.
    fn note(&self, answer: &Answer, change: impl FnOnce(&mut Answer)) {
        let noted = self.pending_answer(answer).and_then(|kept| match kept {
            Some(mut kept) => {
                change(&mut kept);
                self.write_pending(&kept)
            }
            None => Ok(()),
        });
        if let Err(err) = noted {
            link_format::daemon::warn!("keeping how much of an answer is sent: {err:#}");
        }
    }

    /// Whether `answer`, which couldn't go because of `err`, is let go of:
    /// its connection refused it for good, or it's been too long.
    fn lets_go(&self, answer: &Answer, err: &anyhow::Error) -> bool {
        let failing = answer.unsent.unwrap_or_default();
        let failing = failing.again(link_interactions::now());
        let long = failing.is_over();
        let ends = long || link_connection_contract::reply_refused(err);
        if ends {
            link_format::daemon::warn!(
                "letting go of an answer in {}, which {}: {err:#}",
                link_format::clean(&answer.thread),
                match long {
                    true => "couldn't be sent for a week",
                    false => "its chat refuses",
                }
            );
            let told = self.tell_owner(&format!(
                "I couldn't send an answer in {}, as {}, so I've let it go. Ask me again for what \
                 you still need.",
                link_format::clean(&answer.thread),
                match long {
                    true => "it took none for a week",
                    false => "that chat refuses it",
                }
            ));
            if let Err(err) = told {
                link_format::daemon::warn!("telling the owner of an answer let go: {err:#}");
            }
        } else if answer.unsent != Some(failing) {
            self.note(answer, |kept| kept.unsent = Some(failing));
        }
        ends
    }

    fn delivery_lock(&self) -> anyhow::Result<link_files::nofollow::Locked> {
        let path = self.owed.join(PENDING);
        link_files::create_private_dir(&path)?;
        Ok(link_files::nofollow::Dir::open_unlinked(&path)?.lock(libc::LOCK_EX)?)
    }

    fn sending_lock(&self, thread: &str) -> anyhow::Result<Option<std::fs::File>> {
        let path = self.owed.join(DELIVERY_LOCKS);
        link_files::create_private_dir(&path)?;
        let dir = link_files::nofollow::Dir::open_unlinked(&path)?;
        let file = dir.open_file(
            OsStr::new(&link_digest::sha256(thread.as_bytes())),
            libc::O_CREAT | libc::O_RDWR,
            0o600,
        )?;
        match file.try_lock() {
            Ok(()) => Ok(Some(file)),
            Err(std::fs::TryLockError::WouldBlock) => Ok(None),
            Err(error) => Err(error.into()),
        }
    }

    fn pending_answers(&self) -> anyhow::Result<Vec<Answer>> {
        let path = self.owed.join(PENDING);
        let entries = match std::fs::read_dir(&path) {
            Ok(entries) => entries,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(vec![]),
            Err(err) => return Err(err.into()),
        };
        let dir = link_files::nofollow::Dir::open_unlinked(&path)?;
        let mut answers = Vec::new();
        for entry in entries {
            let entry = entry?;
            if entry.path().extension().is_none_or(|e| e != "json") {
                continue;
            }
            // Delivered and removed since the listing, by a retry beside
            // this one, which removes it holding only its thread's lock.
            let name = entry.file_name();
            let answer = match dir.read(&name, WAY_IN.action_max) {
                Ok(bytes) => link_files::saved::parse_json::<Answer>(&bytes),
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => continue,
                Err(err) if err.kind() == std::io::ErrorKind::InvalidData => Err(err.into()),
                Err(err) => return Err(err.into()),
            };
            let answer = match answer {
                Ok(answer) if name == OsStr::new(&file_of(&answer)) => answer,
                other => {
                    let why = match other {
                        Ok(_) => anyhow::anyhow!("it's another answer's"),
                        Err(err) => err,
                    };
                    // Never again in the way of the others, and still there.
                    let mut aside = name.clone();
                    aside.push(UNREADABLE);
                    dir.rename(&name, &aside)?;
                    link_format::daemon::warn!(
                        "an answer waiting to go can't be read, kept as {}: {why:#}",
                        path.join(&aside).display()
                    );
                    continue;
                }
            };
            answers.push(answer);
        }
        answers.sort_by(|a, b| {
            a.thread
                .cmp(&b.thread)
                .then_with(|| receipt_seq(a).cmp(&receipt_seq(b)))
                .then_with(|| a.kept.cmp(&b.kept))
                .then_with(|| a.id.cmp(&b.id))
        });
        Ok(answers)
    }

    #[expect(
        clippy::disallowed_methods,
        reason = "poll the cross-process delivery lock without blocking an asynchronous worker"
    )]
    /// Sends what of `answer`, as it's kept now, hasn't gone.
    pub(super) async fn send_pending(&self, answer: &Answer) -> anyhow::Result<()> {
        let _sending = loop {
            if self.goes(&answer.thread, &answer.owed)? == work::Goes::Later {
                return Ok(());
            }
            if let Some(held) = self.sending_lock(&answer.thread)? {
                break held;
            }
            tokio::time::sleep(RETRY_FIRST).await;
        };
        // Read again: another may have sent it since it was listed.
        let Some(mut answer) = self.pending_answer(answer)? else {
            return Ok(());
        };
        let goes = self.goes(&answer.thread, &answer.owed)?;
        if !answer.sent && goes == work::Goes::Later {
            return Ok(());
        }
        let mut waits = None;
        if !answer.sent {
            // Its chat first, and neither held up by the other.
            let mut unshown = None;
            if let Some(text) = answer.for_chat.take() {
                let to_chat = Owed {
                    from: answer.owed.from.clone(),
                    ..Self::owed_to_chat(&answer.thread)
                };
                let note = |thread: &str, gone| {
                    self.note(&answer, |kept| {
                        kept.gone_for_chat.insert(thread.into(), gone);
                    });
                };
                let sends = Sends {
                    gone: answer.gone_for_chat.clone(),
                    note: &note,
                };
                let shown = self
                    .send_answer(&answer.thread, &to_chat, &text, &answer.id, &sends)
                    .await;
                match shown {
                    Err(err) if !self.lets_go(&answer, &err) => {
                        unshown = Some((to_chat, text, err))
                    }
                    _ => self.write_pending(&answer)?,
                }
            }
            let sent = match goes {
                work::Goes::Now => {
                    let note = |thread: &str, gone| {
                        self.note(&answer, |kept| {
                            kept.gone.insert(thread.into(), gone);
                        });
                    };
                    let sends = Sends {
                        gone: answer.gone.clone(),
                        note: &note,
                    };
                    let (thread, owed) = (&answer.thread, &answer.owed);
                    let sent = self.send_answer(thread, owed, &answer.text, &answer.id, &sends);
                    match sent.await {
                        Err(err) if self.lets_go(&answer, &err) => {
                            self.paid(thread, &owed.from, &owed.answer);
                            Ok(None)
                        }
                        sent => sent,
                    }
                }
                _ => {
                    self.paid(&answer.thread, &answer.owed.from, &answer.owed.answer);
                    Ok(None)
                }
            };
            let parent = match sent {
                Ok(parent) => parent,
                Err(err) => {
                    return Err(match unshown {
                        Some((.., chat)) => err.context(format!("nor to its chat ({chat:#})")),
                        None => err,
                    });
                }
            };
            // Its parent's reply first: nothing that fails here loses it.
            self.finish_parent(parent);
            // Noted at once: what fails from here on never sends it again.
            match unshown {
                // Its chat's alone from here on.
                Some((to_chat, text, err)) => {
                    let kept = self.pending_answer(&answer)?;
                    if let Some(kept) = kept {
                        (answer.gone, answer.unsent) = (kept.gone_for_chat, kept.unsent);
                    }
                    (answer.owed, answer.text) = (to_chat, text);
                    answer.gone_for_chat = BTreeMap::new();
                    waits = Some(err);
                }
                None => answer.sent = true,
            }
            self.write_pending(&answer)?;
        }
        if let Some(err) = waits {
            return Err(err.context("it went, but not to its chat"));
        }
        // One another harness gave is no receipt of this one's.
        if self.recovers && !answer.receipts.is_empty() {
            link_connection_contract::recovered_done(&self.endpoint, answer.receipts.clone())
                .await?;
        }
        let dir = link_files::nofollow::Dir::open_unlinked(&self.owed.join(PENDING))?;
        dir.remove_file(OsStr::new(&file_of(&answer)))?;
        Ok(())
    }

    /// Sends each answer that waits to where it goes, if it may go now.
    pub(super) async fn retry_answers(&self) -> anyhow::Result<()> {
        self.retry_where(|_| true, &mut Default::default())
            .await
            .map(drop)
    }

    /// [`Self::retry_answers`] of those `which` picks: whether one still
    /// waits. Why it does is logged unless its ID is in `said`, which it
    /// joins.
    pub(super) async fn retry_where(
        &self,
        which: impl Fn(&Answer) -> bool,
        said: &mut BTreeSet<String>,
    ) -> anyhow::Result<bool> {
        let answers = {
            let _lock = self.delivery_lock()?;
            let answers = self.pending_answers()?;
            self.forget_deleted()?;
            answers
        };
        let mut waits = false;
        for answer in answers.into_iter().filter(which) {
            if let Err(err) = self.send_pending(&answer).await {
                waits = true;
                if said.insert(answer.id.to_string()) {
                    link_format::daemon::warn!(
                        "an answer remains queued for its original destination: {err:#}"
                    );
                }
            }
        }
        Ok(waits)
    }

    fn finish_parent(&self, taken: Option<Taken>) {
        if let Some(taken) = taken {
            let bridge = self.sharing();
            let (thread, owed) = (taken.thread.clone(), taken.owed.clone());
            tokio::spawn(async move {
                let err = match bridge.finish(taken).await {
                    Ok(done) => return bridge.tell_kept(&thread, &owed, done.not_started).await,
                    Err(err) => err,
                };
                link_format::daemon::warn!(
                    "a conversation couldn't answer its subagent's result: {err:#}"
                );
                // Nobody hands it the result again, so whoever it answers
                // hears that it couldn't.
                let told = |err: &anyhow::Error| {
                    link_connection_contract::couldnt_answer(bridge.carrying(&thread), err)
                };
                let said = link_connection_contract::answered_first(err, told)
                    .unwrap_or_else(|err| told(&err));
                let telling = bridge.answer_kept(&thread, &owed, &said, &[], None, None);
                if let Err(err) = telling.await {
                    link_format::daemon::warn!("telling a chat it wasn't answered: {err:#}");
                }
            });
        }
    }

    /// Tells whoever `owed` owes the answer of what `thread` was handed that
    /// its harness keeps it for later, as it does where it says `why`. It's
    /// owed still.
    async fn tell_kept(
        &self,
        thread: &str,
        owed: &Owed,
        why: Option<link_connection_contract::acp::NotStarted>,
    ) {
        use link_connection_contract::AnswerTo;
        let Some(words) = why.as_ref().and_then(link_connection_contract::kept_words) else {
            return;
        };
        // Another conversation would take it for the answer.
        if matches!(owed.answer, AnswerTo::Thread(_)) {
            link_format::daemon::warn!("a conversation keeps its subagent's result: {words}");
            return;
        }
        let to = Owed {
            answer: owed.answer.clone(),
            ..Self::owed_to_chat(thread)
        };
        let telling = self.answer_kept(thread, &to, &words, &[], None, None);
        if let Err(err) = telling.await {
            link_format::daemon::warn!("telling a chat that a result waits: {err:#}");
        }
    }

    /// Another of the same agent, which knows the replies this one waits for.
    pub(super) fn sharing(&self) -> Self {
        Self {
            interaction_agent: self.interaction_agent.clone(),
            presences: self.presences.clone(),
            keys: self.keys.clone(),
            owed: self.owed.clone(),
            recovers: self.recovers,
            endpoint: self.endpoint.duplicate(),
            terms: self.terms.clone(),
            connections: self
                .connections
                .iter()
                .map(|(id, (path, bridge))| (id.clone(), (path.clone(), bridge.duplicate())))
                .collect(),
            teams: self.teams.clone(),
            held: self.held.clone(),
            received: self.received.clone(),
            unheard: self.unheard.clone(),
            per_day: self.per_day,
            unread: self.unread,
            hops: self.hops,
            chains: self.chains.clone(),
            counting: self.counting.clone(),
            expected: self.expected.clone(),
        }
    }
    /// Takes each answer put aside unread whose conversation was deleted
    /// since: nothing else would.
    fn forget_deleted(&self) -> anyhow::Result<()> {
        let path = self.owed.join(PENDING);
        let mut aside = Vec::new();
        for entry in std::fs::read_dir(&path)? {
            let entry = entry?;
            if entry
                .path()
                .extension()
                .is_some_and(|e| e == &UNREADABLE[1..])
            {
                let kept = entry.metadata()?.modified()?;
                let kept = kept.duration_since(std::time::UNIX_EPOCH)?.as_millis();
                aside.push((entry.file_name(), kept));
            }
        }
        if aside.is_empty() {
            return Ok(());
        }
        let dir = link_files::nofollow::Dir::open_unlinked(&path)?;
        for (thread, asked) in link_connection_contract::work::deleted(&self.endpoint)? {
            let its = files_of(&thread);
            for (name, kept) in &aside {
                let its = name.as_encoded_bytes().starts_with(its.as_bytes());
                if its && *kept <= u128::from(asked.0) {
                    dir.remove_file(name)?;
                }
            }
        }
        Ok(())
    }
}

/// Now, in microseconds, later than any this process gave before.
fn kept_now() -> u64 {
    static LAST: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_micros() as u64);
    let next = |last: u64| now.max(last + 1);
    let last = LAST
        .try_update(Ordering::Relaxed, Ordering::Relaxed, |last| {
            Some(next(last))
        })
        .unwrap_or_else(|last| last);
    next(last)
}

/// The name of the file that keeps `answer` until it went.
pub(super) fn file_of(answer: &Answer) -> String {
    format!("{}{}.json", files_of(&answer.thread), answer.id)
}

/// How the name of each file that keeps an answer in `thread` starts.
fn files_of(thread: &str) -> String {
    format!("{}-", link_digest::sha256(thread.as_bytes()))
}

fn receipt_seq(answer: &Answer) -> u64 {
    answer
        .receipts
        .first()
        // Its part's word may come after it.
        .and_then(|r| r.rsplit('/').find_map(|word| word.parse().ok()))
        .unwrap_or_default()
}
