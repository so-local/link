//! What `lnk agent harness set` carries between harnesses, so nothing is lost on
//! a round trip: each harness's own state as a switch away from it left
//! it, kept in the agent's own folder (`harnesses/<name>.json`, in ASP's
//! portable forms) ([`left`]); and for the harness a switch goes to, the
//! conversations that went on elsewhere since it last held them
//! ([`elsewhere`]), imported on top of its own.
//!
//! A conversation is its thread's: the version a harness left last
//! keeps the thread, so its chat follows it. One that went another way
//! on a harness that couldn't take it in (two versions, neither the
//! other's start) comes too, as a thread of its own
//! (`<thread>~<harness>`): both are kept, neither merged.

use link_format::WithinExt;
use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::io::Read;
use std::path::{Path, PathBuf};

use link_agent_spec::Spec;
use link_files::nofollow::{Copying, Dir, Links};
use link_harness_contract::asp::acp::schema::v1::SessionUpdate;
use link_harness_contract::asp::{self, forms::Session};
use link_harness_contract::harness::layout;
use link_sandbox_contract::dot_files::run_outside;
use serde::{Deserialize, Serialize};

use crate::skills::Beside;

/// A harness's state as a switch away from it left it, and when, by the
/// order of switches (later ones larger).
#[derive(Serialize, Deserialize)]
struct Kept {
    order: u64,
    state: asp::State,
    /// Each copy of one of its conversations that went beside another
    /// harness's own under a name that doesn't say which it copies: that
    /// name, and the conversation's ([`named_beside`]).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    copies: BTreeMap<String, String>,
}

link_files::specification!(Kept, include_str!("carried.schema.toml"));

/// Each agent's carried harness state, which an upgrade converts.
pub(crate) fn saved() -> link_files::upgrade::Saved {
    link_files::upgrade::Saved::of::<Kept>()
}

/// Where a switch of a move carries them, among the connections' folders:
/// no connection's name begins so.
pub(crate) const CARRIED: &str = ".harnesses";

/// The folder of the agent's own folder `own` that holds them.
pub(crate) fn folder(own: &Path) -> PathBuf {
    own.join(layout::HARNESSES)
}

/// What came of an agent's harnesses in a move, read whole before anything
/// of the agent is put in place.
pub(crate) struct Arriving(Vec<(String, Kept)>);

impl Arriving {
    /// Those in `came`, a folder of Link's own that holds what
    /// [`folder`] does. Another machine wrote it: anything that isn't what
    /// Link keeps of a harness refuses the move.
    pub(crate) fn read(came: &Path) -> anyhow::Result<Self> {
        let came = read(came)?;
        for (name, _) in &came {
            check_name(name)?;
        }
        Ok(Self(came))
    }

    /// Keeps them in the agent's own folder `own`, each over the one of its
    /// harness there, and all as left after any other there.
    pub(crate) fn put(self, own: &Path) -> anyhow::Result<()> {
        if self.0.is_empty() {
            return Ok(());
        }
        let here = read(own)?;
        let after = after(here.iter().filter(|(name, _)| !has(&self.0, name)));
        for (name, mut kept) in self.0 {
            kept.order = kept.order.saturating_add(after);
            write(own, &name, &kept)?;
        }
        crate::identity::documents(own, &crate::identity::remembered(own)?).map(|_| ())
    }
}

/// Puts back into the agent's own folder `own` what `left`, the one it left
/// here with, keeps of each harness `own` keeps nothing of, as left before
/// all of `own`'s: a move once didn't carry them. Cut short, the next goes
/// on with the rest.
pub(crate) fn back(left: &Path, own: &Path) -> anyhow::Result<()> {
    let here = read(own)?;
    let mut missing = read(left)?;
    missing.retain(|(name, _)| !has(&here, name));
    if missing.is_empty() {
        return Ok(());
    }
    // The latest first, both times: what's written stays after the rest.
    let after = after(&missing);
    for (name, mut kept) in here.into_iter().rev() {
        kept.order = kept.order.saturating_add(after);
        write(own, &name, &kept)?;
    }
    for (name, kept) in missing.into_iter().rev() {
        write(own, &name, &kept)?;
    }
    crate::identity::documents(own, &crate::identity::remembered(own)?).map(|_| ())
}

fn has(all: &[(String, Kept)], harness: &str) -> bool {
    all.iter().any(|(name, _)| name == harness)
}

