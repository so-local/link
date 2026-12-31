//! [`layers`]: what a sandbox may do with each path its policy names, as
//! one list both systems enforce.
//!
//! The outermost path comes first, and of the layers above a path the
//! nearest decides, so nothing is opened, hidden or kept by when it's
//! said. Linux makes a mount of each in this order, and macOS a rule, the
//! last of which wins: neither has an order of its own, nor a step after
//! the list that opens anything again.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use crate::Common;
use crate::dotfiles::{Entry, Kind};
use crate::links::Found;
use crate::reopened::Seen;

/// What a sandbox may do with a path and all that's in it, up to the next
/// layer inside. Of two at one path, the later here holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Gets {
    /// Read it.
    Read,
    /// Read and write what's in it. The path itself stays what it is:
    /// never renamed, removed or replaced.
    Written,
    /// As [`Gets::Written`]: a folder above another layer, which could
    /// else be renamed, and made again with what the program wants there.
    Pinned,
    /// Read it, never write it: what runs outside the sandbox.
    Kept,
    /// Nothing.
    Hidden,
}

/// One path of a sandbox's, and what it gets.
#[derive(Clone, Debug, PartialEq)]
pub struct Layer<'a> {
    pub at: PathBuf,
    pub gets: Gets,
    /// What runs outside, where that's why it's here.
    pub entry: Option<&'a Entry>,
    /// A link, or what one leads to: macOS keeps both by path. On Linux
    /// one of a person's refuses the sandbox, and a run's is let be
    /// ([`crate::dotfiles::refuse_unkept`]).
    pub linked: bool,
}

