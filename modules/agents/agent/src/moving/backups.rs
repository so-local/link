//! `lnk agent backup` and its restore: an agent's files and state in
//! one archive, and back in place from it.

mod left_behind;

use std::process::Stdio;

use anyhow::{anyhow, ensure};
use link_agent::adapter::Adapter;
use link_agent::layout;
use link_agent::moved;
use link_agent::service;
use link_agent::settings::{self, Settings};
use link_agent::transfer::{self};
use link_files::nofollow::{Dir, Kind, Links};
use link_format::{
    Done, Exit, Foreign, Name, Note, Out, Path, Question, Report, Sentence, Text, Value, WithinExt,
    cmd, prose, sentence,
};

use super::buckets::a_cloud;
use super::journal::{Restore, note_restore, restoring};
use super::lock::{MovingLock, being_moved, try_moving_lock};
use super::state_of;

/// `lnk agent restore`: agent `name` (`id` when two have it) back here
/// from its bucket, found by its labels in your cloud accounts: a key
/// reaching only its buckets, its files pulled, and its harness's state
/// from its last backup (`Backups/<harness>.tar`) unpacked in the
/// harness's home. One cut short goes on as it's run again. Returns its
/// settings, with no model yet.
pub fn restore(
    out: &mut Out,
    name: &str,
    id: Option<&str>,
) -> Result<(Settings, Sentence), Report> {
    link_machine::machine::check_name(name)?;
    if let Some(id) = id {
        link_machine::machine::check_id(id)?;
    }
    let begun = half_restored_here(name)?;
    let free = match &begun {
        Some(begun) => id.is_none_or(|id| begun.agent_id() == Some(id)),
        None => {
            settings::check_new_name("agents", name)?;
            !Settings::path_of(name).exists()
        }
    };
    if !free {
        return Err(anyhow::anyhow!("there's an agent named {name} here already").into());
    }
    // Its secrets are granted by its ID: no other agent here may have it,
    // nor lose them if this restore fails.
    let not_another = |id: &str| -> anyhow::Result<()> {
        for other in settings::names()?.iter().filter(|n| *n != name) {
            ensure!(
                Settings::load(other)?.agent_id() != Some(id),
                "the buckets restored are {other}'s, an agent here already: not restored as \
                 {name}"
            );
        }
        Ok(())
    };
    // Nor one that answers on a box, which would then run in both places.
    let cut_short = begun.is_some();
    let may_come = |id: &str| -> Result<(), Report> {
        not_another(id)?;
        not_on_a_box(name, id, cut_short)
    };
    if let Some(id) = id {
        not_another(id)?;
    }
    link_core::ensure("storage", "lnk agent restore")?;
    // The storage module finds its buckets, asks their password, puts them
    // in place and pulls its files; the rest is the agent's.
    let settings_of = begun.unwrap_or_else(|| Settings::new(name));
    let files = settings_of.files();
    let made = !settings_of.dir().exists();
    link_files::create_private_dir(&settings_of.dir()).within("making its folder")?;
    // Its ID, as its buckets' labels say, when they name one: the agent
    // is here by it before its files are pulled, so its files folder is
    // one of the folders storage pulls into, as this module answers them.
    let known = match id.or(settings_of.agent_id()) {
        Some(id) => Some(id.to_string()),
        None => labelled_id(name),
    };
    let mut settings = settings_of;
    // Held from here, and noted before anything of it is here, until all
    // of it is.
    let mut _held = None;
    if let Some(known) = &known {
        if let Err(err) = may_come(known) {
            if made {
                link_format::aside_unless_missing(
                    AsRef::<std::path::Path>::as_ref(&settings.dir()),
                    std::fs::remove_dir_all(settings.dir()),
                );
            }
            return Err(err);
        }
        _held = Some(begin(known, name)?);
        settle(&mut settings, known)?;
    }
    // By its ID when it's known (two agents may have had the name), else
    // by its name: `lnk storage` finds its buckets by their labels.
    let mut restore = link_core::lnk();
    restore
        .args(["storage", "restore", "--owner"])
        .arg(format!(
            "{}:{}",
            link_agent::owners::AGENT,
            known.as_deref().unwrap_or(name)
        ))
        .arg("--folder")
        .arg(&files);
    out.hand_over();
    let output = restore
        .stdin(Stdio::inherit())
        .stderr(Stdio::inherit())
        .output()
        .within("running lnk storage restore");
    let output = match output {
        Ok(output) if output.status.success() => output,
        failed => {
            if let Some(known) = &known {
                undo(&settings, known);
            }
            let output = failed?;
            return Err(link_format::child_failed(
                output.status,
                anyhow::anyhow!("{name} couldn't be restored from its buckets (above)"),
            )
            .into());
        }
    };
    let restored: serde_json::Value =
        // Not a refusal: lnk storage restore's own output is unreadable.
        serde_json::from_slice(&output.stdout).within("reading lnk storage restore")?;
    let owner: link_storage_contract::Owner = restored["owner"]
        .as_str()
        // Not a refusal: lnk storage restore's own output lacks its owner.
        .within("lnk storage restore named no owner")?
        .parse()
        .within("reading its owner")?;
    if owner.kind().as_str() != link_agent::owners::AGENT {
        // Not a refusal: lnk storage restore restored a kind this move never asked for.
        return Err(anyhow::anyhow!(
            "lnk storage restore restored {owner}, not an agent's buckets"
        )
        .into());
    }
    let id = owner.id().to_string();
    link_machine::machine::check_id(&id)?;
    if known.as_deref().is_some_and(|known| known != id) {
        // Not a refusal: lnk storage restore restored another owner than the one asked.
        return Err(anyhow::anyhow!(
            "lnk storage restore restored {owner}, not the agent asked for"
        )
        .into());
    }
    if known.is_none() {
        if let Err(err) = may_come(&id) {
            // What it pulled isn't to be here: not left.
            if made {
                link_format::aside_unless_missing(
                    AsRef::<std::path::Path>::as_ref(&settings.dir()),
                    std::fs::remove_dir_all(settings.dir()),
                );
            }
            return Err(err);
        }
        _held = Some(begin(&id, name)?);
        settle(&mut settings, &id)?;
    }
    // A machine that's gone: it runs here from now on.
    let note = moved::any_of(&id)?;
    if let Some(note) = note.as_ref().filter(|note| !note.returned) {
        out.block(Report::warning(sentence!(
            "{} went to {} from this computer: it runs here again, and a copy still there would \
             answer its bot too.",
            Name::new("agent", name),
            Foreign::new(&note.place())
        )));
    }
    let restored = unpack_backup(&settings);
    match restored {
        Ok(harness) => {
            settings.harness = Some(harness.clone());
            match note {
                Some(mut note) => {
                    link_format::Reported::reported(
                        moved::picture_back(&note, &settings),
                        "put its picture back",
                    );
                    note.back(&mut settings)?;
                }
                None => settings.save()?,
            }
            super::receiving::rest_of_home(out, &settings)?;
            note_restore(&id, None)?;
            out.block(Note(sentence!(
                "Its files are in {}.",
                Path::new(settings.files())
            )));
            // Its record of them went with its deletion, or its machine.
            match link_agent::archives::note_chats_in_its_bucket(&settings) {
                Ok(0) => {}
                Ok(1) => out.block(Note(sentence!("1 chat is in its bucket."))),
                Ok(chats) => out.block(Note(sentence!(
                    "{} chats are in its bucket.",
                    Value::from(chats)
                ))),
                Err(err) => out.block(
                    Report::warning(sentence!(
                        "Whether its bucket holds chats couldn't be told, so each start asks it."
                    ))
                    .why(Sentence::adopt(&format!("{err:#}"))),
                ),
            }
            out.block(Note(sentence!(
                "A backup holds no schedules, so none came back: make each again with lnk agent \
                 cron create."
            )));
            let restored = sentence!(
                "Restored {}: its files and {}'s memory are back.",
                Name::new("agent", name),
                Name::new("harness", &harness)
            );
            Ok((settings, restored))
        }
        Err(err) => {
            undo(&settings, &id);
            Err(err.into())
        }
    }
}

