//! The messages a cloud that hosts agents held for one: kept, given once
//! the agent runs, or refused.

use super::*;
use link_connection_contract::{
    Asked, Begun, Gave, HeldFirst, Number, Older, access::Standing, work,
};
use link_format::WithinExt;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Mutex, MutexGuard};
use tokio::task::JoinSet;

/// Where the messages a cloud that hosts agents held for agent `agent`
/// while it was paused there wait until they're given (`lnk agent
/// deliver`, and its bridge as it reaches its harness):
/// `~/.lnk/safe/agents/<agent>/held.jsonl`, one JSON line each, only
/// this user's to read, each line naming its schema ([`HELD`]).
pub fn held_file(agent: &str) -> PathBuf {
    settings::config_of(agent).join("held.jsonl")
}

/// A line of `held.jsonl`: a held message, as the cloud's contract
/// writes it, naming its schema.
pub static HELD: std::sync::LazyLock<link_files::schema::Format> = std::sync::LazyLock::new(|| {
    link_files::schema::Format::shipped(include_str!("holding/held.schema.toml"))
});

/// The longest name a folder takes.
const NAME_MAX: usize = 255;

/// The held messages, which an upgrade converts.
pub fn saved_held() -> link_files::upgrade::Saved {
    link_files::upgrade::Saved::shipped::<link_agent_place::Held>(&HELD)
}

/// The most a switch's held messages are.
pub const HELD_MAX: u64 = 256 << 20;

/// Where agent `agent` keeps its generation here: the ID of the move it
/// arrived by (`~/.lnk/safe/agents/<agent>/generation`), none for one
/// made here. Held messages are given only to the generation they name.
pub fn generation_file(agent: &str) -> PathBuf {
    settings::config_of(agent).join("generation")
}

/// Agent `agent`'s generation here, as [`generation_file`] keeps it.
pub fn generation(agent: &str) -> Option<String> {
    std::fs::read_to_string(generation_file(agent))
        .ok()
        .map(|text| text.trim().to_string())
        .filter(|id| link_agent_contract::moving::check_move_id(id).is_ok())
}

/// Agent `agent` arrived here by move `move_id`: its generation from now.
pub fn set_generation(agent: &str, move_id: &str) -> anyhow::Result<()> {
    link_agent_contract::moving::check_move_id(move_id)?;
    link_files::write_private(&generation_file(agent), move_id.as_bytes())
        .within("keeping the agent's generation")
}

/// Whether `held` is for the generation `here`: one naming none, from a
/// cloud that names none, is any generation's.
pub fn for_generation(here: Option<&str>, held: &link_agent_place::Held) -> bool {
    held.generation
        .as_deref()
        .is_none_or(|named| here == Some(named))
}

/// A line of `held.jsonl`.
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
enum Line {
    /// One that waits.
    Waits(Waits),
    /// The ID of one that's over, given or shown: handed over again, it's
    /// passed over. Kept for the generation it was given to alone.
    Given(String),
}

/// A held message that waits, and the most it stands.
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Waits {
    message: link_agent_place::Held,
    /// Its owner's, as the cloud that held it said; a member's at most once
    /// a machine this one doesn't vouch for says whose it was.
    standing: Standing,
    /// Whether its sender was told that it waits for its chat.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    told: bool,
    /// The number it has from the first try to give it: a stop since ends
    /// it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    number: Option<Number>,
    /// Set right before its harness gets it: it's never given again, as
    /// some of it may be done. Who has its answer then.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    begun: Option<Begun>,
}

impl Waits {
    /// The conversation it was sent in.
    fn thread(&self) -> String {
        format!("{}:{}", self.message.connection, self.message.chat)
    }

    /// Whether it's its owner's command.
    fn is_command(&self) -> bool {
        self.standing == Standing::Owner && work::is_command(&self.message.text)
    }
}

/// What agent `agent`'s `held.jsonl` holds.
#[derive(Default)]
struct Kept {
    messages: Vec<Waits>,
    /// The IDs of those given.
    given: Vec<String>,
    /// The lines this `lnk` can't read, as they are: kept, never given.
    unread: Vec<String>,
}