/// The first order after every one of `all`.
fn after<'a>(all: impl IntoIterator<Item = &'a (String, Kept)>) -> u64 {
    let last = all.into_iter().map(|(_, kept)| kept.order).max();
    last.map_or(0, |last| last.saturating_add(1))
}

/// An error unless `harness` can be a harness's name.
fn check_name(harness: &str) -> anyhow::Result<()> {
    anyhow::ensure!(
        !harness.is_empty()
            && harness
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-'),
        "{harness:?} isn't a harness's name"
    );
    Ok(())
}

/// Keeps `state`, what harness `harness` exported as a switch left it,
/// in the agent's own folder `own`, over what it kept of it before: the
/// latest of every harness's. A kind `state` doesn't give (a harness
/// read while it wasn't running gives no sessions) keeps what was kept.
pub fn keep(own: &Path, harness: &str, state: &asp::State) -> anyhow::Result<()> {
    check_name(harness)?;
    let all = read(own)?;
    let order = all
        .iter()
        .map(|(_, kept)| kept.order)
        .max()
        .map_or(0, |o| o + 1);
    let (before, copies) = all
        .into_iter()
        .find(|(name, _)| name == harness)
        .map(|(_, kept)| (kept.state, kept.copies))
        .unwrap_or_default();
    let mut state = state.clone();
    if let Some(notes) = &mut state.memory {
        // A complete native memory export also reports files removed since
        // the previous export. Keep their identities as tombstones.
        for note in notes.iter_mut() {
            note.source.get_or_insert_with(|| harness.to_string());
        }
        for old in before.memory.iter().flatten() {
            let mut old = old.clone();
            old.source.get_or_insert_with(|| harness.to_string());
            if !notes
                .iter()
                .any(|note| note.source == old.source && note.path == old.path)
            {
                old.text.clear();
                old.deleted = true;
                notes.push(old);
            }
        }
    }
    let kept = Kept {
        order,
        state: asp::State {
            omissions: if state.sessions.is_some() {
                state.omissions
            } else {
                before.omissions
            },
            sessions: state.sessions.or(before.sessions),
            instructions: state.instructions.or(before.instructions),
            skills: state.skills.or(before.skills),
            tools: state.tools.or(before.tools),
            memory: state.memory.or(before.memory),
            settings: state.settings.or(before.settings),
            schedules: state.schedules.or(before.schedules),
        },
        copies,
    };
    write(own, harness, &kept)
}

fn write(own: &Path, harness: &str, kept: &Kept) -> anyhow::Result<()> {
    crate::layout::step_down(own, Path::new(layout::HARNESSES), Some(0o755))?
        .write_whole(
            OsStr::new(&format!("{harness}.json")),
            &link_files::saved::print_json(kept)?,
            0o600,
        )
        .within(format!("keeping {harness}'s state"))
}

/// Each harness's state the agent's own folder `own` keeps, by its name,
/// those a switch left earliest first. An unreadable snapshot refuses
/// capture, and so does a link: the agent writes the folder.
pub fn kept(own: &Path) -> anyhow::Result<Vec<(String, asp::State)>> {
    Ok(read(own)?
        .into_iter()
        .map(|(name, kept)| (name, kept.state))
        .collect())
}

fn read(own: &Path) -> anyhow::Result<Vec<(String, Kept)>> {
    let folder = match crate::layout::step_down(own, Path::new(layout::HARNESSES), None) {
        Ok(folder) => folder,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error.into()),
    };
    let mut all = Vec::new();
    for file in folder.names()? {
        let path = own.join(layout::HARNESSES).join(&file);
        if path.extension().is_none_or(|extension| extension != "json") {
            continue;
        }
        let name = path
            .file_stem()
            .and_then(|name| name.to_str())
            .within("a harness snapshot has an invalid name")?
            .to_string();
        let reading = || format!("reading retained harness state at {}", path.display());
        // As large as the conversations it holds.
        let mut bytes = Vec::new();
        folder
            .open_file(&file, libc::O_RDONLY, 0)
            .and_then(|mut file| file.read_to_end(&mut bytes))
            .within(reading())?;
        let kept: Kept = link_files::saved::parse_json(&bytes).within(reading())?;
        all.push((name, kept));
    }
    all.sort_by_key(|(_, kept)| kept.order);
    Ok(all)
}

