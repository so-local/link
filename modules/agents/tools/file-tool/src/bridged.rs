//! A call run through the files bridge, where Home is kept in a bucket,
//! and the storage bridge, where the agent's instructions and skills are
//! kept apart from Home ([`bridged`]).

use std::io::{BufRead, Write};

use anyhow::{Context, bail, ensure};
use serde_json::{Value, json};

use crate::{CONVERSATIONS, limits, team_paths};
use crate::{Caller, FILE_PATH, FOLDER, Query, given, lines, media_of, parts, serve_with};
use crate::{span_of, with_change};

/// Answers the messages on `input` on `output`, until `input` ends, each
/// call run through the bridges `bridges` as its agent, writing only the
/// folders `write` names ([`bridged`]).
pub fn serve_bridged(
    bridges: &Bridges<'_>,
    write: &[String],
    offer: &super::Offer,
    input: impl BufRead,
    output: impl Write,
) -> anyhow::Result<()> {
    let seen = Seen::default();
    let run = |caller: &Caller, name: &str, arguments: &Value| {
        bridged(bridges, write, &seen, caller, name, arguments)
    };
    serve_with(&run, offer, input, output)
}

/// What a bridged call reaches its agent's files through: the files
/// bridge, for Home and its teams' folders; and the storage bridge, for
/// its own `instructions/` and `skills/` where they're kept apart from
/// Home, as a cloud keeps them in its store. Each call is proved with the
/// agent's key, so the storage bridge reads and writes that agent's files
/// alone.
#[derive(Clone, Copy)]
pub struct Bridges<'a> {
    pub files: &'a link_store_contract::files::Client,
    /// None: a path in `instructions/` or `skills/` is refused, as where
    /// only its teams' folders are bridged ([`crate::serve_teamed`]).
    pub store: Option<&'a link_store_contract::store::Bridged>,
}

/// The agent's own folders a bridged call reaches through the storage
/// bridge, by their names as the model sees them.
const OWN: [link_store_contract::storage::Collection; 2] = [
    link_store_contract::storage::Collection::Instructions,
    link_store_contract::storage::Collection::Skills,
];

impl Bridges<'_> {
    /// The storage bridge, and the agent its calls are for: the one its
    /// key proves.
    fn own(
        &self,
    ) -> anyhow::Result<(
        &link_store_contract::store::Bridged,
        link_store_contract::store::Agent,
    )> {
        let store = self
            .store
            .context("your instructions and skills aren't reached here")?;
        let who = &store.binding.identity;
        let agent = link_store_contract::store::Agent {
            id: who.agent.clone(),
            owner: who.owner.clone(),
        };
        Ok((store, agent))
    }

    /// What's at `at` and its version, none when there's nothing.
    fn read(
        &self,
        at: &At,
    ) -> anyhow::Result<Option<(Vec<u8>, link_store_contract::files::Version)>> {
        use link_store_contract::store::Store as _;
        match &at.kept {
            Kept::Home => self.files.read_in(None, &at.path),
            Kept::Team(team) => self.files.read_in(Some(team), &at.path),
            Kept::Own => {
                let (store, agent) = self.own()?;
                let read = store.file_read(&agent, &at.path)?;
                Ok(read.map(|(bytes, version)| (bytes, version.to_string())))
            }
        }
    }

    /// Writes `data` at `at` if it's as `expect` says, else a
    /// [`link_store_contract::files::Conflict`]: its new version.
    fn write(
        &self,
        at: &At,
        data: &[u8],
        expect: link_store_contract::files::Expect,
    ) -> anyhow::Result<link_store_contract::files::Version> {
        use link_store_contract::files::Expect;
        use link_store_contract::store::{Store as _, Written};
        match &at.kept {
            Kept::Home => self.files.write_in(None, &at.path, data, expect),
            Kept::Team(team) => self.files.write_in(Some(team), &at.path, data, expect),
            Kept::Own => {
                let (store, agent) = self.own()?;
                // The store's versions count up from 1; 0 names none.
                let version = match expect {
                    Expect::Absent => 0,
                    Expect::Version(version) => version
                        .parse()
                        .with_context(|| format!("{version:?} isn't a version of the store's"))?,
                    Expect::Any => bail!("{} is written only from a version read", at.path),
                };
                match store.file_write(&agent, &at.path, data, version)? {
                    Written::Version(version) => Ok(version.to_string()),
                    Written::Stale(_) => Err(link_store_contract::files::Conflict {
                        name: at.path.clone(),
                    }
                    .into()),
                }
            }
        }
    }

    /// The files under folder `within` (all of Home for an empty path),
    /// each by its whole path and its size, where its place says it.
    fn list(&self, within: &At) -> anyhow::Result<Vec<(String, Option<u64>)>> {
        use link_store_contract::store::Store as _;
        let folder = match within.path.is_empty() {
            true => String::new(),
            false => format!("{}/", within.path),
        };
        let sized = |files: Vec<link_store_contract::files::Object>| {
            files.into_iter().map(|f| (f.path, Some(f.size))).collect()
        };
        match &within.kept {
            Kept::Home => Ok(sized(self.files.list_in(None, &folder)?)),
            Kept::Team(team) => Ok(sized(self.files.list_in(Some(team), &folder)?)),
            Kept::Own => {
                let (store, agent) = self.own()?;
                let paths = store.file_list(&agent, &folder)?;
                Ok(paths.into_iter().map(|path| (path, None)).collect())
            }
        }
    }
}

