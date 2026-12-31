//! The storage module's part of a move and a backup: a cloud to back up
//! to, its JSON, and an agent's buckets put in place where it lands.

use std::io::Write;
use std::process::Stdio;

use link_format::{
    Exit, Foreign, Name, Out, Question, Report, Sentence, WithinExt, cmd, prose, sentence,
};

use super::journal::Journals;
use super::lock::try_moving_lock;

/// A cloud of the storage module's to back up to, for `doing`: when you
/// have none (`lnk storage list`), one made in a terminal, as you say
/// (`lnk storage create`), else what makes one said.
pub(crate) fn a_cloud(out: &mut Out, doing: &str) -> Result<(), Report> {
    let none = bucket_run(&["list", "--json"])
        .and_then(|clouds| clouds.as_array().map(Vec::is_empty))
        .unwrap_or(false);
    if !none {
        return Ok(());
    }
    let makes = || {
        Report::error(sentence!(
            "{} goes to a bucket in your clouds, and you have none yet.",
            doing
        ))
        .exit(Exit::Usage)
        .next(
            cmd!("lnk storage create <type>"),
            "make one (aws, gcp, s3 or drive --path <folder>)",
        )
    };
    if !out.can_ask() {
        return Err(makes());
    }
    let answer = out.ask(
        Question::text(sentence!(
            "Make one in: aws, gcp, s3 or drive <path> (empty: not now)?"
        ))
        .why(prose!(
            "{} goes to a bucket in your clouds, and you have none yet.",
            doing
        ))
        .default(""),
    )?;
    let words: Vec<&str> = answer.split_whitespace().collect();
    if words.is_empty() {
        return Err(makes());
    }
    out.hand_over();
    let made = link_core::lnk()
        .args(["storage", "create"])
        .args(backend_args(&words))
        .status()
        .within("running lnk storage create")?;
    if !made.success() {
        return Err(makes());
    }
    Ok(())
}

/// What `lnk storage create` takes for the words you answered: a
/// type, then a `drive`'s folder or an rclone type's `key=value`
/// settings.
fn backend_args(words: &[&str]) -> Vec<String> {
    let mut args = vec![words[0].to_string()];
    for rest in &words[1..] {
        match (words[0], rest.contains('=')) {
            ("drive", _) => args.extend(["--path".to_string(), rest.to_string()]),
            (_, true) => args.extend(["--setting".to_string(), rest.to_string()]),
            (_, false) => args.push(rest.to_string()),
        }
    }
    args
}

/// `lnk storage <args>`'s JSON, a failure to run or read returned rather
/// than swallowed: so a caller can tell "null" (read, and nothing) from
/// "couldn't read" (the error). A null comes back as `Value::Null`.
fn bucket_value(args: &[&str]) -> anyhow::Result<serde_json::Value> {
    let output = link_core::lnk()
        .arg("storage")
        .args(args)
        .stdin(Stdio::null())
        .output()
        .within("running lnk storage")?;
    // Not a refusal: a program Link ran failed, and its own words follow.
    anyhow::ensure!(
        output.status.success(),
        "lnk storage {}",
        crate::answered::why_failed(&output)
    );
    serde_json::from_slice(&output.stdout).within("reading what lnk storage printed")
}

/// `lnk storage <args>`'s JSON; none without the storage module, when it
/// fails, or when it says null.
pub(crate) fn bucket_run(args: &[&str]) -> Option<serde_json::Value> {
    link_core::find_module("storage")?;
    crate::answered::json_of::<serde_json::Value>(
        link_core::lnk()
            .arg("storage")
            .args(args)
            .stdin(Stdio::null()),
        "lnk storage",
    )
    .filter(|v| !v.is_null())
}

/// Whether agent `id` backs up to buckets of its own, by this computer's
/// record (`lnk storage export`, no cloud asked): whether to make a key,
/// never whether one is owed. A record that can't be read is said, and
/// makes none.
pub(crate) fn has_buckets(id: &str) -> bool {
    if link_core::find_module("storage").is_none() {
        return false;
    }
    let exported = link_agent::owners::agent_flag(id)
        .and_then(|owner| bucket_value(&["export", &owner[0], &owner[1]]));
    match exported {
        Ok(exported) => !exported.is_null(),
        Err(err) => {
            link_format::aside(
                Report::warning(sentence!("Couldn't read which buckets it backs up to."))
                    .why(Sentence::adopt(&format!("{err:#}"))),
            );
            false
        }
    }
}

/// The boxes whose key to agent `id`'s buckets is still to revoke: a move
/// couldn't, and nothing has since.
pub(crate) fn owed(id: &str) -> anyhow::Result<Vec<String>> {
    Ok(Journals::load(id)?.unrevoked)
}