/// Refused where this computer's note puts agent `name` (`id`) on a box
/// that answers and has it: a move brings it from there, and a restore
/// `cut_short` is given up first. One on a box that doesn't answer, or has
/// it no more, is restored here.
fn not_on_a_box(name: &str, id: &str, cut_short: bool) -> Result<(), Report> {
    use super::there::{There, there};
    let Some(note) = moved::of_id(id)?.filter(|note| !note.to.cloud) else {
        return Ok(());
    };
    match there(&Some(note.to.name.clone()), name, id) {
        There::Absent | There::Partial | There::Unreachable => Ok(()),
        There::Running(_) | There::Stopped(_) | There::Unknown => {
            let shown = Name::new("agent", name);
            let refusal = Report::error(sentence!(
                "{} is on {}, so it isn't restored here, where it would run too.",
                &shown,
                Foreign::new(&note.place())
            ));
            Err(match cut_short {
                true => refusal.next(
                    cmd!("lnk agent delete {}", &shown),
                    "give this restore up, and keep that one",
                ),
                false => refusal.next(
                    cmd!("lnk agent move here --agent {}", &shown),
                    "bring it back",
                ),
            })
        }
    }
}

/// Agent `name` here by a restore of it that was cut short, if it is.
pub(crate) fn half_restored_here(name: &str) -> anyhow::Result<Option<Settings>> {
    if !Settings::path_of(name).exists() {
        return Ok(None);
    }
    let agent = Settings::load(name)?;
    let begun = match agent.agent_id() {
        Some(id) => restoring(id)? == Some(Restore::Agent),
        None => false,
    };
    Ok(begun.then_some(agent))
}

