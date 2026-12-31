//! Taking in a harness's own record of a conversation: what it holds that
//! the archive doesn't, and nothing twice. What's written is put in only
//! where the log still ends as it was read, so nothing kept meanwhile is
//! lost.

use std::collections::BTreeSet;

use anyhow::ensure;
use link_harness_contract::{
    asp::{forms::Session, methods::NotTaken},
    harness::continuation::native_thread,
};

use super::{Archive, Change, Missing, Sources, aligning, empty};
use crate::{continuity::LeftOut, sessions::Sessions};

impl Archive {
    /// Keeps each of `sessions`, for its harness to go on from: those that
    /// can't be are said, and stop no other. Repeating an import that was
    /// interrupted keeps the rest.
    pub fn import_all(&self, sessions: &[Session]) -> anyhow::Result<Vec<NotTaken>> {
        let mut sources = crate::harness::lock(&self.sources);
        let mut seen = BTreeSet::new();
        for session in sessions {
            ensure!(
                seen.insert(crate::serving::thread_of(&session.session_id)?),
                "portable import repeats a routing identity"
            );
        }
        let mut left = Vec::new();
        for session in sessions {
            let kept = self.import(&mut sources, session);
            if kept.is_err() {
                // What wasn't kept is no record to hold others to.
                *sources = None;
            }
            left.extend(LeftOut::said(&session.session_id.0, kept)?);
        }
        Ok(left)
    }

    fn import(&self, sources: &mut Option<Sources>, session: &Session) -> anyhow::Result<()> {
        let thread = session.session_id.0.to_string();
        if let Some(old) = self.session(&thread)? {
            if old.updates.starts_with(&session.updates) {
                return Ok(());
            }
            ensure!(
                session.updates.starts_with(&old.updates),
                "portable import diverges from retained history; keep it as a separate thread"
            );
        }
        self.check_sources(sources, &session.updates)?;
        let change = Change::Import {
            session: session.clone(),
            pending: true,
        };
        let conversation = self.made(&thread)?;
        let log = &mut crate::harness::lock(&conversation.log);
        self.write_whole(&conversation, log, &thread, change)
    }

    /// Takes in `session`, one of the harness's under its own ID, for the
    /// thread `bindings` has it as. One that a thread had before is a start
    /// of that thread's conversation, and a thread of its own only where it
    /// holds more. One that can't be kept is said, and stops no other.
    pub fn take_in(
        &self,
        mut session: Session,
        bindings: &Sessions,
    ) -> anyhow::Result<Option<NotTaken>> {
        let native = session.session_id.0.to_string();
        let thread = match bindings.thread_of(&native)? {
            Some(thread) => thread,
            None => {
                if let Some(thread) = bindings.had(&native)?
                    && self.holds(&thread, &session)?
                {
                    return Ok(None);
                }
                native_thread(self.adapter(), &native)
            }
        };
        session.session_id = thread.clone().into();
        LeftOut::said(&thread, self.backfill(session, &native))
    }

    /// Takes in `session`, a thread's as the harness keeps it under its own
    /// ID `native`. One that parted from the thread's is kept beside it, whole,
    /// and never marked for giving to the harness again.
    pub fn backfill(&self, mut session: Session, native: &str) -> anyhow::Result<()> {
        self.check_sources(&mut crate::harness::lock(&self.sources), &session.updates)?;
        let kept = loop {
            match self.taken(&mut session, native) {
                Ok(true) => break Ok(()),
                Ok(false) => {}
                Err(error) => break Err(error),
            }
        };
        if kept.is_err() {
            // Its records aren't kept: read again for the next.
            *crate::harness::lock(&self.sources) = None;
        }
        kept
    }

    /// Whether `session` was taken in. It wasn't where its thread went on as
    /// it was read, or where it's to be kept beside it, as it's named now.
    fn taken(&self, session: &mut Session, native: &str) -> anyhow::Result<bool> {
        let thread = session.session_id.0.to_string();
        let Some((old, at)) = self.standing(&thread)? else {
            return self.put(&thread, 0, || Change::Import {
                session: std::mem::replace(session, empty(&thread)),
                pending: false,
            });
        };
        if old.updates.starts_with(&session.updates) {
            return Ok(true);
        }
        let (missing, rest) = match session.updates.strip_prefix(old.updates.as_slice()) {
            Some(new) => (Vec::new(), new),
            // Never as the archive has it, where Link was only sent it: one
            // that can't be lined up is kept beside it, so no turn is lost.
            None => match aligning::since(&old, session).filter(|since| !since.less) {
                Some(since) => (since.missing, since.rest),
                None => {
                    self.beside(&old, session, native)?;
                    return Ok(false);
                }
            },
        };
        if missing.is_empty() && rest.is_empty() {
            return Ok(true);
        }
        let missing = missing.into_iter().map(|(before, updates)| Missing {
            before,
            updates: updates.to_vec(),
        });
        self.put(&thread, at, || Change::Filled {
            missing: missing.collect(),
            rest: rest.to_vec(),
        })
    }

    /// Names `session`, which parted from the thread's `old`, as one beside
    /// it: one for each of the harness's sessions, which grows in place, and
    /// another only where that one's own record parted. It's limited to the
    /// tools the thread is.
    pub fn beside(&self, old: &Session, session: &mut Session, native: &str) -> anyhow::Result<()> {
        if let Some(mut limit) = old.tools.clone() {
            limit.retain(|t| session.tools.as_ref().is_none_or(|own| own.contains(t)));
            session.tools = Some(limit);
        }
        for version in 0_u64.. {
            let named = match version {
                0 => format!("native-branch:{native}"),
                _ => format!("native-branch:{native}:{version}"),
            };
            session.session_id = native_thread(self.adapter(), &named).into();
            let kept = self.session(&session.session_id.0)?;
            if kept.is_none_or(|kept| goes_with(&kept, session)) {
                break;
            }
        }
        Ok(())
    }

    /// Names each of `sessions` that parted from what's kept of its thread
    /// as one beside it.
    pub fn part(&self, sessions: &mut [Session]) -> anyhow::Result<()> {
        for session in sessions {
            let thread = session.session_id.0.to_string();
            if let Some(old) = self.session(&thread)?
                && !goes_with(&old, session)
            {
                self.beside(&old, session, &thread)?;
            }
        }
        Ok(())
    }

    /// Whether `thread`'s conversation holds all that `session` does.
    fn holds(&self, thread: &str, session: &Session) -> anyhow::Result<bool> {
        let Some(old) = self.session(thread)? else {
            return Ok(false);
        };
        let nothing = |since: aligning::Since| since.missing.is_empty() && since.rest.is_empty();
        Ok(old.updates.starts_with(&session.updates)
            || aligning::since(&old, session).is_some_and(nothing))
    }

    /// Writes a change to `thread`'s log if it still ends `at`, where it was
    /// read: whether it did.
    fn put(&self, thread: &str, at: u64, change: impl FnOnce() -> Change) -> anyhow::Result<bool> {
        let conversation = self.made(thread)?;
        let log = &mut crate::harness::lock(&conversation.log);
        let index = self.open(&conversation, log, thread)?;
        if index.map_or(0, |index| index.bytes) != at {
            return Ok(false);
        }
        self.write_whole(&conversation, log, thread, change())?;
        Ok(true)
    }
}

/// Whether one of the two is a start of the other.
fn goes_with(old: &Session, session: &Session) -> bool {
    old.updates.starts_with(&session.updates) || session.updates.starts_with(&old.updates)
}
