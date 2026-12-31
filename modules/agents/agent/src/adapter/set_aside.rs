//! What an agent's harness set up while it ran in its sandbox, set aside
//! before anything of it runs with none: it was the agent's to write, and
//! would run as its person. In its home that's all but what its adapter
//! declares data ([`link_harness_contract::harness::set_aside`]).
//!
//! Its home, and a files folder Link made, are Link's to change. A files
//! folder its person chose is theirs, so what's there goes or stays as they
//! say ([`Answer`]).
//!
//! What was there before the agent first ran in its sandbox, unchanged since,
//! stays. An agent with no record of that, one that ran before Link kept any
//! or that came from a backup or another machine, has nothing known so.
//!
//! Once for each harness since the agent last ran in its sandbox, so what
//! its person puts back afterwards stays.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use link_format::{Command, Name, Note, Report, Sentence, WithinExt, cmd, phrase, prose, sentence};
use link_harness_contract::harness::set_aside::{self as finding, Declared, Found};
use serde::{Deserialize, Serialize};

use super::*;
use crate::constants;

pub mod leaving;

/// What becomes of what's found in a files folder its person chose.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    SetAside,
    Keep,
}

impl Answer {
    /// As `--found` takes it.
    pub fn flag(self) -> &'static str {
        match self {
            Self::SetAside => "--found set-aside",
            Self::Keep => "--found keep",
        }
    }
}

/// How this run was told to answer, by a command that takes `--found`.
static GIVEN: OnceLock<Given> = OnceLock::new();

/// What a command that takes `--found` was given.
#[derive(Clone)]
pub struct Given {
    pub answer: Option<Answer>,
    /// The command as typed, which can be run again with an answer.
    pub again: Command,
}

/// This run's command takes `--found`, and was given `given`: said once, as
/// it starts.
pub fn told(given: Given) {
    GIVEN.get_or_init(|| given);
}

/// What `--found` said, where it was given.
pub fn answered() -> Option<Answer> {
    GIVEN.get()?.answer
}

/// One thing that goes, or went.
#[derive(Clone)]
struct Aside {
    /// What it is, where an adapter named it.
    what: Option<String>,
    from: PathBuf,
    /// Where it is now; none while it's only found.
    kept: Option<PathBuf>,
}

/// `~/.lnk/safe/agents/<name>/sandboxed.toml`: what's known of the folders
/// agent `name` writes in its sandbox on this machine.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Sandboxed {
    /// Whether it ran in its sandbox, here or where it came from, or may have.
    ran: bool,
    /// The harnesses whose homes were set aside since it last did.
    #[serde(default)]
    set_aside: Vec<String>,
    /// The files folders that were, or that their person answered for, each
    /// for one harness: a start elsewhere says nothing of this one.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    folders: Vec<Place>,
    /// What each folder is known to have held that isn't the agent's doing:
    /// before it first ran in its sandbox, or as its person last answered.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    known: Vec<Known>,
}

/// What's so where there's no record: it may have run, and nothing is known.
impl Default for Sandboxed {
    fn default() -> Self {
        Self {
            ran: true,
            set_aside: Vec::new(),
            folders: Vec::new(),
            known: Vec::new(),
        }
    }
}

/// A files folder the agent ran harness `harness` in.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Place {
    harness: String,
    folder: Folder,
}

/// One folder, wherever a link that names it leads later, and whatever takes
/// its place.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Folder {
    /// Through no link.
    path: PathBuf,
    /// Its inode and when it was made, which no other there has. Its device
    /// has another number after a restart on some systems.
    id: String,
}