/// A restore of agent `name` (`id`) begun: its lock, held to the
/// restore's end, and its note, which stays when the restore is cut short.
fn begin(id: &str, name: &str) -> anyhow::Result<MovingLock> {
    let lock = try_moving_lock(id)?.ok_or_else(|| being_moved(name))?;
    note_restore(id, Some(Restore::Agent))?;
    Ok(lock)
}

/// A restore of agent `settings` (`id`) that failed: the agent isn't here.
fn undo(settings: &Settings, id: &str) {
    settings.forget_keys_or_warn();
    link_format::aside_unless_missing(
        AsRef::<std::path::Path>::as_ref(&settings.path()),
        std::fs::remove_file(settings.path()),
    );
    link_format::Reported::reported(note_restore(id, None), "note that its restore is over");
}

/// The ID of agent `name`'s buckets, as their labels in your cloud
/// accounts say (`lnk storage find`), when they name exactly one: none
/// when they name none or several, or can't be asked, which `lnk storage
/// restore` then says.
fn labelled_id(name: &str) -> Option<String> {
    let found = link_core::lnk()
        .args(["storage", "find", "--owner"])
        .arg(format!("{}:{name}", link_agent::owners::AGENT))
        .stdin(Stdio::null())
        .output()
        .ok()
        .filter(|o| o.status.success())?;
    let found: Vec<serde_json::Value> = serde_json::from_slice(&found.stdout).ok()?;
    let mut ids: Vec<String> = found
        .iter()
        .filter_map(|b| {
            b["owner"]
                .as_str()?
                .parse::<link_storage_contract::Owner>()
                .ok()
        })
        .filter(|o| o.kind().as_str() == link_agent::owners::AGENT)
        .map(|o| o.id().to_string())
        .collect();
    ids.sort();
    ids.dedup();
    match ids.as_slice() {
        [one] if link_machine::machine::check_id(one).is_ok() => Some(one.clone()),
        _ => None,
    }
}

/// Agent `settings` here by its ID `id`, taken back, its folders laid
/// out and its settings saved: listed from now on, so its files folder is
/// one storage pulls into.
fn settle(settings: &mut Settings, id: &str) -> anyhow::Result<()> {
    use link_agent::settings::ids::{AGENTS, SERVICES};
    // Its own already, where a restore cut short goes on.
    if AGENTS.of(&settings.name).as_deref() != Some(id) {
        AGENTS.restore(id)?;
    }
    if let Some(service) = &settings.service
        && SERVICES.of(&settings.name).as_ref() != Some(service)
    {
        SERVICES.restore(service)?;
    }
    settings.id = Some(link_agent::settings::ids::workload(id)?);
    layout::lay_out(settings)?;
    settings.save()
}