impl Kept {
    fn read(agent: &str) -> anyhow::Result<Self> {
        let text = match std::fs::read_to_string(held_file(agent)) {
            Ok(text) => text,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(err) => return Err(err).within("reading the held messages"),
        };
        let mut kept = Self::default();
        for line in text.lines().filter(|line| !line.trim().is_empty()) {
            match HELD.read_json(line.as_bytes()) {
                Ok(read) => match read.spec {
                    Line::Waits(waits) => kept.messages.push(waits),
                    Line::Given(id) => kept.given.push(id),
                },
                // not an error: kept as it is, and said as the agent leaves
                Err(_) => kept.unread.push(line.to_string()),
            }
        }
        Ok(kept)
    }

    /// Gives each without a number one from now. What came after a command
    /// that's still to run has it from once that ran, as it isn't ended by it.
    fn number(&mut self, way_in: &WayIn) {
        let mut commanded = BTreeSet::new();
        let mut now = None;
        for line in &mut self.messages {
            if commanded.contains(&line.thread()) {
                continue;
            }
            if line.number.is_none() {
                line.number = *now.get_or_insert_with(|| work::number(&way_in.endpoint));
            }
            if line.is_command() {
                commanded.insert(line.thread());
            }
        }
    }

    /// The one named `id`.
    fn at(&mut self, id: &str) -> Option<&mut Waits> {
        self.messages.iter_mut().find(|line| line.message.id == id)
    }

    /// The one named `id` is over: handed over again, it's passed over.
    fn over(&mut self, id: &str) {
        self.messages.retain(|line| line.message.id != id);
        self.given.push(id.to_string());
    }

    /// Its messages, a line each.
    fn lines(&self) -> anyhow::Result<Vec<u8>> {
        let mut lines = Vec::new();
        for message in &self.messages {
            lines.extend(HELD.print_json(&Line::Waits(message.clone()))?);
            lines.push(b'\n');
        }
        Ok(lines)
    }
}

/// How many of agent `agent`'s held messages wait, and how many lines among
/// them this `lnk` can't read, which stay where they are when it moves.
pub(crate) fn held_waiting(agent: &str) -> anyhow::Result<(usize, usize)> {
    let kept = Kept::read(agent)?;
    Ok((kept.messages.len(), kept.unread.len()))
}

/// Agent `agent`'s held messages as a switch carries them, beside the
/// answers it owes ([`owing`]).
pub(crate) fn held_carried(agent: &str) -> anyhow::Result<Vec<u8>> {
    Kept::read(agent)?.lines()
}

/// The held messages that came in the folder `came` kept as agent `agent`'s,
/// each for the generation move `move_id` makes of it here, and none
/// standing past `most`. One that isn't a message is refused.
pub(crate) fn put_held(
    came: &std::path::Path,
    agent: &str,
    move_id: &str,
    most: Standing,
) -> anyhow::Result<()> {
    let dir = match link_files::nofollow::Dir::open_unlinked(came) {
        Ok(dir) => dir,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(err) => return Err(err).within(format!("reading {}", came.display())),
    };
    let bytes = match dir.read(std::ffi::OsStr::new(owing::HELD_CARRIED), HELD_MAX) {
        Ok(bytes) => bytes,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(err) => return Err(err).within("reading the held messages that came"),
    };
    let mut kept = Kept::default();
    for line in bytes.split(|byte| *byte == b'\n').filter(|l| !l.is_empty()) {
        let read = HELD
            .read_json::<Line>(line)
            .within("reading a held message that came")?
            .spec;
        let Line::Waits(mut line) = read else {
            anyhow::bail!("a held message that came was given already");
        };
        line.message.check()?;
        line.message.generation = Some(move_id.to_string());
        line.standing = line.standing.at_most(most);
        // The machine it left gave that one.
        line.number = None;
        // As it did the harness that would bring the answer.
        line.begun = line.begun.map(|_| Begun::NobodyKeeps);
        kept.messages.push(line);
    }
    held_write(agent, &kept)
}

