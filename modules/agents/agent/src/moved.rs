//! What a machine keeps of an agent that moved away (`lnk agent move`):
//! a note of where it went (`~/.lnk/safe/agents/transfers/moved/<id>.toml`), which
//! `start` refuses to run a second copy against, and its files for as
//! long as `agents.toml`'s `keep_moved` says, 30 days by default
//! (`~/.lnk/data/agents/move/<name>-<date>`). Its settings, state and keys
//! are deleted once it answers where it went.

use link_format::WithinExt;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub use link_agent_identity::place::Place;
use serde::{Deserialize, Serialize};

use crate::service;
use crate::settings::{self, Settings};
pub(crate) mod aside;
pub mod lent;
pub mod models;
use aside::{Record, files_stay, going, holds_more, keep_folder, keep_held, keep_state, renew};
pub use aside::{
    arrived, aside_for, begun, home_back, homes_set_aside, kept_files, kept_for, kept_until,
    leaving, picture_back, replaced,
};
pub(crate) use aside::{let_go, stop_here};
mod reading;
pub use reading::Read;
#[cfg(test)]
use reading::notes_in;
use reading::read_in;

/// How many days the files an agent left behind are kept: none, until
/// you delete them (`keep_moved = "never"`, or a `agents.toml` that
/// can't be read, since this deletes).
pub fn keep_days() -> Option<u64> {
    crate::machine_settings::keep_moved().unwrap_or(None)
}

/// Where an agent went from this machine.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Note {
    /// None only for an agent on a box that didn't answer when this
    /// machine first ran a Link with notes (its ID is the box's to say).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// The service it acts as, its ID, which its secrets are given to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub service: Option<String>,
    pub name: String,
    pub to: Place,
    /// When it left, in Unix seconds.
    pub at: u64,
    /// The folder of yours it worked in here when it left, none when it
    /// was its Home: where it works again when it comes back, never one
    /// only the machine it comes from says.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub files: Option<PathBuf>,
    /// The folders of [`files_dir`] its own were put aside in, by name,
    /// the earliest first: noted before anything is put there, so a leave
    /// or a return cut short anywhere still finds each.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub kept: Vec<String>,
    /// Whether it's back here, with what waited here still to be put back
    /// ([`home_back`]): it's away no longer.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub returned: bool,
    /// What its sandbox file here granted it of its teams' shared folders
    /// when it left, by the team's name: what this machine vouches for
    /// again when it comes back, never what the machine it comes from
    /// says.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub teams: std::collections::BTreeMap<String, link_harness_contract::harness::TeamFolders>,
    /// What its sandbox file here granted it when it left, its
    /// `[commands]` by a path or `*` among them: what this machine
    /// vouches for again when it comes back, never what the machine it
    /// comes from says.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sandbox: Option<crate::sandbox_file::Sandbox>,
}

link_files::specification!(Note, include_str!("moved/note.schema.toml"));

/// A move's note, which an upgrade converts.
pub(crate) fn saved() -> link_files::upgrade::Saved {
    link_files::upgrade::Saved::of::<Note>()
}

/// `~/.lnk/safe/agents/transfers/moved`: a note per agent that left this machine.
pub fn dir() -> PathBuf {
    link_files::layout::Hidden::Moved.path()
}

impl Note {
    /// A note that agent `id`, `name` left for machine `to`, now.
    pub fn new(id: Option<String>, name: &str, to: Place) -> Self {
        Self {
            id,
            service: None,
            name: name.to_string(),
            to,
            at: now(),
            teams: Default::default(),
            sandbox: None,
            files: None,
            kept: Vec::new(),
            returned: false,
        }
    }

    /// Its file: `<id>.toml`, or `<name>.toml` while its ID isn't known.
    pub fn path(&self) -> PathBuf {
        dir().join(format!("{}.toml", self.id.as_deref().unwrap_or(&self.name)))
    }

    pub fn save(&self) -> anyhow::Result<()> {
        let path = self.path();
        link_files::create_private_dir(&dir())?;
        link_files::write_private(&path, link_files::saved::print(self)?.as_bytes())
            .within(format!("writing {}", path.display()))
    }