/// After a move to a box that didn't finish, or was taken back: the key
/// made for that box, `made_for` (`lnk storage keys`, which replaces the
/// one before), revoked, and, where agent `id` stays on a box (`stays_on`), a new one
/// made and put in place there, so its backups go on. Here, it backs up
/// with your accounts, and needs none. Said when it can't be.
pub(crate) fn key_back(
    out: &mut Out,
    (id, name): (&str, &str),
    made_for: &str,
    stays_on: Option<&str>,
) {
    let Some(box_name) = stays_on else {
        // Coming home: the key the box had goes.
        revoke(out, (id, name), &[made_for.to_string()]);
        return;
    };
    // Staying on a box: a new key replaces the old and is put in place there.
    // Nothing to make where the agent has no bucket of its own to key.
    let Ok(owner) = link_agent::owners::agent_flag(id) else {
        return;
    };
    if !has_buckets(id) {
        return;
    }
    let given = super::machines::bucket_credentials(id).is_some_and(|credentials| {
        let mut adopting = serde_json::json!({}).into();
        with_credentials(&mut adopting, &credentials);
        let mut command = link_core::lnk();
        command
            .args(["box", "run", box_name, "--", "storage", "adopt"])
            .args(&owner)
            .stdout(Stdio::null());
        adopt(command, &adopting)
    });
    if !given {
        out.block(
            Report::warning(sentence!(
                "Your agent's backups on {} are off: the key the move made replaced its own, and \
                 no new one could be put in place there.",
                Foreign::new(box_name)
            ))
            .next(
                cmd!("lnk agent move --here --agent {}", Name::new("agent", name)),
                "move it here, where it backs up with your accounts, then there again",
            ),
        );
    }
}

/// Every key made for agent `id`'s buckets revoked (`lnk storage revoke`),
/// and the note that each of `boxes` has one kept or ended by whether that
/// worked. Why one may still work, in the storage module's words: it knows
/// each key it made, so its exit code alone says none is left, whatever
/// this computer records of the buckets now. Another box's note stays,
/// until this is asked of it.
pub(crate) fn try_revoke(id: &str, boxes: &[String]) -> anyhow::Result<Option<String>> {
    let stays = run_revoke(id)?;
    note_unrevoked(id, boxes, stays.is_some())?;
    Ok(stays)
}

/// `lnk storage revoke` for agent `id`: none once no key is left, else what
/// it says of those that are, without the commands it gives, since an
/// uninstall that shows this takes `lnk` with it.
fn run_revoke(id: &str) -> anyhow::Result<Option<String>> {
    let owner = link_agent::owners::agent_flag(id)?;
    if link_core::find_module("storage").is_none() {
        return Ok(Some("the storage module isn't installed".to_string()));
    }
    let output = link_core::lnk()
        .args(["storage", "revoke"])
        .args(&owner)
        .stdin(Stdio::null())
        .output()
        .within("running lnk storage revoke")?;
    if output.status.success() {
        return Ok(None);
    }
    let why = crate::answered::why_failed(&output);
    let said = why.split_once("\n\nNext\n").map(|(said, _)| said);
    Ok(Some(said.unwrap_or(&why).to_string()))
}

/// Every key made for the buckets of agent `id`, gone with the box it was
/// on, revoked, which ends every box's note of one. An error says why one
/// may still work.
pub(crate) fn revoke_now(id: &str) -> anyhow::Result<()> {
    let boxes = owed(id)?;
    if let Some(why) = run_revoke(id)? {
        anyhow::bail!(why);
    }
    note_unrevoked(id, &boxes, false)
}

/// The keys `boxes` had to reach agent `id`'s buckets revoked
/// ([`try_revoke`]). What can't be is said, and noted in the moves'
/// journal, so the next move or start of the agent here tries again
/// ([`revoke_again`]). Nothing without the storage module,
/// which made none.
pub(crate) fn revoke(out: &mut Out, (id, name): (&str, &str), boxes: &[String]) {
    if link_core::find_module("storage").is_none() {
        return;
    }
    let tried = try_revoke(id, boxes);
    if let Ok(None) = tried {
        return;
    }
    let by_hand = format!("lnk storage revoke --owner agent:{id}");
    let names = crate::and_list(boxes);
    let (names, agent) = (Foreign::new(&names), Name::new("agent", name));
    let (headline, why) = match tried {
        Ok(why) => (
            sentence!(
                "The key {} had to reach {}'s buckets may still work: the next move or start of \
                 {} here tries again to revoke it, and {} does it now.",
                names,
                &agent,
                &agent,
                Foreign::new(&by_hand)
            ),
            why.unwrap_or_default(),
        ),
        Err(err) => (
            sentence!(
                "The key {} had to reach {}'s buckets may still work: {} revokes it.",
                names,
                &agent,
                Foreign::new(&by_hand)
            ),
            format!("{err:#}"),
        ),
    };
    out.block(Report::warning(headline).why(Sentence::adopt(&why)));
}