impl Folder {
    /// The one at `path`; none where there's none.
    fn at(path: &Path) -> anyhow::Result<Option<Self>> {
        use std::os::unix::fs::MetadataExt;
        let read = || -> std::io::Result<Self> {
            let path = path.canonicalize()?;
            let meta = path.metadata()?;
            let made = match meta.created() {
                Ok(made) => made
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_or(0, |since| since.as_nanos()), // Before then: no time to tell by.
                Err(_) => 0, // This disk keeps none.
            };
            let id = format!("{}-{made}", meta.ino());
            Ok(Self { path, id })
        };
        match read() {
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
            folder => Ok(Some(folder.within(format!("reading {}", path.display()))?)),
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Known {
    harness: String,
    /// Its home, or the agent's files folder.
    folder: Folder,
    /// Each one's digest, by its path in the folder.
    digests: BTreeMap<String, String>,
}

link_files::specification!(Sandboxed, include_str!("sandboxed.schema.toml"));

/// Each agent's record, which an upgrade converts.
pub(crate) fn saved() -> link_files::upgrade::Saved {
    link_files::upgrade::Saved::of::<Sandboxed>()
}

fn record(agent: &str) -> PathBuf {
    settings::config_of(agent).join("sandboxed.toml")
}

/// Agent `agent`'s record.
fn load(agent: &str) -> anyhow::Result<Sandboxed> {
    let path = record(agent);
    match std::fs::read_to_string(&path) {
        Ok(text) => link_files::saved::parse(&text).within(format!("reading {}", path.display())),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(Sandboxed::default()),
        Err(err) => Err(err).within(format!("reading {}", path.display())),
    }
}

fn save(agent: &str, sandboxed: &Sandboxed) -> anyhow::Result<()> {
    link_files::create_private_dir(&settings::config_of(agent))?;
    link_files::saved::write(&record(agent), sandboxed)
}

/// Keeps that agent `agent`, whose first harness's home is about to be made
/// at `home`, never ran in its sandbox: nothing it holds is the agent's
/// doing. Nothing for one that has a record, or a harness's home already.
pub(super) fn new_here(agent: &str, home: &Path) -> anyhow::Result<()> {
    let homes = home.parent().within("its harness's home is in no folder")?;
    if record(agent).try_exists()? || !homes_in(homes)?.is_empty() {
        return Ok(());
    }
    never_ran(agent)
}

/// Keeps that agent `agent` never ran in its sandbox: an install of its
/// person's own, brought in.
pub(crate) fn never_ran(agent: &str) -> anyhow::Result<()> {
    let ran = false;
    save(
        agent,
        &Sandboxed {
            ran,
            ..Sandboxed::default()
        },
    )
}

/// Keeps that what agent `agent`'s folders hold may be the agent's doing, all
/// of it: they're about to come from a backup, or from another machine.
pub fn arrives(agent: &str) -> anyhow::Result<()> {
    save(agent, &Sandboxed::default())
}

/// The harnesses with a home in `homes`.
fn homes_in(homes: &Path) -> anyhow::Result<Vec<String>> {
    let entries = match std::fs::read_dir(homes) {
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        entries => entries.within(format!("reading {}", homes.display()))?,
    };
    let mut names = Vec::new();
    for entry in entries {
        names.extend(entry?.file_name().into_string().ok()); // Not text: no harness's name.
    }
    Ok(names)
}

/// Whether harness `harness` of agent `agent`, working in `files`, is still
/// to be set aside before it runs with no sandbox.
pub(super) fn waits(agent: &str, harness: &str, files: &Path) -> anyhow::Result<bool> {
    let record = load(agent)?;
    Ok(record.home_waits(harness) || record.files_wait(harness, files)?)
}

/// What harness `harness`'s adapter declares; without one, nothing.
fn declared(harness: &str) -> anyhow::Result<Declared> {
    match Adapter::find(harness) {
        Ok(adapter) => Ok(adapter.contract()?.set_aside.clone()),
        Err(_) => Ok(Declared::default()), // Run by name alone: it has none.
    }
}

/// Refuses while a harness of agent `agent` may still run in its sandbox,
/// and write there what was just set aside: a sleeping agent too, which its
/// bridge wakes as it was started, and a command its person runs there. None
/// starts while the lock this gives is held.
fn stopped(agent: &str) -> anyhow::Result<std::fs::File> {
    let runs = crate::service::running_anywhere(agent)
        || crate::bridges::record_of(&settings::key_of(agent)).exists();
    if !runs {
        let lock = crate::service::inside_lock(agent)?;
        return match lock.try_lock() {
            Ok(()) => Ok(lock),
            Err(std::fs::TryLockError::Error(err)) => Err(err.into()),
            Err(std::fs::TryLockError::WouldBlock) => Err(link_format::refused(anyhow!(
                "a command you ran in {agent}'s sandbox (lnk agent harness run) still runs in \
                 another terminal: end it there, then run this again"
            ))),
        };
    }
    Err(link_format::refused(anyhow!(
        "{agent} still runs in the sandbox you turned off, and nothing of its harness runs outside \
         it until what it could change there is set aside (lnk agent start --agent {agent} \
         does both)"
    )))
}

/// What a files folder a person chose holds that they're to answer for.
pub struct Unanswered {
    agent: String,
    harness: String,
    files: PathBuf,
    found: Vec<Aside>,
}

impl Unanswered {
    /// The command that gives `answer` from here: this one again, or for
    /// one that takes no answer, the agent's start.
    fn with(&self, answer: Answer) -> Command {
        match GIVEN.get() {
            Some(given) => given.again.clone().and(answer.flag()),
            None => cmd!(
                "lnk agent start --no-sandbox --agent {}",
                Name::new("agent", &self.agent)
            )
            .and(answer.flag()),
        }
    }

    /// The folder's things, one a line.
    fn lines(&self) -> Vec<String> {
        let mut lines: Vec<String> = self
            .found
            .iter()
            .take(constants::SET_ASIDE_SHOWN)
            .map(line)
            .collect();
        let more = self.found.len().saturating_sub(constants::SET_ASIDE_SHOWN);
        if more > 0 {
            lines.push(format!("{more} more"));
        }
        lines
    }

    fn headline(&self) -> Sentence {
        sentence!(
            "{} holds {} {} would run or trust without Link's sandbox.",
            link_format::Path::new(&self.files),
            link_format::Count::new(self.found.len() as u64, "thing", "things"),
            Name::new("harness", &self.harness)
        )
    }

    /// Nobody here can answer: what's there, and a command for each answer.
    pub fn refusal(&self) -> Report {
        Report::error(self.headline())
            .why(link_format::Prose::from(Sentence::adopt(&format!(
                "Your agent could have changed them in its sandbox, and the folder is yours, so \
                 nothing of it runs until you say what happens to them: {}.",
                self.lines().join("; ")
            ))))
            .exit(link_format::Exit::Usage)
            .next(self.with(Answer::SetAside), "move them out of the folder")
            .next(self.with(Answer::Keep), "leave them where they are")
    }

    /// Their answer: `--found`'s, or asked here, once.
    fn answer(&self) -> anyhow::Result<Answer> {
        if let Some(answer) = answered() {
            return Ok(answer);
        }
        if !link_format::Out::from_env().can_ask() {
            return Err(link_format::refused(anyhow!(
                "{} {}. To move them out of the folder, {}. To leave them where they are, {}",
                self.headline(),
                self.lines().join("; "),
                self.with(Answer::SetAside).text(),
                self.with(Answer::Keep).text()
            )));
        }
        for line in self.lines() {
            link_format::aside(Note(Sentence::adopt(&line)));
        }
        let options = [Answer::SetAside, Answer::Keep];
        let says = vec![
            (
                "Set aside".into(),
                phrase!("move them to a folder of Link's"),
            ),
            ("Keep".into(), phrase!("leave them where they are")),
        ];
        let picked = link_format::ask_aside(
            link_format::Question::choose(
                sentence!(
                    "What happens to these in {}?",
                    link_format::Path::new(&self.files)
                ),
                says,
            )
            .why(prose!(
                "The folder is yours, and your agent could have changed them in its sandbox. {} \
                 may run each by itself, or trust it. A note beside what's set aside says how to \
                 put it back.",
                Name::new("harness", &self.harness)
            ))
            .flag("--found"),
        )
        .map_err(|report| anyhow!("{}", report.headline))?;
        Ok(options[picked])
    }
}

impl Sandboxed {
    fn home_waits(&self, harness: &str) -> bool {
        self.ran && !self.set_aside.iter().any(|h| h == harness)
    }

    fn files_wait(&self, harness: &str, files: &Path) -> anyhow::Result<bool> {
        if !self.ran {
            return Ok(false);
        }
        let here = Folder::at(files)?;
        let is = |place: &Place| place.harness == harness && Some(&place.folder) == here.as_ref();
        Ok(!self.folders.iter().any(is))
    }

    /// Of `found` in folder `folder`, what isn't known to be as it was.
    fn changed(
        &self,
        harness: &str,
        folder: &Path,
        found: Vec<Found>,
    ) -> anyhow::Result<Vec<Found>> {
        let here = Folder::at(folder)?;
        let known = self
            .known
            .iter()
            .find(|known| known.harness == harness && Some(&known.folder) == here.as_ref());
        let same = |found: &Found| {
            known
                .and_then(|known| known.digests.get(&named(&found.path)))
                .is_some_and(|was| finding::digest(folder, &found.path).as_ref() == Some(was))
        };
        Ok(found.into_iter().filter(|found| !same(found)).collect())
    }

    /// Keeps `found` as what folder `folder` is known to hold.
    fn know(&mut self, harness: &str, folder: &Path, found: &[Found]) -> anyhow::Result<()> {
        let Some(here) = Folder::at(folder)? else {
            return Ok(());
        };
        // What was known of another folder here, too.
        self.known
            .retain(|known| known.harness != harness || known.folder.path != here.path);
        let digests: BTreeMap<String, String> = found
            .iter()
            .filter_map(|found| Some((named(&found.path), finding::digest(folder, &found.path)?)))
            .collect();
        if !digests.is_empty() {
            self.known.push(Known {
                harness: harness.to_string(),
                folder: here,
                digests,
            });
        }
        Ok(())
    }
}

/// `path` as a record names it.
fn named(path: &Path) -> String {
    path.display().to_string()
}

impl Boxed {
    /// Keeps that the agent's harnesses may write their homes in its sandbox
    /// from now on, before any does, and what those that didn't since they
    /// were last set aside, or ever, hold already.
    pub(super) fn sandboxed(&self) -> anyhow::Result<()> {
        let mut record = load(&self.agent)?;
        let clean = std::mem::take(&mut record.set_aside);
        let folders = std::mem::take(&mut record.folders);
        let (clean, folders) = match record.ran {
            true => (clean, folders),
            false => {
                let homes = homes_in(self.homes()?)?;
                let mut here = Vec::new();
                for harness in &homes {
                    here.extend(self.place(harness)?);
                }
                (homes, here)
            }
        };
        if record.ran && clean.is_empty() && folders.is_empty() {
            return Ok(());
        }
        // What isn't noted goes, or is asked about, as the agent leaves.
        let noted = |harness: &str, noted: anyhow::Result<()>| {
            if let Err(err) = noted {
                link_format::aside_failed(&format!("note what {harness}'s folders held"), &err);
            }
        };
        for harness in &clean {
            noted(harness, self.note(&mut record, harness));
        }
        for Place { harness, folder } in &folders {
            noted(harness, note_files(&mut record, harness, folder));
        }
        record.ran = true;
        save(&self.agent, &record)
    }

    /// The agent's files folder, for harness `harness`; none before it's made.
    fn place(&self, harness: &str) -> anyhow::Result<Option<Place>> {
        Ok(Folder::at(&self.folder.home)?.map(|folder| Place {
            harness: harness.to_string(),
            folder,
        }))
    }

    /// Keeps in `record` what the home of harness `harness` holds of what
    /// would go.
    fn note(&self, record: &mut Sandboxed, harness: &str) -> anyhow::Result<()> {
        let declared = declared(harness)?;
        let home = self.homes()?.join(harness);
        record.know(harness, &home, &declared.undeclared(&home, &[])?)
    }

    /// The folder the agent's harnesses' homes are in.
    fn homes(&self) -> anyhow::Result<&Path> {
        self.dir.parent().within("its home is in no folder")
    }

    /// Whether [`Self::set_aside`] is still to come: the agent is stopped
    /// first.
    pub fn waits(&self) -> bool {
        self.waits
    }

    /// What its person is to answer for before anything of it is set aside,
    /// when nobody answered and nobody can here: said before the agent is
    /// stopped for it. An error where a connection doesn't say which sign-in
    /// is the agent's to keep.
    pub fn unanswered(&self) -> anyhow::Result<Option<Unanswered>> {
        let record = load(&self.agent)?;
        if record.home_waits(&self.name) {
            self.logins()?;
        }
        if answered().is_some() || link_format::Out::from_env().can_ask() {
            return Ok(None);
        }
        if !record.files_wait(&self.name, &self.folder.home)? {
            return Ok(None);
        }
        let named = declared(&self.name)?.named(&self.folder.home)?;
        Ok(self.asked(&record.changed(&self.name, &self.folder.home, named)?))
    }

    fn asked(&self, found: &[Found]) -> Option<Unanswered> {
        (self.chosen && !found.is_empty()).then(|| Unanswered {
            agent: self.agent.clone(),
            harness: self.name.clone(),
            files: self.folder.home.clone(),
            found: found
                .iter()
                .map(|found| aside(&self.folder.home, found))
                .collect(),
        })
    }

    /// Sets aside what this home holds that is no data and what the agent's
    /// files hold that would run or be trusted, where the agent ran in its
    /// sandbox since it last was, and says so. The agent is stopped first.
    /// Nothing otherwise.
    pub fn set_aside(&self) -> anyhow::Result<()> {
        if self.sandbox || !self.waits {
            return Ok(());
        }
        self.set_aside_for_good()
    }

    /// [`Self::set_aside`], whether or not it's still to come.
    fn set_aside_for_good(&self) -> anyhow::Result<()> {
        let mut record = load(&self.agent)?;
        let files = &self.folder.home;
        let (home_waits, files_wait) = (
            record.home_waits(&self.name),
            record.files_wait(&self.name, files)?,
        );
        if !home_waits && !files_wait {
            return Ok(());
        }
        let _alone = stopped(&self.agent)?;
        let declared = declared(&self.name)?;
        let named = declared.named(files)?;
        let theirs = match files_wait {
            true => self.answered_for(&record, &named)?,
            false => Vec::new(),
        };
        let ours = match home_waits {
            true => {
                let undeclared = declared.undeclared(&self.dir, &self.logins()?)?;
                record.changed(&self.name, &self.dir, undeclared)?
            }
            false => Vec::new(),
        };
        let folder = fresh_folder(&self.agent, &self.name)?;
        let mut went = Vec::new();
        let moved = take(&self.dir, &ours, &folder.join("home"), &mut went)
            .and_then(|()| take(files, &theirs, &folder.join("files"), &mut went));
        if !went.is_empty() {
            let path = folder.join(constants::SET_ASIDE_NOTE);
            link_files::write_private(&path, note(&went).as_bytes())
                .within(format!("writing {}", path.display()))?;
            say(&self.name, &folder, &went);
        }
        moved.within(format!(
            "nothing of {} runs without its sandbox until what it left is set aside",
            self.name
        ))?;
        if self.chosen && files_wait {
            self.know_stays(&mut record, named, &theirs)?;
        }
        // The folder its programs' temporary files go in went too.
        super::boxing::make_home(&self.dir)?;
        if home_waits {
            record.set_aside.push(self.name.clone());
        }
        if files_wait {
            record.folders.extend(self.place(&self.name)?);
        }
        save(&self.agent, &record)
    }

    /// Of what its files folder holds of what `named` names, what goes: in
    /// a folder its person chose, what changed there, as they say.
    fn answered_for(&self, record: &Sandboxed, named: &[Found]) -> anyhow::Result<Vec<Found>> {
        if !self.chosen {
            return Ok(named.to_vec());
        }
        let changed = record.changed(&self.name, &self.folder.home, named.to_vec())?;
        Ok(match self.asked(&changed) {
            Some(asks) if asks.answer()? == Answer::Keep => Vec::new(),
            _ => changed,
        })
    }

    /// Keeps in `record` those of `named` that stay in its files folder, as
    /// `theirs` go.
    fn know_stays(
        &self,
        record: &mut Sandboxed,
        named: Vec<Found>,
        theirs: &[Found],
    ) -> anyhow::Result<()> {
        let stays: Vec<Found> = named
            .into_iter()
            .filter(|found| !theirs.contains(found))
            .collect();
        record.know(&self.name, &self.folder.home, &stays)
    }

    /// What the connections this harness speaks itself keep in its home.
    fn logins(&self) -> anyhow::Result<Vec<String>> {
        let Ok(adapter) = Adapter::find(&self.name) else {
            return Ok(Vec::new()); // Run by name alone: it speaks none.
        };
        let agent = settings::Settings::load_without_keys(&self.agent)?;
        logins_of(&adapter, &agent)
    }
}

/// Keeps in `record` what files folder `folder` holds of what harness
/// `harness` would run or load, while it's still the same folder.
fn note_files(record: &mut Sandboxed, harness: &str, folder: &Folder) -> anyhow::Result<()> {
    if Folder::at(&folder.path)?.as_ref() != Some(folder) {
        return Ok(());
    }
    let named = declared(harness)?.named(&folder.path)?;
    record.know(harness, &folder.path, &named)
}

/// `found` in folder `folder`, as it's said.
fn aside(folder: &Path, found: &Found) -> Aside {
    Aside {
        what: found.what.clone(),
        from: folder.join(&found.path),
        kept: None,
    }
}

/// Moves each of `found` from `folder` to `into`, adding it to `went`.
fn take(folder: &Path, found: &[Found], into: &Path, went: &mut Vec<Aside>) -> anyhow::Result<()> {
    for found in found {
        let kept = finding::take(folder, &found.path, into)?;
        went.push(Aside {
            kept: Some(kept),
            ..aside(folder, found)
        });
    }
    Ok(())
}

/// `~/.lnk/safe/agents/<agent>/set-aside/<harness>-<date>`, or the first
/// after it that isn't there: the agent's records, which no sandbox
/// reaches, and no archive carries.
fn fresh_folder(agent: &str, harness: &str) -> anyhow::Result<PathBuf> {
    let all = settings::config_of(agent).join(constants::SET_ASIDE_FOLDER);
    let day = link_format::time::date(std::time::SystemTime::now());
    let first = all.join(format!("{harness}-{day}"));
    let mut later = (2..).map(|n| all.join(format!("{harness}-{day}-{n}")));
    let mut folder = first;
    while folder
        .try_exists()
        .within(format!("reading {}", all.display()))?
    {
        folder = later.next().within("no name left for its folder")?;
    }
    Ok(folder)
}

/// One thing, on a line, with what it is: names the agent chose, so
/// cleaned.
fn line(aside: &Aside) -> String {
    let from = aside.from.display();
    link_format::clean(&match &aside.what {
        Some(what) => format!("{from} ({what})"),
        None => from.to_string(),
    })
}

/// What the folder's note says: what each was and where, where it is, and
/// how it goes back.
fn note(went: &[Aside]) -> String {
    let mut text = String::from(constants::SET_ASIDE_SAYS);
    for aside in went {
        let mut lines = vec![aside.from.display().to_string()];
        lines.extend(aside.what.as_ref().map(|what| format!("  {what}")));
        let kept = aside.kept.as_ref();
        lines.extend(kept.map(|kept| format!("  now in {}", kept.display())));
        text.push('\n');
        for line in lines {
            text.push_str(&link_format::clean(&line));
            text.push('\n');
        }
    }
    text
}

fn say(harness: &str, folder: &Path, went: &[Aside]) {
    let harness = Name::new("harness", harness);
    link_format::aside(
        Report::warning(sentence!(
            "Link set aside {} your agent could have changed in its sandbox.",
            link_format::Count::new(went.len() as u64, "thing", "things")
        ))
        .why(prose!(
            "Without the sandbox, {} would run or trust what they hold. Your agent keeps its \
             conversations and memory, and Link writes its own settings again. A setting you \
             changed yourself is in {} with the rest, and its {} says how to put one back. What \
             you put back stays.",
            &harness,
            link_format::Path::new(folder),
            link_format::Path::new(constants::SET_ASIDE_NOTE)
        )),
    );
    for aside in went.iter().take(constants::SET_ASIDE_SHOWN) {
        link_format::aside(Note(Sentence::adopt(&format!("Set aside {}", line(aside)))));
    }
    let more = went.len().saturating_sub(constants::SET_ASIDE_SHOWN);
    if more > 0 {
        link_format::aside(Note(sentence!(
            "Set aside {} more, which its note lists.",
            more.to_string()
        )));
    }
}
