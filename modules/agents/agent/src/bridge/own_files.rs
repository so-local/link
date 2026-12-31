//! The owner told when a file of their agent's instructions or skills
//! changes, in Link's words and by Link alone, whatever wrote it: a tool of
//! Link's, a command it ran, or its harness's own. The files are compared,
//! not the calls, with what the owner was last told of, kept beside the
//! agent's settings where no harness reaches.

use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::io::Read as _;
use std::path::{Path, PathBuf};

use anyhow::Context as _;
use link_files::nofollow::{Dir, Kind};
use link_store_contract::storage::Collection;
use link_store_contract::store::Store as _;

use super::*;
use crate::constants::{
    OVER, OWN_FILE_MAX, OWN_FILES_AWAY, OWN_FILES_AWAY_TRIES, OWN_FILES_DEPTH, OWN_FILES_FIRST,
    OWN_FILES_GATHER, OWN_FILES_MAX, UNREADABLE, own_files_changed,
};

/// The folders of an agent's own that change what it's told to do.
const WATCHED: [Collection; 2] = [Collection::Instructions, Collection::Skills];

/// Each file's digest, by its path in the agent's folder.
pub type Files = BTreeMap<String, String>;

/// What the owner was last told the files hold.
#[derive(serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Record {
    /// By source: each collection, and the harness by its name.
    sources: BTreeMap<String, Files>,
}

/// One look, by source: none where a source couldn't be looked at.
pub(super) type Sources = BTreeMap<String, Option<Files>>;

link_files::specification!(Record, include_str!("own_files.schema.toml"));

/// Where agent `agent`'s record is.
pub(crate) fn record(agent: &str) -> PathBuf {
    settings::config_of(agent).join("own-files.json")
}

/// The record at `at`: none where the agent was never looked at, or where
/// what's there can't be read, which is logged.
fn read(at: &Path) -> anyhow::Result<Option<Record>> {
    let bytes = match std::fs::read(at) {
        Ok(bytes) => bytes,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(err).within(format!("reading {}", at.display())),
    };
    match link_files::saved::parse_json(&bytes) {
        Ok(record) => Ok(Some(record)),
        Err(err) => {
            link_format::daemon::warn!("{} is written afresh: {err:#}", at.display());
            Ok(None)
        }
    }
}

/// Tells the owner through `way_in` which of `now` differ from what they
/// were last told of in the record at `at`, and whether they were told. A
/// source new to the record is taken in untold, one that couldn't be looked
/// at keeps what was last told, and one that's no longer looked at is
/// dropped. The record follows only once they're told, so a telling that
/// failed is made again. Link's own copies of the skills, in or linked to
/// `copies`, are no change of their own ([`copy_of`]).
pub(super) fn tell(
    way_in: &WayIn,
    at: &Path,
    agent: &str,
    copies: &Path,
    now: Sources,
) -> anyhow::Result<bool> {
    let was = read(at)?;
    let skills = Collection::Skills.directory();
    let skills = match now.get(skills) {
        Some(Some(files)) => files.clone(),
        _ => was
            .as_ref()
            .and_then(|was| was.sources.get(skills))
            .cloned()
            .unwrap_or_default(),
    };
    let (mut before, mut after) = (Files::new(), Files::new());
    let mut next = BTreeMap::new();
    for (source, files) in now {
        let told = was.as_ref().and_then(|was| was.sources.get(&source));
        match (told, files) {
            (Some(told), Some(files)) => {
                let mut told = told.clone();
                if source.starts_with(HARNESS) {
                    take_in_copies(&mut told, &files, copies, &skills);
                }
                before.extend(told);
                after.extend(files.clone());
                next.insert(source, files);
            }
            (None, Some(files)) => {
                next.insert(source, files);
            }
            (Some(told), None) => {
                next.insert(source, told.clone());
            }
            (None, None) => {}
        }
    }
    let changed = before != after;
    if changed {
        way_in.tell_owner(&own_files_changed(agent, &before, &after))?;
    }
    if was.is_none_or(|was| was.sources != next) {
        if let Some(dir) = at.parent() {
            link_files::create_private_dir(dir)?;
        }
        let record = Record { sources: next };
        link_files::write_private(at, &link_files::saved::print_json(&record)?)
            .within(format!("writing {}", at.display()))?;
    }
    Ok(changed)
}

