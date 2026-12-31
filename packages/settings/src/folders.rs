//! Where Link keeps things: the Link folder, `~/Link` unless this machine's
//! map names another place, is the owner's: their agents, teams and files.
//! `~/.lnk` is this machine's: `lnk` and its modules, its settings and
//! identity, journals, caches. Where each location is on this machine is
//! the map's (`link_files::layout::map`), pinned from `layout.toml`'s
//! defaults; this module finds the Link folder through it, marks it, and
//! keeps the settings that travel with it.

use anyhow::anyhow;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use link_format::WithinExt;
use serde::{Deserialize, Serialize};

use link_files::layout::map::{self, Entry};

/// The shared Home and Hidden roots.
pub use link_files::layout::Root as Folder;

mod moves;
mod rewriting;
pub use moves::{Moving, follow, moving, unmoved};
pub use rewriting::{is_database, rewrite_arrived, rewrite_paths, rewrite_texts, rewrite_tree};

/// `text` with each path in folder `was`, whole (`/a/b` in `/a/b/c`, not
/// in `/a/bc`), in folder `now` instead. A path in `now` already stays,
/// though `now` is in `was`, so doing it again changes nothing.
pub fn replace_paths(text: &str, was: &str, now: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find(was) {
        let after = &rest[at + was.len()..];
        let whole = after
            .chars()
            .next()
            .is_none_or(|c| !c.is_alphanumeric() && c != '-' && c != '_' && c != '.');
        out.push_str(&rest[..at]);
        if whole && now.starts_with(was) && rest[at..].starts_with(now) {
            out.push_str(now);
            rest = &rest[at + now.len()..];
            continue;
        }
        out.push_str(if whole { now } else { was });
        rest = after;
    }
    out.push_str(rest);
    out
}

/// `text` with each absolute path ending in `tail`, whole, as `now`.
fn replace_arrived(text: &str, tail: &str, now: &str) -> String {
    // What ends a path written in settings or state: a quote, a space,
    // a separator of the format around it.
    let ends = |c: char| {
        c.is_whitespace()
            || matches!(
                c,
                '"' | '\'' | '=' | ',' | ';' | '(' | ')' | '[' | ']' | '{' | '}' | '<' | '>' | '`'
            )
    };
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find(tail) {
        let after = &rest[at + tail.len()..];
        let whole = after
            .chars()
            .next()
            .is_none_or(|c| !c.is_alphanumeric() && c != '-' && c != '_' && c != '.');
        let before = &rest[..at];
        let start = before.rfind(ends).map_or(0, |i| i + 1);
        let prefix = &before[start..];
        if whole && prefix.starts_with('/') {
            out.push_str(&before[..start]);
            out.push_str(now);
        } else {
            out.push_str(before);
            out.push_str(tail);
        }
        rest = after;
    }
    out.push_str(rest);
    out
}

/// `path` with the home folder as `~`, as Link says a path.
pub fn tilde(path: &Path) -> String {
    match link_files::try_home_dir()
        .ok()
        .and_then(|home| path.strip_prefix(home).ok().map(Path::to_path_buf))
    {
        Some(rest) if rest.as_os_str().is_empty() => "~".into(),
        Some(rest) => format!("~/{}", rest.display()),
        None => path.display().to_string(),
    }
}

use link_files::layout::{Hidden, Home, LAYOUT, Marker};

pub use link_files::{INSTALLATION_DIR_VAR, installation_dir, try_installation_dir};

/// The Link folder: `~/Link`, or where this machine's settings say it
/// went. It stops where that can't be told: code that can take the error
/// uses [`try_link_dir`] instead.
pub fn link_dir() -> PathBuf {
    Folder::Home.path()
}

/// [`link_dir`], or an error when it can't be an absolute path or the
/// settings naming it can't be read.
pub fn try_link_dir() -> anyhow::Result<PathBuf> {
    link_dir_in(&link_files::try_home_dir()?, &try_installation_dir()?)
}

/// The Link folder of home folder `home`, as installation folder `machine`
/// names it.
fn link_dir_in(home: &Path, machine: &Path) -> anyhow::Result<PathBuf> {
    link_files::layout::link_in(home, machine)
}

/// The Home locator in Hidden and the preferences kept with Home.
#[derive(Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Settings {
    /// The ID of the Link folder this machine uses, from its marker.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// Each module added from outside Link, by name: where it comes from
    /// and the key its releases must be signed with.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub modules: BTreeMap<String, ModuleSource>,
    /// Programs in `lnk`'s folder that are neither Link's nor added from
    /// outside, which `lnk upgrade` has said once how to keep updated.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub noted: Vec<String>,
    /// Each move of a location that some of agents' files still have to
    /// follow, in the order they were made ([`follow`]).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub moving: Vec<Moving>,
    /// How output looks: `[output]`, each key also a variable
    /// (`LNK_OUTPUT_COLOR`).
    #[serde(default, skip_serializing_if = "is_default")]
    pub output: link_format::look::Settings,
    /// Link's labels on other people's text, where changed: `[labels]`,
    /// copied beside the programs for sandboxed runs to read.
    #[serde(default, skip_serializing_if = "is_default")]
    pub labels: link_untrusted::Labels,
}