/// The layers of `common`'s grants, and of the folders of a run's `own`,
/// which it writes though the policy hides where they are, and of its
/// `scratch`, temporary names of its own that hold something the policy
/// names. The outermost comes first.
///
/// What runs outside ([`Common::outside`]) follows what's in the folders,
/// which a program may have left there. So one only ever adds a layer: none
/// takes the place of another, and a link, which Linux mounts nothing for,
/// never counts as keeping what's in it.
pub fn layers<'a>(
    common: &'a Common,
    own: &'a [PathBuf],
    scratch: &'a [PathBuf],
) -> Vec<Layer<'a>> {
    // No grant opens a Safe or writes installed programs, nor writes a
    // folder either is in.
    let safe = |p: &Path| !common.hide.iter().any(|h| p.starts_with(h));
    let writable = |p: &Path| {
        let mut never = common.hide.iter().chain(&common.programs);
        !never.any(|h| p.starts_with(h) || h.starts_with(p))
    };
    let hidden: BTreeSet<&Path> = common
        .hide
        .iter()
        .chain(&common.programs)
        .chain(&common.closed)
        .filter(|path| !own.contains(path))
        .map(PathBuf::as_path)
        .collect();
    let given: BTreeSet<&Path> = common
        .write
        .iter()
        .chain(own)
        .map(PathBuf::as_path)
        .filter(|p| writable(p))
        .collect();
    let scratch = scratch.iter().map(PathBuf::as_path);
    let written: BTreeSet<&Path> = scratch
        .filter(|at| nearest(&hidden, at).is_none())
        .chain(given.iter().copied())
        .collect();
    let open = |path: &Path| nearest(&written, path) > nearest(&hidden, path);
    let mut all: Vec<Layer<'_>> = Vec::new();
    let mut add = |at: &Path, gets, entry, linked| {
        let at = at.to_path_buf();
        all.push(Layer {
            at,
            gets,
            entry,
            linked,
        });
    };
    for at in &hidden {
        add(at, Gets::Hidden, None, false);
    }
    // A path it's given and may not see stays hidden.
    for at in written.difference(&hidden) {
        add(at, Gets::Written, None, false);
    }
    let mut kept: BTreeSet<PathBuf> = BTreeSet::new();
    for entry in &common.outside {
        let path = entry.path();
        let linked = entry.kind == Kind::Link;
        let gets = if entry.pin { Gets::Pinned } else { Gets::Kept };
        // One it's given by name is written.
        let keeps = |at: &Path| open(at) && !given.contains(at);
        // What a link leads to is kept where it is, where that could be
        // written.
        let leads = linked.then(|| path.canonicalize().ok()).flatten(); // one that leads nowhere has none
        for at in [Some(&path), leads.as_ref()].into_iter().flatten() {
            if keeps(at) {
                add(at, gets, Some(entry), linked);
            }
        }
        // Nothing is in a file, whatever it was as it was looked at.
        let holds = gets == Gets::Kept && entry.kind != Kind::File && entry.stands();
        if holds && keeps(&path) {
            kept.insert(path);
        }
    }
    let kept: BTreeSet<&Path> = kept.iter().map(PathBuf::as_path).collect();
    let pinned = |at: &Path| open(at) && nearest(&written, at) > nearest(&kept, at);
    for at in &common.read {
        if !safe(at) || hidden.contains(at.as_path()) || written.contains(at.as_path()) {
            continue;
        }
        // One in a folder it writes is written with it. A folder there stays
        // where it is, and a file may be replaced, as an editor does.
        match open(at) {
            false => add(at, Gets::Read, None, false),
            true if pinned(at) && !at.is_file() => add(at, Gets::Pinned, None, false),
            true => {}
        }
    }
    // Above each layer: first those that hold on every system.
    for linked in [false, true] {
        let held: BTreeSet<&Path> = all
            .iter()
            .filter(|layer| !layer.linked && layer.entry.is_none_or(Entry::stands))
            .map(|layer| layer.at.as_path())
            .collect();
        let pins: BTreeSet<PathBuf> = all
            .iter()
            .filter(|layer| layer.linked == linked)
            .flat_map(|layer| layer.at.ancestors().skip(1))
            .filter(|above| pinned(above) && !held.contains(*above))
            .map(Path::to_path_buf)
            .collect();
        all.extend(pins.into_iter().map(|at| Layer {
            at,
            gets: Gets::Pinned,
            entry: None,
            linked,
        }));
    }
    all.sort_by(|a, b| {
        let key = |layer: &Layer<'_>| (depth(&layer.at), layer.gets);
        key(a).cmp(&key(b)).then_with(|| a.at.cmp(&b.at))
    });
    all
}

/// How many parts `path` has: one inside another has more.
pub(crate) fn depth(path: &Path) -> usize {
    path.components().count()
}

/// How deep the innermost of `among` that `path` is in, or is, lies; None
/// where it's in none.
fn nearest(among: &BTreeSet<&Path>, path: &Path) -> Option<usize> {
    path.ancestors()
        .find(|above| among.contains(above))
        .map(depth)
}

/// Why nothing starts where `path`, which is hidden, is in `closed`.
pub(crate) fn untold(path: &Path, closed: &Path) -> anyhow::Error {
    let opens = link_format::cmd!("chmod u+rx {}", closed.display().to_string().as_str());
    anyhow::anyhow!(
        "{} is hidden from the sandbox, but {} is closed to you, so it can't be covered. Open that \
         one, then start it again: {}",
        path.display(),
        closed.display(),
        opens.text()
    )
}

/// An error for one of `found`, what `common` hides, in one it opens, that
/// can't be told from one that isn't there: Linux covers only what is, so
/// what's hidden would open with the folder above it.
pub(crate) fn refuse_untold(common: &Common, found: &[Found]) -> anyhow::Result<()> {
    let home = common.read_home.then_some(&common.home);
    let opened = common.write.iter().chain(&common.read).chain(home);
    for one in found {
        if let Seen::Closed(closed) = &one.seen
            && opened.clone().any(|above| one.at.starts_with(above))
        {
            return Err(untold(&one.at, closed));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