/// What a session saw through the bridge: the version of each file of
/// Home each of its conversations last read or wrote, by the
/// conversation ([`Caller::thread`]) and the file's path, which that
/// conversation's next write of the file expects; and the file last read
/// from its first line, which the same conversation's `read`s going on
/// from a later line page.
#[derive(Debug, Default)]
pub struct Seen {
    versions: std::cell::RefCell<std::collections::BTreeMap<(Option<String>, String), String>>,
    paged: std::cell::RefCell<Option<Paged>>,
}

/// A file as a conversation read it from its first line: its path as the
/// model gives it, and its text.
#[derive(Debug)]
struct Paged {
    thread: Option<String>,
    path: String,
    text: String,
}

impl Seen {
    fn of(&self, caller: &Caller, path: &str) -> Option<String> {
        let key = (caller.thread.clone(), path.to_string());
        self.versions.borrow().get(&key).cloned()
    }

    fn saw(&self, caller: &Caller, path: &str, version: String) {
        let key = (caller.thread.clone(), path.to_string());
        self.versions.borrow_mut().insert(key, version);
    }

    fn forget(&self, caller: &Caller, path: &str) {
        let key = (caller.thread.clone(), path.to_string());
        self.versions.borrow_mut().remove(&key);
    }

    /// File `path`'s text as `caller`'s conversation last read it from its
    /// first line, unless it was written since.
    fn paged(&self, caller: &Caller, path: &str) -> Option<std::cell::Ref<'_, str>> {
        std::cell::Ref::filter_map(self.paged.borrow(), |paged| match paged {
            Some(paged) if paged.thread == caller.thread && paged.path == path => {
                Some(paged.text.as_str())
            }
            _ => None,
        })
        .ok()
    }

    fn page(&self, caller: &Caller, path: &str, text: String) {
        *self.paged.borrow_mut() = Some(Paged {
            thread: caller.thread.clone(),
            path: path.to_string(),
            text,
        });
    }

    /// Forgets `path`'s pages: the session wrote it.
    fn wrote(&self, caller: &Caller, path: &str, version: String) {
        let mut paged = self.paged.borrow_mut();
        if paged.as_ref().is_some_and(|p| p.path == path) {
            *paged = None;
        }
        self.saw(caller, path, version);
    }
}

