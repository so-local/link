//! What `lnk agent delete` keeps of an agent: its state as one archive
//! in `~/Link/Archive`, `<name>-<date>.tar.gz`, written through the
//! archive package before anything of it goes, recorded as a deletion
//! so it expires; or, when a file no archive carries is in it, its
//! folders put aside instead.

use std::path::{Path, PathBuf};

use link_format::WithinExt;
use link_store_contract::storage::{BUCKET, Collection};

use crate::archives::stores::{AS_FILES, Elsewhere, From, elsewhere};
use crate::moved::{Kept, date, kept_for, now, tilde};
use crate::settings::Settings;
use crate::settings::records::{self, Here};

/// What a deletion keeps of an agent's state, made by [`preserve`]
/// before anything of it goes.
pub enum Preserved {
    /// Nothing: its files go too.
    Nothing,
    /// One archive in `~/Link/Archive`.
    Archive {
        at: PathBuf,
        /// Whether an earlier try at this deletion made it on another day,
        /// so it's kept until you delete it ([`keep`]).
        stays: bool,
        /// What an import of it does.
        import: Import,
        /// What to say of what's in it.
        notes: Vec<String>,
        /// What it lacks, which stays where the agent kept it, or why
        /// where that is can't be read.
        elsewhere: Result<Elsewhere, String>,
    },
    /// Its folders, put aside, since they couldn't be one archive (why).
    Folder(String),
}

/// What `lnk archive import` does with a deleted agent's archive.
#[derive(Clone, Debug, PartialEq)]
pub enum Import {
    /// Brings the agent back, as a new one.
    Takes,
    /// Refuses it: the agent ran on this harness, not Link Harness.
    Harness(String),
    /// Refuses it, for this.
    Refuses(String),
}

impl Import {
    /// What importing agent `agent`'s archive would do, from its files.
    pub fn of(agent: &Settings) -> Self {
        if !crate::archives::carried_on(agent.harness()) {
            return Self::Harness(agent.harness().to_string());
        }
        match crate::archives::refused(agent) {
            None => Self::Takes,
            Some(why) => Self::Refuses(why),
        }
    }
}

impl Preserved {
    /// What the deletion of `agent` says of what it kept, the folders its
    /// files were put aside in `put_aside`: only what's there, and only an
    /// import that works.
    pub fn said(&self, agent: &Settings, put_aside: &[String]) -> Vec<String> {
        let mut said = Vec::new();
        match self {
            Self::Nothing => {}
            Self::Archive {
                at,
                stays,
                import,
                notes,
                elsewhere,
            } => {
                said.extend(notes.iter().cloned());
                let (at, days) = (tilde(at), lasts(*stays));
                let held = held(import, elsewhere.as_ref().ok());
                let out = format!("tar -xzf {at} takes its files out");
                said.push(match import {
                    Import::Takes => format!(
                        "Its {held} are in {at} {days}: lnk archive \
                         import {at} brings it back as a new agent."
                    ),
                    Import::Harness(harness) => format!(
                        "Its {held} are in {at} {days}. It ran on the {harness} \
                         harness, whose chats and memory were in its home and are gone. lnk archive \
                         import doesn't take it: {out}."
                    ),
                    Import::Refuses(why) => format!(
                        "Its {held} are in {at} {days}. lnk archive \
                         import doesn't take it as it is ({why}): {out}."
                    ),
                });
                match elsewhere {
                    Ok(elsewhere) => said.extend(left(agent, elsewhere)),
                    Err(why) => said.push(format!(
                        "What it kept in a bucket, if any, isn't in that archive: its settings \
                         for that couldn't be read ({why})."
                    )),
                }
            }
            Self::Folder(why) if put_aside.is_empty() => {
                said.push(format!("Nothing of its files was here to keep ({why})."))
            }
            Self::Folder(why) => said.push(format!(
                "It couldn't be kept as one archive ({why}), so its files are kept as a folder \
                 instead."
            )),
        }
        said
    }