/// Unpacks the harness's state from the files folder's backup
/// (`Backups/<harness>.tar`) into its home, and the agent's own
/// folder (`Backups/Agent.tar`, when the backup holds one); returns
/// the harness.
///
/// The files folder came from a bucket, written by the agent's harness,
/// so the archive's name picks only a harness there is to use here
/// ([`settings::harnesses`]: Link's, or one added from outside Link; the
/// first by name when several are there),
/// and of the archive only what that harness's adapter says is its state
/// comes, through staging ([`transfer::replace_state`]): never its
/// install or `.env`. It's opened without following a link.
pub(crate) fn unpack_backup(settings: &Settings) -> anyhow::Result<String> {
    let folder = settings.files().join(BACKUP);
    let none = || format!("no backup of its harness in {}", folder.display());
    // Its files alone, pushed with `lnk storage push` and never backed up:
    // they came back, and the agent itself only ever comes from a backup.
    let files_only = || {
        link_format::refused(anyhow!(
            "Its files came back to {}, but its bucket holds no backup of the agent: an agent \
             comes back only from the backup lnk agent backup makes while it lives",
            settings.files().display()
        ))
    };
    let dir = match open_backup_folder(&settings.files()) {
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Err(files_only()),
        opened => opened.within(format!("{} (a folder, not a link)", none()))?,
    };
    let names = dir.names().within(none())?;
    let archived: Vec<&str> = names
        .iter()
        .filter_map(|n| n.to_str()?.strip_suffix(".tar"))
        .filter(|n| {
            ![OWN_ARCHIVE, DATA_ARCHIVE]
                .iter()
                .any(|own| own.strip_suffix(".tar") == Some(*n))
        })
        .collect();
    if archived.is_empty() {
        return Err(files_only());
    }
    let harnesses: Vec<String> = settings::harnesses()
        .into_iter()
        .map(|(name, _)| name)
        .collect();
    let harness = archived
        .iter()
        .copied()
        .find(|h| harnesses.iter().any(|k| k == h))
        .ok_or_else(|| {
            link_format::refused(anyhow!(
                "{}: restoring takes the backup of a harness there is here ({}); one from \
                 outside Link is added first, with lnk module add --url <its URL>",
                none(),
                harnesses.join(", ")
            ))
        })?
        .to_string();
    let name = format!("{harness}.tar");
    let archive = folder.join(&name);
    let file = open_archive(&dir, &name, &archive)?;
    let state = state_of(&Adapter::find_or_add(&harness)?, settings)?;
    link_agent::adapter::set_aside::arrives(&settings.name)?;
    transfer::replace_state(file, &settings.box_of(&harness), &state, Links::Keep)
        .within(format!("unpacking {}", archive.display()))?;
    unpack_own(&dir, &folder, settings)?;
    Ok(harness)
}

/// Where `lnk agent backup` puts the harness's state in the files
/// folder, so `lnk storage push` carries it with the files.
pub(crate) const BACKUP: &str = "Backups";

/// The agent's own folder (`agent/`) in [`BACKUP`], beside its harness's
/// state: named as no harness is (a harness's name is lowercase).
pub(crate) const OWN_ARCHIVE: &str = "Agent.tar";

/// The agent's data (`~/.lnk/data/agents/<name>`) in [`BACKUP`], beside
/// its own folder's: named as no harness is.
pub(crate) const DATA_ARCHIVE: &str = "Data.tar";

/// What of the agent's own folder a backup carries, as a harness's state
/// is said: its instructions, skills and conversations' copies, which were
/// in its files before.
pub(crate) fn own_state() -> link_harness_contract::harness::State {
    link_harness_contract::harness::State {
        include: link_agent_contract::folder::SEEN
            .iter()
            .map(|c| format!("~/{}", c.directory()))
            .collect(),
        exclude: Vec::new(),
    }
}

/// What of the agent's data a backup carries: its conversations' events,
/// and the file driver's declared revision history. Memory's index is
/// made again, and its jobs aren't restored: a backup sits where the
/// agent writes, so nothing restored from it acts by itself.
pub(crate) fn data_state() -> link_harness_contract::harness::State {
    link_harness_contract::harness::State {
        include: std::iter::once(format!(
            "~/{}",
            link_store_contract::storage::Collection::Conversations.directory()
        ))
        .chain(
            link_store_contract::store::file::state_paths()
                .into_iter()
                .map(|path| format!("~/{}", path.display())),
        )
        .collect(),
        exclude: Vec::new(),
    }
}

/// Agent `settings`' own folder's archive and its data's, each with where it
/// goes and what of it a backup holds.
fn own_archives(
    settings: &Settings,
) -> [(
    &'static str,
    std::path::PathBuf,
    link_harness_contract::harness::State,
); 2] {
    let own = settings.folder();
    [
        (OWN_ARCHIVE, own.agent, own_state()),
        (DATA_ARCHIVE, own.data, data_state()),
    ]
}

/// Those of `own` that a backup in `dir` (at `folder`) holds, open, as
/// [`transfer::replace_states`] takes them.
fn open_own<'a>(
    dir: &Dir,
    folder: &std::path::Path,
    own: &'a [(
        &'static str,
        std::path::PathBuf,
        link_harness_contract::harness::State,
    )],
) -> anyhow::Result<
    Vec<(
        std::fs::File,
        &'a std::path::Path,
        &'a link_harness_contract::harness::State,
        Links,
    )>,
