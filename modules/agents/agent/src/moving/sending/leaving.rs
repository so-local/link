//! What an agent leaves behind once it answers on another machine.

use super::*;

/// `lnk agent left`: agent `settings` answers on machine `to` now, so
/// this machine deletes its copy and keeps a note of where it went; with
/// no `to`, it's back with the computer this machine answers to, and
/// nothing of it stays here, a note among it. What every agent here
/// shared ends with the last ([`crate::stopping::helpers_ended`]).
pub(crate) fn left(
    out: &mut Out,
    settings: &Settings,
    to: Option<moved::Place>,
    leave: &Leave,
) -> anyhow::Result<Done> {
    ensure!(
        leave.lets_go(settings),
        "what says {} is elsewhere is of another agent: its copy here stays",
        settings.name
    );
    ensure!(
        !service::running_anywhere(&settings.name),
        "{} runs here: it can't have left",
        settings.name
    );
    // What it's held to when it comes back, kept before anything goes.
    if to.is_some() && settings.agent_id().is_some() {
        transfer::Known::leaving(settings)?;
    }
    let unsent = unsent(settings);
    let mut cleared = moved::leave(settings, to)?;
    if let Some(unsent) = unsent {
        out.block(unsent);
    }
    crate::services::on_stop(&settings.name, false);
    // A copy of it that came here for a move that never switched.
    if let Some(id) = settings.agent_id() {
        transfer::drop_staging(id);
    }
    // Its buckets' password is its own: it went with it, or it's said
    // with what left it.
    if let Some(id) = settings.agent_id()
        && link_core::find_module("storage").is_some()
        && let Ok(owner) = link_agent::owners::agent_flag(id)
    {
        let gone = link_core::lnk()
            .args(["storage", "leave"])
            .args(&owner)
            .stdin(Stdio::null())
            .status()
            .is_ok_and(|s| s.success());
        if !gone {
            cleared.left.push(format!(
                "its buckets' password, still kept here: lnk storage leave {} removes it",
                owner.join(" ")
            ));
        }
    }
    for note in cleared.notes {
        out.block(Note(Sentence::adopt(&note)));
    }
    crate::removing::left_behind(out, &Name::new("agent", &settings.name), &cleared.left);
    moved::prune();
    crate::stopping::helpers_ended();
    Ok(left_done(&settings.name))
}

/// The answers agent `settings`' connections couldn't send, which go with
/// what keeps them as it leaves: how many each.
fn unsent(settings: &Settings) -> Option<Report> {
    let mut each = Vec::new();
    for connection in settings.connections.keys() {
        match link_connection_contract::unsent(&bridge::state(&settings.name, connection)) {
            Ok(0) => {}
            Ok(1) => each.push(format!("1 answer on {connection}")),
            Ok(unsent) => each.push(format!("{unsent} answers on {connection}")),
            Err(err) => link_format::aside_failed(
                &format!("read what {connection} hadn't sent"),
                &format!("{err:#}"),
            ),
        }
    }
    (!each.is_empty()).then(|| {
        Report::warning(sentence!(
            "{} couldn't send {}, which didn't move with it: ask it again for what you need.",
            Name::new("agent", &settings.name),
            Foreign::new(&each.join(" or "))
        ))
    })
}

/// What `left` says once agent `name`'s copy is gone. The machine it left
/// is said in plain words: `left` may run there through a relay, and that
/// machine's own installation name is one the person may never have seen.
pub(super) fn left_done(name: &str) -> Done {
    Done::success(sentence!(
        "Deleted {}'s settings, state and keys from the machine it left.",
        Name::new("agent", name)
    ))
}
