//! Reading a log, and setting aside what isn't one.

use link_harness_contract::store::Agent;
use std::{
    ffi::{OsStr, OsString},
    io::{BufRead, BufReader, Read as _, Seek as _},
    path::Path,
    time::SystemTime,
};

use agent_client_protocol::schema::v1::SessionUpdate;
use link_files::nofollow::Dir;
use link_harness_contract::{
    asp::forms::{COMMAND_META, COMMAND_RAN, COMMAND_REFUSED, Session},
    harness::continuation::Context,
};

use super::{Archive, Change, Index, Missing, Record, SETTINGS, empty, is_log, log_name, no_log};

/// The next line of a log.
enum Line {
    /// A whole one, and its bytes. One that lost only its newline is `cut`.
    Record {
        record: Box<Record>,
        bytes: u64,
        cut: bool,
    },
    /// Its end, or a line cut short.
    End,
    Not(Not),
}

/// Why what's in a log's place isn't this agent's log.
pub(super) enum Not {
    /// The hub didn't write it.
    Damaged(String),
    /// It's another adapter's or agent's.
    Another,
}

impl Archive {
    /// The thread whose log is `name`, by its first line. A log whose first
    /// line was cut short holds nothing that was acknowledged: it's removed.
    /// One that can't be read now is an error, and stays.
    pub(super) fn first(&self, name: &OsStr) -> anyhow::Result<Option<String>> {
        let why = match self.opened(name)? {
            Ok(file) => match self.line(&mut BufReader::new(file))? {
                Line::Record { record, .. } if log_name(&record.thread) == name => {
                    return Ok(Some(record.thread));
                }
                Line::Record { .. } => Not::Damaged("it holds another conversation's".into()),
                Line::End => {
                    self.dir.remove_file(name)?;
                    return Ok(None);
                }
                Line::Not(why) => why,
            },
            Err(why) => Not::Damaged(why),
        };
        self.set_aside(name, 0, &why)?;
        Ok(None)
    }

    /// The log `name`, or why what's there isn't one.
    pub(super) fn opened(&self, name: &OsStr) -> std::io::Result<Result<std::fs::File, String>> {
        match self.dir.open_file(name, libc::O_RDONLY, 0) {
            Err(error) if no_log(&error) => Ok(Err(error.to_string())),
            file => file.map(Ok),
        }
    }

    fn line(&self, log: &mut impl BufRead) -> anyhow::Result<Line> {
        line(&self.context, log)
    }

