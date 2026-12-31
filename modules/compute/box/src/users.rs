//! `lnk box user add`, `list` and `remove`, run on a box as root: a Linux user of
//! the box for each person, made with their own home, their key let in
//! only to their sandbox (`link_sandbox_contract::box_users`, which says where root
//! keeps them and how a session enters).

use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

use anyhow::{bail, ensure};
use link_box::cli::{UserAddArgs as UserAdd, UserRemoveArgs as UserRemove};
use link_box::said::{Asks, said, usage};
use link_format::{
    Done, Foreign, Name, Note, Out, Path as Shown, Question, Refuser, Report, Table, Text, Value,
    Verbatim, WithinExt, cmd, phrase, prose, sentence,
};
use link_sandbox_contract::box_users::{self, BoxUser, GROUP, Places};

/// One of `lnk box user`'s commands.
pub enum UserCommand {
    Add(UserAdd),
    List,
    Remove(UserRemove),
}

/// `lnk box user ...`.
pub fn user(out: &mut Out, command: UserCommand) -> anyhow::Result<Done> {
    let places = Places::here();
    // A box user is a login on a machine of its own: a box here is a
    // folder of this one.
    if let Some(name) = link_box::native::running_in() {
        return Err(usage(
            sentence!(
                "Couldn't run lnk box user in {}, which is a box here.",
                Name::new("box", &name)
            ),
            prose!(
                "A box's users are a machine's own logins, and a box here is a folder of this machine."
            ),
            cmd!("lnk box create <cloud>"),
            "make a box with users of its own in a cloud account",
        ));
    }
    if !link_machine::machine::kind()?.is_box() {
        return Err(usage(
            sentence!("Couldn't run lnk box user on this computer."),
            prose!("A box's users are a box's, and this machine is a computer."),
            cmd!("lnk box ssh <box>"),
            "open a shell on a box, then run sudo lnk box user there",
        ));
    }
    match command {
        UserCommand::List => list(out, &places),
        UserCommand::Add(add) => {
            as_root(&places)?;
            self::add(out, &places, add)
        }
        UserCommand::Remove(remove) => {
            as_root(&places)?;
            self::remove(out, &places, remove)
        }
    }
}

/// An error unless this runs as root, who alone makes users: or in a
/// test's stand-in box.
fn as_root(places: &Places) -> anyhow::Result<()> {
    // SAFETY: geteuid has no failure and touches no memory.
    let root = unsafe { libc::geteuid() } == 0;
    if !root && places.root == Path::new("/") {
        return Err(usage(
            sentence!("Couldn't change a box's users without root."),
            prose!("A box's users are root's to make."),
            cmd!("sudo lnk box user"),
            "run it as root",
        ));
    }
    Ok(())
}

