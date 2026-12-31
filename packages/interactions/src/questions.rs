//! One agent's questions, each a few small files in its own folder.
//!
//! Whoever asks writes the question and holds its lock while it waits.
//! Whoever ends it first writes its ending, once. The asker acts on the
//! ending it finds there and on nothing else, then settles the question:
//! one file that says how it ended. Every file appears whole or not at
//! all, and no step waits on another program.

use std::ffi::OsStr;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{Context, ensure};
use link_files::nofollow::{Dir, Kind};
use link_files::saved::{parse_json, print_json};
use link_files::schema::Specification;
use serde::{Deserialize, Serialize};

use crate::constants::*;
use crate::whole::{Lasts, Published, publish, remove, replace, step};
use crate::*;

mod answering;
mod asking;
mod giving_up;
mod resolution;
mod settling;
mod telling;

pub use answering::{Found, Open, Said, Shown};
pub use asking::{Refused, Waiting};
pub use giving_up::Fate;
pub use telling::Owed;

/// A tool call, as the harness that made it names it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Call {
    /// The conversation it was made in, where its harness says.
    pub conversation: Option<String>,
    /// What its ID counts in, by a name no other ever has: its
    /// conversation's log, or the session of its harness. A conversation
    /// that's deleted and used again counts from the start again, and its
    /// calls are others.
    pub log: String,
    pub id: String,
}

impl Call {
    /// The call `conversation` names by `name`, one [`Self::name`] made.
    /// A name of any other form is a harness's own, and counts in the
    /// conversation alone.
    pub fn named(conversation: &str, name: &str) -> Self {
        let (log, id) = name.rsplit_once(':').unwrap_or((conversation, name));
        Self {
            conversation: Some(conversation.into()),
            log: log.into(),
            id: id.into(),
        }
    }

    /// What a harness calls its call `id` of the turn `turn`, whose name
    /// no other turn has.
    pub fn name(turn: &str, id: &str) -> String {
        format!("{turn}:{id}")
    }

    /// Its name as a file's: a harness may name a call anything.
    fn key(&self) -> anyhow::Result<String> {
        ensure!(
            !self.log.is_empty() && !self.id.is_empty(),
            "a call names the log it's in and its number there"
        );
        let named = serde_json::to_vec(&(&self.log, &self.id))?;
        Ok(crate::key(&named))
    }
}

/// A question as its asker writes it. One that allows something names
/// the call it allows, so that call can be given up.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Asked {
    question: QuestionSet,
    /// The call it was asked for, if it was for one.
    call: Option<Call>,
    /// The conversation it was asked in, where its asker knows.
    conversation: Option<String>,
    /// Whether a program waits on the answer, holding the question's
    /// lock. A webhook's question waits by itself.
    held: bool,
}

impl Asked {
    /// One asked for `call`, whether to make it or anything else.
    pub fn of_call(question: QuestionSet, call: Call) -> Self {
        Self {
            question,
            conversation: call.conversation.clone(),
            call: Some(call),
            held: true,
        }
    }

    /// One asked for no call. It can only be replied to.
    pub fn to_reply(question: QuestionSet, conversation: Option<String>) -> anyhow::Result<Self> {
        let asked = Self {
            question,
            call: None,
            conversation,
            held: true,
        };
        asked.check()?;
        Ok(asked)
    }

    fn check(&self) -> anyhow::Result<()> {
        ensure!(
            self.call.is_some() || self.question.effect == approval::Effect::ReplyOnly,
            "a question that allows something names the call it allows"
        );
        Ok(())
    }

    pub fn question(&self) -> &QuestionSet {
        &self.question
    }

    pub fn call(&self) -> Option<&Call> {
        self.call.as_ref()
    }

    pub fn conversation(&self) -> Option<&str> {
        self.conversation.as_deref()
    }

    /// Where the owner is asked first, where its asker knows: a
    /// subagent's conversation is nobody's chat, so a bridge finds the one
    /// it was started from.
    pub fn chat(&self) -> Option<&str> {
        self.conversation()
    }

    /// Whether a program waits on the answer.
    pub fn held(&self) -> bool {
        self.held
    }
}

/// Where a question was asked.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Place {
    /// The chat, as its connection names it.
    pub route: String,
    pub surface: String,
    /// Whether it got there. Until then a bridge that dies as it sends
    /// leaves not knowing, so the next sends it again.
    pub sent: bool,
    /// The messages it took there, where the connection says.
    pub messages: Vec<String>,
}