    /// Read `thread`'s log, a line at a time. A last line cut short was
    /// never acknowledged: it's taken off, unless only its newline is gone.
    /// From a line the hub didn't write on, it's set aside.
    pub(super) fn read(&self, thread: &str, mut each: impl FnMut(Change)) -> anyhow::Result<Index> {
        let name = log_name(thread);
        let mut index = self.new_index();
        let file = match self.opened(&name) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(index),
            file => match file? {
                Ok(file) => file,
                Err(why) => {
                    self.set_aside(&name, 0, &Not::Damaged(why))?;
                    return Ok(index);
                }
            },
        };
        let mut log = BufReader::new(&file);
        loop {
            let why = match self.line(&mut log)? {
                Line::Record {
                    record,
                    mut bytes,
                    cut,
                } => match self.takes(&index, thread, &record.change) {
                    Ok(()) if record.thread == thread => {
                        if cut {
                            let mut file =
                                (self.dir).open_file(&name, libc::O_WRONLY | libc::O_APPEND, 0)?;
                            (self.append)(&mut file, b"\n")?;
                            bytes += 1;
                        }
                        self.apply(&mut index, &record.change, bytes);
                        each(record.change);
                        continue;
                    }
                    Ok(()) => Not::Damaged("it holds another conversation's".into()),
                    Err(error) => Not::Damaged(format!("{error:#}")),
                },
                Line::End => break,
                Line::Not(why) => why,
            };
            self.set_aside(&name, index.bytes, &why)?;
            return Ok(index);
        }
        if file.metadata()?.len() > index.bytes {
            self.cut(&name, index.bytes)?;
        }
        Ok(index)
    }

    pub(super) fn cut(&self, name: &OsStr, bytes: u64) -> std::io::Result<()> {
        let file = self.dir.open_file(name, libc::O_RDWR, 0)?;
        file.set_len(bytes)?;
        file.sync_all()
    }

    /// Keep the log `name` under a name that says why it isn't read, and
    /// leave its first `whole` bytes in its place. The copy gets that name
    /// once it's whole. The person is told: once, since it's no longer read.
    pub(super) fn set_aside(&self, name: &OsStr, whole: u64, why: &Not) -> anyhow::Result<()> {
        let mut aside = name.to_owned();
        aside.push(match why {
            Not::Damaged(_) => &SETTINGS.damaged,
            Not::Another => &SETTINGS.another,
        });
        aside.push(&link_id::candidate()?);
        if whole == 0 {
            self.dir.rename(name, &aside)?;
        } else {
            let mut from = self.dir.open_file(name, libc::O_RDONLY, 0)?;
            from.rewind()?;
            let copy = OsString::from(link_files::layout::temporary_name());
            let mut to = self.dir.create_new(&copy, 0o600)?;
            let copied =
                (self.copy)(&mut from, &mut to).and_then(|()| self.dir.rename(&copy, &aside));
            if let Err(error) = copied {
                link_format::Reported::reported(
                    self.dir.remove_file(&copy),
                    "remove part of a copy",
                );
                return Err(error.into());
            }
            self.dir.sync_all()?;
            self.cut(name, whole)?;
        }
        self.dir.sync_all()?;
        let kept = aside.to_string_lossy();
        let kept = link_format::Foreign::new(&kept);
        match why {
            Not::Damaged(why) => crate::warned(
                link_format::sentence!(
                    "Part of a conversation's portable history was damaged. It's kept as {}.",
                    kept
                ),
                why,
            ),
            Not::Another => crate::warned(
                link_format::sentence!(
                    "A conversation's portable history isn't this agent's. It's kept as {}.",
                    kept
                ),
                &"it belongs to another adapter or agent",
            ),
        }
        Ok(())
    }
}

/// The next line of `log`. A newer Link's is an error: it isn't damaged,
/// and nothing may be written after it.
fn line(context: &Context, log: &mut impl BufRead) -> anyhow::Result<Line> {
    let mut line = Vec::new();

    log.take(SETTINGS.record_max + 1)
        .read_until(b'\n', &mut line)?;
    let bytes = line.len() as u64;
    let (text, cut) = match line.split_last() {
        None => return Ok(Line::End),
        Some((b'\n', text)) => (text, false),
        Some(_) if bytes > SETTINGS.record_max => {
            return Ok(Line::Not(Not::Damaged(
                "it holds a line that's too long".into(),
            )));
        }
        Some(_) => (line.as_slice(), true),
    };
    Ok(match link_files::saved::parse_line::<Record>(text) {
        Err(error) if link_files::schema::is_newer(&error) => return Err(error),
        Err(_) if cut => Line::End,
        Err(error) => Line::Not(Not::Damaged(format!("{error:#}"))),
        Ok(record)
            if record.adapter != context.adapter
                || !Agent::now_is(record.agent.as_ref(), context.agent.as_ref()) =>
        {
            Line::Not(Not::Another)
        }
        Ok(record) => Line::Record {
            record: Box::new(record),
            bytes,
            cut,
        },
    })
}

/// A conversation as its log stands, and when the log was last written.
pub(crate) struct Looked {
    pub session: Session,
    pub modified: SystemTime,
}