    /// Notes that the agent is back here, before it can run: what waited
    /// for it is put back ([`home_back`]), now or, cut short, at its next
    /// start, move or delete here.
    /// Its settings `agent` are saved with it: where they can't be, it's
    /// away still.
    pub fn back(&mut self, agent: &mut Settings) -> anyhow::Result<()> {
        self.returned = true;
        self.save()?;
        agent.save().inspect_err(|_| {
            self.returned = false;
            link_format::Reported::reported(self.save(), "note that it's away still");
        })
    }

    /// Removes it (the agent came back, or is known to be elsewhere).
    /// What it kept is no longer held for its return ([`prune`]), so where
    /// that's more than a move carries, it's kept [`keep_days`] from today:
    /// where it can't be, the note stays, which holds it.
    pub fn remove(&mut self) {
        if self.holds_more()
            && let Err(err) = self.renew()
        {
            link_format::Reported::reported(
                Err::<(), _>(err),
                &format!("keep the rest of {}'s Home longer", self.name),
            );
            return;
        }
        stop_here();
        self.forget();
    }

    /// [`remove`](Self::remove), the agent gone where it was: what to tell
    /// you of what it left here, which nothing brings back now.
    pub fn gone(&mut self) -> Vec<String> {
        self.remove();
        let kept = self
            .kept
            .iter()
            .filter(|kept| files_dir().join(kept).is_dir());
        kept.map(|kept| {
            let until = match (keep_days(), day_of(kept)) {
                (Some(days), Some(day)) => date((day + days) * 86400),
                _ => "you delete it".into(),
            };
            format!(
                "What it left here stays in {} until {until}.",
                tilde(&files_dir().join(kept))
            )
        })
        .collect()
    }

    /// Removes it, and what this machine knew of the agent with it.
    fn forget(&self) {
        if let Some(id) = &self.id {
            link_format::Reported::reported(
                crate::transfer::Known::forget(id),
                "forget what the agent left with",
            );
        }
        let path = self.path();
        link_format::aside_unless_missing(&path, std::fs::remove_file(&path));
    }

    /// [`renew`] of what it kept, noted as it goes.
    fn renew(&mut self) -> anyhow::Result<()> {
        let mut note = self.clone();
        renew(&self.name, &mut self.kept, &mut |kept| {
            note.kept = kept.to_vec();
            note.save()
        })
    }

    /// Whether what it kept is more than a move carries.
    fn holds_more(&self) -> bool {
        let home = settings::home(&self.name);
        let files = self.files.as_deref().unwrap_or(&home);
        self.kept
            .iter()
            .any(|kept| holds_more(&files_dir().join(kept), &home, files))
    }

    /// Its ID, learned from the machine it went to: the note under its
    /// name gives way to one under its ID.
    pub fn learn_id(&mut self, id: &str) -> anyhow::Result<()> {
        link_machine::machine::check_id(id)?;
        let before = self.clone();
        self.id = Some(id.to_string());
        self.save()?;
        if before.path() != self.path() {
            before.forget();
        }
        Ok(())
    }

    /// Where it went, for the user: "your box gcp-1 on 2026-09-27".
    pub fn place(&self) -> String {
        match self.to.cloud {
            true => format!(
                "your cloud account {} since {}",
                self.to.name,
                date(self.at)
            ),
            false => format!("your box {} since {}", self.to.name, date(self.at)),
        }
    }
}

/// Every note here of an agent that's away, oldest first. A note this
/// `lnk` can't read, as one a newer release wrote, is refused, naming its
/// file and the upgrade: never taken for no note, which would lose where
/// an agent went.
pub fn notes() -> anyhow::Result<Vec<Note>> {
    let mut notes = all()?;
    notes.retain(|note| !note.returned);
    Ok(notes)
}

/// [`notes`], and those of agents back here with what waited here still
/// to be put back.
fn all() -> anyhow::Result<Vec<Note>> {
    let read = read_in(&link_files::layout::Hidden::Moved.try_path()?)?;
    match read.unreadable.into_iter().next() {
        Some(err) => Err(err),
        None => Ok(read.notes),
    }
}

/// [`notes`], as a list reads them: each note it can't read said apart, by
/// its file, never hiding the rest.
pub fn listed() -> anyhow::Result<Read> {
    let mut read = read_in(&link_files::layout::Hidden::Moved.try_path()?)?;
    read.notes.retain(|note| !note.returned);
    Ok(read)
}

