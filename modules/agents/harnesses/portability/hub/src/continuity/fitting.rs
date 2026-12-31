//! A change longer than a line of a log, as the lines it takes.

use std::{ffi::OsString, sync::MutexGuard};

use agent_client_protocol::schema::v1::SessionUpdate;
use anyhow::Context as _;
use link_harness_contract::asp::{Kind, methods::NotTaken, parts::bytes};

use super::{Archive, Change, Conversation, Index, Log, Missing, SETTINGS, is_said};

/// Why a conversation alone can't be kept, so the others go on without it.
#[derive(Debug)]
pub(crate) struct LeftOut(pub String);

impl std::fmt::Display for LeftOut {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for LeftOut {}

impl LeftOut {
    /// What `kept`, the keeping of conversation `named`, leaves out by name: any
    /// other failure is everyone's.
    pub fn said(named: &str, kept: anyhow::Result<()>) -> anyhow::Result<Option<NotTaken>> {
        let Err(error) = kept else {
            return Ok(None);
        };
        let Self(why) = error.downcast::<Self>()?;
        Ok(Some(NotTaken {
            kind: Kind::Sessions,
            reason: format!("{named} couldn't be taken in: {why}. Its original stays where it is"),
        }))
    }
}

impl Archive {
    /// Writes `change`, however long, to `thread`'s log: all of it or, where
    /// that fails or the hub stops, none. One of several lines goes to a
    /// copy of the log, which then takes its place.
    pub(super) fn write_whole(
        &self,
        conversation: &Conversation,
        log: &mut MutexGuard<'_, Log>,
        thread: &str,
        change: Change,
    ) -> anyhow::Result<()> {
        let mut lines = self.fitted(thread, change)?;
        if lines.len() == 1
            && let Some(line) = lines.pop()
        {
            return self.write_in(conversation, log, thread, line);
        }
        let index = self.open(conversation, log, thread)?.cloned();
        let copy = OsString::from(link_files::layout::temporary_name());
        let mut to = self.dir.create_new(&copy, 0o600)?;
        let written = self
            .written(conversation, index, thread, lines, &mut to)
            .and_then(|index| {
                self.dir.rename(&copy, &conversation.name)?;
                Ok(index)
            });
        let index = written.inspect_err(|_| {
            link_format::Reported::reported(
                self.dir.remove_file(&copy),
                "remove part of a conversation",
            );
        })?;
        // Read again if its place in the folder can't be synced.
        conversation.stands(log, Log::Closed);
        self.dir.sync_all()?;
        conversation.stands(log, Log::Open(index));
        Ok(())
    }

    /// The log of `conversation`, which stands at `index`, and then `lines`,
    /// written to the new file `to`: where that stands.
    fn written(
        &self,
        conversation: &Conversation,
        index: Option<Index>,
        thread: &str,
        lines: Vec<Change>,
        to: &mut std::fs::File,
    ) -> anyhow::Result<Index> {
        if index.is_some() {
            let mut from = self.dir.open_file(&conversation.name, libc::O_RDONLY, 0)?;
            (self.copy)(&mut from, to)?;
        }
        let mut index = index.unwrap_or_else(|| self.new_index());
        for change in lines {
            self.takes(&index, thread, &change)?;
            let (record, line) = self.line_with(thread, change)?;
            (self.append)(to, &line)?;
            self.apply(&mut index, &record.change, line.len() as u64);
        }
        Ok(index)
    }

