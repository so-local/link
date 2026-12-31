//! A secret too long for one Keychain item, kept over several.
//!
//! Its text goes in parts, each an item of its own under a name made for
//! that one save (`<account>:part:<save>:<number>`). The account's own
//! item then names them: the save, how many there are, and the whole
//! secret's digest. That one item is what changes the secret, at once, so
//! a save cut anywhere leaves the old secret or the new one. The old
//! parts go last. Parts no item names are what a save or a removal cut
//! short left: they're never read, and the account's next save or removal
//! takes them. Those of an account with no item of its own go with any.

use anyhow::{bail, ensure};
use link_format::WithinExt;
use link_secretive::Secret;

use crate::constants::LINE_MAX;

/// What an item naming parts starts with. A secret that starts so itself
/// is kept in parts, however short, so the two are never confused.
const MARK: &str = "link-keychain-parts-1";

/// Between an account and its part's save and number.
const PART: &str = ":part:";

/// The name of part `number` of `account`'s save `save`.
fn part(account: &str, save: &str, number: usize) -> String {
    format!("{account}{PART}{save}:{number}")
}

/// The account and the save an item's name is a part of; none for an
/// account's own item.
pub(crate) fn part_of(name: &str) -> Option<(&str, &str)> {
    let (account, rest) = name.rsplit_once(PART)?;
    let (save, number) = rest.split_once(':')?;
    let made = !save.is_empty() && save.bytes().all(|b| b.is_ascii_hexdigit());
    (made && number.parse::<usize>().is_ok()).then_some((account, save))
}

/// What an account's own item says of its parts.
struct Parts {
    save: String,
    count: usize,
    digest: String,
}

impl Parts {
    /// What `item` says, or none when it's a secret itself.
    fn named_in(item: &Secret) -> anyhow::Result<Option<Self>> {
        let mut words = item.expose().split(' ');
        if !item.expose().starts_with(MARK) {
            return Ok(None);
        }
        let read = (words.next(), words.next(), words.next(), words.next());
        let (Some(MARK), Some(save), Some(count), Some(digest)) = read else {
            bail!("the item naming its parts is damaged");
        };
        Ok(Some(Self {
            save: save.into(),
            count: count
                .parse()
                .within("the item naming its parts is damaged")?,
            digest: digest.into(),
        }))
    }

    fn item(&self) -> Secret {
        Secret::new(format!(
            "{MARK} {} {} {}",
            self.save, self.count, self.digest
        ))
    }

    /// The secret `account`'s parts make, only when it's whole.
    fn joined(&self, account: &str) -> anyhow::Result<Secret> {
        let mut text = Secret::new(String::new());
        for number in 0..self.count {
            let part = crate::item(&part(account, &self.save, number))?.within(format!(
                "part {} of {} is gone",
                number + 1,
                self.count
            ))?;
            text = text.expose_map(|sofar| [sofar.as_str(), part.expose()].concat());
        }
        ensure!(
            digest(&text) == self.digest,
            "its parts aren't the ones it was saved in"
        );
        Ok(text)
    }
}

fn digest(secret: &Secret) -> String {
    link_digest::sha256(secret.expose().as_bytes())
}

/// The most bytes one item named `name` holds.
fn most(name: &str) -> usize {
    (LINE_MAX - crate::saving(name, "").len()) / 2
}

/// `text` in pieces of at most `most` bytes, none ending inside a
/// character: each item is text.
fn pieces(text: &str, most: usize) -> Vec<&str> {
    let mut pieces = Vec::new();
    let mut rest = text;
    while !rest.is_empty() {
        let (piece, after) = rest.split_at(rest.floor_char_boundary(most));
        pieces.push(piece);
        rest = after;
    }
    pieces
}

/// The secret kept as `account`, whole. One whose parts aren't all there
/// as they were saved is an error, never what's left of it.
pub(crate) fn load(account: &str) -> anyhow::Result<Option<Secret>> {
    loop {
        let Some(item) = crate::item(account)? else {
            return Ok(None);
        };
        let secret = match Parts::named_in(&item) {
            Ok(None) => return Ok(Some(item)),
            Ok(Some(parts)) => parts.joined(account),
            Err(why) => Err(why),
        };
        match secret {
            Ok(secret) => return Ok(Some(secret)),
            // Saved again as its parts were read: they went with the old one.
            Err(_) if crate::item(account)?.as_ref() != Some(&item) => {}
            Err(why) => {
                return Err(why).within(format!(
                    "the Keychain no longer holds all of {account}: save it again"
                ));
            }
        }
    }
}

/// Keeps `secret` as `account`, in one item where it fits.
pub(crate) fn save(account: &str, secret: &Secret) -> anyhow::Result<()> {
    let held = held()?;
    let saved = write(&held, account, secret);
    // The secret is kept, or not, by now: parts that stay harm nothing,
    // and go with the next save or removal.
    if let Err(why) = sweep(&held, account) {
        link_format::aside_failed(
            &format!("remove what {account} no longer uses from the Keychain"),
            &why,
        );
    }
    saved
}

fn write(held: &std::fs::File, account: &str, secret: &Secret) -> anyhow::Result<()> {
    let text = secret.expose();
    if text.len() <= most(account) && !text.starts_with(MARK) {
        return crate::put(held, account, secret);
    }
    let save = link_files::random_token()?;
    let pieces = pieces(text, most(&part(account, &save, text.len())));
    for (number, piece) in pieces.iter().enumerate() {
        crate::put(
            held,
            &part(account, &save, number),
            &(*piece).to_string().into(),
        )?;
    }
    // Each part is there, read back: the one change that counts.
    let parts = Parts {
        save,
        count: pieces.len(),
        digest: digest(secret),
    };
    crate::put(held, account, &parts.item())
}

/// Removes `account`, its own item first: what's cut short after it
/// leaves no secret, only parts that [`crate::accounts`] still lists.
pub(crate) fn remove(account: &str) -> anyhow::Result<()> {
    let held = held()?;
    crate::remove(&held, account)?;
    sweep(&held, account).within(format!(
        "{account} is removed, but the Keychain kept parts of it, each an item whose name \
         starts with {}:{account}{PART}",
        crate::SERVICE
    ))
}

/// Removes each part of `account` that its own item doesn't name, and
/// each of an account with no item of its own: every save holds the lock,
/// so none is still being written.
fn sweep(held: &std::fs::File, account: &str) -> anyhow::Result<()> {
    let names = crate::names()?;
    let left: Vec<_> = names
        .iter()
        .filter_map(|name| part_of(name).map(|(of, save)| (name, of, save)))
        .filter(|(_, of, _)| *of == account || !names.iter().any(|name| name == of))
        .collect();
    if left.is_empty() {
        return Ok(());
    }
    let used = match crate::item(account)? {
        Some(item) => Parts::named_in(&item)?.map(|parts| parts.save),
        None => None,
    };
    for (name, of, save) in left {
        if of != account || Some(save) != used.as_deref() {
            crate::remove(held, name)?;
        }
    }
    Ok(())
}

/// Held while an account changes, so no save takes the parts another is
/// still writing. It's in the runtime folder, which no sandbox reaches.
fn held() -> anyhow::Result<std::fs::File> {
    let runtime = link_files::layout::Root::Runtime.try_path()?;
    link_files::lock_file(
        &link_files::layout::Runtime::Locks
            .at(&runtime)
            .join("keychain"),
    )
}

#[cfg(all(test, unix))]
mod tests;