/// Runs call `name` with `arguments` on Home through the files bridge of
/// `bridges`, and on the agent's own `instructions/` and `skills/`
/// through its storage bridge, writing only the folders `write` names
/// (`.` for all of Home but its conversations and its own folders). A `write` of a file `caller`'s
/// conversation read (or wrote) names the version it last saw ([`Seen`]), and an `edit`
/// the version it reads, so a file changed meanwhile, by another of the
/// agent's units, is refused and read again, never overwritten unseen.
/// A `write` of a file it never read replaces what's there. A `read` from
/// a later line than the first goes on in the text the session read from
/// the first line, so a file's pages are of one version and the file is
/// never read whole again for each; a `read` from the first line reads it
/// anew. A path under
/// `teams/<team>/` (`teams/<account>/<team>/` for another account's team)
/// is that team's folder, reached as the bridge says at each call
/// ([`link_store_contract::files::TeamRef`]); a `glob` or `grep` with no
/// `path` looks in Home alone.
pub fn bridged(
    bridges: &Bridges<'_>,
    write: &[String],
    seen: &Seen,
    caller: &Caller,
    name: &str,
    arguments: &Value,
) -> anyhow::Result<Value> {
    use link_store_contract::files::Expect;
    let text = |key: &str| -> anyhow::Result<&str> {
        arguments
            .get(key)
            .and_then(Value::as_str)
            .with_context(|| format!("{name} needs '{key}', a string"))
    };
    // A path as Home has it, or a team's folder: relative, no `..`, none
    // hidden.
    let home_path = |path: &str| -> anyhow::Result<At> {
        let at = at(&parts(path)?)?;
        link_store_contract::files::check_path(&at.path)?;
        Ok(at)
    };
    // What's there and its version, at most `file_max` ([`Limits`]).
    let current_bytes = |at: &At| -> anyhow::Result<Option<(Vec<u8>, String)>> {
        let path = &at.path;
        let Some((bytes, version)) = bridges.read(at)? else {
            return Ok(None);
        };
        ensure!(
            bytes.len() as u64 <= limits().file_max,
            "{path} is over {} MiB, larger than file reads",
            limits().file_max >> 20
        );
        Ok(Some((bytes, version)))
    };
    // As text.
    let current = |at: &At| -> anyhow::Result<Option<(String, String)>> {
        let Some((bytes, version)) = current_bytes(at)? else {
            return Ok(None);
        };
        let path = &at.path;
        let text =
            String::from_utf8(bytes).with_context(|| format!("{path} isn't text (UTF-8)"))?;
        Ok(Some((text, version)))
    };
    // Home's folders as its grants say, the same check the local tool
    // makes; a team's, as the bridge does.
    let writable = |at: &At| -> anyhow::Result<()> {
        if let Kept::Team(_) = at.kept {
            return Ok(());
        }
        let parts: Vec<String> = at.path.split('/').map(str::to_string).collect();
        crate::home_writable(write, &parts, &at.path)
    };
    let changed =
        |err: anyhow::Error, path: &str| match link_store_contract::files::is_conflict(&err) {
            true => anyhow::anyhow!("{path} changed since it was read: read it again, then write"),
            false => err,
        };
    match name {
        "read" => {
            let at = home_path(text(FILE_PATH)?)?;
            let path = at.shown();
            let span = span_of(arguments)?;
            if span.offset > 1
                && let Some(text) = seen.paged(caller, &path)
            {
                return lines(&text, &path, span);
            }
            let Some((bytes, version)) = current_bytes(&at)? else {
                // Nothing seen: a file removed since is written anew.
                seen.forget(caller, &path);
                bail!("no file {path}");
            };
            seen.saw(caller, &path, version);
            // An image or a PDF, whole; text, paged.
            if media_of(&bytes).is_some() {
                return given(bytes, &path, span);
            }
            let (content, decoded) = crate::contents::text_or_refused(bytes, &path)?;
            let read = crate::contents::lines_of(&content, &path, span, decoded);
            if span.offset == 1 {
                seen.page(caller, &path, content);
            }
            read
        }
        "write" => {
            let at = home_path(text(FILE_PATH)?)?;
            let path = at.shown();
            let content = text("content")?;
            writable(&at)?;
            crate::refuse_repository(&at.path, content)?;
            ensure!(
                content.len() as u64 <= limits().file_max,
                "a file written is at most {} MiB",
                limits().file_max >> 20
            );
            // What's there, to show the change; the version last seen, else
            // what's there, never read. Written, it's what the version names.
            let there = bridges.read(&at)?;
            let expect = match (seen.of(caller, &path), &there) {
                (Some(version), _) => Expect::Version(version),
                (None, Some((_, version))) => Expect::Version(version.clone()),
                (None, None) => Expect::Absent,
            };
            let created = expect == Expect::Absent;
            let replaced = there.as_ref().map(|(bytes, _)| bytes.len());
            // Unknown if it isn't text, or is larger than a file read.
            let before = match there {
                None => Some(None),
                Some((bytes, _)) => (bytes.len() as u64 <= limits().file_max)
                    .then(|| String::from_utf8(bytes).ok().map(Some))
                    .flatten(),
            };
            let version = bridges
                .write(&at, content.as_bytes(), expect)
                .map_err(|err| changed(err, &path))?;
            seen.wrote(caller, &path, version);
            let mut answer = json!({"wrote": path, "bytes": content.len(), "created": created});
            if let Some(size) = replaced {
                answer["replaced_bytes"] = size.into();
            }
            Ok(with_change(
                answer,
                before.map(|before| crate::diff::unified(&path, before.as_deref(), Some(content))),
                content,
            ))
        }
        "edit" => {
            let at = home_path(text(FILE_PATH)?)?;
            let path = at.shown();
            let (old, new) = (text("old_string")?, text("new_string")?);
            ensure!(
                !old.is_empty(),
                "'old_string' is the text to replace: it can't be empty"
            );
            let all = arguments
                .get("replace_all")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            writable(&at)?;
            let (content, version) = current(&at)?.with_context(|| format!("no file {path}"))?;
            let found = content.matches(old).count();
            ensure!(
                found > 0,
                "{path} doesn't hold 'old_string': read it, and give its text exactly"
            );
            ensure!(
                found == 1 || all,
                "{path} holds 'old_string' {found} times: give more of the text around it, \
                 or 'replace_all'"
            );
            let size = content.len() as u128 - (found * old.len()) as u128
                + found as u128 * new.len() as u128;
            ensure!(
                size <= limits().file_max as u128,
                "replaced, {path} would be over {} MiB, larger than a file written",
                limits().file_max >> 20
            );
            let after = content.replace(old, new);
            crate::refuse_repository(&at.path, &after)?;
            // The version last seen, as a `write` expects it: changed
            // since, the edit is refused; never read, what's there.
            let version = bridges
                .write(
                    &at,
                    after.as_bytes(),
                    Expect::Version(seen.of(caller, &path).unwrap_or(version)),
                )
                .map_err(|err| changed(err, &path))?;
            seen.wrote(caller, &path, version);
            Ok(with_change(
                json!({"replaced": found, "path": path}),
                Some(crate::diff::unified(&path, Some(&content), Some(&after))),
                &after,
            ))
        }
        "glob" | "grep" => find_in(bridges, name, arguments, limits().find_time_max()),
        other => bail!("no call {other:?}"),
    }
}