/// The note of agent `id`, if it left this machine.
pub fn of_id(id: &str) -> anyhow::Result<Option<Note>> {
    Ok(any_of(id)?.filter(|note| !note.returned))
}

/// The note of agent `id`, away or back here ([`Note::returned`]).
pub fn any_of(id: &str) -> anyhow::Result<Option<Note>> {
    Ok(all()?.into_iter().find(|n| n.id.as_deref() == Some(id)))
}

/// The latest note of an agent named `name`.
pub fn of_name(name: &str) -> anyhow::Result<Option<Note>> {
    Ok(notes()?.into_iter().rev().find(|n| n.name == name))
}

/// `~/.lnk/data/agents/move`: the files agents left behind when they
/// moved, a folder each, apart from `~/Link/Archive`, which is the
/// archive's.
pub fn files_dir() -> PathBuf {
    link_files::layout::Hidden::AgentMove.path()
}

/// What of an agent's own files folder [`clear`] keeps: never a whole
/// harness home, which keeps credentials.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kept {
    /// Its Home and its own folder.
    Files,
    /// Those, and what a move carries of its harness's home: an agent that
    /// leaves, whose memory may be nowhere else.
    State,
    /// Nothing: its files go with it.
    Nothing,
}

/// Agent `agent` left this machine for `to`: its service, settings,
/// harness homes (installs, keys), log, sockets, sandbox rules and
/// its memory's and scheduler's tools go, its files folder and its harness's state are kept [`keep_days`] when it's its own (a folder
/// you chose stays where it is), and a note says where it went, unless
/// it's back with the computer this machine answers to (no `to`). Returns
/// what to tell the user.
pub fn leave(agent: &Settings, to: Option<Place>) -> anyhow::Result<Cleared> {
    let lent = lent::of(&agent.name)?;
    // Where an earlier try of this leave, cut short, put its folders.
    let earlier = agent.agent_id().map(any_of).transpose()?.flatten();
    let mut kept = settings::records::here(&agent.name)?.put_aside;
    kept.extend(earlier.iter().flat_map(|note| note.kept.clone()));
    // An earlier try noted what its settings said, before they went: what's
    // there now may be made again, empty.
    let earlier = earlier.filter(|note| !note.returned);
    let files = match &earlier {
        Some(note) => note.files.clone(),
        None => agent.files.clone().filter(|files| *files != agent.home()),
    };
    // Gone to a box or an account: noted. Back with the computer this
    // machine answers to, it's nowhere this machine lists.
    let mut note = to.clone().map(|to| {
        let new = Note::new(agent.agent_id().map(str::to_string), &agent.name, to);
        match earlier {
            Some(note) => Note {
                to: new.to,
                at: new.at,
                ..note
            },
            None => {
                // What it was granted, its teams' folders among it, read
                // before its sandbox file goes.
                let sandbox = crate::sandbox_file::of(&agent.name);
                Note {
                    teams: sandbox.spec.teams.clone(),
                    sandbox: Some(sandbox),
                    files: files.clone(),
                    service: agent.service.clone(),
                    ..new
                }
            }
        }
    });
    // Noted first: from here on this copy isn't whole to anyone who asks.
    stop_here();
    match &mut note {
        Some(note) => {
            note.kept = kept.clone();
            note.save()?;
        }
        None => going(&agent.name, &mut kept)?,
    }
    stop_here();
    // Its keys next: while they stay here it hasn't left, so no folder of
    // it goes, and `left` is tried again. What you gave it stays, granted.
    let stayed = agent
        .leave_keys()
        .within(format!("{}'s keys stay in your secrets", agent.name))?;
    // A cloud keeps what waits, but sends and gives none of it itself.
    let waits = match to.as_ref().is_some_and(|to| to.cloud) {
        true => (
            crate::bridge::owing::waiting(&agent.name)?,
            crate::bridge::held_waiting(&agent.name)?.0,
        ),
        false => (0, 0),
    };
    let mut cleared = clear(
        agent,
        Kept::State,
        &[],
        &mut kept,
        &mut |kept| match &mut note {
            Some(note) => {
                note.kept = kept.to_vec();
                note.save()
            }
            None => settings::records::put_aside(&agent.name, kept),
        },
    )?;
    if !lent.is_empty() {
        cleared.notes.push(format!(
            "{}'s own install worked in its files folder too, which isn't there while it's away.",
            lent::harnesses(&lent)
        ));
    }
    if waits.0 > 0 {
        cleared.notes.push(format!(
            "{} answer(s) of its wait to be sent. The cloud keeps them, and each is sent once it's \
             home: lnk agent move --here --agent {}.",
            waits.0, agent.name
        ));
    }
    if waits.1 > 0 {
        cleared.notes.push(format!(
            "{} message(s) held for it wait. The cloud keeps them, and each is given once it's \
             home: lnk agent move --here --agent {}.",
            waits.1, agent.name
        ));
    }
    for kept in &kept {
        let kept = files_dir().join(kept);
        if !holds_more(
            &kept,
            &agent.home(),
            files.as_deref().unwrap_or(&agent.home()),
        ) {
            continue;
        }
        let rest = tilde(&kept);
        cleared.notes.push(match &to {
            Some(_) => format!(
                "A move carries its files folder alone. The rest of its Home stays in {rest} \
                 while it's away, and is put back when it returns."
            ),
            None => format!(
                "A move carries its files folder alone. The rest of its Home stays on this box, \
                 in {rest}."
            ),
        });
    }
    cleared.notes.extend(
        stayed
            .iter()
            .map(|secret| stays_behind(secret, &agent.name, to.as_ref())),
    );
    // A harness keeps credentials in its home (DeepSeek's
    // `.credentials.yaml`, OpenClaw's `auth-profiles.json`), and the
    // agent's configuration folder holds its own: while either stays, it
    // hasn't left, and `left` is tried again.
    anyhow::ensure!(
        cleared.left.is_empty(),
        "{} hasn't left: what keeps its credentials stays here ({})",
        agent.name,
        cleared.left.join("; ")
    );
    if let Some(mut note) = note {
        note.kept = kept;
        note.save()?;
    }
    cleared.left.extend(remove_settings(agent)?);
    Ok(cleared)
}