> {
    let names = dir.names()?;
    own.iter()
        .filter(|(name, ..)| names.iter().any(|n| n == name))
        .map(|(name, to, state)| {
            let file = open_archive(dir, name, &folder.join(name))?;
            Ok((file, to.as_path(), state, Links::Refuse))
        })
        .collect()
}

/// Puts back what a backup in `dir` (at `folder`) holds of the agent's
/// own folder and its data, each where the backup holds one.
fn unpack_own(dir: &Dir, folder: &std::path::Path, settings: &Settings) -> anyhow::Result<()> {
    let own = own_archives(settings);
    transfer::replace_states(open_own(dir, folder, &own)?, || Ok(()))
}

/// Writes archive `name` in the backup folder `open` (at `folder`) with
/// `write`, through a file of its own beside it, then put in its place:
/// its path. The harness may have left anything there, a link included:
/// a new file, never what a name points to, all through the folder's
/// handle.
pub(crate) fn write_archive(
    open: &Dir,
    folder: &std::path::Path,
    name: &str,
    write: impl FnOnce(std::fs::File) -> anyhow::Result<()>,
) -> anyhow::Result<std::path::PathBuf> {
    let archive = folder.join(name);
    let partial = archive.with_extension("tar.partial");
    let names = (
        std::ffi::OsString::from(name),
        std::ffi::OsString::from(format!("{name}.partial")),
    );
    match open.kind(&names.1) {
        Ok(Kind::Folder) => {
            return Err(link_format::refused(anyhow!(
                "{} is a folder: remove it to go on",
                partial.display()
            )));
        }
        Ok(_) => open.remove_file(&names.1)?,
        Err(_) => {}
    }
    write(
        open.create_new(&names.1, 0o600)
            .within(format!("writing {}", partial.display()))?,
    )?;
    open.rename(&names.1, &names.0)
        .within(format!("writing {}", archive.display()))?;
    Ok(archive)
}

/// `files`' backup folder, made if it's missing: its path, and the
/// folder, open. The harness writes the files folder, and a process of it
/// can outlive `lnk agent stop` (a `setsid` child on macOS): a link or a
/// file in its place (to `~/.ssh`, ...) is removed, never written
/// through, and the folder is opened without following a link, so what's
/// written through that handle lands in it, whatever takes its name after.
pub(crate) fn backup_folder(files: &std::path::Path) -> anyhow::Result<(std::path::PathBuf, Dir)> {
    let folder = files.join(BACKUP);
    std::fs::create_dir_all(files).within(format!("creating {}", files.display()))?;
    let parent = Dir::open(files).within(format!("opening {}", files.display()))?;
    let name = std::ffi::OsStr::new(BACKUP);
    match parent.kind(name) {
        Ok(Kind::Folder) | Err(_) => {}
        Ok(_) => parent.remove_file(name)?,
    }
    let open = parent.create_folder(name, 0o755).within(format!(
        "creating {} (a link? not following it)",
        folder.display()
    ))?;
    Ok((folder, open))
}

/// `files`' backup folder, opened without following a link: the harness
/// writes the files folder, and a link there to another agent's backup
/// folder is refused, whenever it's put there.
pub(crate) fn open_backup_folder(files: &std::path::Path) -> std::io::Result<Dir> {
    Dir::open(files)?.folder(std::ffi::OsStr::new(BACKUP))
}

/// The archive `name` in the backup folder `folder` (at `shown`), a file
/// of its own: not a link the harness made to another tar of the user's,
/// for `lnk` to unpack into its home, nor a pipe to hold it. Opened
/// without following a link, and checked on the handle it's read from.
pub(crate) fn open_archive(
    folder: &Dir,
    name: &str,
    shown: &std::path::Path,
) -> anyhow::Result<std::fs::File> {
    let file = folder
        .open_entry(std::ffi::OsStr::new(name))
        .within(format!("opening {} (a file, not a link)", shown.display()))?;
    ensure!(
        file.metadata().is_ok_and(|m| m.is_file()),
        "{} isn't a file: not opening it",
        shown.display()
    );
    Ok(file)
}