/// `glob` and `grep` on the bridge (`call`): as the local tool finds,
/// looking at most `time_max` (`find_time_max_ms`, [`crate::Limits`])
/// before it answers with what it found, and says it stopped (`stopped`)
/// and how many files it looked at (`looked`) of those it was to (`of`).
fn find_in(
    bridges: &Bridges<'_>,
    call: &str,
    arguments: &Value,
    time_max: std::time::Duration,
) -> anyhow::Result<Value> {
    let query = Query::of(call, arguments)?;
    // Home's, or a team's folder (the whole of it for none under it).
    // Left out, empty or `.`, Home, as the local tool has it.
    let named = match arguments.get(FOLDER).and_then(Value::as_str) {
        Some(folder) if !folder.is_empty() => Some(parts(folder)?),
        _ => None,
    };
    let within = match named.filter(|parts| !parts.is_empty()) {
        Some(parts) => {
            let at = at(&parts)?;
            if !at.path.is_empty() {
                link_store_contract::files::check_path(&at.path)?;
            }
            at
        }
        _ => At {
            kept: Kept::Home,
            path: String::new(),
        },
    };
    let folder = match within.path.is_empty() {
        true => String::new(),
        false => format!("{}/", within.path),
    };
    let started = std::time::Instant::now();
    let mut files = bridges.list(&within)?;
    // Left out, Home but its conversations and the agent's own folders, as
    // the local tool looks in Home alone; a conversation's own folder is
    // found when named.
    if within.kept == Kept::Home && folder.is_empty() {
        files.retain(|(path, _)| {
            let top = path.split('/').next().unwrap_or_default();
            top != CONVERSATIONS
                && link_store_contract::storage::Collection::named_by(top, &OWN).is_none()
        });
    }
    // In the order of their paths.
    files.sort_by(|a, b| a.0.cmp(&b.0));
    let named = |(path, _): &&(String, Option<u64>)| {
        query.names(path.strip_prefix(&folder).unwrap_or(path))
    };
    let within_max = files.iter().take(limits().files_max);
    let (of, mut looked) = match query.reads() {
        true => {
            let asked: Vec<_> = within_max.filter(named).collect();
            let looked = searched(bridges, &within, &query, &asked, (started, time_max))?;
            (files.iter().filter(named).count(), looked)
        }
        false => {
            let mut looked = Looked::default();
            for file in within_max {
                if started.elapsed() >= time_max {
                    looked.stopped = Some("time");
                    break;
                }
                looked.files += 1;
                if !named(&file) {
                    continue;
                }
                looked
                    .found
                    .push(json!({"path": within.beside(&file.0).shown()}));
                if looked.found.len() >= limits().found_max {
                    looked.stopped = Some("found");
                    break;
                }
            }
            (files.len(), looked)
        }
    };
    if files.len() > limits().files_max {
        looked.stopped.get_or_insert("looked");
    }
    let mut answer = json!({"found": looked.found, "more": looked.stopped.is_some()});
    looked.skipped.said(&mut answer);
    if let Some(stopped) = looked.stopped {
        answer["stopped"] = stopped.into();
        if let Some(unread) = looked.unread {
            answer["unread"] = unread.into();
        }
        answer["looked"] = looked.files.into();
        answer["of"] = of.into();
    }
    Ok(answer)
}