fn add(out: &mut Out, places: &Places, add: UserAdd) -> anyhow::Result<Done> {
    let UserAdd {
        name,
        public_key,
        sandbox,
        yes,
    } = add;
    box_users::check_name(&name)?;
    let key = box_users::public_key(&public_key)?;
    // One add at a time: what another is making is never taken for what a
    // killed one left.
    root_dir(&places.users())?;
    let _adding = link_files::lock_of_folder(&places.users(), WAIT_UNSAID, || {
        link_format::aside(Note(sentence!(
            "Another lnk box user add is under way, so this waits for it."
        )));
    })?;
    let known = box_users::load(places, &name)?;
    if known.is_none() {
        undo_killed(places, &name)?;
    }
    if known.is_none() && user_exists(&name) {
        return Err(usage(
            sentence!(
                "Couldn't add {}, who is a user of this box already.",
                Name::new("user", &name)
            ),
            prose!("They are not a user lnk box user add made."),
            cmd!("lnk box user list"),
            "list the users it made",
        ));
    }
    let shown = Name::new("user", &name);
    let folder = match &known {
        Some(user) => user.folder.clone(),
        None => places.home(&name),
    };
    let kept = known.is_none() && is_kept(places, &name, &folder)?;
    install_programs(places)?;
    // Who reads their spec: they themselves where they're a user of the
    // machine already, whose folder is theirs to fill; root only where it
    // isn't yet, or is root's, kept from a user removed.
    let reader = known.as_ref().and_then(|_| ids_of(&name));
    // Their spec, read as it would be in their session (`~` their home),
    // kept absolute, checked and shown, all before anything is made.
    // No user's name has a dot, so it's never taken for one.
    let staged = places.users().join(format!("{name}.adding"));
    link_format::aside_unless_missing(&staged, std::fs::remove_dir_all(&staged));
    root_dir(&staged)?;
    let result = (|| {
        let absolute = as_them(
            places,
            reader,
            &folder,
            &["spec", "show", "--spec"],
            &sandbox,
            &[],
        )
        .within("reading their sandbox's spec")?;
        let spec = staged.join(format!("{name}.toml"));
        root_file(&spec, absolute.as_bytes())?;
        let folder_flag = folder.display().to_string();
        let opens = as_them(
            places,
            reader,
            &folder,
            &["enter", "--check", "--spec"],
            &spec,
            &["--folder", &folder_flag],
        )?;
        let mut opens_lines = Verbatim::new().lead(phrase!(
            "With {}, {}'s sandbox, besides their folder ({}), they open",
            Shown::new(&sandbox),
            &shown,
            Shown::new(&folder)
        ));
        for line in opens.lines() {
            opens_lines = opens_lines.line(link_format::clean(line));
        }
        out.now(opens_lines);
        if kept {
            out.now(Note(sentence!(
                "{} is there already, kept from an older user named {}: they get it with everything in it, though they may be someone else.",
                Shown::new(&folder),
                &shown
            )));
        }
        if !out.asks(Question::confirm(sentence!("Add them?"), true).yes(yes))? {
            return Err(said(Report::refusal(
                Refuser::Person,
                sentence!("Didn't add {}.", &shown),
            )));
        }
        Ok(spec)
    })();
    let spec = match result {
        Ok(spec) => spec,
        Err(err) => {
            link_format::aside_unless_missing(&staged, std::fs::remove_dir_all(&staged));
            return Err(err);
        }
    };
    let added = (|| {
        if known.is_none() {
            root_file(&making(places, &name), b"")?;
            new_user(places, &name, &folder, kept)?;
        }
        box_users::make_wire(places, &name)?;
        // Every other user's too, since the programs just installed look
        // for each one's. What's wrong with theirs is no reason to refuse
        // this one.
        for other in box_users::names(places)?.iter().filter(|n| **n != name) {
            if let Err(err) = box_users::make_wire(places, other) {
                out.block(
                    Report::warning(sentence!(
                        "What {}'s sessions reach isn't kept.",
                        Name::new("user", other)
                    ))
                    .why(link_box::said::words(&err)),
                );
            }
        }
        let user = BoxUser {
            folder: folder.clone(),
            key,
        };
        let dir = places.user(&name);
        root_dir(&dir)?;
        std::fs::rename(&spec, places.spec(&name)).within("keeping their spec")?;
        root_file(
            &dir.join("user.toml"),
            link_files::saved::print(&user)?.as_bytes(),
        )?;
        let line = box_users::line(places, &name, &user)?;
        root_file(&places.keys(&name), format!("{line}\n").as_bytes())
    })();
    link_format::aside_unless_missing(&staged, std::fs::remove_dir_all(&staged));
    if let Err(err) = added {
        // Taken away again, so the same add goes through once what
        // failed is put right.
        if known.is_none()
            && let Err(left) = undo(places, &name, kept.then_some(&*folder))
        {
            link_format::aside_failed(&format!("take {name} away again"), &left);
        }
        return Err(err);
    }
    made(places, &name)?;
    sshd_reads_them(out, places)?;
    out.block(Text(prose!(
        "They write only {}; scp and sftp work there.",
        Shown::new(&folder)
    )));
    Ok(
        Done::success(sentence!("{} can SSH in, into their sandbox.", &shown))
            .next(cmd!("lnk box user list"), "list the users"),
    )
}

/// How long an add waits for another before it says so.
const WAIT_UNSAID: std::time::Duration = std::time::Duration::from_secs(1);

/// The file there while an add makes new user `name`, and after it when
/// the add was killed. No user's name has a dot, so it's never one's.
fn making(places: &Places, name: &str) -> std::path::PathBuf {
    places.users().join(format!("{name}.making"))
}