/// What a move says of `secret`, given to agent `name` by `lnk secret
/// add`, which stays on the machine it left: still granted, for its
/// return, and how to add it on the box it went to. With no `to`, the
/// agent is going home from this box, so the secret stays on the box.
fn stays_behind(secret: &link_secret_contract::Listed, name: &str, to: Option<&Place>) -> String {
    let Some(to) = to else {
        return format!(
            "{} stays on this box, still given to {name} if it comes back here.",
            secret.called()
        );
    };
    let stays = format!(
        "{} stays on this machine, still given to {name} for when it's back.",
        secret.called()
    );
    match Some(to)
        .filter(|to| !to.cloud)
        .and_then(|to| Some((to, secret.add_there(&to.name, &format!("agent:{name}"))?)))
    {
        Some((to, [create, add])) => format!(
            "{stays} To give it to {name} on {}, keep it there with {create}, then give it \
             with {add}.",
            to.name
        ),
        None => stays,
    }
}

/// Deletes agent `agent` here (`lnk agent delete`): all [`leave`] does,
/// but no note says where it went, and its own files folder goes too
/// unless `kept`. Once its files start going, its keys go whatever a
/// folder of its files does: what can't be removed is left and said, for
/// the user to finish, never a delete stopped halfway. Its settings stay,
/// for its caller to remove last ([`remove_settings`]): while they say
/// the agent is here, a delete that stops can be run again.
pub fn delete(agent: &Settings, kept: &crate::deleted::Preserved) -> anyhow::Result<Cleared> {
    if let Some(id) = agent.agent_id() {
        models::release(id)?;
    }
    let files_go = matches!(kept, crate::deleted::Preserved::Nothing);
    // What an install it left for works in stays, unless its files go too.
    if files_go {
        settings::records::lend(&agent.name, Vec::clear)?;
    }
    let lent = lent::of(&agent.name)?;
    // What an earlier try, or a return that couldn't put it all back, put
    // aside: noted by its records until it's gone.
    let returned = agent
        .agent_id()
        .map(any_of)
        .transpose()?
        .flatten()
        .filter(|note| note.returned);
    let mut put_aside = settings::records::here(&agent.name)?.put_aside;
    // Its files go, and what a try that stopped put aside with them.
    if files_go && !put_aside.is_empty() {
        for kept in put_aside.drain(..) {
            let kept = files_dir().join(kept);
            if kept.symlink_metadata().is_ok() {
                link_files::moving::remove_whole(&kept)?;
            }
        }
        settings::records::put_aside(&agent.name, &put_aside)?;
    }
    let mut left_here = Vec::new();
    match returned {
        // No part of what's deleted: it waited here for its return.
        Some(mut note) if files_go => left_here = note.gone(),
        Some(note) => {
            put_aside.extend(note.kept.clone());
            settings::records::put_aside(&agent.name, &put_aside)?;
            note.forget();
        }
        None => {}
    }
    let mut cleared = clear(
        agent,
        match kept {
            crate::deleted::Preserved::Folder(_) => Kept::Files,
            _ => Kept::Nothing,
        },
        &lent,
        &mut put_aside,
        &mut |kept| settings::records::put_aside(&agent.name, kept),
    )?;
    // What it asked and what you stopped of it: a move keeps them, for
    // its return, and a delete doesn't.
    if let Some(id) = agent.agent_id()
        && let Err(err) = link_files::layout::Hidden::Approvals
            .try_path()
            .and_then(|approvals| link_interactions::forget_agent(&approvals, id))
    {
        cleared
            .left
            .push(format!("its questions and stops: {err:#}"));
    }
    // Its keys go whatever a folder of its files did, every grant with
    // them: a deleted agent is given nothing again. (A move takes back
    // its own alone, in [`leave`].)
    if let Err(err) = agent.forget_keys() {
        cleared
            .left
            .push(format!("its keys, still in your secrets: {err:#}"));
    }
    cleared.notes.extend(left_here);
    cleared
        .notes
        .extend(crate::deleted::earlier(&agent.name, kept.archive())?);
    cleared.notes.extend(kept.said(agent, &put_aside));
    if !lent.is_empty() && kept.archive().is_some() {
        let copy = "That archive holds a copy of the files that stay, as they are now.";
        cleared.notes.push(copy.into());
    }
    // Its harnesses' installs, each its own, every version: nothing runs
    // them again.
    let keys: Vec<&str> = agent
        .agent_id()
        .into_iter()
        .chain([agent.name.as_str()])
        .collect();
    match crate::adapter::programs::remove_installs(&keys) {
        Ok(installs) => cleared.left.extend(installs),
        Err(err) => cleared
            .left
            .push(format!("its harnesses' installs: {err:#}")),
    }
    Ok(cleared)
}