/// What a `glob` or `grep` through a bridge found, how many files it
/// looked at, and why it stopped before the last, if it did.
#[derive(Default)]
struct Looked {
    found: Vec<Value>,
    files: usize,
    skipped: crate::find::Skipped,
    stopped: Option<&'static str>,
    /// The file it stopped at, where it couldn't be read.
    unread: Option<String>,
}

/// The places an agent's `grep`s read files in at once, `reads_max` for
/// all of them: each conversation's is a program of its own, so each place
/// is a lock file beside the bridge's socket.
struct Slots {
    folder: link_files::nofollow::Dir,
    names: Vec<String>,
    /// The turn's lock file: a search with no place holds it until it has
    /// one, and no other takes a place meanwhile.
    turn: String,
}

impl Slots {
    fn of(client: &link_store_contract::files::Client) -> anyhow::Result<Slots> {
        let folder = client.socket.parent().context("its socket is in none")?;
        let agent = &client.binding.identity.agent;
        Ok(Slots {
            folder: link_files::nofollow::Dir::open_passing(folder)
                .with_context(|| format!("opening {}", folder.display()))?,
            names: (0..limits().reads_max)
                .map(|n| format!("{agent}.reads.{n}.lock"))
                .collect(),
            turn: format!("{agent}.reads.turn.lock"),
        })
    }

    /// `name`'s lock, held until its file is dropped: none while another
    /// holds it.
    fn lock(&self, name: &str) -> anyhow::Result<Option<std::fs::File>> {
        let file = self
            .folder
            .open_file(name.as_ref(), libc::O_WRONLY | libc::O_CREAT, 0o600)
            .with_context(|| format!("opening {name}"))?;
        Ok(link_files::fs::try_lock(&file)
            .with_context(|| format!("locking {name}"))?
            .then_some(file))
    }

    /// A free place, while it's this search's `turn`, taken here where it
    /// can be: none while every place, or the turn, is another's.
    fn take(&self, turn: &mut Option<std::fs::File>) -> anyhow::Result<Option<std::fs::File>> {
        if turn.is_none() {
            *turn = self.lock(&self.turn)?;
        }
        if turn.is_none() {
            return Ok(None);
        }
        for name in &self.names {
            if let Some(file) = self.lock(name)? {
                *turn = None;
                return Ok(Some(file));
            }
        }
        Ok(None)
    }
}