/// New user `name` is made, or taken away again: no longer being made.
fn made(places: &Places, name: &str) -> anyhow::Result<()> {
    let making = making(places, name);
    match std::fs::remove_file(&making) {
        Err(err) if err.kind() != std::io::ErrorKind::NotFound => {
            Err(err).within(format!("removing {}", making.display()))
        }
        _ => Ok(()),
    }
}

/// What an add of `name` that was killed made, taken away, so the same
/// add goes through. Their folder stays, root's, as a removed user's does.
/// A user of that name outside [`GROUP`] was made otherwise since, and is
/// left alone.
fn undo_killed(places: &Places, name: &str) -> anyhow::Result<()> {
    if !making(places, name).exists() || (user_exists(name) && !in_group(name)?) {
        return Ok(());
    }
    link_format::aside(Note(sentence!(
        "An earlier add of {} was stopped, so what it made is taken away first.",
        Name::new("user", name)
    )));
    undo(places, name, Some(&places.home(name)))
}

/// Whether the machine's user `name` is in [`GROUP`].
fn in_group(name: &str) -> anyhow::Result<bool> {
    let output = link_secretive::process::command("id")
        .args(["-nG", name])
        .stdin(Stdio::null())
        .output()
        .within("running id")?;
    ensure!(
        output.status.success(),
        "id couldn't read {name}'s groups: {}",
        link_format::clean(String::from_utf8_lossy(&output.stderr).trim())
    );
    Ok(String::from_utf8_lossy(&output.stdout)
        .split_whitespace()
        .any(|group| group == GROUP))
}

/// Whether `folder`, where new user `name`'s goes, is there already, root's
/// alone since a removal kept it ([`keep_for_root`]). Refused when it's
/// anyone else's, or no folder: it isn't given away.
fn is_kept(places: &Places, name: &str, folder: &Path) -> anyhow::Result<bool> {
    use std::os::unix::fs::MetadataExt;
    match std::fs::symlink_metadata(folder) {
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(err) => Err(err).within(format!("reading {}", folder.display())),
        Ok(meta) if meta.is_dir() && places.owners.contains(&meta.uid()) => Ok(true),
        Ok(_) => Err(usage(
            sentence!(
                "Couldn't add {}, since {} is there already and isn't root's.",
                Name::new("user", name),
                Shown::new(folder)
            ),
            prose!(
                "It may be someone else's, so it isn't given to them: move it elsewhere and add them again, or add them by another name."
            ),
            cmd!("lnk box user list"),
            "list the users it made",
        )),
    }
}

/// A Linux user `name` with home `folder`, theirs alone: the one `kept`
/// from an older user of the name, with all in it, or a new one.
fn new_user(places: &Places, name: &str, folder: &Path, kept: bool) -> anyhow::Result<()> {
    // What a removal cut short left of an older user of this name.
    let wire = places.wire(name);
    link_format::aside_unless_missing(&wire, std::fs::remove_dir_all(&wire));
    host(link_secretive::process::command("groupadd").args(["-f", GROUP]))?;
    host(
        link_secretive::process::command("useradd")
            .args(["--create-home", "--home-dir"])
            .arg(folder)
            .args(["--shell", "/bin/sh", "--user-group", "--groups", GROUP])
            .arg(name),
    )?;
    if kept {
        // Theirs and their own group's.
        give(&format!("{name}:"), folder)?;
    }
    // useradd's default (`HOME_MODE`, often 755) lets every other user of
    // the box read it.
    close_folder(folder)
}

/// What an add of new user `name` made before it failed, removed: their
/// key first, and their home, unless it was `kept` from an older user:
/// then it's root's again.
fn undo(places: &Places, name: &str, kept: Option<&Path>) -> anyhow::Result<()> {
    for made in [places.user(name), places.wire(name)] {
        if made.exists() {
            std::fs::remove_dir_all(&made).within(format!("removing {}", made.display()))?;
        }
    }
    // Before they go: their ID is free from then on. One that can't be
    // is said once they're gone, so the same add can be tried again.
    let folder = kept
        .filter(|folder| folder.exists())
        .map_or(Ok(()), keep_for_root);
    let mut userdel = link_secretive::process::command("userdel");
    if kept.is_none() {
        userdel.arg("--remove");
    }
    // One never made, or gone already, is gone.
    if let Err(err) = host(userdel.arg(name))
        && user_exists(name)
    {
        return Err(err);
    }
    folder?;
    made(places, name)
}

