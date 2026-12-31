//! What each start of a sandbox mounts, decided once, as it starts.
//!
//! A command may be saved, as a service's is, and started long after. So
//! what's saved is only what its policy says ([`Paths`]), and nothing that
//! was seen as it was wrapped. Each start looks at every path a single time
//! while it holds the list of what every sandbox here has ([`super::locked`]):
//! what's there, what a run left there, what's a link. By that look it's told
//! which placeholders to make, what to sweep as it ends, and what to mount,
//! so none of these can be about another moment than the rest. A start that
//! keeps nothing in what it writes looks once too, and leaves the list alone.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use anyhow::{Context, bail, ensure};
use link_format::{Foreign, Note, aside, sentence};
use serde::{Deserialize, Serialize};

use super::within::{self, Kept};
use super::{Listed, Theirs, command_at, have, kept_open, let_go, links};
use crate::constants::MOUNTS_HERE;
use crate::dotfiles::{self, Entry};
use crate::layers::{Gets, refuse_untold};
use crate::links::{Found, Given};
use crate::linux::bwrap::{self, Machine, Shown};
use crate::reopened::{Is, Seen};
use crate::rules::link_folders;
use crate::{Common, Rules};

/// What a saved command keeps of its sandbox's paths: what each gets.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Paths {
    /// Its policy's, what's hidden as it was named.
    common: Common,
    /// What it sees of the machine beside.
    machine: Machine,
    /// The folders of the run's own that it writes.
    own: Vec<PathBuf>,
    /// Link's data folders, where no person's project lives.
    data: Vec<PathBuf>,
    /// Link's own folders, where what's hidden is made if it isn't there.
    roots: Vec<PathBuf>,
}

/// What one start decided.
pub(super) struct Start {
    pub(super) mounts: Vec<Shown>,
    /// Every mount of the sandbox's, those among them, as bubblewrap is given
    /// them.
    pub(super) words: Vec<String>,
    /// Each place a hook manager reads, and the link there now.
    pub(super) links: links::Places,
    /// What another run's program had made as this one started.
    pub(super) theirs: Theirs,
}

impl Paths {
    pub(crate) fn of(rules: &Rules) -> anyhow::Result<Self> {
        use link_files::layout::Root;
        let roots = [Root::Home.try_path()?, Root::Hidden.try_path()?];
        Ok(Self {
            common: Common {
                closed: rules.common.named.clone(),
                ..rules.common.clone()
            },
            machine: Machine::of(&rules.linux),
            own: rules.linux.own.clone(),
            data: link_folders(),
            roots: roots.iter().map(|root| crate::resolve(root)).collect(),
        })
    }

    /// Link's data folders.
    pub(super) fn data(&self) -> &[PathBuf] {
        &self.data
    }

    /// `text`, as a saved command holds it.
    pub(super) fn read(text: &str) -> anyhow::Result<Self> {
        let read: Self = serde_json::from_str(text)?;
        let common = &read.common;
        let lists = [
            &common.write,
            &common.open,
            &common.keep,
            &common.read,
            &common.hide,
            &common.programs,
            &common.closed,
            &read.own,
            &read.data,
            &read.roots,
        ];
        let machines = read.machine.hosts.iter().chain(&read.machine.resolv);
        let named = lists.into_iter().flatten().chain([&common.home]);
        for path in named.chain(machines) {
            ensure!(path.is_absolute(), "{} isn't from /", path.display());
        }
        Ok(read)
    }