/// A switch away from harness `harness`, which exported `state`: kept in
/// the agent's own folder `own`, who the agent became there brought into
/// it as `spec` names its files wherever it has none
/// ([`crate::identity::bring_out`]), and what it remembered there
/// written into its notes ([`crate::identity::remember_elsewhere`]).
pub fn left(spec: &Spec, own: &Path, harness: &str, state: &asp::State) -> anyhow::Result<Left> {
    keep(own, harness, state)?;
    let taken = crate::identity::bring_out(spec, own, state)?;
    let no_room = crate::identity::remember_elsewhere(own, crate::identity::notes_most(spec)?)?;
    Ok(Left { taken, no_room })
}

/// What a switch away brings into the agent's own folder.
#[derive(Debug, Default)]
pub struct Left {
    /// What came, as said (`its persona`, `skill summarize`).
    pub taken: Vec<String>,
    /// The folder where what the agent remembered elsewhere is whole,
    /// when its notes leave no room for any of it.
    pub no_room: Option<PathBuf>,
}

/// A switch away from harness `harness` of agent `agent`, whose
/// contract names a workspace in its home
/// ([`link_harness_contract::harness::traces::Workspace`]): the
/// owner's files there, what isn't the harness's own, copied into the
/// agent's files folder wherever it has none, where the next harness
/// works.
pub fn workspace_files(
    agent: &crate::settings::Settings,
    harness: &str,
) -> anyhow::Result<Brought> {
    let adapter = crate::adapter::Adapter::find(harness)?;
    let Some(workspace) = adapter.contract()?.workspace else {
        return Ok(Brought::default());
    };
    let files = agent.files();
    let granted = crate::sandbox_file::of(&agent.name)
        .write_dot_files(&agent.folder())
        .iter()
        .any(|named| crate::transfer::workspace_here(Path::new(named)) == files);
    brought(
        &agent.box_of(harness),
        &workspace.folder,
        &workspace.own,
        &files,
        granted,
    )
}

/// The agent's own notes, the `memory` folder of its files, copied into the
/// memory harness `harness` reads in its workspace: a move out to its own
/// install writes them there with the rest. One whose name that memory has
/// already, holding something else, comes in beside it under a name of its
/// own, as when both wrote a note on the same day. Empty for a harness that
/// works in the files folder, or keeps no notes.
pub fn notes_into_workspace(
    agent: &crate::settings::Settings,
    harness: &str,
) -> anyhow::Result<Notes> {
    let adapter = crate::adapter::Adapter::find(harness)?;
    let Some(workspace) = adapter.contract()?.workspace else {
        return Ok(Notes::default());
    };
    let files = agent.files();
    if !files.join(NOTES).is_dir() {
        return Ok(Notes::default());
    }
    let into = Path::new(&workspace.folder).join(NOTES);
    let held = agent.box_of(harness);
    // Made a folder at a time, a link on the way refused: the harness writes
    // its home.
    crate::layout::step_down(&held, &into, Some(0o700))?;
    let came = brought(&files, NOTES, &[], &held.join(&into), false)?;
    let mut notes = Notes {
        beside: Vec::new(),
        stayed: came.stayed,
    };
    // Every note not there as it is here, whichever of the two is newer.
    let mut left = Vec::new();
    missing_from(&files.join(NOTES), &held.join(&into), &mut left)?;
    for at in left {
        // One already said to stay, with why, isn't said twice.
        if notes.stayed.iter().any(|(stays, _)| at.starts_with(stays)) {
            continue;
        }
        // Only here in a folder that's in both: what your own tools run is
        // held back as one that's only here is.
        let theirs = |under: &Path| {
            let top = under.iter().next();
            top.is_some_and(|top| run_outside(&top.to_string_lossy()))
        };
        if at.strip_prefix(files.join(NOTES)).is_ok_and(theirs) {
            let why = "your own tools run it, outside the agent's sandbox";
            notes.stayed.push((at, anyhow::anyhow!(why)));
            continue;
        }
        match note_beside(&files, &at, &held, &into) {
            // Under its own name, all of it there: nothing to say.
            Ok(name) if at.file_name() == Some(OsStr::new(&name)) => {}
            Ok(name) => notes.beside.push((at, name)),
            Err(err) => notes.stayed.push((at, err)),
        }
    }
    Ok(notes)
}