fn is_default<T: Default + PartialEq>(value: &T) -> bool {
    *value == T::default()
}

/// Where a module from outside Link comes from, and the key its releases
/// must be signed with.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModuleSource {
    /// Its repository: `https://github.com/<owner>/<repo>`.
    pub source: String,
    /// The signer pinned on the first `add`: `ssh-ed25519 <base64>`.
    pub signer: String,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct MachineSettings {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    id: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    noted: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    moving: Vec<Moving>,
}

link_files::specification!(MachineSettings, include_str!("folders/machine.schema.toml"));
link_files::specification!(Preferences, include_str!("folders/preferences.schema.toml"));

/// The machine's settings, which an upgrade converts.
pub fn saved_machine() -> link_files::upgrade::Saved {
    link_files::upgrade::Saved::of::<MachineSettings>()
}

/// A person's settings, which an upgrade converts.
pub fn saved_settings() -> link_files::upgrade::Saved {
    link_files::upgrade::Saved::of::<Preferences>()
}

#[derive(Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Preferences {
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    modules: BTreeMap<String, ModuleSource>,
    #[serde(default, skip_serializing_if = "is_default")]
    output: link_format::look::Settings,
    #[serde(default, skip_serializing_if = "is_default")]
    labels: link_untrusted::Labels,
}

impl Settings {
    pub fn load() -> anyhow::Result<Self> {
        Self::load_in(&link_files::try_home_dir()?, &try_installation_dir()?)
    }

    /// Writes them whole.
    pub fn save(&self) -> anyhow::Result<()> {
        self.save_in(&link_files::try_home_dir()?, &try_installation_dir()?)
    }

    /// Every file [`Settings::save`] may write: the machine's settings,
    /// yours, and the map it pins.
    pub fn files() -> anyhow::Result<Vec<PathBuf>> {
        let (home, machine) = (link_files::try_home_dir()?, try_installation_dir()?);
        Ok(vec![
            Self::path_in(&machine)?,
            Home::Settings.try_at(&link_dir_in(&home, &machine)?)?,
            Hidden::Map.at_default(&machine),
        ])
    }

    fn path_in(machine: &Path) -> anyhow::Result<PathBuf> {
        Hidden::Settings.try_at(machine)
    }

    fn load_at(machine: &Path, dir: &Path) -> anyhow::Result<Self> {
        fn read<T: link_files::schema::Specification + Default>(path: &Path) -> anyhow::Result<T> {
            link_files::saved::read(path)
        }
        let machine: MachineSettings = read(&Self::path_in(machine)?)?;
        let preferences: Preferences = read(&Home::Settings.try_at(dir)?)?;
        Ok(Self {
            id: machine.id,
            noted: machine.noted,
            moving: machine.moving,
            modules: preferences.modules,
            output: preferences.output,
            labels: preferences.labels,
        })
    }

    fn load_in(user_home: &Path, machine: &Path) -> anyhow::Result<Self> {
        Self::load_at(machine, &link_dir_in(user_home, machine)?)
    }

    /// What of these settings is this machine's own.
    fn of_machine(&self) -> MachineSettings {
        MachineSettings {
            id: self.id.clone(),
            noted: self.noted.clone(),
            moving: self.moving.clone(),
        }
    }

    /// An error where this machine's settings would be too long to read,
    /// which would stop every command.
    fn check_length(&self, machine: &Path) -> anyhow::Result<()> {
        link_files::settings::check_length(
            &link_files::saved::print(&self.of_machine())?,
            &Self::path_in(machine)?,
        )
    }

    fn save_in(&self, user_home: &Path, machine: &Path) -> anyhow::Result<()> {
        // Checked before anything is written.
        self.check_length(machine)?;
        let machine_settings = self.of_machine();
        map::pin(user_home, machine)?;
        let dir = link_dir_in(user_home, machine)?;
        let preferences = Preferences {
            modules: self.modules.clone(),
            output: self.output,
            labels: self.labels.clone(),
        };
        let path = Home::Settings.try_at(&dir)?;
        if preferences != Preferences::default() || path.exists() {
            link_files::saved::write(&path, &preferences)?;
        }
        link_files::saved::write(&Self::path_in(machine)?, &machine_settings)
            .within(format!("writing {}", Self::path_in(machine)?.display()))
    }
}