    /// Where the archive is, for a deletion that stopped after making it.
    pub fn archive(&self) -> Option<&Path> {
        match self {
            Self::Archive { at, .. } => Some(at),
            _ => None,
        }
    }
}

/// What an agent's archive holds of it, in words: nothing that stays
/// `elsewhere`, and only its files where `import` says that another
/// harness kept the rest.
fn held(import: &Import, elsewhere: Option<&Elsewhere>) -> String {
    let ours = !matches!(import, Import::Harness(_));
    let mut held = vec!["settings"];
    for (collection, kept) in [
        (Collection::Home, true),
        (Collection::Conversations, ours),
        (Collection::Memory, ours),
    ] {
        let mut left = elsewhere.iter().flat_map(|left| left.kept.values());
        if kept && !left.any(|there| there.contains(&collection)) {
            held.push(in_words(collection));
        }
    }
    and(&held)
}

/// What a deletion says of what agent `agent` keeps `elsewhere`, which its
/// archive doesn't hold, a place at a time.
fn left(agent: &Settings, elsewhere: &Elsewhere) -> Vec<String> {
    let mut left = elsewhere.kept.clone();
    // It may hold some it no longer reads, too.
    if elsewhere.bucket {
        left.entry(BUCKET.into()).or_default().extend(AS_FILES);
    }
    let said = |(place, collections): (&String, &std::collections::BTreeSet<Collection>)| {
        let names: Vec<&str> = collections.iter().map(|c| in_words(*c)).collect();
        let stay = format!(
            "Any {} it kept in {} stay there, not in that archive",
            and(&names),
            link_format::clean(place)
        );
        match agent.agent_id().filter(|_| place == BUCKET) {
            Some(id) => format!(
                "{stay}: lnk agent restore {} --id {id} brings the agent back from its bucket, \
                 with its bucket's password.",
                agent.name
            ),
            None => format!("{stay}."),
        }
    };
    left.iter().map(said).collect()
}

/// What a person calls `collection`.
fn in_words(collection: Collection) -> &'static str {
    match collection {
        Collection::Home => "files",
        Collection::Instructions => "instructions",
        Collection::Skills => "skills",
        Collection::Memory => "memory",
        Collection::Conversations => "chats",
        Collection::Schedule => "scheduled messages",
    }
}

/// `words` in one phrase: `settings, files, and chats`.
fn and(words: &[&str]) -> String {
    match words {
        [] => String::new(),
        [one] => one.to_string(),
        [one, two] => format!("{one} and {two}"),
        [first @ .., last] => format!("{}, and {last}", first.join(", ")),
    }
}

/// How long what a deletion made stays, as said: `stays` when it's kept
/// until you delete it.
fn lasts(stays: bool) -> String {
    match stays {
        true => "until you delete it".into(),
        false => kept_for(),
    }
}

/// The archives deletes of agent `name`, cut short, kept it in, where they
/// are now.
pub(crate) fn kept_in(here: &Here) -> anyhow::Result<Vec<PathBuf>> {
    let folder = link_archive::Roots::here()?.archive();
    let mut kept = Vec::new();
    for archive in &here.archived {
        let named = archive.file_name().within("an archive has a name")?;
        let at = folder.join(named);
        if at.exists() && !kept.contains(&at) {
            kept.push(at);
        }
    }
    Ok(kept)
}

/// Keeps the archive at `at`, which a delete of agent `name` cut short
/// made, until you delete it, where it was made on another day: it goes
/// [`crate::moved::keep_days`] after its own day, which may be past, so
/// it's renamed, and stays as one of yours does. Returns where it is, and
/// whether it stays so.
fn keep(name: &str, at: PathBuf) -> anyhow::Result<(PathBuf, bool)> {
    let today = date(now());
    let named = at.file_name().and_then(|name| name.to_str());
    let named = named.within("an archive has a name")?;
    if named.starts_with(&format!("{name}-{today}")) {
        return Ok((at, false));
    }
    if !link_archive::expired(&link_archive::Roots::here()?.archive(), 0, &today).contains(&at) {
        return Ok((at, true));
    }
    let base = named.trim_end_matches(".tar.gz");
    let mut to = at.with_file_name(format!("{base}-kept.tar.gz"));
    let mut n = 2;
    while to.symlink_metadata().is_ok() {
        to = at.with_file_name(format!("{base}-kept-{n}.tar.gz"));
        n += 1;
    }
    records::archived(name, &to)?;
    std::fs::rename(&at, &to).within(format!("moving {} to {}", at.display(), to.display()))?;
    Ok((to, true))
}