/// The note at `at`, in the notes of `files`, copied into `into` of harness
/// home `held`, under its own name or the first of its own that's free
/// there: that name. One there already that holds all of it is that one, and
/// one it goes on from, as an earlier move's copy of a note added to since,
/// is written over by it, all of its lines among the note's.
fn note_beside(files: &Path, at: &Path, held: &Path, into: &Path) -> anyhow::Result<String> {
    let under = (at.strip_prefix(files.join(NOTES))).within("a note is in the notes' folder")?;
    // not an error: a note at the top has no folder of its own
    let folder = under.parent().unwrap_or(Path::new(""));
    let name = under.file_name().within("a note has a name")?;
    let from = crate::layout::step_down(files, &Path::new(NOTES).join(folder), None)?;
    let to = crate::layout::step_down(held, &into.join(folder), Some(0o700))?;
    let named = Path::new(name);
    let stem = (named.file_stem()).map_or("note".into(), |stem| stem.to_string_lossy());
    let end =
        (named.extension()).map_or(String::new(), |end| format!(".{}", end.to_string_lossy()));
    let mut count = 0;
    loop {
        let own = match count {
            0 => name.to_os_string(),
            1 => format!("{stem}-from-link{end}").into(),
            more => format!("{stem}-from-link-{more}{end}").into(),
        };
        let said = || format!("reading {}", own.to_string_lossy());
        let goes = match to.stat(&own) {
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => true,
            Err(err) => return Err(err).within(said()),
            Ok(stat) if stat.kind == link_files::nofollow::Kind::File => {
                let note = from.open_file(name, libc::O_RDONLY, 0)?;
                let there = to.open_file(&own, libc::O_RDONLY, 0).within(said())?;
                match compared(note, there).within(said())? {
                    There::Held => return Ok(own.to_string_lossy().into_owned()),
                    There::GoesOn => true,
                    There::Another => false,
                }
            }
            Ok(_) => false,
        };
        if goes {
            let mut note = from.open_file(name, libc::O_RDONLY, 0)?;
            to.copy_whole(&own, &mut note, 0o600)?;
            return Ok(own.to_string_lossy().into_owned());
        }
        count += 1;
    }
}

/// How a note is to a file there already.
#[derive(Debug, PartialEq, Eq)]
enum There {
    /// It starts with every line of the note.
    Held,
    /// The note starts with every line of it, and goes on.
    GoesOn,
    /// Each holds what the other doesn't.
    Another,
}

/// How `note` is to `there`, neither held whole in memory.
fn compared(note: impl Read, there: impl Read) -> std::io::Result<There> {
    use std::io::BufRead;
    let (mut note, mut there) = (
        std::io::BufReader::new(note),
        std::io::BufReader::new(there),
    );
    // Whether what's the same so far ends with a line: one cut inside a line
    // is another line, as `call 555` is to `call 5551`.
    let mut lines = true;
    loop {
        let (ours, theirs) = (note.fill_buf()?, there.fill_buf()?);
        let ends = |rest: &[u8]| lines || rest.starts_with(b"\n") || rest.starts_with(b"\r\n");
        match (ours.is_empty(), theirs.is_empty()) {
            (true, true) => return Ok(There::Held),
            (true, false) if ends(theirs) => return Ok(There::Held),
            (false, true) if ends(ours) => return Ok(There::GoesOn),
            (true, false) | (false, true) => return Ok(There::Another),
            (false, false) => {}
        }
        let both = ours.len().min(theirs.len());
        if ours[..both] != theirs[..both] {
            return Ok(There::Another);
        }
        lines = ours[..both].ends_with(b"\n");
        note.consume(both);
        there.consume(both);
    }
}

/// What came of an agent's notes on a move out ([`notes_into_workspace`]).
#[derive(Debug, Default)]
pub struct Notes {
    /// Each that came in beside another of its name, and the name it has.
    pub beside: Vec<(PathBuf, String)>,
    /// Those that didn't come, where each still is, and why.
    pub stayed: Vec<(PathBuf, anyhow::Error)>,
}