/// Where the Link folder stands on this machine.
#[derive(Debug, PartialEq, Eq)]
pub enum Found {
    /// It's where the settings say, marked as theirs (or nothing was
    /// recorded yet, and it's there or not made yet).
    Here(PathBuf),
    /// The settings record a Link folder that isn't at its place: moved,
    /// renamed or deleted. Link asks where it went, never searching.
    Lost(PathBuf),
}

/// Inspect the Link folder without creating its marker or machine records.
pub fn inspect() -> anyhow::Result<Found> {
    inspect_in(&link_files::try_home_dir()?, &try_installation_dir()?)
}

fn inspect_in(home: &Path, machine: &Path) -> anyhow::Result<Found> {
    let settings = Settings::load_in(home, machine)?;
    let dir = link_dir_in(home, machine)?;
    Ok(match judge(&dir, settings.id.as_deref())? {
        Judged::Lost => Found::Lost(dir),
        Judged::Ours | Judged::Fresh | Judged::Unmarked(_) => Found::Here(dir),
    })
}

/// What folder `dir` is to a machine that remembers the Link folder `known`.
enum Judged {
    /// Marked with the ID this machine remembers.
    Ours,
    /// Empty, or holding only an empty Safe: nothing of anyone's, so it's
    /// marked as the Link folder when needed, with no question.
    Fresh,
    /// Remembered by no ID yet: marked with this ID, or none.
    Unmarked(Option<String>),
    /// Missing, or holding what isn't the remembered folder's: Link asks
    /// where it went, never searching.
    Lost,
}

/// Judges `dir` against the remembered ID `known`. A marker Link can't
/// read is that error, never a folder that moved.
fn judge(dir: &Path, known: Option<&str>) -> anyhow::Result<Judged> {
    let marker = link_files::layout::read_marker(dir)
        .within(format!("reading {}'s marker", dir.display()))?
        .map(|marker| marker.id);
    Ok(match (known, marker) {
        (None, marker) => Judged::Unmarked(marker),
        (Some(known), Some(id)) if id == known => Judged::Ours,
        (Some(_), None) if dir.is_dir() && fresh(dir)? => Judged::Fresh,
        (Some(_), _) => Judged::Lost,
    })
}

/// Need the Link folder for state or a run: create and protect it, then
/// remember its identity. A moved folder must be selected first.
pub fn need() -> anyhow::Result<PathBuf> {
    need_in(&link_files::try_home_dir()?, &try_installation_dir()?)
}

pub(super) fn need_in(home: &Path, machine: &Path) -> anyhow::Result<PathBuf> {
    let dir = match inspect_in(home, machine)? {
        Found::Here(dir) => dir,
        Found::Lost(dir) => {
            return Err(link_format::refused(anyhow!(
                "the Link folder is missing at {}: use lnk location set link <path>",
                dir.display()
            )));
        }
    };
    link_files::create_private_dir(&dir)?;
    map::pin(home, machine)?;
    link_files::layout::prepare_at(machine, &dir)?;
    match find_in(home, machine)? {
        Found::Here(dir) => Ok(dir),
        Found::Lost(dir) => {
            anyhow::bail!("the Link folder moved while preparing {}", dir.display())
        }
    }
}

/// Find and remember a needed Link folder's identity on this machine.
pub fn find() -> anyhow::Result<Found> {
    find_in(&link_files::try_home_dir()?, &try_installation_dir()?)
}

fn find_in(home: &Path, machine: &Path) -> anyhow::Result<Found> {
    let mut settings = Settings::load_in(home, machine)?;
    let dir = link_dir_in(home, machine)?;
    let id = match judge(&dir, settings.id.as_deref())? {
        Judged::Ours => return Ok(Found::Here(dir)),
        Judged::Lost => return Ok(Found::Lost(dir)),
        Judged::Unmarked(None) if !dir.is_dir() => return Ok(Found::Here(dir)),
        Judged::Unmarked(Some(id)) => id,
        Judged::Fresh | Judged::Unmarked(None) => mark(&dir)?,
    };
    settings.id = Some(id);
    settings.save_in(home, machine)?;
    Ok(Found::Here(dir))
}

/// Marks folder `dir` as a Link folder, returning its ID: a new one, or
/// the one already there. The first marker stays: several `lnk`
/// commands start at once on a fresh machine (an agent's start runs
/// its sandbox's), and each marking with an ID of its own would leave
/// the marker naming one and the settings another, a folder lost. A
/// marker is published atomically under the same settings lock used by
/// every first-use caller, so readers never see a partially written marker
/// or a temporary second hard link to it.
fn mark(dir: &Path) -> anyhow::Result<String> {
    let path = Home::Marker.try_at(dir)?;
    let lock = link_files::settings::lock(&path)?;
    if let Some(marker) = link_files::layout::read_marker(dir)? {
        return Ok(marker.id);
    }
    let id = link_files::random_token()?;
    lock.write(&Marker { id: id.clone() })
        .within(format!("marking {} as a Link folder", dir.display()))?;
    Ok(id)
}

