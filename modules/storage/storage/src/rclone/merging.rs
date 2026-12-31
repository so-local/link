//! What rclone's own setup changed, saved: the config file's sections, and
//! on a Mac the Keychain's settings of those it renamed. A stop midway
//! leaves a list of what was being changed, and the next command settles
//! it, so no password is ever only where nothing reads it.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use anyhow::ensure;
use link_secretive::Secret;

use super::config::{
    KeychainList, Sections, add_section, key_account, keychain_list, locked, save_list, saved_list,
    section_names, section_of, without_section,
};

/// Saves in `config` what rclone's own setup changed: each section of
/// `after` that isn't as it was `before`, in place of the one there now,
/// and none of those it left alone, which another command may have
/// changed since. A setting kept in the Keychain stays there: rclone sees
/// none of those, so a section it renamed or copied has the settings of
/// the one it was, and takes its Keychain's too, and those of one it
/// removed stay, perhaps the only copy of a password, until one of that
/// name is given its own.
pub(super) fn merge(config: &Path, before: &str, after: &str) -> anyhow::Result<()> {
    ensure!(
        !after
            .lines()
            .any(|line| line.starts_with("RCLONE_ENCRYPT_")),
        "rclone encrypted its settings, which Link can't then read: nothing was changed"
    );
    let _held = locked(config)?;
    let mut text = std::fs::read_to_string(config)?;
    let names: BTreeSet<&str> = section_names(before).chain(section_names(after)).collect();
    let had = keychain_list(config)?;
    let mut to = had.clone();
    let (mut carried, mut given) = (Vec::new(), Vec::new());
    for name in names {
        let (old, new) = (section_of(before, name), section_of(after, name));
        if new == old {
            continue;
        }
        text = without_section(&text, name);
        let Some(settings) = new else {
            continue;
        };
        add_section(&mut text, name, &settings);
        let kept = had.get(name).into_iter().flatten();
        given.extend(
            kept.filter(|kept| settings.iter().any(|(key, _)| key == *kept))
                .map(|key| (name, key.clone())),
        );
        // Whatever its name had before, as when one is deleted and another
        // given its name. Only where one section alone was it: another's
        // password would open nothing. One that was there already takes
        // it only from one that no longer has those settings: another it
        // now matches still has its own.
        let there = old.is_some();
        let mut was = section_names(before)
            .filter(|was| section_of(before, was).as_ref() == Some(&settings))
            .filter(|was| had.contains_key(*was))
            .filter(|was| !there || section_of(after, was).as_ref() != Some(&settings));
        if let (Some(was), None) = (was.next(), was.next()) {
            carried.push((was, name));
        }
    }
    // All read before any is kept: two may have swapped names.
    let mut moves = Moves::default();
    for (was, name) in &carried {
        moves.taken.insert(name.to_string(), items_of(&had, was)?);
        if had.contains_key(*name) {
            moves.had.insert(name.to_string(), items_of(&had, name)?);
        }
    }
    for (was, _) in &carried {
        if section_of(after, was).is_none() {
            to.remove(*was);
        }
    }
    to.extend(keys_of(&moves.taken));
    // Set in the setup, so what the Keychain has isn't it any more.
    for (name, key) in given {
        if let Some(keys) = to.get_mut(name) {
            keys.retain(|kept| *kept != key);
        }
    }
    to.retain(|_, keys| !keys.is_empty());
    if carried.is_empty() && to == had {
        return Ok(link_files::write_private(config, text.as_bytes())?);
    }
    // One listed with nothing there has nothing to go back to.
    let mut from = had;
    from.extend(keys_of(&moves.had));
    let saves = link_digest::sha256(text.as_bytes());
    let text = marked(&text, &saves);
    let change = Change { saves, from, to };
    let done = moves
        .keep(config, change)
        .and_then(|()| Ok(link_files::write_private(config, text.as_bytes())?));
    if let Err(err) = done {
        return Err(moves.stopped(settle(config), &err));
    }
    settle(config)
}

/// A change to which section has which settings in the Keychain, saved
/// before the first of them and gone after the last. The config file says
/// which of the two it stopped at.
#[derive(Debug, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Change {
    /// The digest of the settings it ends with, which the config file
    /// saved with them names on its first line ([`marked`]).
    saves: String,
    /// What each section had, and what it's to have.
    #[serde(default)]
    from: Sections,
    #[serde(default)]
    to: Sections,
}

/// What every line that names a change starts with: a comment, to rclone.
const MARK: &str = "; Link's last change of these: ";

/// The line that says the change that `saves` this was saved.
fn mark(saves: &str) -> String {
    format!("{MARK}{saves}")
}

/// The config file `text` with that line first, in place of any before.
fn marked(text: &str, saves: &str) -> String {
    let rest = text.split_inclusive('\n').filter(|l| !l.starts_with(MARK));
    format!("{}\n{}", mark(saves), rest.collect::<String>())
}

/// What ends the name a cloud's settings have in the Keychain while its
/// own name is given others: no name of a cloud holds a colon.
const ASIDE: &str = ":before";