/// Adds to `left` each file under `from` that `into` doesn't hold all of. A
/// link is no note, on either side.
fn missing_from(from: &Path, into: &Path, left: &mut Vec<PathBuf>) -> anyhow::Result<()> {
    for entry in std::fs::read_dir(from).within(format!("reading {}", from.display()))? {
        let entry = entry.within(format!("reading {}", from.display()))?;
        let (at, to) = (entry.path(), into.join(entry.file_name()));
        let kind = entry
            .file_type()
            .within(format!("reading {}", at.display()))?;
        if kind.is_dir() {
            missing_from(&at, &to, left)?;
        } else if kind.is_file() {
            let open = |path: &Path| {
                std::fs::File::open(path).within(format!("reading {}", path.display()))
            };
            let same = to.symlink_metadata().is_ok_and(|m| m.is_file())
                && compared(open(&at)?, open(&to)?).within(format!("reading {}", at.display()))?
                    == There::Held;
            if !same {
                left.push(at);
            }
        }
    }
    Ok(())
}

/// The folder of an agent's notes, in its files and in a workspace.
const NOTES: &str = "memory";

/// What came of a folder copied entry by entry ([`workspace_files`],
/// [`crate::moved::home_back`]).
#[derive(Debug, Default)]
pub struct Brought {
    /// The files and folders that came, by name.
    pub came: Vec<String>,
    /// Those that didn't, where each still is, and why.
    pub stayed: Vec<(PathBuf, anyhow::Error)>,
    /// Each file that's in both, and newer and otherwise where it comes
    /// from; or only there, in a folder that's in both. A folder of
    /// [`run_outside`] is named alone, for all it holds.
    pub newer: Vec<PathBuf>,
}

/// What starts the name of the folder each file and folder is copied
/// into, in the folder it comes to, before it takes its name there: what
/// follows is made anew for each copy, so the agent, which may write there,
/// can't have anything in its way.
const ARRIVING: &str = "lnk-tmp-workspace";

/// Whether `name` is one of Link's own copies': [`ARRIVING`], alone or
/// with what a copy made of it.
fn arriving(name: &OsStr) -> bool {
    let name = name.to_string_lossy();
    name.strip_prefix(ARRIVING).is_some_and(|made| {
        made.is_empty()
            || made.strip_prefix('-').is_some_and(|token| {
                token.len() == 32 && token.bytes().all(|b| b.is_ascii_hexdigit())
            })
    })
}

/// Each file and folder of `folder`, in harness home `home`, but those
/// named `own`, copied into `to` wherever it has none. The harness writes
/// its home, so each folder on the way is opened from the one holding it,
/// a link there refused, and links in it are left out. What your own tools
/// run from the top of a folder, outside any sandbox ([`run_outside`]),
/// stays, and is said, unless the agent may write it in `to` (`granted`).
fn brought(
    home: &Path,
    folder: &str,
    own: &[String],
    to: &Path,
    granted: bool,
) -> anyhow::Result<Brought> {
    let missing = |err: &std::io::Error| err.kind() == std::io::ErrorKind::NotFound;
    let from = match crate::layout::step_down(home, Path::new(folder), None) {
        Ok(from) => from,
        Err(err) if missing(&err) => return Ok(Brought::default()),
        Err(err) => return Err(err.into()),
    };
    let at = home.join(folder);
    std::fs::create_dir_all(to).within(format!("creating {}", to.display()))?;
    let into = Dir::open(to).within(format!("opening {}", to.display()))?;
    let (mut coming, mut stayed, mut newer) = (Vec::new(), Vec::new(), Vec::new());
    for name in from.names().within(format!("reading {}", at.display()))? {
        if own.iter().any(|own| name == own.as_str()) {
            continue;
        }
        match into.stat(&name) {
            Ok(_) if !arriving(&name) => {
                let mut here = Vec::new();
                match differing((&from, &at), &into, &name, 0, &mut here) {
                    Ok(()) if here.is_empty() => {}
                    Ok(()) if run_outside(&name.to_string_lossy()) => newer.push(at.join(&name)),
                    Ok(()) => newer.append(&mut here),
                    Err(err) => stayed.push((at.join(&name), err)),
                }
                continue;
            }
            Ok(_) => {}
            Err(err) if missing(&err) => {}
            Err(err) => return Err(err).within(format!("reading {}", to.join(&name).display())),
        }
        match !granted && run_outside(&name.to_string_lossy()) {
            true => stayed.push((
                at.join(&name),
                anyhow::anyhow!("your own tools run it, outside the agent's sandbox"),
            )),
            false => coming.push(name),
        }
    }
    let mut brought = bring((&from, &at), coming, (&into, to), Links::LeaveOut)?;
    brought.stayed.extend(stayed);
    newer.sort();
    brought.newer = newer;
    Ok(brought)
}

