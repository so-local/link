//! A box's key to an agent's buckets that an earlier move home couldn't
//! revoke, revoked before a delete or an uninstall removes the agent,
//! while its records still name its owner; and how each says one it still
//! can't revoke, rather than leave it in your clouds without a word.

use link_agent::settings::Settings;
use link_format::{Foreign, Name, Out, Report, Sentence, cmd, prose, sentence};

/// A box's key to agent `id`'s (`agent`) buckets that an earlier move
/// home couldn't revoke, revoked before the delete removes anything of
/// it: once the agent is forgotten nothing would try again, and the box
/// would keep a working key to the buckets this delete leaves in your
/// clouds. Nothing where none is owed. One that still can't be revoked
/// refuses the delete with the agent whole, carrying the cloud's own
/// reason and the ways on; `leave_anyway` (from `--leave-cloud-key`) goes
/// on and leaves the key, saying which box keeps it, for which buckets.
pub(super) fn leftover_key(
    out: &mut Out,
    agent: &Settings,
    id: &str,
    leave_anyway: bool,
) -> Result<(), Report> {
    let shown = Name::new("agent", &agent.name);
    let owed = match crate::moving::buckets::owed(id) {
        Ok(owed) => owed,
        // Rather than delete blind to a key that may stay: the rerun
        // reads it again, and --leave-cloud-key accepts whatever stays.
        Err(err) if leave_anyway => {
            out.block(
                Report::warning(sentence!(
                    "Couldn't check whether a box keeps a key to {}'s buckets.",
                    &shown
                ))
                .why(Sentence::adopt(&format!("{err:#}"))),
            );
            return Ok(());
        }
        Err(err) => {
            return Err(Report::error(sentence!("Couldn't delete {}.", &shown))
                .why(prose!(
                    "Link couldn't check whether a box keeps a key to its buckets: {}.",
                    Foreign::new(&format!("{err:#}"))
                ))
                .next(cmd!("lnk agent delete {}", &shown), "try again")
                .next(
                    cmd!("lnk agent delete {} --leave-cloud-key", &shown),
                    "delete it anyway, leaving any such key",
                ));
        }
    };
    if owed.is_empty() {
        return Ok(());
    }
    let boxes = crate::and_list(&owed);
    let box_shown = Foreign::new(&boxes);
    // With the storage module gone, Link can't revoke here: the key stays,
    // and that's said, not forgotten in silence.
    if link_core::find_module("storage").is_none() {
        let revoke = link_agent::owners::agent_flag(id)
            .ok()
            .map(|owner| cmd!("lnk storage revoke --owner {}", &owner[1]));
        let why = match revoke {
            Some(revoke) => prose!(
                "The storage module is gone, so Link can't revoke it here; whoever holds it can still \
                 read {}'s buckets in your clouds until you do. Add it back, then run {}.",
                &shown,
                revoke
            ),
            None => prose!(
                "The storage module is gone, so Link can't revoke it here; whoever holds it can still \
                 read {}'s buckets in your clouds until you do.",
                &shown
            ),
        };
        out.block(
            Report::warning(sentence!(
                "The key {} had to {}'s buckets stays.",
                box_shown,
                &shown
            ))
            .why(why)
            .next(cmd!("lnk module add storage"), "add storage back first"),
        );
        return Ok(());
    }
    let reason = match crate::moving::buckets::try_revoke(id, &owed) {
        Ok(None) => return Ok(()),
        Ok(Some(reason)) => reason,
        // --leave-cloud-key was given, so a revoke that couldn't even run
        // leaves the key with a word, not a refusal naming that same flag.
        Err(err) if leave_anyway => {
            out.block(
                Report::warning(sentence!(
                    "Deleting {} and leaving the key {} had to its buckets.",
                    &shown,
                    box_shown
                ))
                .why(prose!(
                    "Link couldn't revoke it ({}), so whoever holds it can still read {}'s buckets in \
                     your clouds until you revoke it.",
                    Foreign::new(&format!("{err:#}")),
                    &shown
                )),
            );
            return Ok(());
        }
        Err(err) => {
            return Err(Report::error(sentence!(
                "Couldn't revoke the key {} had to {}'s buckets.",
                box_shown,
                &shown
            ))
            .why(Sentence::adopt(&format!("{err:#}")))
            .next(
                cmd!("lnk agent delete {} --leave-cloud-key", &shown),
                "delete it anyway, leaving the key",
            ));
        }
    };
    let owner = link_agent::owners::agent_flag(id).ok();
    let by_hand = owner
        .as_ref()
        .map(|owner| cmd!("lnk storage revoke --owner {}", &owner[1]));
    if leave_anyway {
        let why = match by_hand {
            Some(by_hand) => prose!(
                "It couldn't be revoked ({}), so whoever holds it can still read {}'s buckets in your \
                 clouds until you revoke it: {}.",
                Foreign::new(&reason),
                &shown,
                by_hand
            ),
            None => prose!(
                "It couldn't be revoked ({}), so whoever holds it can still read {}'s buckets in your \
                 clouds until you revoke it.",
                Foreign::new(&reason),
                &shown
            ),
        };
        out.block(
            Report::warning(sentence!(
                "Deleting {} and leaving the key {} had to its buckets.",
                &shown,
                box_shown
            ))
            .why(why),
        );
        return Ok(());
    }
    let why = match by_hand {
        Some(by_hand) => prose!(
            "The cloud wouldn't revoke it ({}), so whoever holds it would still read {}'s buckets in \
             your clouds once it's gone. Reconnect that cloud account and try again, or revoke \
             it by hand: {}.",
            Foreign::new(&reason),
            &shown,
            by_hand
        ),
        None => prose!(
            "The cloud wouldn't revoke it ({}), so whoever holds it would still read {}'s buckets in \
             your clouds once it's gone. Reconnect that cloud account and try again.",
            Foreign::new(&reason),
            &shown
        ),
    };
    Err(Report::error(sentence!(
        "Couldn't delete {}: the key {} had to its buckets is still to revoke.",
        &shown,
        box_shown
    ))
    .why(why)
    .next(
        cmd!("lnk cloud connect <cloud>"),
        "connect that cloud account again, then delete",
    )
    .next(
        cmd!("lnk agent delete {} --leave-cloud-key", &shown),
        "delete it anyway, leaving the key",
    ))
}