/// What [`delete`] and [`leave`] did.
#[derive(Debug, Default)]
pub struct Cleared {
    /// What to tell the user.
    pub notes: Vec<String>,
    /// What couldn't be removed, each by its path and why, for the user
    /// to remove by hand.
    pub left: Vec<String>,
}

/// Removes agent `agent`'s settings: an error if a grant can't be
/// revoked; what of its control folder can't go is returned.
pub fn remove_settings(agent: &Settings) -> anyhow::Result<Vec<String>> {
    stop_here();
    remove_control(
        &[crate::sandbox_file::path(&agent.name), agent.path()],
        &link_files::layout::Home::AgentSettings.path(),
        &settings::config_of(&agent.name),
        &agent.name,
    )
}

/// Removes an agent's control: `controls`, its grants and then its
/// settings file, then the rest of its folder in `settings_root`, and
/// only then `identity`, its folder of what steers it here, its
/// `identity.toml` among it. Settings and identity go together or the
/// identity stays: a control file that can't go is an error with the
/// identity untouched, so the agent is still whole, to remove again,
/// never settings left with no identity. What of either folder can't go
/// is returned, by its path and why.
fn remove_control(
    controls: &[PathBuf],
    settings_root: &Path,
    identity: &Path,
    name: &str,
) -> anyhow::Result<Vec<String>> {
    // Revoke grants before removing the file that says the agent is here.
    remove_control_files(controls)?;
    stop_here();
    // Then what remains of its control folder, with nothing left to grant.
    let mut left = remove_owned(&[settings_root.to_path_buf()], name)?;
    // What says whose its files folder is now outlives it, alone.
    let stays = match settings::records::only_lent(name)? {
        true => vec![settings::records::here_path(name)],
        false => Vec::new(),
    };
    let goes = lent::but(vec![identity.to_path_buf()], &stays)?;
    left.extend(lent::remove_each(&goes));
    Ok(left)
}