fn list(out: &mut Out, places: &Places) -> anyhow::Result<Done> {
    let mut users = Vec::new();
    for name in box_users::names(places)? {
        if let Some(user) = box_users::load(places, &name)? {
            users.push((name, user));
        }
    }
    let listed: Vec<serde_json::Value> = users
        .iter()
        .map(|(name, user)| {
            serde_json::json!({
                "name": name,
                "folder": user.folder,
                "key": user.key,
                "sandbox": places.spec(name),
            })
        })
        .collect();
    out.reply(&link_actions::answer::output::<link_box::cli::Users>(
        &listed,
    )?);
    let mut table = Table::new(
        ["Name", "Folder", "Key", "Sandbox"],
        sentence!("No users on this box."),
    );
    for (name, user) in &users {
        let tail = &user.key[user.key.len().saturating_sub(8)..];
        table.row([
            Name::new("user", name).into(),
            Shown::new(&user.folder).into(),
            Value::from(format!("...{tail}")),
            Shown::new(places.spec(name)).into(),
        ]);
    }
    out.block(table);
    Ok(Done::shown().next(
        cmd!("sudo lnk box user add <name> --public-key <key> --sandbox <spec>"),
        "add one",
    ))
}

fn remove(out: &mut Out, places: &Places, remove: UserRemove) -> anyhow::Result<Done> {
    let UserRemove {
        name,
        delete_folder,
    } = remove;
    let Some(user) = box_users::load(places, &name)? else {
        return Err(usage(
            sentence!(
                "Couldn't find a user named {} on this box.",
                Name::new("user", &name)
            ),
            prose!("No user was added by that name."),
            cmd!("lnk box user list"),
            "list the users",
        ));
    };
    // Their key first: nothing lets them in while the rest goes. One
    // gone already (a remove cut short) is gone.
    match std::fs::remove_file(places.keys(&name)) {
        Err(err) if err.kind() != std::io::ErrorKind::NotFound => {
            return Err(err).within("removing their key");
        }
        _ => {}
    }
    // Their sessions ended, so none outlives them and userdel, which
    // refuses a user still running, goes ahead. None running is fine.
    match link_secretive::process::command("pkill")
        .args(["-KILL", "-u"])
        .arg(&name)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .output()
    {
        // Exit 1 is no process of theirs to end.
        Ok(output) if output.status.success() || output.status.code() == Some(1) => {}
        Ok(output) => link_format::aside_failed(
            "end the user's sessions",
            &format!(
                "pkill ended with {}: {}",
                output.status,
                String::from_utf8_lossy(&output.stderr).trim()
            ),
        ),
        Err(err) => link_format::aside_failed("end the user's sessions", &err),
    }
    // Their secrets in the keeper go before they do, so a user given
    // their name or their ID later never finds them.
    if let Some((uid, _)) = ids_of(&name) {
        link_secret_contract::keeper::remove_user(uid)
            .within("removing their secrets from the keeper")?;
    }
    // Before they go: their ID is free from then on.
    if !delete_folder {
        keep_for_root(&user.folder)?;
    }
    let mut userdel = link_secretive::process::command("userdel");
    if delete_folder {
        userdel.arg("--remove");
    }
    // Gone already where a remove was cut short after it.
    if let Err(err) = host(userdel.arg(&name))
        && (user_exists(&name) || places.root != Path::new("/"))
    {
        return Err(err);
    }
    if delete_folder && user.folder.exists() {
        // userdel leaves one its user doesn't own.
        std::fs::remove_dir_all(&user.folder)
            .within(format!("removing {}", user.folder.display()))?;
    }
    let wire = places.wire(&name);
    if wire.exists() {
        std::fs::remove_dir_all(&wire).within("removing the log of what they reached")?;
    }
    std::fs::remove_dir_all(places.user(&name)).within("removing what root kept of them")?;
    let _ = out;
    Ok(match delete_folder {
        true => Done::success(sentence!(
            "{} can't SSH in anymore, and their folder is gone.",
            Name::new("user", &name)
        )),
        false => Done::success(sentence!(
            "{} can't SSH in anymore; their folder stays at {}, root's alone.",
            Name::new("user", &name),
            Shown::new(&user.folder)
        )),
    }
    .next(cmd!("lnk box user list"), "list the users"))
}