    /// Has what these need while run `me` goes on, by `listed`, the list in
    /// `dir`, and says what to mount. What runs that are gone left goes
    /// first; what couldn't be taken away is kept read only.
    pub(super) fn start(&self, listed: &mut Listed, dir: &Path, me: &str) -> anyhow::Result<Start> {
        let left = let_go(listed, dir, &self.data, None, &Theirs::new());
        if !left.is_empty() {
            link_format::aside_failed("take away what an earlier run left", &kept_open(&left));
        }
        let mut common = self.kept()?;
        // An empty folder another run keeps in place of a repository's HEAD is
        // no person's to write in.
        for entry in common.outside.iter_mut().filter(|entry| entry.pin) {
            let (path, mut kept) = (entry.path(), listed.records.iter());
            entry.pin = !kept.any(|record| record.keeps(&path));
        }
        // Nor is another run's placeholder anything that's there.
        for entry in common
            .outside
            .iter_mut()
            .filter(|one| one.swept && !one.pin)
        {
            let (path, mut kept) = (entry.path(), listed.records.iter());
            entry.exists &= !kept.any(|record| record.keeps(&path));
        }
        let left = |entry: &Entry| entry.managed && links::is_left(&listed.links, &entry.path());
        for link in dotfiles::refuse_unkept(&common.outside, left)? {
            aside(Note(sentence!(
                "{} is a link made while a sandbox ran here, so it isn't kept read only: look at \
                 where it leads before a hook manager reads it, or remove it.",
                Foreign::new(&link.display().to_string())
            )));
        }
        let links = links::now_in(common.outside.iter().map(|entry| &entry.folder));
        let (mut wanted, swept) = (
            dotfiles::wanted(&common.outside),
            dotfiles::swept(&common.outside),
        );
        // What was made there before is the program's again.
        let again = swept.iter().filter_map(|one| within::kept(one, &self.data));
        let again: Vec<Kept> = again.collect();
        wanted.extend(again.iter().map(|kept| kept.over.clone()));
        let mut theirs = Theirs::new();
        for entry in common.outside.iter().filter(|entry| entry.exists) {
            let path = entry.path();
            if listed.records.iter().any(|r| r.sweep && r.path == path) {
                theirs.extend(super::which(&path).map(|which| (path, which)));
            }
        }
        have(listed, dir, &wanted, &swept, me)?;
        for entry in &mut common.outside {
            // Another run's to take away, whenever that one ends.
            let sweeps = |path| listed.records.iter().any(|r| r.sweep && r.path == path);
            entry.swept |= entry.exists && sweeps(entry.path());
        }
        let start = self.decided(common, links, &again)?;
        Ok(Start { theirs, ..start })
    }

    /// What to mount where nothing is kept in what this writes, and so
    /// nothing is listed: None where something is, or may be. Whoever runs a
    /// command another user wrapped can't write that one's list.
    pub(super) fn unlisted(&self) -> anyhow::Result<Option<Start>> {
        let kept = dotfiles::kept(&self.common.write, &self.common.open);
        if !kept.is_empty() || !self.common.keep.is_empty() {
            return Ok(None);
        }
        let common = self.kept()?;
        match common.outside.is_empty() {
            true => self.decided(common, links::Places::new(), &[]).map(Some),
            false => Ok(None),
        }
    }

    /// The policy, with what it keeps in what's written, by a look now.
    fn kept(&self) -> anyhow::Result<Common> {
        let named = crate::reopened::again(&self.common)?;
        let mut common = self.common.clone();
        common.outside = dotfiles::of(&common.write, &common.open, &named, &self.data);
        let keep = &common.keep;
        crate::keeping::add(&mut common.outside, &common.write, keep, &self.data)?;
        // Nothing is made in a folder that isn't there, nor in place of one
        // the sandbox is given itself.
        let given = &common.write;
        common.outside.retain(|entry| {
            entry.folder.is_dir() && (entry.exists || !given.contains(&entry.path()))
        });
        Ok(common)
    }

    /// What to mount by `common`, whose placeholders are made, and what's
    /// written `again` over some of them.
    fn decided(
        &self,
        mut common: Common,
        links: links::Places,
        again: &[Kept],
    ) -> anyhow::Result<Start> {
        // Only now: what's hidden may be where a placeholder was just made.
        let there = self.look(&mut common)?;
        let mut mounts = bwrap::shown(&common, &self.own);
        for mount in mounts.iter_mut().filter(|one| one.gets == Gets::Hidden) {
            mount.later = !covers(mount, &there, &common);
        }
        say_files(&mounts, &common);
        let again = again
            .iter()
            .map(|kept| Shown::from_elsewhere(&kept.from, kept.over.folder.join(&kept.over.rel)));
        mounts.extend(again);
        // All that's kept there is seen only where it's mounted.
        let folders = common.outside.iter().filter(|entry| entry.swept);
        let folders: BTreeSet<&Path> = folders.map(|entry| entry.folder.as_path()).collect();
        for at in folders.into_iter().filter_map(within::all) {
            let meta = at.symlink_metadata();
            let is = Is::of(&meta.with_context(|| format!("looking at {}", at.display()))?);
            mounts.push(Shown::hidden(at, is));
        }
        let words = bwrap::mounted(&self.machine, &common, &mounts);
        Ok(Start {
            mounts,
            words,
            links,
            theirs: Theirs::new(),
        })
    }