/// What begins a harness's source.
const HARNESS: &str = "harness:";

/// The file of the agent's own skills that `path` of its harness's home is
/// Link's copy of, and whether it's a copy by being a link: one in
/// Link's folder of copies, or one to a skill in it, `copies`.
fn copy_of(path: &str, state: &str, copies: &Path) -> Option<(String, bool)> {
    let skills = Collection::Skills.directory();
    let relative = link_harness_contract::harness::identity::skills_relative();
    if let Ok(rest) = Path::new(path).strip_prefix(&relative) {
        return Some((format!("{skills}/{}", rest.display()), false));
    }
    let name = Path::new(path).file_name()?;
    let link = format!("link:{}", copies.join(name).display());
    (state == link).then(|| (format!("{skills}/{}/SKILL.md", name.display()), true))
}

/// Takes into `told` what Link did to its copies of `skills` in a harness's
/// home, as `files` has them now: a copy that is the skill, and one gone
/// with it. A copy that differs from its skill is told as any file is.
fn take_in_copies(told: &mut Files, files: &Files, copies: &Path, skills: &Files) {
    for (path, state) in files {
        let as_the_skill = copy_of(path, state, copies).is_some_and(|(skill, link)| {
            let own = skills.get(&skill);
            own == Some(state) || link && own.is_some()
        });
        if as_the_skill {
            told.insert(path.clone(), state.clone());
        }
    }
    told.retain(|path, state| {
        files.contains_key(path)
            || copy_of(path, state, copies).is_none_or(|(skill, _)| skills.contains_key(&skill))
    });
}

/// The files of skill `name` as the owner gave it, the open folder `from`:
/// each regular file, but `.git`'s, as a look in the agent's folder says it.
pub(crate) fn given(from: &Dir, name: &str) -> Files {
    let its = format!("{}/{name}", Collection::Skills.directory());
    let mut look = Look::after(&mut Seen::new());
    look.walk(from, &its, 0);
    let mut files = look.done(&mut Seen::new());
    files.retain(|path, state| {
        let git = Path::new(path)
            .components()
            .any(|part| part.as_os_str() == ".git");
        !git && !state.starts_with("link:") && state != "special"
    });
    files
}

/// What the owner did in removing the skill whose folder was `at`, by the
/// folder's name, which may not be the skill's.
pub fn removed(at: &Path) -> (String, Files) {
    let folder = at.file_name().unwrap_or_default();
    (folder.to_string_lossy().into_owned(), Files::new())
}

/// Runs `change`, the owner's own command to agent `agent`'s skill, and
/// takes as told what `did` says it did there, the skill's folder and the
/// files they gave it: they know. What else is there by now is another's. A
/// command the agent typed is told as any change of its is. No look is
/// made while it runs.
pub fn by_owner<T>(
    agent: &Settings,
    change: impl FnOnce() -> anyhow::Result<T>,
    did: impl FnOnce(&T) -> (String, Files),
) -> anyhow::Result<T> {
    use link_format::Reported as _;
    if std::env::var_os(link_core::CALLER_ID).is_some()
        || crate::archives::stores::places(agent)?.elsewhere(Collection::Skills)
    {
        return change();
    }
    let at = record(&agent.name);
    let _held = link_files::lock_of(&at)?;
    let changed = change()?;
    let (skill, given) = did(&changed);
    settle(&at, &agent.folder(), &skill, given).reported("note that you changed this skill");
    Ok(changed)
}