/// Removes agent `name`'s own folder in each of `roots`, the managed
/// locations the catalogue (`layout.toml`) gives it: its harness homes
/// in `Hidden::AgentData`, its control in `Home::AgentSettings`. Each
/// root is opened refusing a link, and what's in the agent's folder is
/// removed through handles, a link removed itself, never followed. The
/// name is an agent's (lowercase, no dots), so it can't name a root's
/// shared entries, such as `Teams` or `defaults.toml`. Work files are
/// never in these roots. An error only for a name that isn't an agent's;
/// otherwise each root is tried, and what couldn't go is returned, by
/// its path and why.
fn remove_owned(roots: &[PathBuf], name: &str) -> anyhow::Result<Vec<String>> {
    link_machine::machine::check_name(name)?;
    let mut left = Vec::new();
    for root in roots {
        let dir = match link_files::nofollow::Dir::open_unlinked(root) {
            Ok(dir) => dir,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => continue,
            Err(err) => {
                left.push(format!("{}: {err}", root.join(name).display()));
                continue;
            }
        };
        match dir.remove_all(std::ffi::OsStr::new(name)) {
            // The error names what it left from `name` down.
            Err(err) if err.kind() != std::io::ErrorKind::NotFound => {
                left.push(format!("{}/{err}", root.display()));
            }
            _ => {}
        }
    }
    Ok(left)
}

fn remove_control_files(paths: &[PathBuf]) -> anyhow::Result<()> {
    for path in paths {
        let parent = path
            .parent()
            .within("an agent's control file has a folder")?;
        let dir = match link_files::nofollow::Dir::open_unlinked(parent) {
            Ok(dir) => dir,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => continue,
            Err(err) => return Err(err).within(format!("opening {}", parent.display())),
        };
        match dir.remove_file(
            path.file_name()
                .within("an agent's control file has a name")?,
        ) {
            Err(err) if err.kind() != std::io::ErrorKind::NotFound => {
                return Err(err).within(format!("removing {}", path.display()));
            }
            _ => {}
        }
    }
    Ok(())
}

/// Stops agent `agent`, which won't start here again: whoever waits is told
/// to look elsewhere, as nothing kept outlasts it. One paused already, for
/// a move, stays so.
pub(crate) fn stop_for_good(agent: &Settings) -> anyhow::Result<()> {
    if service::running(&agent.name) && !crate::bridge::paused(&agent.name) {
        let stopped = crate::bridge::quieted(&agent.name).and_then(|()| service::stop(&agent.name));
        crate::bridge::unpause(&agent.name);
        return stopped;
    }
    service::stop(&agent.name)
}