/// The held messages of agent `agent` locked for one reader and writer,
/// and read.
fn held_locked(agent: &str) -> anyhow::Result<(std::fs::File, Kept)> {
    let path = held_file(agent);
    let dir = path.parent().within("no folder for held messages")?;
    std::os::unix::fs::DirBuilderExt::mode(std::fs::DirBuilder::new().recursive(true), 0o700)
        .create(dir)?;
    let lock = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(dir.join("held.lock"))?;
    lock.lock()?;
    Ok((lock, Kept::read(agent)?))
}

/// `kept` written as agent `agent`'s held messages, or the file gone when
/// there's nothing in it.
fn held_write(agent: &str, kept: &Kept) -> anyhow::Result<()> {
    let path = held_file(agent);
    if kept.messages.is_empty() && kept.given.is_empty() && kept.unread.is_empty() {
        return match std::fs::remove_file(&path) {
            Err(err) if err.kind() != std::io::ErrorKind::NotFound => Err(err.into()),
            _ => Ok(()),
        };
    }
    let mut text = kept.lines()?;
    for id in &kept.given {
        text.extend(HELD.print_json(&Line::Given(id.clone()))?);
        text.push(b'\n');
    }
    for line in &kept.unread {
        text.extend(line.bytes());
        text.push(b'\n');
    }
    // A look that changes nothing writes nothing.
    if matches!(std::fs::read(&path), Ok(was) if was == text) {
        return Ok(());
    }
    link_files::write_private(&path, &text).within("keeping the held messages")
}

/// Keeps `messages` with agent `agent`'s held messages, before any is
/// given: given or not, none is lost, and one kept or given already is
/// passed over. How many wait now.
pub fn keep_held(agent: &str, messages: &[link_agent_place::Held]) -> anyhow::Result<usize> {
    let (_lock, mut kept) = held_locked(agent)?;
    for message in messages {
        let same = |waits: &Waits| waits.message.id == message.id;
        if kept.given.contains(&message.id) || kept.messages.iter().any(same) {
            continue;
        }
        kept.messages.push(Waits {
            message: message.clone(),
            standing: Standing::Owner,
            told: false,
            number: None,
            begun: None,
        });
    }
    held_write(agent, &kept)?;
    mark_first(agent, kept.messages.iter(), BTreeSet::new())?;
    Ok(kept.messages.len())
}

/// Gives agent `agent`, carried as `plan` says, each of its held
/// messages ([`deliver_held`]): those given go, those refused are handed
/// to the caller (and kept too with `keep_refused`, for a caller with
/// nobody to show them), the rest stay for the next try.
pub async fn give_held(agent: &Settings, plan: &Plan, keep_refused: bool) -> anyhow::Result<Given> {
    let way_in = WayIn::new(agent, plan);
    let refused = |held: &_| refused(agent, plan, held);
    give_by(&way_in, &agent.name, &refused, keep_refused).await
}

/// [`give_held`], by `way_in`, but for those `refused` says why of. Those of
/// one chat go in the order they came: once one waits, so do the later ones,
/// but for what a pause doesn't hold. No chat waits for another's.
pub(super) async fn give_by(
    way_in: &WayIn,
    agent: &str,
    refused: &dyn Fn(&link_agent_place::Held) -> Option<String>,
    keep_refused: bool,
) -> anyhow::Result<Given> {
    let (_lock, kept) = held_locked(agent)?;
    let mut giving = Giving {
        agent: agent.to_string(),
        kept,
        never: BTreeSet::new(),
        turns: BTreeSet::new(),
        given: Given::default(),
    };
    giving.refuse(refused, keep_refused);
    giving.kept.number(way_in);
    giving.write()?;
    let giving = Arc::new(Mutex::new(giving));
    loop {
        let chats = {
            let mut giving = locked(&giving);
            giving.given.failed = 0;
            let chats = giving.chats();
            giving.turns = chats.iter().cloned().collect();
            giving.write()?;
            chats
        };
        let mut commanded = false;
        // Each ends by itself, as one that failed mustn't end another's turn.
        let mut failed = None;
        let mut gives = JoinSet::new();
        for chat in chats {
            if gives.len() >= link_connection_contract::at_once(way_in.endpoint()) {
                gave(gives.join_next().await, &mut commanded, &mut failed);
            }
            gives.spawn(give_chat(way_in.sharing(), giving.clone(), chat));
        }
        while !gives.is_empty() {
            gave(gives.join_next().await, &mut commanded, &mut failed);
        }
        if let Some(err) = failed {
            return Err(err);
        }
        // A command may have ended what holds another chat's.
        if !commanded || locked(&giving).chats().is_empty() {
            break;
        }
    }
    let mut giving = locked(&giving);
    let mut given = std::mem::take(&mut giving.given);
    given.waiting = giving.kept.messages.len();
    Ok(given)
}