/// Says where earlier deletes of agent `name`, cut short, kept it, but
/// `this` one, each kept as [`keep`] does.
pub(crate) fn earlier(name: &str, this: Option<&Path>) -> anyhow::Result<Vec<String>> {
    let mut said = Vec::new();
    for at in kept_in(&records::here(name)?)? {
        if this == Some(&at) {
            continue;
        }
        let (at, stays) = keep(name, at)?;
        said.push(format!(
            "What an earlier delete of it kept is in {}, as it was then, {}.",
            tilde(&at),
            lasts(stays)
        ));
    }
    Ok(said)
}

/// Keeps agent `agent`'s state as `kept` asks, before anything of it
/// goes: stopped, then written to one archive, or, when a file in it is
/// one no archive carries (a link, a hard link), or part of it was put
/// aside before a stop, left to be put aside as a folder.
pub fn preserve(agent: &Settings, kept: Kept) -> anyhow::Result<Preserved> {
    crate::moved::stop_for_good(agent)?;
    if matches!(kept, Kept::Nothing) {
        return Ok(Preserved::Nothing);
    }
    // Part of it is in a folder already, which an archive would lack.
    if let Some(begun) = crate::moved::begun(agent)? {
        return Ok(Preserved::Folder(format!(
            "a move or a delete that stopped had put part of it in {}",
            tilde(&begun)
        )));
    }
    let import = Import::of(agent);
    let elsewhere = elsewhere(agent).map_err(|err| format!("{err:#}"));
    // One a try that stopped made holds more than what's left here.
    if let Some(at) = made_already(agent)? {
        let (at, stays) = keep(&agent.name, at)?;
        let import = match import {
            Import::Harness(harness) => Import::Harness(harness),
            _ => import_of(&at, agent),
        };
        return Ok(Preserved::Archive {
            at,
            stays,
            import,
            notes: Vec::new(),
            elsewhere,
        });
    }
    Ok(match archive_deleted(agent) {
        Ok(made) => Preserved::Archive {
            at: made.path,
            stays: false,
            import,
            notes: made.notes,
            elsewhere,
        },
        Err(err) => Preserved::Folder(format!("{err:#}")),
    })
}

/// The archive an earlier try at this deletion of agent `agent` made that
/// holds all that's left of it here, each file as it is now: the newest,
/// when there is one.
fn made_already(agent: &Settings) -> anyhow::Result<Option<PathBuf>> {
    let roots = link_archive::Roots::here()?;
    let thing = link_archive::Selection::new(crate::archives::KIND, &agent.name)?;
    for at in kept_in(&records::here(&agent.name)?)?.into_iter().rev() {
        match link_archive::holds(&at, &roots, &thing, &Deleting) {
            Ok(true) => return Ok(Some(at)),
            Ok(false) => {}
            // No reason to stop: another is made, and this one stays.
            Err(err) => link_format::aside_failed(
                &format!("see whether {} holds what's left of it", tilde(&at)),
                &format!("{err:#}"),
            ),
        }
    }
    Ok(None)
}