/// Everything of agent `agent` here but its settings file, which says
/// it's here until the caller removes it: its service, forgotten by the
/// service manager, harness homes, log, sockets, sandbox rules, its
/// memory's and scheduler's tools, never its keys (its caller's); of its folder, what `kept` says, put aside for
/// [`keep_days`]: its Home, whole, whichever folder it works in, its own
/// folder (`agent/`) with it, and what else is there. Where is added to
/// `put_aside`, which has where an earlier try did, and told to `record`
/// first ([`keep_folder`]). Each folder `lent` to another install
/// stays as it is.
fn clear(
    agent: &Settings,
    kept: Kept,
    lent: &[lent::Lent],
    put_aside: &mut Vec<String>,
    record: &mut Record,
) -> anyhow::Result<Cleared> {
    stop_for_good(agent)?;
    service::forget(&agent.name);
    let dir = agent.dir();
    let files = agent.files();
    let own_files = files.starts_with(&dir);
    let stays = lent::at(&agent.name, lent);
    let mut notes = Vec::new();
    // Its background commands: none goes with it, and none stays running.
    let stopped = crate::background::stop_background(agent, true);
    if !stopped.is_empty() {
        notes.push(format!(
            "Its background commands were stopped, and don't move: {}.",
            stopped.join("; ")
        ));
    }
    if let Ok(harnesses) = std::fs::read_dir(agent.boxes()) {
        for harness in harnesses.flatten() {
            let Some(harness) = harness.file_name().to_str().map(str::to_string) else {
                continue;
            };
            let profile = agent.profile(&harness);
            for rules in [
                profile.clone(),
                format!("{profile}-setup"),
                format!("{profile}-check"),
            ] {
                link_sandbox_client::forget(&rules);
            }
        }
    }
    // Its own tools, which no other agent may be granted, and what its
    // owner's memory service would serve it with.
    let key = agent.key();
    if let Ok(owner) = agent.owner() {
        let _ = std::fs::remove_file(settings::memory_record_of(&owner, &key));
    }
    for tool in link_agent_contract::agent_sandbox::own_tools(&key) {
        let _ = link_core::lnk()
            .args(["sandbox", "tool", "remove", &tool])
            .stdin(std::process::Stdio::null())
            .output();
    }
    // What an earlier try put aside is said to stay as long as what this
    // one does.
    renew(&agent.name, put_aside, record)?;
    if kept != Kept::Nothing {
        let data = agent.folder().data;
        keep_folder(
            &files_dir(),
            &agent.name,
            (&dir, &data),
            &stays,
            put_aside,
            record,
        )?;
    }
    if kept == Kept::State {
        keep_state(&files_dir(), agent, put_aside, record)?;
        let (_, unread) = crate::bridge::held_waiting(&agent.name)?;
        if let Some(at) = keep_held(&files_dir(), &agent.name, put_aside, record)?
            && unread > 0
        {
            notes.push(format!(
                "{unread} message(s) held for it can't be read by this lnk, so they didn't go \
                 with it: they stay in {}.",
                tilde(&at)
            ));
        }
    }
    // One made to say it was going, which nothing was put in.
    put_aside.retain(|kept| std::fs::remove_dir(files_dir().join(kept)).is_err());
    notes.extend(put_aside.iter().map(|kept| files_stay(kept)));
    notes.extend(lent.iter().map(|one| {
        format!(
            "Its files folder, {}, stays, where {}'s own install keeps working in it.",
            tilde(&one.at(&agent.name)),
            one.harness
        )
    }));
    if !own_files {
        notes.push(format!("Its files folder, {}, stays.", tilde(&files)));
    }
    // From here on, what can't be removed is left and said: its keys
    // and settings go all the same.
    let mut left = Vec::new();
    stop_here();
    let own = lent::but(vec![dir], &stays)?;
    left.extend(lent::remove_each(&own));
    let _ = std::fs::remove_dir_all(agent.wires());
    // Its data, but for its state set aside: its harnesses' homes, with
    // their settings and keys, and the rest it kept while it ran.
    match remove_owned(&[link_files::layout::Hidden::AgentData.path()], &agent.name) {
        Ok(homes) => left.extend(homes),
        Err(err) => left.push(format!("{err:#}")),
    }
    Ok(Cleared { notes, left })
}

/// `path` under `~` as `~/...`.
pub(crate) fn tilde(path: &Path) -> String {
    match path.strip_prefix(link_files::home_dir()) {
        Ok(rest) => format!("~/{}", rest.display()),
        Err(_) => path.display().to_string(),
    }
}

/// Deletes what agents left behind more than [`keep_days`] ago (by the
/// date in the folder's name), and deleted agents' archives as old;
/// returns what went. What of an agent's Home a move didn't carry has no
/// other copy, so it's held for as long as its note says it's away.
pub fn prune() -> Vec<PathBuf> {
    prune_staging(&crate::transfer::moving_dir(), now());
    prune_spool(&link_files::layout::Hidden::Sending.path(), now());
    match keep_days() {
        Some(days) => {
            let mut removed = match held() {
                Ok(held) => {
                    let mut removed = prune_in(&files_dir(), now() / 86400, days, &held);
                    removed.extend(prune_archives(days, &held));
                    removed
                }
                // Which are held isn't known: none goes.
                Err(err) => {
                    link_format::Reported::reported(
                        Err::<(), _>(err),
                        "remove what agents that moved left here long ago",
                    );
                    Vec::new()
                }
            };
            removed.extend(prune_in(
                &link_files::layout::Hidden::HarnessHistory.path(),
                now() / 86400,
                days,
                &[],
            ));
            removed
        }
        None => Vec::new(),
    }
}

/// Removes deleted agents' archives, only those a deletion made, older
/// than `days` days, but those `held`; returns what went.
fn prune_archives(days: u64, held: &[PathBuf]) -> Vec<PathBuf> {
    let Ok(roots) = link_archive::Roots::here() else {
        return Vec::new();
    };
    let mut gone = link_archive::expired(&roots.archive(), days, &date(now()));
    gone.retain(|archive| !held.contains(archive) && std::fs::remove_file(archive).is_ok());
    gone
}