/// One try at an agent's held messages, whose lock its caller holds.
struct Giving {
    agent: String,
    kept: Kept,
    /// Those refused, which stay as their caller shows them later.
    never: BTreeSet<String>,
    /// The chats whose turn hasn't come, while others' are at work.
    turns: BTreeSet<String>,
    given: Given,
}

fn locked(giving: &Mutex<Giving>) -> MutexGuard<'_, Giving> {
    giving.lock().unwrap_or_else(|e| e.into_inner())
}

impl Giving {
    /// Puts aside those `refused` says why of, which stay when they're `kept`.
    fn refuse(&mut self, refused: &dyn Fn(&link_agent_place::Held) -> Option<String>, kept: bool) {
        for line in self.kept.messages.clone() {
            let who = speaker(&line.message, line.standing);
            let why = refused(&line.message).or_else(|| who.err().map(|err| format!("{err:#}")));
            let Some(why) = why.filter(|_| line.begun.is_none()) else {
                continue;
            };
            match kept {
                true => drop(self.never.insert(line.message.id.clone())),
                false => self.kept.over(&line.message.id),
            }
            self.given.refused.push((line.message, why));
        }
    }

    /// Those that may be given, in the order they came.
    fn may_go(&self) -> impl Iterator<Item = &Waits> {
        let lines = self.kept.messages.iter();
        lines.filter(|line| !self.never.contains(&line.message.id))
    }

    /// Their chats, the one whose message came first before the others.
    fn chats(&self) -> Vec<String> {
        let mut chats = Vec::new();
        for chat in self.may_go().map(Waits::thread) {
            if !chats.contains(&chat) {
                chats.push(chat);
            }
        }
        chats
    }

    fn write(&self) -> anyhow::Result<()> {
        held_write(&self.agent, &self.kept)?;
        mark_first(&self.agent, self.may_go(), self.turns.clone())
    }

    /// Marks the one named `id` as begun, and who has its answer.
    fn begin(&mut self, id: &str, begun: Begun) -> anyhow::Result<()> {
        let line = self.kept.at(id).within("the held message is gone")?;
        line.begun = Some(begun);
        self.write()
    }
}

/// Notes what came of one chat's [`give_chat`]: whether it `commanded`, or
/// how the first that did `failed`.
fn gave(
    chat: Option<Result<anyhow::Result<bool>, tokio::task::JoinError>>,
    commanded: &mut bool,
    failed: &mut Option<anyhow::Error>,
) {
    let Some(chat) = chat else { return };
    match chat.map_err(Into::into).flatten() {
        Ok(did) => *commanded |= did,
        Err(err) => drop(failed.get_or_insert(err)),
    }
}