/// Whether a search may read one more file now.
enum Next {
    /// It may, in this place: in none where places can't be shared.
    Read(Option<std::fs::File>),
    /// Once one it reads is done.
    Later,
    /// Its time is up.
    Late,
}

/// Whether a search reading others now (`another`) may read one more, one
/// reading none waiting for its turn until `until`. Where `slots` can't be
/// used, that's logged, and it reads one at a time.
#[expect(clippy::disallowed_methods, reason = "polls a lock with no wake-up")]
fn next(slots: &mut anyhow::Result<Slots>, another: bool, until: std::time::Instant) -> Next {
    let mut turn = None;
    loop {
        if std::time::Instant::now() >= until {
            return Next::Late;
        }
        match slots.as_ref().map(|slots| slots.take(&mut turn)) {
            Ok(Ok(Some(slot))) => return Next::Read(Some(slot)),
            Ok(Ok(None)) | Err(_) if another => return Next::Later,
            Ok(Ok(None)) => std::thread::sleep(crate::LOCK_ASKED_AGAIN),
            Ok(Err(err)) => {
                link_format::aside_failed("share a search's reads", &format!("{err:#}"));
                *slots = Err(err);
            }
            Err(_) => return Next::Read(None),
        }
    }
}

/// A file being read, or read.
enum Reading<'scope> {
    On(std::thread::ScopedJoinHandle<'scope, anyhow::Result<Bytes>>),
    Done(anyhow::Result<Bytes>),
}

/// What's read of a file: none where it's gone.
type Bytes = Option<Vec<u8>>;

impl Reading<'_> {
    fn done(self) -> anyhow::Result<Bytes> {
        match self {
            Reading::On(read) => read
                .join()
                .unwrap_or_else(|panicked| std::panic::resume_unwind(panicked)),
            Reading::Done(read) => read,
        }
    }
}

/// `files`, each with its size where its place says it, searched for
/// `query` in their order. Each is a round trip to the bucket, so up to
/// `reads_max` are read at once, among all the agent's searches
/// ([`Slots`]), holding at most `held_max` bytes. None is begun `time_max`
/// after `started`; those begun are searched. One that can't be read, as
/// from a bridge too busy, is read again alone, as every one after it is;
/// failing that too, the search ends there with what it found.
fn searched(
    bridges: &Bridges<'_>,
    within: &At,
    query: &Query,
    files: &[&(String, Option<u64>)],
    (started, time_max): (std::time::Instant, std::time::Duration),
) -> anyhow::Result<Looked> {
    let limits = limits();
    let until = started + time_max;
    let mut looked = Looked::default();
    let mut slots = Slots::of(bridges.files);
    if let Err(err) = &slots {
        link_format::aside_failed("share a search's reads", &format!("{err:#}"));
    }
    std::thread::scope(|scope| {
        let mut files = files.iter().peekable();
        let mut reading = std::collections::VecDeque::new();
        let mut held = 0;
        let mut alone = false;
        loop {
            while reading.len() < limits.reads_max
                && looked.stopped.is_none()
                && let Some((path, size)) = files.peek()
            {
                if std::time::Instant::now() >= until {
                    looked.stopped = Some("time");
                    break;
                }
                // As large as it may be, where its place doesn't say.
                let size = size.unwrap_or(limits.searched_max);
                if size > limits.searched_max {
                    looked.files += 1;
                    looked.skipped.large += 1;
                    files.next();
                    continue;
                }
                let another = !reading.is_empty();
                if held + size > limits.held_max || (alone && another) {
                    break;
                }
                let slot = match next(&mut slots, another, until) {
                    Next::Read(slot) => slot,
                    Next::Later => break,
                    Next::Late => {
                        looked.stopped = Some("time");
                        break;
                    }
                };
                files.next();
                held += size;
                let at = within.beside(path);
                let read = scope.spawn({
                    let at = at.clone();
                    move || {
                        let read = bridges.read(&at);
                        drop(slot);
                        Ok(read?.map(|(bytes, _)| bytes))
                    }
                });
                reading.push_back((at, size, Reading::On(read)));
            }
            let Some((at, size, read)) = reading.pop_front() else {
                return Ok(looked);
            };
            let mut read = read.done();
            if let Err(err) = read {
                // Alone: those begun with it are done first.
                alone = true;
                for (_, _, other) in &mut reading {
                    let on = std::mem::replace(other, Reading::Done(Ok(None)));
                    *other = Reading::Done(on.done());
                }
                let _slot = match next(&mut slots, false, until) {
                    Next::Read(slot) => slot,
                    // No time to read it again: why it failed is all
                    // that's known.
                    Next::Later | Next::Late if looked.files == 0 => return Err(err),
                    Next::Later | Next::Late => {
                        let shown = at.shown();
                        link_format::aside_failed(&format!("read {shown}"), &format!("{err:#}"));
                        looked.stopped = Some("time");
                        return Ok(looked);
                    }
                };
                read = bridges.read(&at).map(|read| read.map(|(bytes, _)| bytes));
            }
            let bytes = match read {
                Ok(bytes) => bytes,
                Err(err) if looked.files == 0 => return Err(err),
                Err(err) => {
                    let shown = at.shown();
                    link_format::aside_failed(&format!("read {shown}"), &format!("{err:#}"));
                    looked.stopped = Some("unread");
                    looked.unread = Some(shown);
                    return Ok(looked);
                }
            };
            looked.files += 1;
            if let Some(bytes) = bytes {
                // A size its place didn't say, known once read.
                if bytes.len() as u64 > limits.searched_max {
                    looked.skipped.large += 1;
                } else if let Some((content, _)) = crate::contents::decoded(bytes) {
                    if query.found_in(&at.shown(), &content, &mut looked.found) {
                        looked.stopped = Some("found");
                        return Ok(looked);
                    }
                } else {
                    looked.skipped.binary += 1;
                }
            }
            held -= size;
        }
    })
}