impl Place {
    /// The chat `route`, about to be sent a question.
    pub fn on(route: &str, surface: &str) -> Self {
        Self {
            route: route.into(),
            surface: surface.into(),
            sent: false,
            messages: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Sent {
    question: RequestId,
    places: Vec<Place>,
}

/// How a question ended. It has one ending.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Ending {
    pub question: RequestId,
    pub how: How,
    pub at: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum How {
    /// A person answered.
    Answered {
        by: Ingress,
        value: ResponseValue,
        event: TransportEventId,
    },
    /// Nobody answered in time.
    TimedOut,
    /// Whoever made the call stopped waiting for it.
    CallerLeft,
    /// The program that asked ended first.
    AskerGone,
    /// The call was given up by its harness, for a steer or after a crash.
    GivenUp,
    /// The owner stopped the work it was for.
    Stopped,
}

impl Ending {
    /// What this ending allows `question` to do.
    pub fn allows(&self, question: &QuestionSet) -> approval::EffectState {
        match &self.how {
            How::Answered { value, .. } if self.question == question.id => {
                link_approvals::decision(question, value)
            }
            _ if matches!(question.effect, approval::Effect::ReplyOnly) => {
                approval::EffectState::None
            }
            _ => approval::EffectState::Denied,
        }
    }

    /// Whether it's a yes to `question`'s call.
    pub fn is_yes(&self, question: &QuestionSet) -> bool {
        self.allows(question) == approval::EffectState::Authorized
    }

    /// The yes or no it ended with, for a source that passes on only that:
    /// a yes with a condition isn't one.
    pub fn confirmed(&self) -> Option<bool> {
        let How::Answered {
            value: ResponseValue::Submit(set),
            ..
        } = &self.how
        else {
            return None;
        };
        set.answers.values().find_map(|answer| match answer {
            ItemAnswer::Confirmation { yes } => Some(*yes && set.comment.is_none()),
            _ => None,
        })
    }

    /// What the owner wrote with their yes or no, for a source that passes
    /// it on: its first [`MAX_WORDS_CHARS`], and whether that's all of it.
    pub fn words(&self) -> Option<(String, bool)> {
        self.confirmed()?;
        let How::Answered {
            value: ResponseValue::Submit(set),
            ..
        } = &self.how
        else {
            return None;
        };
        let mut chars = set.comment.as_ref()?.chars();
        let words = chars.by_ref().take(MAX_WORDS_CHARS).collect();
        Some((words, chars.next().is_none()))
    }

    /// The answers `question` ended with, its fallbacks among them.
    pub fn resolution(&self, question: &QuestionSet) -> Resolution {
        match &self.how {
            How::Answered { by, value, .. } => resolution::submitted(question, value, by, self.at),
            How::TimedOut => resolution::timeout(question),
            how => resolution::closed(question, how.why()),
        }
    }
}

impl How {
    /// Why it ended, in Link's own words.
    pub fn why(&self) -> &'static str {
        match self {
            Self::Answered { .. } => "it was answered",
            Self::TimedOut => "nobody answered in time",
            Self::CallerLeft => "its caller left",
            Self::AskerGone => "the program that asked ended",
            Self::GivenUp => "the call was given up",
            Self::Stopped => "you stopped it",
        }
    }
}

/// That an approved call was handed over.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Started {
    question: RequestId,
    at: u64,
}

/// What came of a question's call.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Outcome {
    /// It allowed no call: an answer was all it asked for.
    NoCall,
    /// The call was made, and answered.
    Ran,
    /// The call was made, and failed. A fixed sentence, never the tool's
    /// own text.
    Failed { why: String },
    /// The call was never made, and can't be any more.
    NeverMade { why: String },
    /// The call may have been made. Nobody can say.
    NotKnown,
}

/// A question that's over.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Settled {
    pub code: String,
    pub title: String,
    pub requester: Requester,
    /// Who was asked.
    pub recipient: Actor,
    pub conversation: Option<String>,
    /// Where it was asked, so those chats can be told.
    pub places: Vec<Place>,
    pub ending: Ending,
    pub outcome: Outcome,
    /// Its call was given up, so no other question makes it either.
    pub given_up: bool,
    /// Until when it could be answered.
    pub expires_at: u64,
    pub at: u64,
}