/// Gives those of `chat`: whether one was its owner's command.
async fn give_chat(
    way_in: WayIn,
    giving: Arc<Mutex<Giving>>,
    chat: String,
) -> anyhow::Result<bool> {
    locked(&giving).turns.remove(&chat);
    let mut commanded = false;
    // Those of it that wait.
    let mut waits = BTreeSet::new();
    loop {
        let line = {
            let giving = locked(&giving);
            let mut lines = giving.may_go();
            lines
                .find(|line| line.thread() == chat && !waits.contains(&line.message.id))
                .cloned()
        };
        let Some(line) = line else {
            return Ok(commanded);
        };
        let id = line.message.id.clone();
        let said = match line.begun {
            // Its harness brings the answer itself.
            Some(Begun::HarnessKeeps) if way_in.recovers => None,
            Some(_) => Some(link_connection_contract::constants::LOST_MIDWAY.to_string()),
            None => {
                let begin = {
                    let (giving, id) = (giving.clone(), id.clone());
                    Arc::new(move |begun| locked(&giving).begin(&id, begun))
                };
                match deliver_held(&way_in, &line, !waits.is_empty(), begin).await {
                    Ok(Gave::Over(asked)) => said_of(&way_in, &line, asked),
                    waited => {
                        let (mut told, mut failed) = (None, true);
                        match waited {
                            Ok(Gave::Waits { told: words, asked }) => {
                                (told, failed) = (words, asked)
                            }
                            Err(err) => link_format::aside_failed("give a held message", &err),
                            Ok(Gave::Over(_)) => {}
                        }
                        // Said once for all that wait there.
                        let first = !(locked(&giving).kept.messages.iter())
                            .any(|line| line.told && line.thread() == chat);
                        let told = told.filter(|_| first).is_some_and(|told| {
                            let telling = way_in.deliver(&chat, &told);
                            if let Err(err) = &telling {
                                // Tried again with the message.
                                link_format::aside_failed("say that a held message waits", err);
                            }
                            telling.is_ok()
                        });
                        let mut giving = locked(&giving);
                        giving.given.failed += usize::from(failed);
                        if let Some(line) = giving.kept.at(&id) {
                            // Its harness doesn't have it.
                            line.begun = None;
                            line.told |= told;
                        }
                        giving.write()?;
                        waits.insert(id);
                        continue;
                    }
                }
            }
        };
        // Its answer waits by itself from here on, wherever it can't go yet.
        if let Some(said) = said.filter(|said| !said.trim().is_empty()) {
            let owed = WayIn::owed_to_chat(&chat);
            way_in
                .answer_kept(&chat, &owed, &said, &[], None, None)
                .await?;
        }
        let mut giving = locked(&giving);
        giving.kept.over(&id);
        giving.given.given += 1;
        if line.is_command() {
            // It may have ended what holds those before it.
            commanded = true;
            waits.clear();
            giving.kept.number(&way_in);
        }
        giving.write()?;
    }
}

/// Has a bridge that ended leave agent `agent`'s held message `id` `begun`.
#[cfg(test)]
pub(super) fn left_begun(agent: &str, id: &str, begun: Begun) {
    let (_lock, mut kept) = held_locked(agent).unwrap();
    kept.at(id).unwrap().begun = Some(begun);
    held_write(agent, &kept).unwrap();
}

/// Says of each chat that one of `lines` waits in which is first
/// ([`link_connection_contract::held_first`]), and takes what's said of any
/// other away. A chat `at_work` has one before it that is, whatever begun.
fn mark_first<'a>(
    agent: &str,
    lines: impl Iterator<Item = &'a Waits>,
    mut at_work: BTreeSet<String>,
) -> anyhow::Result<()> {
    let mut marks = BTreeMap::new();
    for line in lines {
        let thread = line.thread();
        if line.begun.is_some() {
            at_work.insert(thread);
            continue;
        }
        let first = HeldFirst {
            number: line.number,
            owners: line.standing == Standing::Owner,
            at_work: at_work.contains(&thread),
        };
        let mark = link_connection_contract::held_first(agent, &thread);
        // No folder takes a longer name, and without a mark only the order
        // of such a chat is lost.
        if mark.file_name().is_some_and(|name| name.len() > NAME_MAX) {
            continue;
        }
        marks.entry(mark).or_insert(first);
    }
    let dir = link_connection_contract::held_first(agent, "");
    let there = match std::fs::read_dir(&dir) {
        Ok(entries) => entries
            .map(|entry| entry.map(|entry| entry.path()))
            .collect::<Result<BTreeSet<_>, _>>()?,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => BTreeSet::new(),
        Err(err) => return Err(err).within("looking for the chats held messages wait in"),
    };
    for (mark, first) in &marks {
        let first = link_files::saved::print_json(first)?;
        if !there.contains(mark) || std::fs::read(mark)? != first {
            link_files::write_private(mark, &first)?;
        }
    }
    for mark in there.iter().filter(|mark| !marks.contains_key(*mark)) {
        std::fs::remove_file(mark)?;
    }
    Ok(())
}