    /// `change` to `thread` as the lines it takes, each no longer than a log
    /// holds.
    fn fitted(&self, thread: &str, change: Change) -> anyhow::Result<Vec<Change>> {
        if self.line_of(thread, &change)? <= SETTINGS.record_max as usize {
            return Ok(vec![change]);
        }
        let filled = |missing, rest| Change::Filled { missing, rest };
        let each = self.room(
            thread,
            &filled(vec![missing(usize::MAX, Vec::new())], Vec::new()),
        )?;
        match change {
            Change::Import {
                mut session,
                pending,
            } => {
                let updates = std::mem::take(&mut session.updates);
                let mut import = Change::Import { session, pending };
                let mut lines = cut(updates, self.room(thread, &import)?, each)?.into_iter();
                if let Change::Import { session, .. } = &mut import {
                    session.updates = lines.next().unwrap_or_default();
                }
                let rest = lines.map(|rest| filled(Vec::new(), rest));
                // What's brought in is never a turn that was cut off.
                Ok(std::iter::once(import)
                    .chain(rest)
                    .chain([Change::Ended])
                    .collect())
            }
            Change::Filled { missing: all, rest } => {
                let mut lines = Vec::new();
                // The last first, so each place still stands.
                for Missing { before, updates } in all.into_iter().rev() {
                    let mut before = before;
                    for updates in cut(updates, each, each)? {
                        let next = before + updates.len();
                        lines.push(filled(vec![missing(before, updates)], Vec::new()));
                        before = next;
                    }
                }
                if !rest.is_empty() {
                    let rest = cut(rest, each, each)?.into_iter();
                    lines.extend(rest.map(|rest| filled(Vec::new(), rest)));
                }
                Ok(lines)
            }
            other => Ok(vec![other]),
        }
    }

    /// How much more a line that says `change` holds.
    fn room(&self, thread: &str, change: &Change) -> anyhow::Result<usize> {
        (SETTINGS.record_max as usize)
            .checked_sub(self.line_of(thread, change)?)
            .with_context(|| LeftOut("what it's named and limited to is too long to keep".into()))
    }

    /// How long the line that says `change` is.
    fn line_of(&self, thread: &str, change: &Change) -> anyhow::Result<usize> {
        #[derive(serde::Serialize)]
        struct Record<'a> {
            schema: u32,
            adapter: &'a str,
            agent: &'a Option<link_harness_contract::store::Agent>,
            thread: &'a str,
            change: &'a Change,
        }
        // And its line's end.
        Ok(1 + bytes(&Record {
            schema: u32::MAX,
            adapter: self.adapter(),
            agent: &self.context.agent,
            thread,
            change,
        }))
    }
}

fn missing(before: usize, updates: Vec<SessionUpdate>) -> Missing {
    Missing { before, updates }
}

/// `updates` in pieces, the first of at most `room` bytes of JSON and the rest
/// of `each`: cut where a message starts, unless its turn is longer than that.
fn cut(
    updates: Vec<SessionUpdate>,
    mut room: usize,
    each: usize,
) -> anyhow::Result<Vec<Vec<SessionUpdate>>> {
    let mut pieces = Vec::new();
    let mut piece: Vec<(SessionUpdate, usize)> = Vec::new();
    let mut used = 0;
    for update in updates {
        // And the comma after it.
        let long = 1 + bytes(&update);
        anyhow::ensure!(
            long <= each,
            LeftOut(format!(
                "one message or tool answer of it is longer than the {} MiB a line holds",
                SETTINGS.record_max >> 20
            ))
        );
        if used + long > room {
            let said = |at: usize| match piece.get(at) {
                Some((update, _)) => is_said(update),
                None => is_said(&update),
            };
            let turn = (1..=piece.len())
                .rev()
                .find(|at| said(*at) && !said(at - 1))
                .unwrap_or(piece.len());
            let mut next = piece.split_off(turn);
            let left: usize = next.iter().map(|(_, long)| long).sum();
            if left + long > each {
                piece.append(&mut next);
            }
            used = next.iter().map(|(_, long)| long).sum();
            pieces.push(std::mem::replace(&mut piece, next));
            room = each;
        }
        used += long;
        piece.push((update, long));
    }
    pieces.push(piece);
    let updates = |piece: Vec<(SessionUpdate, usize)>| piece.into_iter().map(|(one, _)| one);
    Ok(pieces
        .into_iter()
        .map(|one| updates(one).collect())
        .collect())
}