/// Adds to `found` each file at `name` of the open folder `from`, at its
/// path, that `into` holds an older, other version of, or none of in a
/// folder both have. A link, a pipe or a folder in a file's place in either
/// is no version of a file, and is passed over; so is what's `deep` past
/// where a copy goes.
fn differing(
    (from, at): (&Dir, &Path),
    into: &Dir,
    name: &OsStr,
    deep: usize,
    found: &mut Vec<PathBuf>,
) -> anyhow::Result<()> {
    use link_files::nofollow::Kind;
    let path = at.join(name);
    let reading = || format!("reading {}", path.display());
    let there = from.stat(name).within(reading())?;
    let here = match into.stat(name) {
        Ok(here) => Some(here),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => None,
        Err(err) => return Err(err.into()),
    };
    match (there.kind, here.map(|here| (here.kind, here))) {
        (Kind::File | Kind::Folder, None) => found.push(path),
        (Kind::File, Some((Kind::File, here))) => {
            let newer = there.modified_ns > here.modified_ns;
            if newer
                && (there.size != here.size
                    || !same(
                        from.open_file(name, libc::O_RDONLY, 0).within(reading())?,
                        into.open_file(name, libc::O_RDONLY, 0)?,
                    )
                    .within(reading())?)
            {
                found.push(path);
            }
        }
        (Kind::Folder, Some((Kind::Folder, _))) if deep < link_files::nofollow::DEEPEST => {
            let (from, into) = (from.folder(name).within(reading())?, into.folder(name)?);
            for name in from.names().within(reading())? {
                differing((&from, &path), &into, &name, deep + 1, found)?;
            }
        }
        _ => {}
    }
    Ok(())
}

/// Whether two files hold the same bytes.
fn same(one: std::fs::File, other: std::fs::File) -> std::io::Result<bool> {
    use std::io::BufRead;
    let (mut one, mut other) = (std::io::BufReader::new(one), std::io::BufReader::new(other));
    loop {
        let (a, b) = (one.fill_buf()?, other.fill_buf()?);
        let read = a.len().min(b.len());
        if read == 0 {
            return Ok(a.len() == b.len());
        }
        if a[..read] != b[..read] {
            return Ok(false);
        }
        one.consume(read);
        other.consume(read);
    }
}

/// `names` of the open folder `from`, at its path, copied into the open
/// folder `into`, at its own, links as `links` says. Each is copied beside
/// its place and renamed there whole, replacing nothing: one that can't be
/// stays, and is said, and the rest come. One copy at a time into a
/// folder, another waited for, by a lock the agent can't hold
/// ([`link_files::lock_of_folder`]).
pub(crate) fn bring(
    from: (&Dir, &Path),
    names: Vec<OsString>,
    into: (&Dir, &Path),
    links: Links,
) -> anyhow::Result<Brought> {
    let ((from, at), (into, to)) = (from, into);
    let mut brought = Brought::default();
    if names.is_empty() {
        return Ok(brought);
    }
    let _copying = link_files::lock_of_folder(to, crate::constants::WAITS_UNSAID, || {
        link_format::aside(link_format::Note(link_format::sentence!(
            "Waiting for another copy into {} to finish.",
            link_format::Path::new(to)
        )))
    })?;
    // What copies cut short left: one that can't go is said, and is in
    // nothing's way.
    for name in into.names().within(format!("reading {}", to.display()))? {
        if arriving(&name) {
            link_format::aside_unless_missing(&to.join(&name), into.remove_all(&name));
        }
    }
    let arrives = Beside::cleared(into, format!("{ARRIVING}-{}", link_files::random_token()?));
    let whole = into
        .create_new_folder(&arrives.1, 0o700)
        .within(format!("making a folder in {}", to.display()))?;
    for name in names {
        let come = || -> anyhow::Result<bool> {
            anyhow::ensure!(
                !arriving(&name),
                "Link's own copies go through folders of its name: rename it"
            );
            from.copy_into(
                &whole,
                &Copying {
                    skip: &|path| path.components().count() == 1 && path.as_os_str() != name,
                    links,
                    limit: None,
                    private: false,
                },
            )?;
            match whole.rename_new_to(&name, into, &name) {
                Ok(()) => Ok(true),
                Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => {
                    anyhow::bail!("{} is there already", to.join(&name).display())
                }
                // A link or a pipe, left out.
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(false),
                Err(err) => Err(err).within(format!("writing {}", to.join(&name).display())),
            }
        };
        match come() {
            Ok(true) => brought.came.push(name.to_string_lossy().into_owned()),
            Ok(false) => {}
            Err(err) => brought.stayed.push((at.join(&name), err)),
        }
    }
    Ok(brought)
}