/// The folders of [`files_dir`] and the archives kept however old they
/// are: what of an agent's a move didn't carry, while it's away, and all
/// of one whose leave, return or delete was cut short.
fn held() -> anyhow::Result<Vec<PathBuf>> {
    let at = |kept: Vec<String>| kept.into_iter().map(|kept| files_dir().join(kept));
    let mut held = Vec::new();
    for note in all()? {
        if Settings::path_of(&note.name).exists() || note.returned || note.holds_more() {
            held.extend(at(note.kept));
        }
    }
    for here in settings::records::every()? {
        held.extend(crate::deleted::kept_in(&here)?);
        held.extend(at(here.put_aside));
    }
    Ok(held)
}

/// How many days a move's copy waits for its switch before it's removed.
pub const STAGING_DAYS: u64 = 7;

/// Removes what moves to this machine copied into `dir`
/// (`~/.lnk/safe/agents/transfers/receiving`) and never switched, after [`STAGING_DAYS`]
/// from their copy (`now`, in Unix seconds); returns what went.
pub fn prune_staging(dir: &Path, now: u64) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut gone = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if !entry.file_type().is_ok_and(|t| t.is_dir()) {
            continue;
        }
        let at = crate::transfer::record_of(&path).map(|r| r.at).or_else(|| {
            let modified = entry.metadata().and_then(|m| m.modified()).ok()?;
            Some(modified.duration_since(UNIX_EPOCH).ok()?.as_secs())
        });
        if at.is_some_and(|at| now.saturating_sub(at) > STAGING_DAYS * 86400)
            && std::fs::remove_dir_all(&path).is_ok()
        {
            gone.push(path);
        }
    }
    gone
}

/// Removes what a move that stopped left in `dir`
/// (`~/.lnk/safe/agents/transfers/sending`), a copy of memory's index set aside to
/// hash: anything there a day old at `now`.
fn prune_spool(dir: &Path, now: u64) {
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let at = entry
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|m| m.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_secs());
        if at.is_some_and(|at| now.saturating_sub(at) > 86400)
            && entry.file_type().is_ok_and(|t| t.is_file())
        {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// [`prune`] in folder `dir` on day `today`, keeping `days`, and `held`.
fn prune_in(dir: &Path, today: u64, days: u64, held: &[PathBuf]) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut gone = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let Some(day) = path.file_name().and_then(|n| n.to_str()).and_then(day_of) else {
            continue;
        };
        if held.contains(&path) {
            continue;
        }
        if today.saturating_sub(day) > days && std::fs::remove_dir_all(&path).is_ok() {
            gone.push(path);
        }
    }
    gone
}

/// The day (since 1970) in a [`files_dir`] folder's name: `<name>-<date>`,
/// or `<name>-<date>-<n>`.
fn day_of(folder: &str) -> Option<u64> {
    let parts: Vec<&str> = folder.split('-').collect();
    [3, 4].iter().find_map(|&skip| {
        let end = parts.len().checked_sub(skip - 3)?;
        let start = end.checked_sub(3)?;
        (start > 0).then_some(())?;
        let date = parts[start..end].join("-");
        days_from_date(&date)
    })
}

/// Now, in Unix seconds.
pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// `YYYY-MM-DD` of Unix seconds `at`, in UTC.
pub fn date(at: u64) -> String {
    // Howard Hinnant's days-to-civil.
    let z = (at / 86400) as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}")
}

/// The day since 1970 of a `YYYY-MM-DD` date.
fn days_from_date(date: &str) -> Option<u64> {
    let mut parts = date.split('-');
    let (y, m, d) = (parts.next()?, parts.next()?, parts.next()?);
    if y.len() != 4 || m.len() != 2 || d.len() != 2 || parts.next().is_some() {
        return None;
    }
    let (y, m, d): (i64, i64, i64) = (y.parse().ok()?, m.parse().ok()?, d.parse().ok()?);
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    // Howard Hinnant's days-from-civil.
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let mp = if m > 2 { m - 3 } else { m + 9 };
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    u64::try_from(era * 146_097 + doe - 719_468).ok()
}

#[cfg(test)]
mod tests;