/// A call given up, until a question of its own is settled and says so,
/// or its bridge lets go of it. Its file's name is the
/// call's [`key`](Call::key).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Left {
    at: u64,
}

link_files::specification!(Asked, include_str!("questions/question.schema.toml"));
link_files::specification!(Sent, include_str!("questions/sent.schema.toml"));
link_files::specification!(Ending, include_str!("questions/end.schema.toml"));
link_files::specification!(Started, include_str!("questions/started.schema.toml"));
link_files::specification!(Settled, include_str!("questions/settled.schema.toml"));
link_files::specification!(Left, include_str!("questions/left.schema.toml"));

/// Each file of a question, which an upgrade converts.
pub const SAVED: [fn() -> link_files::upgrade::Saved; 6] = {
    use link_files::upgrade::Saved;
    [
        Saved::of::<Asked>,
        Saved::of::<Sent>,
        Saved::of::<Ending>,
        Saved::of::<Started>,
        Saved::of::<Settled>,
        Saved::of::<Left>,
    ]
};

/// The files of a question's code, each by the end of its name. The
/// question's own also names its call and who asks,
/// `<code>.<call>.<asker>.question.json`, so that nobody reads a question,
/// which may be large, to find that it isn't theirs.
const QUESTION: &str = ".question.json";
const SENT: &str = ".sent.json";
const END: &str = ".end.json";
const STARTED: &str = ".started.json";
const JSON: &str = ".json";
/// The call part of a settled question's name, when it's no call's.
const NO_CALL: &str = "none";

/// What a program that looks for everyone's questions again and again found
/// the last time ([`Questions::changed`]).
#[derive(Default)]
pub struct Looked {
    /// When each one's waiting questions last changed.
    changed: std::collections::BTreeMap<String, std::time::SystemTime>,
    /// Those that couldn't be read, which was said.
    failed: std::collections::BTreeSet<String>,
}

/// The questions of one agent, or of a source that isn't an agent's. A
/// clone is the same open folders.
#[derive(Clone)]
pub struct Questions {
    agent: String,
    path: PathBuf,
    open: Arc<Dir>,
    settled: Arc<Dir>,
    left: Arc<Dir>,
    limits: Limits,
}

/// How many questions one asker may have waiting at once, and how many
/// an agent asks of its owner in a day: an agent's are its spec's
/// (`[connections] ask_waiting` and `ask_per_day`).
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub waiting: usize,
    pub per_day: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            waiting: crate::constants::MAX_ASKER_WAITING,
            per_day: crate::constants::MAX_ASKED_A_DAY,
        }
    }
}

impl Questions {
    /// Those of `agent`, by its ID, in the approvals folder `approvals`.
    pub fn of(approvals: &Path, agent: &str) -> anyhow::Result<Self> {
        ensure!(
            plain(agent),
            "{agent:?} isn't an agent's ID, which names its questions' folder"
        );
        let path = approvals.join(agent);
        let folder = |name: &str| {
            crate::whole::folder(approvals, &Path::new(agent).join(name)).map(Arc::new)
        };
        Ok(Self {
            open: folder("open")?,
            settled: folder("settled")?,
            left: folder("left")?,
            agent: agent.into(),
            path,
            limits: Limits::default(),
        })
    }

    /// The same questions, asked within `limits`.
    pub fn limited(self, limits: Limits) -> Self {
        Self { limits, ..self }
    }

    /// Those of `agent`, by its ID, on this machine.
    pub fn machine(agent: &str) -> anyhow::Result<Self> {
        Self::of(&link_files::layout::Hidden::Approvals.try_path()?, agent)
    }

    /// Those of `agent`, unless it never had any.
    pub fn if_any(approvals: &Path, agent: &str) -> anyhow::Result<Option<Self>> {
        let there = plain(agent) && approvals.join(agent).join("open").is_dir();
        there.then(|| Self::of(approvals, agent)).transpose()
    }

    /// Those of everyone who ever asked in the approvals folder
    /// `approvals`, for an owner's command that names no agent.
    pub fn everyones(approvals: &Path) -> anyhow::Result<Vec<Self>> {
        Self::changed(approvals, &mut Looked::default())
    }