/// The conversations harness `to` doesn't hold as they stand: each
/// thread's latest version that isn't the start of one `to` kept when
/// it last left, or of a later version elsewhere; the latest keeping its
/// thread, any that went another way named `<thread>~<harness>`. Each is
/// limited to the tools every version of its thread that names some
/// allows, and of the thread it's a copy of, since a harness that keeps
/// no such limit drops it.
pub fn elsewhere(own: &Path, to: &str) -> anyhow::Result<asp::State> {
    let all = read(own)?;
    let mut theirs: BTreeMap<String, Vec<Vec<SessionUpdate>>> = BTreeMap::new();
    for (_, kept) in all.iter().filter(|(name, _)| name == to) {
        for session in kept.state.sessions.iter().flatten() {
            theirs
                .entry(session.session_id.0.to_string())
                .or_default()
                .push(session.updates.clone());
        }
    }
    let mut threads: BTreeMap<String, Vec<Version>> = BTreeMap::new();
    for (name, kept) in all.iter().filter(|(name, _)| name != to) {
        for session in kept.state.sessions.iter().flatten() {
            threads
                .entry(session.session_id.0.to_string())
                .or_default()
                .push((name, session, session.updates.clone()));
        }
    }
    let limits = Limits::of(&all);
    let mut sessions = Vec::new();
    for (thread, versions) in threads {
        // A version later ones went on from, or `to` holds, is theirs.
        let standing: Vec<_> = versions
            .iter()
            .enumerate()
            .filter(|(i, (_, _, messages))| {
                let went_on = versions.iter().enumerate().any(|(j, (_, _, later))| {
                    j != *i && starts(messages, later) && (messages != later || j > *i)
                });
                !went_on
                    && !theirs
                        .get(&thread)
                        .is_some_and(|held| held.iter().any(|updates| starts(messages, updates)))
            })
            .map(|(_, version)| version)
            .collect();
        let last = standing.len().saturating_sub(1);
        for (i, (name, session, _)) in standing.into_iter().enumerate() {
            let id = match i == last {
                true => thread.clone(),
                false => format!("{thread}~{name}"),
            };
            sessions.push(Session {
                evidence: None,
                session_id: id.into(),
                harness: Some(name.to_string()),
                tools: limits.on(&thread),
                ..(*session).clone()
            });
        }
    }
    let omissions = all
        .iter()
        .filter(|(name, _)| name != to)
        .flat_map(|(_, kept)| kept.state.omissions.clone())
        .collect();
    Ok(asp::State {
        sessions: Some(sessions),
        omissions,
        ..asp::State::default()
    })
}

/// The tools each conversation is limited to, as any harness's version of
/// it says, and which conversation each copy is of.
struct Limits<'a> {
    said: BTreeMap<&'a str, Vec<String>>,
    copies: BTreeMap<&'a str, &'a str>,
    harnesses: Vec<&'a str>,
}

impl<'a> Limits<'a> {
    fn of(all: &'a [(String, Kept)]) -> Self {
        let mut said: BTreeMap<&str, Vec<String>> = BTreeMap::new();
        let sessions = all.iter().flat_map(|(_, kept)| &kept.state.sessions);
        for session in sessions.flatten() {
            let Some(tools) = &session.tools else {
                continue;
            };
            said.entry(&session.session_id.0)
                .and_modify(|limit| limit.retain(|tool| tools.contains(tool)))
                .or_insert_with(|| tools.clone());
        }
        let copies = all.iter().flat_map(|(_, kept)| &kept.copies);
        Self {
            said,
            copies: copies
                .map(|(copy, of)| (copy.as_str(), of.as_str()))
                .collect(),
            harnesses: all.iter().map(|(name, _)| name.as_str()).collect(),
        }
    }

