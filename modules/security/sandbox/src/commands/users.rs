//! What a box's users' sessions reach, for the box's owner: each user's
//! wire is in a folder of their own that root made
//! (`link_sandbox_contract::box_users`), read and set by running root's
//! `lnk-sandbox` as them there. So their files stay theirs, and nothing
//! they left is read as another user.

use std::path::Path;
use std::process::Stdio;

use anyhow::ensure;
use link_format::{Note, Out, WithinExt, sentence};
use link_sandbox_contract::box_users::{self, Places};
use link_sandbox_contract::box_workers;

/// This box's users, for the box's owner to reach; none for anyone else,
/// who'd be asked for sudo they don't have, or on a computer.
pub(super) fn names() -> anyhow::Result<Vec<String>> {
    let places = Places::here();
    // Run as one of them, on their wire: theirs alone.
    if link_files::try_installation_dir()?.starts_with(places.wires()) {
        return Ok(Vec::new());
    }
    let names = box_users::names(&places)?;
    match !names.is_empty() && box_workers::owns_box(&places)? {
        true => Ok(names),
        false => Ok(Vec::new()),
    }
}

/// Whether this box has users whose wires aren't this caller's to reach.
pub(super) fn others() -> anyhow::Result<bool> {
    let places = Places::here();
    Ok(
        !link_files::try_installation_dir()?.starts_with(places.wires())
            && !box_users::names(&places)?.is_empty()
            && !box_workers::owns_box(&places)?,
    )
}

/// Whether this is run for box user `name`, in their own folder.
pub(super) fn is(name: &str) -> anyhow::Result<bool> {
    Ok(link_files::try_installation_dir()? == Places::here().wire(name))
}

/// Says, to anyone but the box's owner, that its users' sessions aren't in
/// what they were just shown.
pub(super) fn say_left_out(out: &mut Out) -> anyhow::Result<()> {
    if others()? {
        out.block(Note(sentence!(
            "This box's users aren't shown: only its owner sees their sessions."
        )));
    }
    Ok(())
}

/// What `lnk sandbox <args>` prints, run as box user `name` on their wire.
pub(super) fn run_as(name: &str, args: &[&str]) -> anyhow::Result<String> {
    let places = Places::here();
    let wire = places.wire(name);
    // Their folder for home too: nothing in their own is read.
    let environment = [
        ("HOME", wire.as_path()),
        ("PATH", Path::new("/usr/bin:/bin")),
        (link_files::INSTALLATION_DIR_VAR, wire.as_path()),
    ];
    let mut command = match places.root == Path::new("/") {
        true => {
            let mut command = link_secretive::process::command("sudo");
            command.args(["-n", "-u", name, "--", "/usr/bin/env", "-i"]);
            for (variable, value) in environment {
                command.arg(format!("{variable}={}", value.display()));
            }
            command.arg(places.sandbox());
            command
        }
        // A test's stand-in box, whose users are all this one.
        false => {
            let mut command = link_secretive::process::command(places.sandbox());
            command
                .env_clear()
                .envs(environment)
                .env(box_users::TEST_ROOT, &places.root);
            command
        }
    };
    let output = command
        .args(args)
        .stdin(Stdio::null())
        .output()
        .within(format!("running lnk-sandbox as {name}"))?;
    ensure!(
        output.status.success(),
        "lnk-sandbox as {name} ended with {}: {}",
        output.status,
        link_format::clean(String::from_utf8_lossy(&output.stderr).trim())
    );
    String::from_utf8(output.stdout).within("its answer isn't text")
}

/// What `lnk sandbox <args>` answers as JSON for each of the box's users,
/// one who can't be read said and left out.
pub(super) fn answers<T>(
    args: &[&str],
    read: impl Fn(&str) -> anyhow::Result<T>,
) -> anyhow::Result<Vec<T>> {
    let mut answers = Vec::new();
    for name in names()? {
        match run_as(&name, args).and_then(|text| read(&text)) {
            Ok(answer) => answers.push(answer),
            Err(err) => link_format::aside_failed(&format!("read what {name} reached"), &err),
        }
    }
    Ok(answers)
}

/// Each of the box's users that `args` couldn't be run as, said why.
pub(super) fn failed(args: &[&str]) -> anyhow::Result<Vec<String>> {
    let mut failed = Vec::new();
    for name in names()? {
        if let Err(err) = run_as(&name, args) {
            link_format::aside_failed(&format!("reach {name}'s wire"), &err);
            failed.push(name);
        }
    }
    Ok(failed)
}