/// The name what section `name` had is kept aside under.
fn aside(name: &str) -> String {
    format!("{name}{ASIDE}")
}

/// Sections' settings in the Keychain, each with its value.
type Items = BTreeMap<String, Vec<(String, Secret)>>;

/// The items `listed` says section `name` has, of those that are there.
fn items_of(listed: &Sections, name: &str) -> anyhow::Result<Vec<(String, Secret)>> {
    let mut items = Vec::new();
    for key in listed.get(name).into_iter().flatten() {
        if let Some(value) = link_keychain::fetch(&key_account(name, key), None)? {
            items.push((key.clone(), value));
        }
    }
    Ok(items)
}

/// Which settings each section of `items` has.
fn keys_of(items: &Items) -> impl Iterator<Item = (String, Vec<String>)> {
    items.iter().map(|(name, items)| {
        let keys = items.iter().map(|(key, _)| key.clone());
        (name.clone(), keys.collect())
    })
}

/// The settings sections take from others, and what those had themselves.
#[derive(Default)]
struct Moves {
    taken: Items,
    had: Items,
}

impl Moves {
    /// Keeps what each section had aside, then what it takes: all of it
    /// listed first, with `change`.
    fn keep(&self, config: &Path, change: Change) -> anyhow::Result<()> {
        let mut sections = change.from.clone();
        for (name, keys) in keys_of(&self.had) {
            sections.insert(aside(&name), keys);
        }
        for (name, keys) in keys_of(&self.taken) {
            let listed = sections.entry(name).or_default();
            listed.extend(keys);
            listed.sort();
            listed.dedup();
        }
        let change = Some(change);
        save_list(config, &KeychainList { change, sections })?;
        let asides = self.had.iter().map(|(name, items)| (aside(name), items));
        let taken = self.taken.iter().map(|(name, items)| (name.clone(), items));
        for (name, items) in asides.chain(taken) {
            for (key, value) in items {
                link_keychain::stash(&key_account(&name, key), Some(value))?;
            }
        }
        Ok(())
    }

    /// What a setup that `err` stopped says, everything put back as it was
    /// or, as `back` says, not yet.
    fn stopped(&self, back: anyhow::Result<()>, err: &anyhow::Error) -> anyhow::Error {
        let changed = "the Keychain didn't take a cloud's password under its new name, so nothing \
                       of the setup was saved: unlock the Keychain, then run lnk storage rclone \
                       config again";
        let Err(failed) = back else {
            return link_format::refused(anyhow::anyhow!("{changed} ({err:#})"));
        };
        let kept: Vec<String> = self.had.keys().map(|name| aside(name)).collect();
        link_format::refused(anyhow::anyhow!(
            "{changed} ({err:#}). What they had couldn't be put back yet ({failed:#}): the \
             Keychain has it as {}, and the next lnk storage command puts it back",
            kept.join(" and ")
        ))
    }
}

/// [`settle`] for what only reads the Keychain's settings: with its lock,
/// taken only when something is to be settled.
pub(super) fn settled(config: &Path) -> anyhow::Result<()> {
    if saved_list(config)?.change.is_some() {
        drop(locked(config)?);
    }
    Ok(())
}

/// Ends the change the list says is under way, whose setup stopped: as it
/// was where the config file wasn't saved, and else as it was to be. A
/// Keychain that doesn't answer is an error, and all of it stays listed.
/// Its caller holds the config file's lock.
pub(super) fn settle(config: &Path) -> anyhow::Result<()> {
    let list = saved_list(config)?;
    let Some(change) = list.change else {
        return Ok(());
    };
    // Whatever else was written in it by hand since.
    let line = mark(&change.saves);
    let text = std::fs::read_to_string(config)?;
    let saved = text.lines().any(|at| at.trim_end() == line);
    let to = if saved { change.to } else { change.from };
    let ended = || -> anyhow::Result<()> {
        for (name, keys) in &list.sections {
            let Some(section) = name.strip_suffix(ASIDE).filter(|_| !saved) else {
                continue;
            };
            for key in keys {
                let value = link_keychain::fetch(&key_account(name, key), None)?;
                let at = key_account(section, key);
                // None aside: it stopped before any was written over.
                if value.is_some() && link_keychain::fetch(&at, None)? != value {
                    link_keychain::stash(&at, value.as_ref())?;
                }
            }
        }
        for (name, keys) in &list.sections {
            for key in keys {
                if !to.get(name).is_some_and(|kept| kept.contains(key)) {
                    link_keychain::delete(&key_account(name, key))?;
                }
            }
        }
        Ok(())
    };
    ended().map_err(|err| {
        link_format::refused(anyhow::anyhow!(
            "a setup of your clouds stopped before their passwords were all in place in the \
             Keychain, and they couldn't be now: unlock the Keychain, then try again ({err:#})"
        ))
    })?;
    save_list(
        config,
        &KeychainList {
            change: None,
            sections: to,
        },
    )
}