/// The boxes' keys to agent `name`'s (`id`) buckets that earlier moves
/// couldn't revoke, tried again: by its next move, which holds the
/// agent's lock, before that makes a new key. Not while it's on a box,
/// whose own key it would revoke: its return tries that one, and the start
/// or move after it these.
pub(crate) fn revoke_again(out: &mut Out, id: &str, name: &str) -> anyhow::Result<()> {
    let boxes = Journals::load(id)?.unrevoked;
    if boxes.is_empty() || link_agent::moved::of_id(id)?.is_some_and(|note| !note.to.cloud) {
        return Ok(());
    }
    revoke(out, (id, name), &boxes);
    Ok(())
}

/// [`revoke_again`] by `lnk agent start` of it here: nothing while a move
/// holds it.
pub(crate) fn revoke_before_start(out: &mut Out, id: &str, name: &str) -> anyhow::Result<()> {
    if Journals::load(id)?.unrevoked.is_empty() {
        return Ok(());
    }
    let Some(_lock) = try_moving_lock(id)? else {
        return Ok(());
    };
    revoke_again(out, id, name)
}

/// Notes whether the keys `boxes` had to agent `id`'s buckets are still to
/// revoke (`owed`). Another box's note is left as it is.
pub(crate) fn note_unrevoked(id: &str, boxes: &[String], owed: bool) -> anyhow::Result<()> {
    let mut journals = Journals::load(id)?;
    let mut now = journals.unrevoked.clone();
    now.retain(|name| owed || !boxes.contains(name));
    for name in boxes {
        if owed && !now.contains(name) {
            now.push(name.clone());
        }
    }
    if journals.unrevoked == now {
        return Ok(());
    }
    journals.unrevoked = now;
    journals.save(id)
}

/// Agent `id`'s buckets put in place here (`lnk storage adopt`), from
/// what the stream and the header carry; said when they can't be.
pub(crate) fn adopt_buckets(
    out: &mut Out,
    id: &str,
    bucket: Option<&serde_json::Value>,
    credentials: Option<&link_secretive::Secret<link_secretive::Json>>,
) {
    if bucket.is_none() && credentials.is_none() {
        return;
    }
    let off = |out: &mut Out, why: &str| {
        out.block(Report::warning(sentence!("Its backups are off here.")).why(Sentence::adopt(why)))
    };
    if let Err(err) = link_core::ensure("storage", "Keeping its backups") {
        return off(out, &format!("{err:#}"));
    }
    let mut adopting: link_secretive::Secret<link_secretive::Json> = bucket
        .cloned()
        .unwrap_or_else(|| serde_json::json!({}))
        .into();
    // Credentials come only in the header, never in what the stream says
    // of its buckets; `lnk storage adopt` takes a credential only as `keys`
    // make it.
    if let Some(object) = adopting.expose_mut().as_object_mut() {
        object.remove("credentials");
    }
    if let Some(credentials) = credentials {
        with_credentials(&mut adopting, credentials);
    }
    let owner = match link_agent::owners::agent_flag(id) {
        Ok(owner) => owner,
        Err(err) => return off(out, &format!("{err:#}")),
    };
    let mut command = link_core::lnk();
    command.args(["storage", "adopt"]).args(owner);
    if !adopt(command, &adopting) {
        off(out, "lnk storage adopt failed (above)");
    }
}

/// `credentials`, as `lnk storage keys` made them, put in `adopting`.
fn with_credentials(
    adopting: &mut link_secretive::Secret<link_secretive::Json>,
    credentials: &link_secretive::Secret<link_secretive::Json>,
) {
    adopting.expose_mut()["credentials"] = credentials.duplicate().into_exposed().0;
}

/// Whether `command`, a `lnk storage adopt`, took `adopting` on its
/// standard input and succeeded.
fn adopt(
    mut command: std::process::Command,
    adopting: &link_secretive::Secret<link_secretive::Json>,
) -> bool {
    command
        .stdin(Stdio::piped())
        .spawn()
        .and_then(|mut child| {
            if let Some(mut input) = child.stdin.take() {
                let text = link_secretive::Secret::new(serde_json::to_vec(adopting.expose())?);
                input.write_all(text.expose())?;
            }
            child.wait()
        })
        .is_ok_and(|s| s.success())
}