/// Takes skill `name` in `folder` as the owner `given` it (nothing: they
/// removed it) into the record at `at`, where there is one: a first look
/// takes in everything untold.
pub(super) fn settle(
    at: &Path,
    folder: &link_agent_contract::folder::Folder,
    name: &str,
    mut given: Files,
) -> anyhow::Result<()> {
    let skills = Collection::Skills;
    let Some(mut record) = read(at)? else {
        return Ok(());
    };
    let Some(told) = record.sources.get_mut(skills.directory()) else {
        return Ok(());
    };
    let its = Path::new(skills.directory()).join(name);
    told.retain(|path, _| !Path::new(path).starts_with(&its));
    // Past what a look reads, a file is in none.
    let now = local(folder, skills, &mut Seen::new());
    let over: Files = (now.iter())
        .filter(|(path, state)| *state == OVER && Path::new(path).starts_with(&its))
        .map(|(path, state)| (path.clone(), state.clone()))
        .collect();
    let above = |path: &String| its.starts_with(path.trim_end_matches('/'));
    if !over.is_empty() || now.iter().any(|(path, state)| state == OVER && above(path)) {
        given.retain(|path, _| now.contains_key(path));
        given.extend(over);
    }
    told.extend(given);
    link_files::write_private(at, &link_files::saved::print_json(&record)?)
        .within(format!("writing {}", at.display()))
}

/// A look at `collection`'s files where `storage`'s driver keeps them.
fn stored(
    agent: &Settings,
    storage: &StoragePlan,
    collection: Collection,
) -> anyhow::Result<Files> {
    let whose = link_store_contract::store::Agent {
        owner: agent.owner()?,
        id: agent.agent_id().context("the agent has no ID")?.to_string(),
    };
    let driver = storage.driver(&whose.id, collection)?;
    let kept = driver.files_read(&whose, &format!("{}/", collection.directory()))?;
    Ok(kept
        .into_iter()
        .map(|(path, bytes, _)| (path, link_digest::sha256(&bytes)))
        .collect())
}

/// Each file read before, by its path, with what tells whether it changed
/// since: its size and times, and where it is on the disk. The time it
/// changed (`ctime`) is one no program sets back.
pub(super) type Seen = std::collections::HashMap<String, (Stamp, String)>;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Stamp {
    size: u64,
    modified: (i64, i64),
    changed: (i64, i64),
    file: (u64, u64),
}

impl Stamp {
    /// Whether it changed so lately that the disk's clock may give a second
    /// change the same times.
    fn fresh(&self) -> bool {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
        now.is_ok_and(|now| now.as_secs().saturating_sub(self.changed.0.max(0) as u64) <= 2)
    }

    fn of(meta: &std::fs::Metadata) -> Self {
        use std::os::unix::fs::MetadataExt as _;
        Self {
            size: meta.len(),
            modified: (meta.mtime(), meta.mtime_nsec()),
            changed: (meta.ctime(), meta.ctime_nsec()),
            file: (meta.dev(), meta.ino()),
        }
    }
}