    /// What `thread` is limited to: what's said of it and of each
    /// conversation it's a copy of, however many copies on.
    fn on(&self, thread: &str) -> Option<Vec<String>> {
        let mut limit = self.said.get(thread).cloned();
        let mut of = thread;
        // A name leads to a shorter one, or through one of the copies
        // kept, each once.
        for _ in 0..=self.copies.len() + thread.len() {
            of = match (self.copies.get(of), of.rsplit_once('~')) {
                (Some(thread), _) => thread,
                (None, Some((thread, from))) if self.harnesses.contains(&from) => thread,
                _ => break,
            };
            match (&mut limit, self.said.get(of)) {
                (Some(limit), Some(said)) => limit.retain(|tool| said.contains(tool)),
                (None, said) => limit = said.cloned(),
                (Some(_), None) => {}
            }
        }
        limit
    }
}

/// Keeps which conversation each of `named` ([`beside`]) copies, in the
/// agent's own folder `own`, wherever its new name doesn't say: called
/// before a harness takes them in, so a copy is never without the limit
/// on its conversation's tools.
pub fn named_beside(own: &Path, named: &[(String, String, String)]) -> anyhow::Result<()> {
    let unsaid =
        |(thread, copy, from): &&(String, String, String)| *copy != format!("{thread}~{from}");
    for (harness, mut kept) in read(own)? {
        let before = kept.copies.len();
        let its = named
            .iter()
            .filter(unsaid)
            .filter(|(_, _, from)| *from == harness);
        let its = its.map(|(thread, copy, _)| (copy.clone(), thread.clone()));
        kept.copies.extend(its);
        if kept.copies.len() > before {
            write(own, &harness, &kept)?;
        }
    }
    Ok(())
}

/// The names a harness may hold one of `coming`'s conversations under: its
/// thread's, and that of the copy beside it ([`beside`]).
pub fn names(coming: &asp::State) -> std::collections::BTreeSet<String> {
    let sessions = coming.sessions.iter().flatten();
    let both = sessions.flat_map(|session| {
        let thread = session.session_id.0.to_string();
        let copy = (session.harness.as_ref()).map(|from| format!("{thread}~{from}"));
        [Some(thread), copy]
    });
    both.flatten().collect()
}

/// Each session of `coming` for a thread `held` has a version of, that
/// doesn't go on from its complete portable prefix, named `<thread>~<harness>` for the harness it
/// came from, so the destination's own keeps the thread: both kept,
/// neither merged. Each so named, as (thread, its new name, harness).
pub fn beside(held: &asp::State, coming: &mut asp::State) -> Vec<(String, String, String)> {
    let held: BTreeMap<String, Vec<SessionUpdate>> = held
        .sessions
        .iter()
        .flatten()
        .map(|session| (session.session_id.0.to_string(), session.updates.clone()))
        .collect();
    let mut named = Vec::new();
    for session in coming.sessions.iter_mut().flatten() {
        let thread = session.session_id.0.to_string();
        let (Some(own), Some(from)) = (held.get(&thread), session.harness.clone()) else {
            continue;
        };
        let goes_on = session.updates.starts_with(own);
        if !goes_on {
            let mut copy = format!("{thread}~{from}");
            if copy.len() > 128
                || held.get(&copy).is_some_and(|old| {
                    !session.updates.starts_with(old) && !old.starts_with(&session.updates)
                })
            {
                copy = branch(&thread, &from, &session.updates);
            }
            session.session_id = copy.clone().into();
            named.push((thread, copy, from));
        }
    }
    named
}

/// The name of `thread`'s version from harness `from`, holding
/// `updates`, where `<thread>~<harness>` won't do: the same for the same
/// version, another for another.
fn branch(thread: &str, from: &str, updates: &[SessionUpdate]) -> String {
    let bytes = serde_json::to_vec(&(thread, from, updates)).expect("portable session updates");
    format!("branch:{}", link_digest::sha256(&bytes))
}

/// One harness's version of a thread's conversation: whose, the
/// session, and its messages.
type Version<'a> = (&'a str, &'a Session, Vec<SessionUpdate>);

/// Whether `messages` is where `other` starts, or all of it.
fn starts(messages: &[SessionUpdate], other: &[SessionUpdate]) -> bool {
    messages.len() <= other.len() && other[..messages.len()] == *messages
}

#[cfg(test)]
mod tests;