/// Each conversation of `home`'s archive that is `wanted`, one at a time,
/// read as it stands: nothing is locked, repaired or set aside, so it may
/// be read while its hub runs. A line cut short or not this agent's ends
/// its log there.
pub(crate) fn look(
    home: &Path,
    context: &Context,
    wanted: impl Fn(&str) -> bool,
    mut each: impl FnMut(Looked),
) -> anyhow::Result<()> {
    let folder = link_harness_contract::harness::continuation::folder(home).join(&SETTINGS.folder);
    let dir = match Dir::open_unlinked(&folder) {
        Ok(dir) => dir,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error.into()),
    };
    for name in dir.names()? {
        if !is_log(&name) {
            continue;
        }
        if let Err(error) = looked(&dir, &name, context, &wanted, &mut each) {
            crate::warned(
                link_format::sentence!(
                    "A conversation's history couldn't be read. It's left as {}.",
                    link_format::Foreign::new(&name.to_string_lossy())
                ),
                &format!("{error:#}"),
            );
        }
    }
    Ok(())
}

fn looked(
    dir: &Dir,
    name: &OsStr,
    context: &Context,
    wanted: &impl Fn(&str) -> bool,
    each: &mut impl FnMut(Looked),
) -> anyhow::Result<()> {
    let file = dir.open_file(name, libc::O_RDONLY, 0)?;
    let modified = file.metadata()?.modified()?;
    let mut log = BufReader::new(file);
    let mut whole: Option<Whole> = None;
    loop {
        let record = match line(context, &mut log)? {
            Line::Record { record, .. } => record,
            Line::End => break,
            Line::Not(why) => {
                crate::warned(
                    link_format::sentence!(
                        "Part of a conversation's history couldn't be read, and isn't shown."
                    ),
                    &format!(
                        "{}: {}",
                        name.to_string_lossy(),
                        match why {
                            Not::Damaged(why) => why,
                            Not::Another => "it's another adapter's or agent's".into(),
                        }
                    ),
                );
                break;
            }
        };
        if log_name(&record.thread) != name || !wanted(&record.thread) {
            return Ok(());
        }
        whole
            .get_or_insert_with(|| Whole::new(&record.thread))
            .take(record.change);
    }
    if let Some(Whole { session, .. }) = whole {
        each(Looked { session, modified });
    }
    Ok(())
}

/// A conversation as its log says it, a line at a time.
pub(super) struct Whole {
    pub session: Session,
    /// Where its last message is.
    said: usize,
}

impl Whole {
    pub fn new(thread: &str) -> Self {
        Self {
            session: empty(thread),
            said: 0,
        }
    }

    pub fn take(&mut self, change: Change) {
        match change {
            Change::Import { session, .. } => {
                self.said = session.updates.len();
                self.session = session;
            }
            Change::Append { updates, .. } => self.goes_on(updates),
            Change::Filled { missing, rest } => {
                // The last first, so each place still stands.
                for Missing { before, updates } in missing.into_iter().rev() {
                    self.said += updates.len();
                    self.session.updates.splice(before..before, updates);
                }
                self.goes_on(rest);
            }
            Change::Command { ran, .. } => mark(&mut self.session.updates[self.said..], ran),
            Change::Supplied { .. } | Change::Ended => {}
        }
    }

    fn goes_on(&mut self, updates: Vec<SessionUpdate>) {
        if updates.iter().any(is_said) {
            self.said = self.session.updates.len();
        }
        self.session.updates.extend(updates);
    }
}

/// Whether `update` is of a message to the harness.
pub(super) fn is_said(update: &SessionUpdate) -> bool {
    matches!(update, SessionUpdate::UserMessageChunk(_))
}

/// Marks the message `updates` begin with as a command, which `ran` or was
/// refused, as every harness's history says it. What was typed after one
/// that clears, and kept beside it, is a message.
fn mark(updates: &mut [SessionUpdate], ran: bool) {
    let command = updates.iter_mut().find_map(|update| match update {
        SessionUpdate::UserMessageChunk(chunk) => Some(chunk),
        _ => None,
    });
    if let Some(chunk) = command {
        let said = if ran { COMMAND_RAN } else { COMMAND_REFUSED };
        let meta = chunk.meta.get_or_insert_default();
        meta.insert(COMMAND_META.into(), said.into());
    }
}