/// `lnk agent backup`: the files folder to your clouds, with the harness's
/// state (memory, conversations, skills) in it as `Backups/<harness>.tar`,
/// the agent stopped meanwhile. A bucket its first push makes is billed
/// by its cloud: `lnk storage push` asks, or `yes` (`--yes`) answers it.
pub fn backup(out: &mut Out, settings: &Settings, yes: bool) -> Result<Done, Report> {
    link_core::ensure("storage", "lnk agent backup")?;
    a_cloud(out, "Backing up")?;
    if service::foreground_running(&settings.name) {
        return Err(Report::error(sentence!(
            "{} runs in a terminal.",
            Name::new("agent", &settings.name)
        ))
        .why(prose!("Stop it there first."))
        .exit(Exit::Usage));
    }
    // Held to its end, and only where nothing else holds it: part of it, or
    // a copy a move left, would take its last backup's place.
    let held = crate::launching::holding::to_restart(settings)?;
    // Half brought in, its copy may hold secrets not taken out of it yet.
    crate::migrate::check_in(&settings.name)?;
    let running = link_agent::losses::serves(&settings.name);
    if running {
        out.block(Note(sentence!(
            "Stopping your agent while its files are copied."
        )));
    }
    service::stop(&settings.name)?;
    let files = settings.files();
    let name = settings.harness();
    out.hand_over();
    let pushed = (|| -> anyhow::Result<std::path::PathBuf> {
        let state = state_of(&Adapter::find(name)?, settings)?;
        let (folder, open) = backup_folder(&files)?;
        let archive = write_archive(&open, &folder, &format!("{name}.tar"), |file| {
            transfer::archive_state(file, &settings.box_of(name), &state)
        })?;
        // Its own folder's instructions, skills and conversations, and
        // its data's conversations' events, beside it.
        let own = settings.folder();
        let own_archive = write_archive(&open, &folder, OWN_ARCHIVE, |file| {
            transfer::archive_state(file, &own.agent, &own_state())
        })?;
        let data_archive = write_archive(&open, &folder, DATA_ARCHIVE, |file| {
            transfer::archive_state(file, &own.data, &data_state())
        })?;
        // A backup is this machine's copy, the latest: what changed since
        // the last one (the state, a conversation that grew) replaces it.
        // The state goes first, so it's kept even if a file fails.
        let state_pushed = link_core::lnk()
            .args(["storage", "push", "--replace"])
            .args(yes.then_some("--yes"))
            .arg(&archive)
            .arg(&own_archive)
            .arg(&data_archive)
            .status()
            .within("running lnk storage push")?;
        if !state_pushed.success() {
            return Err(link_format::child_failed(
                state_pushed,
                anyhow::anyhow!("backing up {name}'s state failed (above)"),
            ));
        }
        let files_pushed = link_core::lnk()
            .args(["storage", "push", "--replace"])
            .args(yes.then_some("--yes"))
            .arg(&files)
            .status()
            .within("running lnk storage push")?;
        if !files_pushed.success() {
            return Err(link_format::child_failed(
                files_pushed,
                anyhow::anyhow!("backing up {} failed (above)", files.display()),
            ));
        }
        Ok(archive)
    })();
    // Read while nothing changes them: the agent isn't back yet.
    let schedules = left_behind::schedules_missing(settings);
    let left =
        link_storage_contract::left_out(&files).within(format!("reading {}", files.display()));
    drop(held);
    if running {
        start_again(out, settings);
    }
    let archive = pushed?;
    let left = left?;
    out.block(Note(sentence!(
        "Its files, {}, and {}'s state and its own folder in them, {}, are in your clouds.",
        Path::new(&files),
        Name::new("harness", name),
        Path::new(&archive)
    )));
    let agent = Name::new("agent", &settings.name);
    Ok(left_behind::said(out, agent, schedules, &left))
}

/// Starts agent `settings` again after a backup or a restore stopped it.
pub(crate) fn start_again(out: &mut Out, settings: &Settings) {
    start_again_during(out, settings, None);
}

/// [`start_again`], as a part of move `move_id` (`lnk agent start
/// --during-move`): a move's take-back, which that move lets through.
pub(crate) fn start_again_during(out: &mut Out, settings: &Settings, move_id: Option<&str>) {
    out.hand_over();
    let mut start = link_core::lnk();
    start
        .arg("agent")
        .args(super::naming(&settings.name))
        .arg("start");
    if let Some(move_id) = move_id {
        start.args(["--during-move", move_id]);
    }
    let started = start
        .stdin(Stdio::null())
        .status()
        .is_ok_and(|s| s.success());
    if !started {
        out.block(
            Report::warning(sentence!("Your agent didn't start again."))
                .next(cmd!("lnk agent start"), "start it"),
        );
    }
}