    /// Finds each path `common` hides, once, and says what's there. An error
    /// is one that can't be told in what the sandbox is given.
    fn look(&self, common: &mut Common) -> anyhow::Result<BTreeMap<PathBuf, Is>> {
        let home = common.read_home.then_some(&common.home);
        let home = home.map(std::slice::from_ref).unwrap_or_default();
        let given = Given {
            write: &common.write,
            seen: &[&common.read, &self.own, home],
        };
        let find = |paths: &[PathBuf]| crate::links::hidden(paths, &given);
        let mut closed = find(&common.closed)?;
        let (hide, programs) = (find(&common.hide)?, find(&common.programs)?);
        // Every closed folder in Link's own roots exists, so a mount covers
        // it however late what's in it is made.
        bwrap::make_closed(&mut closed, &self.roots)?;
        let at = |found: &[Found]| found.iter().map(|one| one.at.clone()).collect();
        (common.closed, common.hide) = (at(&closed), at(&hide));
        common.programs = at(&programs);
        closed.extend(hide.into_iter().chain(programs));
        refuse_untold(common, &closed)?;
        let there = closed.into_iter().filter_map(|one| match one.seen {
            Seen::There(is) => Some((one.at, is)),
            Seen::Missing | Seen::Theirs | Seen::Closed(_) => None,
        });
        Ok(there.collect())
    }
}

/// Whether `mount`, which hides a path, covers something, and has it do so by
/// what's `there`: an empty folder covers a folder, and an empty device what
/// isn't one. Where there's nothing none does yet, or bubblewrap would make it
/// in the folder above, nor in a folder of another user's that no program of
/// this one's can look in. Link's own Safes are covered always.
fn covers(mount: &mut Shown, there: &BTreeMap<PathBuf, Is>, common: &Common) -> bool {
    mount.which = there.get(&mount.at).copied();
    if mount.which.is_some_and(|is| !is.folder) {
        mount.over_a_file();
    }
    mount.which.is_some() || common.hide.contains(&mount.at)
}

/// Says each file of `mounts` that's hidden in a folder `common` shows: the
/// mount over it goes with it, until it's covered again
/// ([`crate::linux::covers`]).
fn say_files(mounts: &[Shown], common: &Common) {
    let home = common.read_home.then_some(&common.home);
    let shown = || common.write.iter().chain(&common.read).chain(home);
    let files: Vec<String> = mounts
        .iter()
        .filter(|mount| mount.hides_a_file() && shown().any(|at| mount.at.starts_with(at)))
        .map(|mount| mount.at.display().to_string())
        .collect();
    if !files.is_empty() {
        aside(Note(sentence!(
            "A program that reads all the while can catch a hidden file in the moment it's saved, \
             so hide its folder instead where you can: {}.",
            Foreign::new(&files.join(", "))
        )));
    }
}

/// Puts `words`, every mount of a sandbox's, in `argv`, its whole command,
/// where [`bwrap::framed`] left their place, and tells the first program
/// inside what of the policy's `mounts` is to be closed or read only once each
/// is made ([`crate::linux::pins::verify`]).
pub(crate) fn fill(
    argv: &mut Vec<String>,
    words: Vec<String>,
    mounts: &[Shown],
) -> anyhow::Result<()> {
    let first = command_at(argv);
    let ends = argv[first..].iter().position(|word| word == "--");
    let Some(ends) = ends.map(|ends| first + ends) else {
        bail!("sandbox mount command has no --");
    };
    if argv.get(ends + 2).is_some_and(|verb| verb == "confine") {
        let told = mounts.iter().flat_map(Shown::told);
        argv.splice(ends + 3..ends + 3, told);
    }
    let here = argv[first..ends]
        .iter()
        .position(|word| word == MOUNTS_HERE);
    let here = first + here.context("the sandbox's command has no place for its mounts")?;
    argv.splice(here..=here, words);
    Ok(())
}

#[cfg(all(test, target_os = "linux"))]
mod tests;