/// Every file of the folder `folder` holds here for `collection`, only
/// those that changed since `seen` read again.
///
/// Nothing the agent can put there stops a look: what can't be read is a
/// state of its own, and past [`OWN_FILES_MAX`] entries or
/// [`OWN_FILES_DEPTH`] folders deep, the rest of the folder is one.
pub(super) fn local(
    folder: &link_agent_contract::folder::Folder,
    collection: Collection,
    seen: &mut Seen,
) -> Files {
    let mut look = Look::after(seen);
    let name = collection.directory();
    match Dir::open(&folder.of(collection)) {
        Ok(dir) => {
            // What a harness reads first is compared however much else is
            // there: the instructions, and each skill's own.
            if collection == Collection::Skills {
                look.skills(&dir, name);
            }
            look.walk(&dir, name, 0);
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
        Err(_) => {
            look.files.insert(format!("{name}/"), UNREADABLE.into());
        }
    }
    look.done(seen)
}

/// What a harness keeps of its own in home `home`: each of `places`, by
/// path from `~/`. A link on the way to one is never followed: the link is
/// what's compared.
pub(super) fn harness_own(home: &Path, places: &[String], seen: &mut Seen) -> Files {
    let mut look = Look::after(seen);
    for place in places {
        if let Some(place) = place.strip_prefix("~/") {
            look.place(home, place);
        }
    }
    look.done(seen)
}

/// One look at a folder.
struct Look {
    files: Files,
    entries: usize,
    /// What the last look read, and what this one keeps of it.
    before: Seen,
    seen: Seen,
}

impl Look {
    /// A look that reads again only what changed since `seen`.
    fn after(seen: &mut Seen) -> Self {
        Self {
            files: Files::new(),
            entries: 0,
            before: std::mem::take(seen),
            seen: Seen::new(),
        }
    }

    /// Its files, what it read kept in `seen` for the next.
    fn done(self, seen: &mut Seen) -> Files {
        *seen = self.seen;
        self.files
    }

    /// Each `<name>/SKILL.md` of skills folder `dir`.
    fn skills(&mut self, dir: &Dir, under: &str) {
        let Ok(mut names) = dir.names() else {
            return;
        };
        // As Link Harness takes them.
        names.sort();
        for name in names.iter().take(OWN_FILES_MAX) {
            // One that isn't a folder, or can't be opened, the walk says.
            if let Ok(skill) = dir.folder(name) {
                let path = format!("{under}/{}/SKILL.md", name.to_string_lossy());
                if let Ok(stat) = skill.stat(OsStr::new("SKILL.md")) {
                    let state = self.state(&skill, OsStr::new("SKILL.md"), &path, &stat);
                    self.files.insert(path, state);
                }
            }
        }
    }

    /// The file or folder `place` of home `home`, where there is one.
    fn place(&mut self, home: &Path, place: &str) {
        let missing = |err: &std::io::Error| err.kind() == std::io::ErrorKind::NotFound;
        let mut dir = match Dir::open(home) {
            Ok(dir) => dir,
            Err(err) if missing(&err) => return,
            Err(_) => {
                self.files.insert(place.to_string(), UNREADABLE.into());
                return;
            }
        };
        let parts: Vec<&str> = place.split('/').collect();
        for (at, part) in parts.iter().enumerate() {
            let name = OsStr::new(part);
            let path = parts[..=at].join("/");
            let stat = match dir.stat(name) {
                Ok(stat) => stat,
                Err(err) if missing(&err) => return,
                Err(_) => {
                    self.files.insert(path, UNREADABLE.into());
                    return;
                }
            };
            let last = at + 1 == parts.len();
            if stat.kind != Kind::Folder {
                let state = self.state(&dir, name, &path, &stat);
                self.files.insert(path, state);
                return;
            }
            dir = match dir.folder(name) {
                Ok(inner) => inner,
                Err(_) => {
                    self.files.insert(format!("{path}/"), UNREADABLE.into());
                    return;
                }
            };
            if last {
                if *part == "skills" {
                    self.skills(&dir, &path);
                }
                self.walk(&dir, &path, 0);
            }
        }
    }

    fn walk(&mut self, dir: &Dir, under: &str, depth: usize) {
        let Ok(mut names) = dir.names() else {
            self.files.insert(format!("{under}/"), UNREADABLE.into());
            return;
        };
        // The files a prompt is made of before any other.
        names.sort_by_key(|name| !OWN_FILES_FIRST.iter().any(|first| name == first));
        for name in names {
            if self.entries >= OWN_FILES_MAX {
                self.files.insert(format!("{under}/"), OVER.into());
                return;
            }
            self.entries += 1;
            let path = format!("{under}/{}", name.to_string_lossy());
            match dir.stat(&name) {
                Ok(stat) if stat.kind == Kind::Folder => match dir.folder(&name) {
                    Ok(_) if depth >= OWN_FILES_DEPTH => {
                        self.files.insert(format!("{path}/"), OVER.into());
                    }
                    Ok(inner) => self.walk(&inner, &path, depth + 1),
                    Err(_) => {
                        self.files.insert(format!("{path}/"), UNREADABLE.into());
                    }
                },
                Ok(stat) => {
                    let state = self.state(dir, &name, &path, &stat);
                    self.files.insert(path, state);
                }
                Err(_) => {
                    self.files.insert(path, UNREADABLE.into());
                }
            }
        }
    }

    /// What tells one state of `name`, at `path`, from another: its size
    /// and its start's digest (a harness reads no further), or where it's a
    /// link's target.
    fn state(
        &mut self,
        dir: &Dir,
        name: &OsStr,
        path: &str,
        stat: &link_files::nofollow::Stat,
    ) -> String {
        let read = match stat.kind {
            Kind::File => self.digest(dir, name, path),
            Kind::Link => dir
                .read_link(name)
                .map(|target| format!("link:{}", target.display())),
            Kind::Folder | Kind::Other => Ok("special".into()),
        };
        // Why it can't be read changes nothing: that it can't is what's
        // told.
        read.unwrap_or_else(|_| UNREADABLE.into())
    }

    /// File `name`'s size and start's digest: as last read, where nothing
    /// says it changed since.
    fn digest(&mut self, dir: &Dir, name: &OsStr, path: &str) -> std::io::Result<String> {
        let file = dir.open_file(name, libc::O_RDONLY, 0)?;
        let stamp = Stamp::of(&file.metadata()?);
        let state = match self.before.get(path) {
            Some((before, state)) if *before == stamp && !stamp.fresh() => state.clone(),
            _ => format!(
                "{}:{}",
                stamp.size,
                link_digest::sha256_of(file.take(OWN_FILE_MAX))?
            ),
        };
        self.seen.insert(path.to_string(), (stamp, state.clone()));
        Ok(state)
    }
}

/// A collection a store off this machine keeps, as it last answered.
pub(super) struct Away {
    collection: Collection,
    /// What the owner was last told it held, if ever.
    held: Option<Files>,
    pub(super) files: Option<Files>,
    looked: Option<Instant>,
    failed: u32,
}

impl Away {
    pub(super) fn new(collection: Collection, held: Option<Files>) -> Self {
        Self {
            collection,
            held,
            files: None,
            looked: None,
            failed: 0,
        }
    }

    /// Asks the store by `fetch` where it's due: each look until it first
    /// answers, then hourly. One that keeps failing is said as unreadable,
    /// beside what it last held; one never told of stays unlooked at.
    pub(super) fn look(&mut self, fetch: impl FnOnce(Collection) -> anyhow::Result<Files>) {
        let waiting = self.files.is_some() && self.failed == 0;
        if waiting && self.looked.is_some_and(|at| at.elapsed() < OWN_FILES_AWAY) {
            return;
        }
        self.looked = Some(Instant::now());
        let name = self.collection.directory();
        match fetch(self.collection) {
            Ok(files) => {
                self.files = Some(files);
                self.failed = 0;
            }
            Err(err) => {
                link_format::daemon::warn!("reading {name} from its store: {err:#}");
                self.failed += 1;
                if self.failed >= OWN_FILES_AWAY_TRIES
                    && let Some(mut files) = self.files.take().or_else(|| self.held.clone())
                {
                    files.insert(format!("{name}/"), UNREADABLE.into());
                    self.files = Some(files);
                }
            }
        }
    }
}

/// When a harness the record doesn't hold yet is first looked at: one look
/// after it first answers, so what it puts in its home as it starts is
/// where it begins, not told as added.
#[derive(Default)]
pub(super) struct Starting {
    answered: bool,
}

impl Starting {
    pub(super) fn ready(&mut self, recorded: bool, answers: impl FnOnce() -> bool) -> bool {
        if recorded || self.answered {
            return true;
        }
        self.answered = answers();
        false
    }
}

/// Looks at agent `agent`'s instructions and skills as its bridge starts
/// and every so often until `stop`, telling its owner what changed. What a
/// store off this machine keeps is fetched as it starts and then hourly:
/// each look there costs its owner.
pub(super) fn keep_telling(
    way_in: &WayIn,
    agent: &Settings,
    storage: Option<&StoragePlan>,
    stop: &AtomicBool,
) {
    let folder = agent.folder();
    let home = agent.box_of(agent.harness());
    let at = record(&agent.name);
    let (away, here): (Vec<Collection>, Vec<Collection>) = WATCHED
        .into_iter()
        .partition(|c| storage.is_some_and(|storage| storage.places.elsewhere(*c)));
    let held = read(&at).unwrap_or_else(|err| {
        link_format::daemon::warn!("reading what the owner was told: {err:#}");
        None
    });
    let mut away: Vec<Away> = away
        .into_iter()
        .map(|collection| {
            let held = held
                .as_ref()
                .and_then(|held| held.sources.get(collection.directory()));
            Away::new(collection, held.cloned())
        })
        .collect();
    let mut starting = Starting::default();
    let mut unsaid = true;
    let port = link_harness_contract::harness::endpoint_port(&way_in.endpoint.endpoint).ok();
    // With no port to ask, it's taken as answering.
    let answers = || {
        port.is_none_or(|port| {
            let at = std::net::SocketAddr::from((std::net::Ipv4Addr::LOCALHOST, port));
            std::net::TcpStream::connect_timeout(&at, RETRY_FIRST).is_ok()
        })
    };
    let mut told: Option<Instant> = None;
    let mut seen: BTreeMap<String, Seen> = BTreeMap::new();
    loop {
        let mut look = || -> anyhow::Result<()> {
            if let Some(storage) = storage {
                for kept in &mut away {
                    kept.look(|collection| stored(agent, storage, collection));
                }
            }
            // After one telling, what follows is gathered into the next.
            if told.is_some_and(|when| when.elapsed() < OWN_FILES_GATHER) {
                return Ok(());
            }
            // The owner's own command is changing them: at the next look.
            let Some(_held) = link_files::try_lock_of(&at)? else {
                return Ok(());
            };
            let mut now = Sources::new();
            for collection in &here {
                let source = collection.directory().to_string();
                let files = local(
                    &folder,
                    *collection,
                    seen.entry(source.clone()).or_default(),
                );
                now.insert(source, Some(files));
            }
            for kept in &away {
                let source = kept.collection.directory().to_string();
                now.insert(source, kept.files.clone());
            }
            let source = format!("{HARNESS}{}", agent.harness());
            // What its harness keeps of its own, as its adapter says, and
            // Link's copy of its skills there.
            let copied = link_harness_contract::harness::identity::skills_relative();
            let places = crate::adapter::Adapter::find(agent.harness())
                .and_then(|adapter| adapter.contract())
                .map(|contract| {
                    let mut places = contract.set_aside.instructions;
                    places.push(format!("~/{}", copied.display()));
                    places
                });
            let recorded = read(&at)?.is_some_and(|was| was.sources.contains_key(&source));
            let files = match places {
                _ if !starting.ready(recorded, answers) => None,
                Ok(places) => Some(harness_own(
                    &home,
                    &places,
                    seen.entry(source.clone()).or_default(),
                )),
                Err(err) => {
                    // Kept by the adapter until the bridge starts again.
                    if std::mem::take(&mut unsaid) {
                        link_format::daemon::warn!("its harness's own instructions: {err:#}");
                    }
                    None
                }
            };
            now.insert(source, files);
            if tell(way_in, &at, &agent.name, &home.join(&copied), now)? {
                told = Some(Instant::now());
            }
            Ok(())
        };
        if let Err(err) = look() {
            link_format::daemon::warn!(
                "telling the owner of changed instructions and skills: {err:#}"
            );
        }
        if sleep_unless(way_in::ASK_AGAIN, stop) {
            return;
        }
    }
}