/// Whether the machine has a user named `name`.
fn user_exists(name: &str) -> bool {
    let Ok(name) = std::ffi::CString::new(name) else {
        return false;
    };
    // SAFETY: a NUL-ended name; the entry it points to isn't kept.
    !unsafe { libc::getpwnam(name.as_ptr()) }.is_null()
}

/// The user and group IDs of the machine's user `name`, if there is one.
fn ids_of(name: &str) -> Option<(u32, u32)> {
    let name = std::ffi::CString::new(name).ok()?;
    // SAFETY: a NUL-ended name; the entry is read before any other call.
    let entry = unsafe { libc::getpwnam(name.as_ptr()) };
    // SAFETY: a non-null entry getpwnam returned, read at once.
    (!entry.is_null()).then(|| unsafe { ((*entry).pw_uid, (*entry).pw_gid) })
}

/// A new user's folder closed to everyone but them (700).
fn close_folder(folder: &Path) -> anyhow::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(folder, std::fs::Permissions::from_mode(0o700))
        .within("closing their folder to the box's other users")
}

/// What root's copy of `lnk-sandbox` prints for `lnk sandbox <args>
/// <file> <more>`, run as a session of theirs would be: `HOME` their
/// folder, nothing else of this user's, and as `ids` (theirs) where
/// they're a user already, so nothing they put in their folder is read
/// as root.
fn as_them(
    places: &Places,
    ids: Option<(u32, u32)>,
    folder: &Path,
    args: &[&str],
    file: &Path,
    more: &[&str],
) -> anyhow::Result<String> {
    use std::os::unix::process::CommandExt;
    let mut command = link_secretive::process::command(places.sandbox());
    if let Some((uid, gid)) = ids {
        // std drops root's other groups (`setgroups`) with its ID.
        command.uid(uid).gid(gid);
    }
    let output = command
        .args(args)
        .arg(file)
        .args(more)
        .env_clear()
        .env("HOME", folder)
        .env("PATH", "/usr/local/bin:/usr/bin:/bin")
        .stdin(Stdio::null())
        .output()
        .within("running lnk-sandbox")?;
    let text = String::from_utf8_lossy(&output.stdout).into_owned();
    if !output.status.success() {
        let why = String::from_utf8_lossy(&output.stderr);
        bail!(
            "{}",
            link_format::clean(why.trim().trim_start_matches("Error: "))
        );
    }
    Ok(text)
}

/// Root's copies of `lnk` and `lnk-sandbox` (those this `lnk` runs), in
/// a folder every user reaches and none writes: the box's own user's home
/// is closed to the rest. Replaced when they differ, so each `add`
/// brings them up to this `lnk`'s.
fn install_programs(places: &Places) -> anyhow::Result<()> {
    let lnk = link_core::lnk().get_program().to_owned();
    let lnk = Path::new(&lnk)
        .canonicalize()
        .within("can't find lnk, which a user's key runs")?;
    let sandbox =
        link_core::find_module("sandbox").within("the sandbox module isn't installed here")?;
    let dir = places.programs();
    root_dir(&dir)?;
    for (from, name) in [(lnk, "lnk"), (sandbox, "lnk-sandbox")] {
        let to = dir.join(name);
        let new = std::fs::read(&from).within(format!("reading {}", from.display()))?;
        if std::fs::read(&to).is_ok_and(|old| old == new) {
            continue;
        }
        root_write(&to, &new, 0o755)?;
    }
    Ok(())
}

