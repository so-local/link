//! An agent this computer's note puts on a box, deleted there or gone with
//! the box: asked of the box, deleted there from here, and its note
//! forgotten once the box no longer has it, so nothing here outlives the
//! agent (`lnk agent delete`, `lnk agent list`, `lnk box delete`).

use std::process::Stdio;

use link_agent::moved::Note;
use link_format::{Done, Exit, Name, Note as Said, Out, Report, WithinExt, cmd, prose, sentence};

/// Box `name`'s own agents, as it lists them (`lnk agent list --json
/// --here` there): none when it doesn't answer; empty for a box with no
/// harness module, which runs no agent.
pub(crate) fn agents_on(name: &str) -> Option<Vec<serde_json::Value>> {
    let output = link_core::lnk()
        .args([
            "box", "run", name, "--", "agent", "list", "--json", "--here",
        ])
        .stdin(Stdio::null())
        .output()
        .ok()?;
    if link_core::modules::not_installed(&output.status) {
        return Some(Vec::new());
    }
    if !output.status.success() {
        return None;
    }
    let listed: serde_json::Value = serde_json::from_slice(&output.stdout).ok()?;
    Some(listed["agents"].as_array()?.clone())
}

/// Whether `agents`, a box's own, include the agent `note` puts there: by
/// its ID, or by its name while the note has none.
pub(crate) fn listed(note: &Note, agents: &[serde_json::Value]) -> bool {
    agents.iter().any(|agent| match &note.id {
        Some(id) => crate::listing::workload_of(agent).as_ref() == Some(id),
        None => agent["name"] == note.name.as_str(),
    })
}

/// Whether the agent `note` puts on a box is gone from it: the box lists
/// `agents` without it, and no move of it is under way here, which may
/// have it on neither machine for a moment.
pub(crate) fn gone(note: &Note, agents: &[serde_json::Value]) -> bool {
    !listed(note, agents)
        && !note
            .id
            .as_deref()
            .is_some_and(crate::moving::journal::under_way)
}

/// `note` forgotten: any key made for its box to reach the agent's
/// buckets revoked (`lnk storage revoke`), the copies of its own secrets
/// noted on that box no longer noted (they went with the agent there, or
/// with the box), then the note ends. A key that won't go keeps the note,
/// and is said, with what revokes it; so does the storage module gone,
/// which alone can say there's none, and a move of the agent that hasn't
/// ended, which may have it answering where it was going.
pub(crate) fn forget(note: &Note) -> Result<(), String> {
    if let Some(id) = &note.id
        && crate::moving::journal::under_way(id)
    {
        return Err(format!(
            "A move of your agent {} from {} hasn't ended, so it may run where it was going: \
             lnk agent move here --agent {} finds it.",
            note.name, note.to.name, note.name
        ));
    }
    if let Some(id) = &note.id
        && let Err(err) = crate::moving::buckets::revoke_now(id)
    {
        return Err(format!(
            "The key {} had to reach {}'s buckets may still work ({err:#}): lnk storage revoke --owner agent:{id} revokes it.",
            note.to.name, note.name
        ));
    }
    if let Some(service) = &note.service
        && let Err(err) = link_secret_contract::gone_from(service, &note.to)
    {
        return Err(format!(
            "Your secrets still note copies of {}'s own on {}: {err:#}. lnk secret list names \
             them, and lnk secret delete removes each.",
            note.name, note.to.name
        ));
    }
    for kept in note.clone().gone() {
        link_format::aside(Said(link_format::Sentence::adopt(&kept)));
    }
    Ok(())
}

/// Whether box `name` is no longer yours: this computer's boxes list it
/// no more, or as its cloud no longer having it. Unknown (no box module)
/// is never taken as gone.
fn box_gone(name: &str) -> bool {
    crate::moving::machines::boxes(true)
        .is_ok_and(|boxes| !boxes.iter().any(|b| b.name == name && !b.is_gone()))
}

/// `lnk agent delete <name>` of agent `name`, which `note` puts on a box:
/// deleted there (`lnk box run <box> -- agent delete`), as typed, then its
/// note forgotten. An agent the box no longer has, or whose box is gone
/// (listed so, or found so when it's asked), is only forgotten here,
/// which is said. A box that doesn't answer deletes nothing.
pub(crate) fn delete_on_box(
    out: &mut Out,
    name: &str,
    note: &Note,
    yes: bool,
    files: bool,
) -> Result<Done, Report> {
    let agent = Name::new("agent", name);
    let on = Name::new("box", &note.to.name);
    // A box deleted in its cloud is found so only once something tries to
    // reach it, as asking it for its agents does, which keeps it as gone.
    let mut lost = box_gone(&note.to.name);
    let agents = match lost {
        true => Some(Vec::new()),
        false => agents_on(&note.to.name).or_else(|| {
            lost = box_gone(&note.to.name);
            lost.then(Vec::new)
        }),
    };
    let Some(agents) = agents else {
        return Err(Report::error(sentence!(
            "Couldn't delete {}: your box {} didn't answer.",
            &agent,
            &on
        ))
        .why(prose!("Nothing of it was deleted."))
        .exit(Exit::Usage)
        .next(
            cmd!("lnk box start {}", &on),
            "start the box if it's stopped",
        ));
    };
    // A move of it from there that hasn't ended may have it answering
    // elsewhere, the box gone or not. Let go before the box is asked, which
    // holds it itself.
    if let Some(id) = &note.id {
        drop(crate::launching::holding::to_delete(
            out,
            (name, id),
            Some(&note.to),
        )?);
    }
    if lost {
        forgotten(out, note)?;
        return Ok(Done::success(sentence!(
            "Deleted {} here: your box {} is gone from its cloud, and it with it.",
            &agent,
            &on
        )));
    }
    if gone(note, &agents) {
        forgotten(out, note)?;
        return Ok(Done::success(sentence!(
            "{} is no longer on your box {}, so this computer forgot it.",
            &agent,
            &on
        )));
    }
    out.hand_over();
    let status = link_core::lnk()
        .args(["box", "run", &note.to.name, "--", "agent", "delete", name])
        .args(yes.then_some("--yes"))
        .args(files.then_some("--delete-files"))
        .status()
        .within("running lnk box run")?;
    if !status.success() {
        return Ok(Done::passed(status.code().unwrap_or(1)));
    }
    // Kept there when its owner said no: the note stays with it.
    if agents_on(&note.to.name).is_some_and(|agents| gone(note, &agents)) {
        forgotten(out, note)?;
    }
    Ok(Done::shown())
}

/// [`forget`], a key that won't go said as an error that keeps the note.
fn forgotten(out: &mut Out, note: &Note) -> Result<(), Report> {
    forget(note).map_err(|stays| {
        Report::error(sentence!(
            "Couldn't forget {}.",
            Name::new("agent", &note.name)
        ))
        .why(link_format::Sentence::adopt(&stays))
    })?;
    if link_core::find_module("storage").is_some() {
        out.block(Said(sentence!("Its buckets stay in your clouds.")));
    }
    Ok(())
}