    /// [`Self::everyones`], but only those whose waiting questions may have
    /// changed since `looked` last did, for a program that looks again and
    /// again. One whose folder can't be read is said, once, and left out.
    pub fn changed(approvals: &Path, looked: &mut Looked) -> anyhow::Result<Vec<Self>> {
        let entries = match std::fs::read_dir(approvals) {
            Ok(entries) => entries,
            Err(err) if err.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
            Err(err) => return Err(err).context("listing whose questions wait"),
        };
        let mut found = Vec::new();
        for entry in entries {
            let entry = entry?;
            // Beside theirs are folders and files of other kinds.
            let Some(agent) = entry.file_name().to_str().map(str::to_owned) else {
                continue;
            };
            match Self::of_changed(approvals, &agent, looked) {
                Ok(its) => {
                    looked.failed.remove(&agent);
                    found.extend(its);
                }
                Err(err) => {
                    if looked.failed.insert(agent.clone()) {
                        let what = format!("read the questions of {agent}");
                        link_format::aside_failed(&what, &format!("{err:#}"));
                    }
                }
            }
        }
        found.sort_by(|one, other| one.agent.cmp(&other.agent));
        Ok(found)
    }

    /// Those of `agent`, if it has any and they may have changed.
    fn of_changed(
        approvals: &Path,
        agent: &str,
        looked: &mut Looked,
    ) -> anyhow::Result<Option<Self>> {
        if !plain(agent) {
            return Ok(None);
        }
        let changed = match std::fs::metadata(approvals.join(agent).join("open")) {
            Ok(there) if there.is_dir() => there.modified()?,
            Ok(_) => return Ok(None),
            Err(err) if matches!(err.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => {
                return Ok(None);
            }
            Err(err) => return Err(err).context("looking for waiting questions"),
        };
        if looked.changed.get(agent) == Some(&changed) {
            return Ok(None);
        }
        let its = Self::of(approvals, agent)?;
        // A file system's clock is coarse: a change just after this look
        // may bear the same time. A time ahead of the clock says nothing.
        if changed.elapsed().is_ok_and(|ago| ago > CHANGE_SETTLES) {
            looked.changed.insert(agent.into(), changed);
        }
        Ok(Some(its))
    }

    /// Ends every question asked in `conversation`, which its owner stopped,
    /// paused, archived or deleted. Whether any still waited.
    pub fn stop_in(&self, conversation: &str) -> anyhow::Result<bool> {
        let mut any = false;
        for open in self.list()? {
            if open.asked.conversation() == Some(conversation) {
                any |= !matches!(open.end(How::Stopped)?, answering::Tried::Lost(_));
            }
        }
        Ok(any)
    }

    /// The questions that wait, watched. Watch first, and list second.
    pub fn watch(&self) -> watch::Watch {
        watch::Watch::on(&self.path.join("open"))
    }

    /// The questions that wait, by their files' names alone.
    fn waiting(&self) -> anyhow::Result<Vec<Name>> {
        let mut waiting: Vec<Name> = names(&self.open)?
            .iter()
            .filter_map(|name| Name::read(name))
            .collect();
        waiting.sort();
        Ok(waiting)
    }

    /// Whose they are: the ID they were opened by.
    pub fn agent(&self) -> &str {
        &self.agent
    }

    /// Every waiting question's code, without reading any.
    pub fn codes(&self) -> anyhow::Result<Vec<String>> {
        Ok(self.waiting()?.into_iter().map(|name| name.code).collect())
    }

    fn is_open(&self, code: &str) -> anyhow::Result<bool> {
        Ok(self.waiting()?.iter().any(|name| name.code == code))
    }

    /// The file of the question `name`, or `None` once it's over.
    fn open_file(&self, name: &Name) -> anyhow::Result<Option<std::fs::File>> {
        let file = name.file();
        match self.open.open_file(OsStr::new(&file), libc::O_RDONLY, 0) {
            Err(err) if err.kind() == ErrorKind::NotFound => Ok(None),
            file => file
                .map(Some)
                .with_context(|| format!("opening the question {}", name.code)),
        }
    }

    /// The question `name`, read, or `None` once it's over.
    fn load(&self, name: Name) -> anyhow::Result<Option<Open>> {
        let Some(file) = self.open_file(&name)? else {
            return Ok(None);
        };
        let code = &name.code;
        let bytes = file
            .try_clone()
            .and_then(|file| link_files::nofollow::read_open(file, MAX_QUESTION_BYTES as u64 * 2))
            .with_context(|| format!("reading the question {code}"))?;
        let asked: Asked = parsed(&bytes, &name.file())?;
        ensure!(
            name == Name::of(code, &asked)?,
            Unreadable(format!(
                "the question {code}, which isn't the one its name says"
            ))
        );
        asked
            .check()
            .with_context(|| Unreadable(format!("the question {code}")))?;
        Ok(Some(Open::new(self, name.code, asked, file)))
    }

    /// The settled files, each with its asker's folder: those of an asker
    /// that `asked`, whose name `matches`.
    fn settled_where(
        &self,
        asked: impl Fn(&str) -> bool,
        matches: impl Fn(&str) -> bool,
    ) -> anyhow::Result<Vec<(String, String)>> {
        let mut found = Vec::new();
        for asker in names(&self.settled)?.into_iter().filter(|by| asked(by)) {
            let Some(folder) = self.settled_folder(&asker)? else {
                continue;
            };
            for name in names(&folder)? {
                if name.ends_with(JSON) && matches(&name) {
                    found.push((asker.clone(), name));
                }
            }
        }
        Ok(found)
    }

    /// `asker`'s folder of settled questions, made if it isn't there.
    fn make_settled_folder(&self, asker: &str) -> anyhow::Result<Dir> {
        if let Some(folder) = self.settled_folder(asker)? {
            return Ok(folder);
        }
        let made = self.settled.create_folder(OsStr::new(asker), 0o700);
        let made = made
            .and_then(|folder| step("sync folder", || self.settled.sync_all()).map(|()| folder));
        made.with_context(|| format!("making a folder for {asker}'s settled questions"))
    }

    fn settled_folder(&self, asker: &str) -> anyhow::Result<Option<Dir>> {
        match self.settled.folder(OsStr::new(asker)) {
            Ok(folder) => Ok(Some(folder)),
            Err(err) if err.kind() == ErrorKind::NotFound => Ok(None),
            // Something of another program's, which holds none.
            Err(_)
                if self
                    .settled
                    .kind(OsStr::new(asker))
                    .is_ok_and(|is| is != Kind::Folder) =>
            {
                Ok(None)
            }
            Err(err) => Err(err).with_context(|| format!("opening {asker}'s settled questions")),
        }
    }

    fn settled_at(&self, (asker, name): &(String, String)) -> anyhow::Result<Option<Settled>> {
        match self.settled_folder(asker)? {
            None => Ok(None),
            Some(folder) => read(&folder, name),
        }
    }

    /// Whether `code` is one of a settled question.
    fn is_settled(&self, code: &str) -> anyhow::Result<bool> {
        let end = format!(".{code}{JSON}");
        Ok(!self
            .settled_where(|_| true, |name| name.ends_with(&end))?
            .is_empty())
    }

    /// How the question of `code` was settled, once it was.
    pub fn settled(&self, code: &str) -> anyhow::Result<Option<Settled>> {
        Ok(self.settled_found(code)?.map(|(_, settled)| settled))
    }

    /// [`Self::settled`], with where its file is.
    fn settled_found(&self, code: &str) -> anyhow::Result<Option<((String, String), Settled)>> {
        if !is_code(code) {
            return Ok(None);
        }
        let end = format!(".{code}{JSON}");
        let found = self.settled_where(|_| true, |name| name.ends_with(&end))?;
        match found.into_iter().next() {
            None => Ok(None),
            Some(at) => Ok(self.settled_at(&at)?.map(|settled| (at, settled))),
        }
    }
}

/// What a waiting question's file is named by.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Name {
    code: String,
    /// Its call's [`key`](Call::key), or [`NO_CALL`].
    call: String,
    asker: String,
}