/// Points this machine at the Link folder now at `dir`, which must be in
/// the home folder: a person naming a folder makes it theirs, so one
/// with no marker is marked.
pub fn point_at(dir: &Path) -> anyhow::Result<PathBuf> {
    point_in(&link_files::try_home_dir()?, &try_installation_dir()?, dir)
}

/// A place the Link folder can't be at: it stays in the home folder.
#[derive(Debug)]
pub struct OutsideHome(PathBuf);

impl std::fmt::Display for OutsideHome {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} isn't in your home folder", self.0.display())
    }
}

impl std::error::Error for OutsideHome {}

/// [`OutsideHome`] where `dir`, its links followed, isn't in the home
/// folder.
fn in_home(home: &Path, dir: &Path) -> anyhow::Result<()> {
    match dir.starts_with(home) {
        true => Ok(()),
        false => Err(OutsideHome(dir.to_path_buf()).into()),
    }
}

/// Moves the Link folder to `dir`, with its links followed, and points
/// this machine at it there, once [`moving`] found it may be. A folder
/// that can't be used once it's there goes back, or the error says where
/// it is.
pub fn move_to(dir: &Path) -> anyhow::Result<PathBuf> {
    move_in(&link_files::try_home_dir()?, &try_installation_dir()?, dir)
}

fn move_in(home: &Path, machine: &Path, dir: &Path) -> anyhow::Result<PathBuf> {
    let was = link_dir_in(home, machine)?;
    let moves = was.try_exists()? && !dir.try_exists()?;
    map::set(home, machine, Entry::Link, dir)?;
    point_in(home, machine, dir).map_err(|err| {
        // Files already at `dir` are where the person put them: only the
        // map goes back.
        let back = match moves {
            true => map::set(home, machine, Entry::Link, &was),
            false => map::point(home, machine, Entry::Link, &was),
        };
        match back {
            Ok(_) => err,
            Err(back) => anyhow!(
                "{err:#}. The Link folder is at {} now, and couldn't be moved back to {}: {back:#}",
                dir.display(),
                was.display()
            ),
        }
    })
}

fn point_in(home: &Path, machine: &Path, dir: &Path) -> anyhow::Result<PathBuf> {
    let dir = dir
        .canonicalize()
        .within(format!("finding {}", dir.display()))?;
    in_home(home, &dir)?;
    // Read with its error kept: a folder on the way others may write is
    // refused as untrusted, never taken for a missing marker.
    let id = match link_files::layout::read_marker(&dir)? {
        Some(marker) => marker.id,
        None => mark(&dir)?,
    };
    let mut settings = Settings::load_at(machine, &dir)?;
    map::point(home, machine, Entry::Link, &dir)?;
    settings.id = Some(id);
    settings.save_in(home, machine)?;
    Ok(dir)
}

/// Makes a new, empty Link folder at the default place, `~/Link`, and
/// points this machine at it. Refused when something is there already.
pub fn make_new() -> anyhow::Result<PathBuf> {
    make_new_in(&link_files::try_home_dir()?, &try_installation_dir()?)
}

fn make_new_in(home: &Path, machine: &Path) -> anyhow::Result<PathBuf> {
    let dir = Folder::Home.default_in(home);
    if dir.exists() && !fresh(&dir)? {
        return Err(link_format::refused(anyhow!(
            "{} is there already: point Link at it with lnk location set link {}",
            dir.display(),
            dir.display()
        )));
    }
    // Asked first: where the map can't be read, nothing is made.
    let was = link_dir_in(home, machine)?;
    link_files::create_private_dir(&dir)?;
    let id = mark(&dir)?;
    let mut settings = Settings::load_in(home, machine)?;
    if was != dir {
        map::set(home, machine, Entry::Link, &dir)?;
    }
    settings.id = Some(id);
    settings.save_in(home, machine)?;
    Ok(dir)
}

/// Whether folder `dir` holds nothing of anyone's: it's empty, or holds
/// only the empty Safe that preparing a run makes. Other contents are
/// never adopted without a person naming the folder.
fn fresh(dir: &Path) -> anyhow::Result<bool> {
    let mut entries = std::fs::read_dir(dir)?;
    let Some(entry) = entries.next().transpose()? else {
        return Ok(true);
    };
    Ok(entry.file_name() == LAYOUT.boundaries.home_safe.as_str()
        && entry.file_type()?.is_dir()
        && entries.next().transpose()?.is_none()
        && std::fs::read_dir(entry.path())?
            .next()
            .transpose()?
            .is_none())
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod resilience;