/// `lnk agent restore` of an agent that's here: its harness's state
/// (memory, conversations, skills) replaced by the one in its last
/// backup, `Backups/<harness>.tar` pulled from your clouds, and its own
/// folder's instructions, skills and conversations by `Backups/Agent.tar`
/// beside it, the agent stopped meanwhile. Its files, settings and keys
/// stay as they are.
pub fn restore_state(
    out: &mut Out,
    settings: &Settings,
    yes: bool,
    no_start: bool,
) -> Result<Done, Report> {
    link_core::ensure("storage", "lnk agent restore")?;
    let agent = Name::new("agent", &settings.name);
    if service::foreground_running(&settings.name) {
        return Err(Report::error(sentence!("{} runs in a terminal.", &agent))
            .why(prose!("Stop it there first."))
            .exit(Exit::Usage));
    }
    let harness = settings.harness();
    let state = state_of(&Adapter::find(harness)?, settings)?;
    out.block(Text(prose!(
        "This replaces what {} knows as {} (its memory, conversations and skills) with its last \
         backup: what it learned since is lost. Its files, settings and keys stay.",
        Name::new("harness", harness),
        &agent
    )));
    let restore = out.ask(Question::confirm(sentence!("Restore?"), false).yes(yes))?;
    if !restore {
        return Ok(Done::success(sentence!("Nothing restored.")));
    }
    let name = format!("{harness}.tar");
    let archive = settings.files().join(BACKUP).join(&name);
    let own_archive = settings.files().join(BACKUP).join(OWN_ARCHIVE);
    let data_archive = settings.files().join(BACKUP).join(DATA_ARCHIVE);
    // Held to its end, and only where nothing else holds it. One cut short
    // goes on, from the backup that came then where none comes now.
    let held = crate::launching::holding::to_restore(settings)?;
    let id = settings.agent_id();
    let cut = id.map(restoring).transpose()?.flatten().is_some();
    // Stopped first: its owner running, storage pulls nothing into its
    // folder, which the agent could change meanwhile.
    let running = link_agent::losses::serves(&settings.name);
    if running {
        out.block(Note(sentence!(
            "Stopping your agent while its state is replaced."
        )));
    }
    service::stop(&settings.name)?;
    // The clouds' copy is the last backup: it replaces any here.
    out.hand_over();
    let pulled = link_core::lnk()
        .args(["storage", "pull", "--replace"])
        .arg(&archive)
        .arg(&own_archive)
        .arg(&data_archive)
        .stdin(Stdio::inherit())
        .status()
        .within("running lnk storage pull");
    let came = pulled.as_ref().is_ok_and(|p| p.success());
    if !came && cut && archive.is_file() {
        out.block(Note(sentence!(
            "No newer backup came: going on from {}, which came before.",
            Path::new(&archive)
        )));
    } else if !came || !archive.is_file() {
        drop(held);
        if running && !no_start && !cut {
            start_again(out, settings);
        }
        pulled?;
        return Err(Report::error(sentence!(
            "No backup of {}'s state came back from your clouds (above).",
            Name::new("harness", harness)
        )));
    }
    // Opened only now, by handle: the harness ran until `stop`, and could
    // have put a link to another agent's backup in place of the folder.
    // Its own folder's conversations go back with the harness's state:
    // what was said since the backup is lost from both, as asked. Noted
    // before anything of it goes, until all of it is in place.
    let replaced = open_backup_folder(&settings.files())
        .within(format!(
            "opening {} (a folder, not a link)",
            settings.files().join(BACKUP).display()
        ))
        .and_then(|folder| {
            let home = settings.box_of(harness);
            let own = own_archives(settings);
            let mut states = vec![(
                open_archive(&folder, &name, &archive)?,
                home.as_path(),
                &state,
                Links::Keep,
            )];
            states.extend(open_own(&folder, &settings.files().join(BACKUP), &own)?);
            // Noted first, so one cut off after this isn't started: then
            // whose doing its home is, which only what replaces it changes.
            transfer::replace_states(states, || {
                if let Some(id) = id {
                    note_restore(id, Some(Restore::State))?;
                }
                link_agent::adapter::set_aside::arrives(&settings.name)
            })
        });
    if let (Ok(()), Some(id)) = (&replaced, id) {
        note_restore(id, None)?;
    }
    // One that failed with only part of it back runs again only once it's
    // whole; one that replaced nothing is as it was.
    let whole = id.map(restoring).transpose()?.flatten().is_none();
    drop(held);
    if running && !no_start && whole {
        start_again(out, settings);
    }
    if let (Err(err), false) = (&replaced, whole) {
        return Err(Report::error(sentence!(
            "Only part of {}'s last backup is back, so it doesn't start.",
            &agent
        ))
        .why(Sentence::adopt(&format!("{err:#}")))
        .next(cmd!("lnk agent restore {}", &agent), "go on with it"));
    }
    replaced?;
    out.block(Note(sentence!(
        "Restored from {}, pulled from your clouds.",
        Path::new(&archive)
    )));
    Ok(Done::success(sentence!(
        "{}'s {} knows what it knew at its last backup.",
        &agent,
        Name::new("harness", harness)
    )))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backups_keep_the_file_drivers_declared_revision_history() {
        use link_store_contract::store::{Agent, Store as _, Written, file};
        let root = link_test_kit::TempDir::new("backup-revisions");
        let source = root.join("source");
        let agent = Agent {
            id: "aaaaaaaaaaaa".into(),
            owner: "me@box".into(),
        };
        let data = root.join("data");
        let driver = file::Folder::at(&source, &data, &agent.id).unwrap();
        let path = "instructions/instruction.md";
        let Written::Version(first) = driver.file_write(&agent, path, b"A", 0).unwrap() else {
            panic!("the first version was not written");
        };
        let last = driver.file_append(&agent, path, b"B").unwrap();
        let mut bytes = Vec::new();
        transfer::archive_state(&mut bytes, &data, &data_state()).unwrap();
        let mut archive = tar::Archive::new(std::io::Cursor::new(&bytes));
        let archived: Vec<_> = archive
            .entries()
            .unwrap()
            .map(|entry| entry.unwrap().path().unwrap().into_owned())
            .collect();
        for declared in file::state_paths() {
            assert!(
                archived.contains(&declared.join("next")),
                "missing declared revision state: {archived:?}"
            );
        }
        let mut own = Vec::new();
        transfer::archive_state(&mut own, &source, &own_state()).unwrap();
        // The actual owner archives, expanded in another fresh driver's
        // folders, preserve its high-water mark; inode changes receive new
        // versions.
        let (copied_own, copied_data) = (root.join("copied"), root.join("copied-data"));
        tar::Archive::new(std::io::Cursor::new(own))
            .unpack(&copied_own)
            .unwrap();
        tar::Archive::new(std::io::Cursor::new(bytes))
            .unpack(&copied_data)
            .unwrap();
        let copied = file::Folder::at(&copied_own, &copied_data, &agent.id).unwrap();
        let (body, version) = copied.file_read(&agent, path).unwrap().unwrap();
        assert_eq!(body, b"AB");
        assert!(version > last && last > first);
        assert!(matches!(
            copied.file_write(&agent, path, b"stale", first).unwrap(),
            Written::Stale(_)
        ));
    }

    /// A link the harness left for the backup folder is removed, never
    /// written through, and a linked archive is never opened.
    #[test]
    fn backups_never_follow_the_harness_links() {
        let root = link_test_kit::TempDir::new("backup-links");
        let (files, outside) = (root.join("files"), root.join("outside"));
        std::fs::create_dir_all(&files).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(outside.join("keys"), "mine").unwrap();

        std::os::unix::fs::symlink(&outside, files.join(BACKUP)).unwrap();
        let (folder, _) = backup_folder(&files).unwrap();
        assert!(std::fs::symlink_metadata(&folder).unwrap().is_dir());
        assert_eq!(
            std::fs::read_to_string(outside.join("keys")).unwrap(),
            "mine"
        );

        std::os::unix::fs::symlink(outside.join("keys"), folder.join("h.tar")).unwrap();
        let open = |name: &str| {
            let dir = open_backup_folder(&files)?;
            open_archive(&dir, name, &folder.join(name))
        };
        assert!(open("h.tar").is_err());
        std::fs::write(folder.join("real.tar"), "").unwrap();
        open("real.tar").unwrap();
        // A pipe is refused without waiting on it.
        use std::os::unix::ffi::OsStrExt;
        let pipe = std::ffi::CString::new(folder.join("p.tar").as_os_str().as_bytes()).unwrap();
        // SAFETY: a valid C string.
        assert_eq!(unsafe { libc::mkfifo(pipe.as_ptr(), 0o600) }, 0);
        assert!(open("p.tar").is_err());

        // The backup folder swapped for a link to another agent's, after
        // the pull: its archive is never opened.
        let other = root.join("other");
        std::fs::create_dir_all(&other).unwrap();
        std::fs::write(other.join("real.tar"), "theirs").unwrap();
        std::fs::rename(&folder, root.join("moved")).unwrap();
        std::os::unix::fs::symlink(&other, &folder).unwrap();
        assert!(open("real.tar").is_err());
    }
}