impl Name {
    fn of(code: &str, asked: &Asked) -> anyhow::Result<Self> {
        Ok(Self {
            code: code.into(),
            call: match &asked.call {
                Some(call) => call.key()?,
                None => NO_CALL.into(),
            },
            asker: asker(&asked.question.requester),
        })
    }

    fn read(file: &str) -> Option<Self> {
        let mut parts = file.strip_suffix(QUESTION)?.split('.');
        let (code, call, asker) = (parts.next()?, parts.next()?, parts.next()?);
        (parts.next().is_none() && is_code(code) && plain(asker)).then(|| Self {
            code: code.into(),
            call: call.into(),
            asker: asker.into(),
        })
    }

    fn file(&self) -> String {
        format!("{}.{}.{}{QUESTION}", self.code, self.call, self.asker)
    }
}

/// The folder of who asks: its source and, of a webhook or a sandbox that
/// runs no agent, which one. Those share one folder of questions, so each
/// has limits of its own there.
fn asker(requester: &Requester) -> String {
    let source = requester.source.as_str();
    let named = match source {
        WEBHOOK_SOURCE => true,
        SANDBOX_SOURCE => requester.routing_agent.is_none(),
        _ => false,
    };
    match named {
        true => format!(
            "{source}-{}",
            &link_digest::sha256(requester.label.as_bytes())[..16]
        ),
        false => source.to_string(),
    }
}