/// Revokes a box's key to agent `id`'s (`name`) buckets that an earlier
/// move home couldn't, as `lnk-agent uninstall` removes the agent and its
/// records still name its owner. One that can't be revoked, here or with
/// the storage module gone, is added to `stays` naming the box and where
/// the key lives, rather than left in your clouds without a word. It never
/// sends the person to `lnk`: an uninstall takes `lnk` with it.
pub(super) fn revoke_on_uninstall(id: &str, name: &str, stays: &std::cell::RefCell<Vec<String>>) {
    let owed = match crate::moving::buckets::owed(id) {
        Ok(owed) if owed.is_empty() => return,
        Ok(owed) => owed,
        Err(err) => {
            stays.borrow_mut().push(format!(
                "A box's key to {name}'s buckets may stay: Link couldn't check ({err:#})."
            ));
            return;
        }
    };
    let box_name = crate::and_list(&owed);
    if link_core::find_module("storage").is_none() {
        stays.borrow_mut().push(format!(
            "The key {box_name} had to {name}'s buckets stays: the storage module is gone. \
             Remove it where those buckets live."
        ));
        return;
    }
    match crate::moving::buckets::try_revoke(id, &owed) {
        Ok(None) => {}
        Ok(Some(reason)) => stays.borrow_mut().push(format!(
            "The key {box_name} had to {name}'s buckets stays: {reason}. Remove it where \
             those buckets live."
        )),
        Err(err) => stays.borrow_mut().push(format!(
            "The key {box_name} had to {name}'s buckets stays: {err:#}. Remove it where \
             those buckets live."
        )),
    }
}