/// What an import of archive `at` of agent `agent` does, from what the
/// archive holds: what's left here is less.
fn import_of(at: &Path, agent: &Settings) -> Import {
    let refused = || -> anyhow::Result<Option<String>> {
        let staging = link_archive::Roots::here()?.staging();
        let staged = link_archive::stage(at, &staging, link_archive::limits().max_bytes)?;
        let thing = link_archive::Selection::new(crate::archives::KIND, &agent.name)?;
        let folders = staged
            .thing(&thing)
            .into_iter()
            .flat_map(|thing| &thing.folders)
            .map(|folder| (folder.entry(), folder.staged.clone()));
        Ok(crate::archives::refused_in(&agent.name, folders))
    };
    match refused() {
        Ok(None) => Import::Takes,
        Ok(Some(why)) => Import::Refuses(why),
        Err(err) => Import::Refuses(format!("{err:#}")),
    }
}

/// What a deletion asks of an agent it archives: nothing, since it's
/// stopped and its files are what they are, on whichever harness. What no
/// archive of an agent carries, it leaves out ([`crate::archives::carry`]):
/// the deletion says it's gone.
struct Deleting;

impl link_archive::Owner for Deleting {
    fn check(&self, _: &link_archive::ThingFolders) -> anyhow::Result<()> {
        Ok(())
    }
    fn running(
        &self,
        _: &link_archive::ThingFolders,
    ) -> anyhow::Result<Option<link_archive::Running>> {
        Ok(None)
    }
    /// What an export carries of it, but what a bucket keeps, which stays
    /// there.
    fn carry(
        &self,
        thing: &link_archive::ThingFolders,
        staging: &Path,
    ) -> anyhow::Result<link_archive::Carried> {
        let carried = crate::archives::carry_from(
            &link_archive_contract::Carry {
                thing: link_archive_contract::Thing {
                    kind: crate::archives::KIND.into(),
                    name: thing.name.clone(),
                    folders: thing
                        .folders
                        .iter()
                        .map(|(entry, folder)| (entry.name(), folder.clone()))
                        .collect(),
                },
                staging: staging.to_path_buf(),
            },
            From::Here,
        )?;
        Ok(link_archive::Carried {
            replaced: carried
                .replaced
                .into_iter()
                .map(|r| link_archive::Replaced {
                    file: r.file,
                    with: r.with,
                })
                .collect(),
            notes: carried.notes,
            ..link_archive::Carried::default()
        })
    }
    fn missing(
        &self,
        _: &link_archive::ThingFolders,
    ) -> anyhow::Result<Vec<link_archive::Missing>> {
        Ok(Vec::new())
    }
    fn adopt(
        &self,
        thing: &link_archive::ThingFolders,
        _: &str,
        _: &std::collections::BTreeMap<String, String>,
    ) -> anyhow::Result<link_archive::Adopted> {
        anyhow::bail!("{} is being deleted, not imported", thing.name)
    }
}

impl link_archive::Owners for Deleting {
    fn of(&self, kind: &str) -> Option<&dyn link_archive::Owner> {
        (kind == crate::archives::KIND).then_some(self as &dyn link_archive::Owner)
    }
}

/// Writes agent `agent`'s state to `~/Link/Archive/<name>-<date>.tar.gz`
/// (`-2`, `-3`, ... when that's taken), recording that a deletion made
/// it, so it expires after [`crate::moved::keep_days`]; returns what it
/// wrote. The agent's records name it before it's there, so a try cut
/// short anywhere leaves it to the next.
fn archive_deleted(agent: &Settings) -> anyhow::Result<link_archive::Exported> {
    let roots = link_archive::Roots::here()?;
    let today = date(now());
    let base = format!("{}-{today}", agent.name);
    let mut to = roots.archive().join(format!("{base}.tar.gz"));
    let mut n = 2;
    while to.symlink_metadata().is_ok() {
        to = roots.archive().join(format!("{base}-{n}.tar.gz"));
        n += 1;
    }
    let thing = link_archive::Selection::new(crate::archives::KIND, &agent.name)?;
    records::archived(&agent.name, &to)?;
    link_archive::export(
        &roots,
        std::slice::from_ref(&thing),
        &Deleting,
        &to,
        &format!("{thing}, deleted on {today}"),
        Some(&today),
    )
}

#[cfg(test)]
mod tests;