/// The source of who asks as `asker`.
fn source_of(asker: &str) -> &str {
    let of = |source: &&str| {
        let rest = asker.strip_prefix(*source);
        rest.is_some_and(|rest| rest.starts_with('-'))
    };
    [WEBHOOK_SOURCE, SANDBOX_SOURCE]
        .into_iter()
        .find(of)
        .unwrap_or(asker)
}

/// Whether `folder` is a webhook's, which asks for no call.
fn is_webhooks(folder: &str) -> bool {
    folder
        .strip_prefix(WEBHOOK_SOURCE)
        .is_some_and(|rest| rest.starts_with('-'))
}

/// Whether `name` can name a folder here as it is.
pub(crate) fn plain(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 128
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
}

fn is_code(code: &str) -> bool {
    code.len() == CODE_LENGTH && code.bytes().all(|b| CODE_ALPHABET.contains(&b))
}

/// A code nobody has, at random.
fn new_code() -> anyhow::Result<String> {
    let mut code = String::new();
    while code.len() < CODE_LENGTH {
        for pair in link_files::random_token()?.as_bytes().as_chunks::<2>().0 {
            let byte = u8::from_str_radix(std::str::from_utf8(pair)?, 16)? as usize;
            // The last bytes are left out, so each letter is as likely.
            if byte < 256 - 256 % CODE_ALPHABET.len() && code.len() < CODE_LENGTH {
                code.push(CODE_ALPHABET[byte % CODE_ALPHABET.len()] as char);
            }
        }
    }
    Ok(code)
}

/// The names in `dir`, those being written left out.
fn names(dir: &Dir) -> anyhow::Result<Vec<String>> {
    Ok(dir
        .names()?
        .into_iter()
        .filter_map(|name| name.into_string().ok()) // Link writes none that isn't text.
        .filter(|name| !link_files::layout::is_temporary(name))
        .collect())
}

/// A file that's there and can't be read as what it should be, however
/// often it's tried. Every file is synced before it has its name, so a
/// failing disk or another program did that.
#[derive(Debug)]
struct Unreadable(String);

impl std::fmt::Display for Unreadable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} is damaged", self.0)
    }
}

fn is_unreadable(err: &anyhow::Error) -> bool {
    err.is::<Unreadable>()
}

fn parsed<T: Specification>(bytes: &[u8], name: &str) -> anyhow::Result<T> {
    match parse_json(bytes) {
        // It says what it says, to a newer Link.
        Err(err) if link_files::schema::is_newer(&err) => Err(err),
        read => read.with_context(|| Unreadable(name.into())),
    }
}

/// Whether `name` is in `dir`.
fn is_there(dir: &Dir, name: &str) -> anyhow::Result<bool> {
    match dir.stat(OsStr::new(name)) {
        Ok(_) => Ok(true),
        Err(err) if err.kind() == ErrorKind::NotFound => Ok(false),
        Err(err) => Err(err).with_context(|| format!("looking for {name}")),
    }
}

/// The file `name` in `dir`, or `None` if it isn't there.
fn read<T: Specification>(dir: &Dir, name: &str) -> anyhow::Result<Option<T>> {
    match dir.read(OsStr::new(name), MAX_QUESTION_BYTES as u64 * 2) {
        Ok(bytes) => parsed(&bytes, name).map(Some),
        Err(err) if err.kind() == ErrorKind::NotFound => Ok(None),
        Err(err) => Err(err).with_context(|| format!("reading {name}")),
    }
}

/// Puts `value` at `name` in `dir`, unless something is there.
fn put<T: Specification>(
    dir: &Dir,
    name: &str,
    value: &T,
    lasts: Lasts,
) -> anyhow::Result<Published> {
    publish(dir, name, &print_json(value)?, lasts).with_context(|| format!("writing {name}"))
}

#[cfg(test)]
pub(crate) mod tests;