/// Where a bridged call's path is: where it's kept, and `path` there.
#[derive(Clone)]
struct At {
    kept: Kept,
    path: String,
}

/// Which of the agent's places a bridged call's path is in.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Kept {
    /// Home, through the files bridge.
    Home,
    /// Under `teams/`, a team's folder, through the files bridge.
    Team(link_store_contract::files::TeamRef),
    /// Its own `instructions/` and `skills/` ([`OWN`]), through the
    /// storage bridge, by the same paths.
    Own,
}

impl At {
    /// `path` of the same place.
    fn beside(&self, path: &str) -> Self {
        Self {
            kept: self.kept.clone(),
            path: path.to_string(),
        }
    }

    /// As the model gives it.
    fn shown(&self) -> String {
        match &self.kept {
            Kept::Team(team) => format!("{}/{team}/{}", team_paths(), self.path),
            Kept::Home | Kept::Own => self.path.clone(),
        }
    }
}

/// `parts` of a bridged call's path, as [`At`]: `teams/<team>/...` a team
/// of the agent's owner's, `teams/<account>/<team>/...` another account's
/// (an account's ID is never a team's name), `instructions/...` and
/// `skills/...` the agent's own, the rest Home's.
fn at(parts: &[String]) -> anyhow::Result<At> {
    let rest = |n: usize| parts.get(n..).unwrap_or_default().join("/");
    let named = |text: &str| {
        link_store_contract::files::TeamRef::parse(text)
            .with_context(|| format!("{}/{text} isn't a team's folder", team_paths()))
    };
    match parts {
        [top, ..] if link_store_contract::storage::Collection::named_by(top, &OWN).is_some() => {
            Ok(At {
                kept: Kept::Own,
                path: parts.join("/"),
            })
        }
        [top, ..] if *top != team_paths() => Ok(At {
            kept: Kept::Home,
            path: parts.join("/"),
        }),
        [_, first, second, ..] if link_store_contract::files::TeamRef::parse(first).is_err() => {
            Ok(At {
                kept: Kept::Team(named(&format!("{first}/{second}"))?),
                path: rest(3),
            })
        }
        [_, first, ..] => Ok(At {
            kept: Kept::Team(named(first)?),
            path: rest(2),
        }),
        _ => bail!("name a team's folder: {}/<team>/...", team_paths()),
    }
}

#[cfg(test)]
mod tests;