/// Gives agent `agent`'s held messages ([`give_held`]) until `stop`: those
/// here as it starts, those `lnk agent deliver` leaves since, and each again
/// a while after a try that leaves one it may still be given.
pub(super) fn give_held_until(agent: &Settings, plan: &Plan, stop: &AtomicBool) {
    let mut wait = RETRY_FIRST;
    // Said once, not at every try.
    let mut never = 0;
    // A mark that a stop left holds up what's sent since.
    let marks = held_locked(&agent.name)
        .and_then(|(_lock, kept)| mark_first(&agent.name, kept.messages.iter(), BTreeSet::new()));
    if let Err(err) = marks {
        link_format::daemon::warn!("marking the chats held messages wait in: {err:#}");
    }
    while !stop.load(Ordering::Relaxed) {
        let given = match held_file(&agent.name).exists() {
            true => link_runtime::block_on(give_held(agent, plan, true)),
            false => Ok(Given::default()),
        };
        let next = match given {
            Ok(given) => {
                let refused = given.refused.len();
                if refused > never {
                    link_format::daemon::info!(
                        "{refused} held message(s) can't be given here: lnk agent deliver \
                         --agent {} shows them",
                        agent.name
                    );
                }
                never = refused;
                match given.failed {
                    // Soon after its chat goes on, as what's sent since waits.
                    0 if given.waiting > refused => Some(crate::constants::STOPS_LOOK),
                    0 => Some(way_in::ASK_AGAIN),
                    _ => None,
                }
            }
            Err(err) => {
                link_format::daemon::warn!("giving the held messages: {err:#}");
                None
            }
        };
        if sleep_unless(next.unwrap_or(wait), stop) {
            return;
        }
        wait = match next {
            Some(_) => RETRY_FIRST,
            None => (wait * 2).min(RETRY_MOST),
        };
    }
}

/// Why agent `agent`, carried as `plan` says, is never given `held`: a
/// message `lnk` doesn't give, a connection Link doesn't carry for it, or a
/// sender the connection isn't paired with (its `allowed_users`), as for
/// any message. None when it may be.
fn refused(agent: &Settings, plan: &Plan, held: &link_agent_place::Held) -> Option<String> {
    if let Err(err) = held.check() {
        return Some(format!("{err:#}"));
    }
    let connection = &held.connection;
    if !plan.connections.contains(connection) {
        return Some(format!(
            "{connection} isn't a connection Link carries for {}",
            agent.name
        ));
    }
    let Some(section) = section(agent, connection) else {
        return Some(format!("{} has no {connection} connected", agent.name));
    };
    if !paired(section.expose(), &held.from) {
        return Some(format!(
            "{} isn't who {} on {connection} is paired with",
            link_format::clean(&held.from),
            agent.name
        ));
    }
    None
}

/// Who `held` is from as its harness is asked: its owner (none), or the
/// chat's member its sender is where it stands no higher.
fn speaker(held: &link_agent_place::Held, standing: Standing) -> anyhow::Result<Option<String>> {
    use link_connection_contract::access::ChatMember;
    match standing {
        Standing::Owner => Ok(None),
        Standing::Member | Standing::Stranger => {
            ChatMember::new(&held.connection, &held.from).map(|member| Some(member.to_string()))
        }
    }
}