/// sshd's drop-in for box users, written if it isn't, and sshd told.
fn sshd_reads_them(out: &mut Out, places: &Places) -> anyhow::Result<()> {
    let path = places.sshd();
    let text = places.sshd_text();
    if std::fs::read_to_string(&path).is_ok_and(|old| old == text) {
        return Ok(());
    }
    if let Some(dir) = path.parent() {
        root_dir(dir)?;
    }
    root_file(&path, text.as_bytes())?;
    let mut refused = String::new();
    let reloaded =
        ["ssh", "sshd"].into_iter().any(|unit| {
            match link_secretive::process::command("systemctl")
                .args(["reload", unit])
                .stdout(Stdio::null())
                .output()
            {
                Ok(output) if output.status.success() => true,
                Ok(output) => {
                    refused = String::from_utf8_lossy(&output.stderr).trim().to_string();
                    false
                }
                Err(err) => {
                    refused = err.to_string();
                    false
                }
            }
        });
    if refused.is_empty() {
        refused = "nothing".to_string();
    }
    if !reloaded {
        out.block(
            Report::warning(sentence!(
                "Couldn't reload sshd after writing {}.",
                Shown::new(&path)
            ))
            .why(prose!(
                "Until it reads the file again, a user's key opens nothing. systemctl said: {}.",
                Foreign::new(&refused)
            )),
        );
    }
    Ok(())
}

/// Runs one of the machine's own commands (`useradd`, ...), its output
/// said only when it fails.
/// A removed user's kept folder, made root's and closed to everyone else:
/// the next user `useradd` makes may be given the removed one's user ID,
/// and would own their files as they were.
fn keep_for_root(folder: &Path) -> anyhow::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    give("0:0", folder)?;
    std::fs::set_permissions(folder, std::fs::Permissions::from_mode(0o700))
        .within("closing their folder")
}

/// `folder` and all in it, made `owner`'s, as chown names one; a link in it
/// is, never what it leads to.
fn give(owner: &str, folder: &Path) -> anyhow::Result<()> {
    host(
        link_secretive::process::command("chown")
            .args(["-R", "--no-dereference", owner])
            .arg(folder),
    )
}

fn host(command: &mut Command) -> anyhow::Result<()> {
    let output = command
        .stdin(Stdio::null())
        .output()
        .within(format!("running {:?}", command.get_program()))?;
    ensure!(
        output.status.success(),
        "{:?} failed: {}",
        command.get_program(),
        link_format::clean(String::from_utf8_lossy(&output.stderr).trim())
    );
    Ok(())
}

/// A folder of root's, readable by all, written by root alone.
fn root_dir(path: &Path) -> anyhow::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::create_dir_all(path).within(format!("making {}", path.display()))?;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755))?;
    Ok(())
}

/// A file of root's, readable by all.
fn root_file(path: &Path, text: &[u8]) -> anyhow::Result<()> {
    root_write(path, text, 0o644)
}

/// `path` written whole with `mode`, in one rename: never half there.
fn root_write(path: &Path, text: &[u8], mode: u32) -> anyhow::Result<()> {
    use std::os::unix::fs::OpenOptionsExt;
    let new = path.with_extension(format!("new-{}", std::process::id()));
    link_format::aside_unless_missing(&new, std::fs::remove_file(&new));
    let written = (|| {
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(mode)
            .open(&new)?;
        file.write_all(text)?;
        file.sync_all()?;
        std::fs::rename(&new, path)
    })();
    if written.is_err() {
        link_format::aside_unless_missing(&new, std::fs::remove_file(&new));
    }
    written.within(format!("writing {}", path.display()))
}

#[cfg(test)]
mod tests {
    /// A user's spec is read as them where they're a user already: their
    /// IDs are the machine's, and a name it doesn't have has none.
    #[test]
    fn a_user_of_the_machine_is_read_as_themselves() {
        assert_eq!(super::ids_of("root"), Some((0, 0)));
        assert_eq!(super::ids_of("lnk-no-such-user"), None);
        assert_eq!(super::ids_of("bad\0name"), None);
    }

    /// Only a user in the box users' group is one an add made: a killed
    /// add's record never takes away another.
    #[test]
    fn a_user_made_otherwise_is_in_no_box_users_group() {
        assert!(!super::in_group("root").unwrap());
        assert!(super::in_group("lnk-no-such-user").is_err());
    }
}