/// Gives `way_in`'s agent `line`, a message that came for it while it was
/// paused on a cloud that hosts agents: asked of its harness as a message of
/// its owner's in that chat, as the connection's bridge would, or of a
/// member's where it stands no higher. `behind`: an earlier one of its chat
/// waits. Only when it isn't [`refused`].
async fn deliver_held(
    way_in: &WayIn,
    line: &Waits,
    behind: bool,
    begin: Arc<dyn Fn(Begun) -> anyhow::Result<()> + Send + Sync>,
) -> anyhow::Result<Gave> {
    let thread = line.thread();
    let (progress, _) = tokio::sync::watch::channel(link_connection_contract::Progress::default());
    let member = speaker(&line.message, line.standing)?;
    let older = Older {
        text: &line.message.text,
        from: member
            .as_deref()
            .map(|from| link_connection_contract::Speaker {
                from,
                ..Default::default()
            }),
        number: line.number,
        behind,
        begin,
    };
    // By the connection's bridge, which knows who else writes there.
    link_connection_contract::ask_held(way_in.carrying(&thread), &thread, older, &progress).await
}

/// What the chat of `line` is said of what it was `asked`: none, where it's
/// shown already.
fn said_of(way_in: &WayIn, line: &Waits, asked: anyhow::Result<Asked>) -> Option<String> {
    // Why its model was refused is the owner's alone to hear, in their own
    // chat: anywhere else, only that it was.
    let owners = line.standing == Standing::Owner && line.message.chat == line.message.from;
    let told = |err: &anyhow::Error| {
        let bridge = way_in.carrying(&line.thread());
        match owners {
            true => link_connection_contract::couldnt_answer_owner(bridge, err),
            false => link_connection_contract::couldnt_answer(bridge, err),
        }
    };
    match asked {
        Ok(Asked::Answer(answer)) => Some(answer),
        // One that came along with another message's.
        Ok(Asked::Steered | Asked::Along(_)) => None,
        Err(err) => Some(
            link_connection_contract::answered_first(err, told).unwrap_or_else(|err| told(&err)),
        ),
    }
}

/// Whether `from` is one a connection's settings `section` is paired with:
/// in its `allowed_users`, by number or by name.
pub(super) fn paired(section: &serde_json::Value, from: &str) -> bool {
    section["allowed_users"].as_array().is_some_and(|users| {
        users.iter().any(|user| match user {
            serde_json::Value::String(user) => user == from,
            serde_json::Value::Number(user) => user.to_string() == from,
            _ => false,
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One handed over again, as a move cut off after it does, is kept
    /// once, and never again once it was given.
    #[test]
    fn a_held_message_is_kept_once() {
        let held = |id: &str| link_agent_place::Held {
            id: id.into(),
            connection: "telegram".into(),
            chat: "42".into(),
            from: "42".into(),
            text: "hi".into(),
            generation: None,
        };
        let agent = "kept-once";
        let path = held_file(agent);
        link_files::create_private_dir(path.parent().unwrap()).unwrap();
        link_files::write_private(&path, b"{\"schema\":1,\"given\":\"a-1\"}\n").unwrap();
        assert_eq!(keep_held(agent, &[held("a-1"), held("a-2")]).unwrap(), 1);
        assert_eq!(keep_held(agent, &[held("a-1"), held("a-2")]).unwrap(), 1);
        let kept = Kept::read(agent).unwrap();
        assert_eq!(kept.messages[0].message.id, "a-2");
        assert_eq!(kept.given, ["a-1"]);
        std::fs::remove_file(&path).unwrap();
    }

    /// A held message is asked as its owner's only where it stands as
    /// theirs: one a box brought is its sender's, a member's.
    #[test]
    fn a_held_message_is_asked_as_it_stands() {
        let held = link_agent_place::Held {
            id: "a-1".into(),
            connection: "telegram".into(),
            chat: "42".into(),
            from: "42".into(),
            text: "hi".into(),
            generation: None,
        };
        assert_eq!(speaker(&held, Standing::Owner).unwrap(), None);
        let member = speaker(&held, Standing::Member).unwrap();
        assert_eq!(member.as_deref(), Some("member:telegram:42"));
        let standing = link_connection_contract::access::standing_from(member.as_deref());
        assert_eq!(standing, Standing::Member);
    }
}
