//! Which links a grant follows on its way to where it really is
//! ([`resolve_grant`]), and why another is refused ([`GrantRefused`]).

use std::path::{Path, PathBuf};

use anyhow::Context;

use crate::constants::LINKS_FOLLOWED;
use crate::homebrew::Homebrew;
use crate::reopened::{Is, Seen, closed_at, look};
use crate::rules::resolve;
use crate::unwritten::Unwritten;

/// A grant refused because a symbolic link that someone but the system may
/// have made, or that leads nowhere, lies on the way to it
/// ([`resolve_grant`]). The real path is named where there is one, since
/// the user can grant it directly.
#[derive(Debug)]
pub struct GrantRefused {
    /// The grant as it was named.
    pub grant: PathBuf,
    /// The component on the way that isn't trusted.
    pub at: PathBuf,
    /// Why it isn't.
    pub why: Untrusted,
    /// Where that link leads, when it reads as one.
    pub target: Option<PathBuf>,
    /// The grant with every link on the way followed: the path a person
    /// can grant instead, when it resolves.
    pub real: Option<PathBuf>,
}

/// Why a link on the way to a grant isn't followed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Untrusted {
    /// A non-root user controls it.
    Others,
    /// Root owns it and root runs this, so a sandboxed program may have
    /// made it.
    Planted,
    /// The system's own, which leads nowhere, or round to itself.
    Nowhere,
}

impl std::fmt::Display for GrantRefused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "not granting {}: ", self.grant.display())?;
        match &self.target {
            Some(target) if self.why == Untrusted::Nowhere => {
                return write!(
                    f,
                    "{} is a symbolic link to {}, which leads nowhere; make what it names, or \
                     remove the link",
                    self.at.display(),
                    target.display()
                );
            }
            Some(target) if self.why == Untrusted::Planted => write!(
                f,
                "{} is a symbolic link to {}, which a sandboxed program run by root may have \
                 made. If you didn't, remove it. If you did, ",
                self.at.display(),
                target.display()
            )?,
            Some(target) => write!(
                f,
                "{} is a symbolic link to {}, which a non-root user controls; ",
                self.at.display(),
                target.display()
            )?,
            None => write!(
                f,
                "{} can't be resolved without trusting what a non-root user controls; ",
                self.at.display()
            )?,
        }
        match &self.real {
            Some(real) => write!(f, "grant its real path, {}, instead", real.display()),
            None => write!(f, "grant the real path instead"),
        }
    }
}

impl std::error::Error for GrantRefused {}

/// A sandbox refused because what it would keep read only in a folder it
/// writes is a link there ([`crate::dotfiles`]). Nothing on Linux holds the
/// link itself, so what's in the sandbox could point it elsewhere.
#[derive(Debug)]
pub struct Unkept {
    /// The link.
    pub link: PathBuf,
    /// The folders whose dot files, opened, let the sandbox start.
    pub folders: Vec<PathBuf>,
}

impl std::fmt::Display for Unkept {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{} is a link: the sandbox keeps what runs outside it read only there (git's \
             settings and hooks, .envrc, your editor's, what [files] keep names), and can't \
             through a link. Make it a folder or file",
            self.link.display()
        )?;
        if self.folders.is_empty() {
            return Ok(());
        }
        f.write_str(", or let it write them: write_dot_files (")?;
        for (i, folder) in self.folders.iter().enumerate() {
            let gap = if i == 0 { "" } else { " " };
            write!(f, "{gap}--files.write_dot_files {}", folder.display())?;
        }
        f.write_str(")")
    }
}

impl std::error::Error for Unkept {}

/// `path` resolved to where it really is, following a symbolic link only
/// where it's the system's own (`/tmp` to `/private/tmp`, a distro's
/// `/home` link): root owns it, so no other user can have planted it or
/// can swap it, and where root runs this too, no sandboxed program can
/// have, by where it is ([`Links::systems`]). Any other is refused
/// ([`GrantRefused`]), at the grant's own root as much as below it and in
/// what a followed link leads through, since a sandboxed program, another
/// agent with a writable shared folder, or another local user could point
/// it at `~/.ssh`, Link's settings, or anything else the grant never
/// named. The one other link followed is Homebrew's own
/// ([`Homebrew::followed`]): inside its prefix, owned by whoever installed
/// it, and leading into that prefix's Cellar or `opt`, as
/// `/opt/homebrew/bin/python3` does. A component that isn't there yet is
/// taken literally under the real parent: the program makes it, so no
/// link can lie on the way. Every raw grant reaching a backend passes
/// here, and so does one added to a resolved snapshot (a run's given
/// folders, a session's). What's returned is a name with no link in it:
/// Linux pins it one component at a time and Seatbelt matches where a
/// file really is, so one swapped in after this reaches nothing.
pub fn resolve_grant(path: &Path) -> Result<PathBuf, GrantRefused> {
    // SAFETY: geteuid has no preconditions.
    let runner = unsafe { libc::geteuid() };
    let links = Links {
        system: 0,
        runner,
        homebrew: Homebrew::here(),
        unwritten: Unwritten::holds_here,
    };
    links.resolved(path)
}

/// Which links a grant follows here.
struct Links<'a> {
    /// The user the system's own links belong to: root.
    system: u32,
    /// The user running this, as whom sandboxed programs run too.
    runner: u32,
    homebrew: &'a Homebrew,
    /// Whether no sandbox `system` runs can have made a link in a folder.
    unwritten: fn(&Path) -> bool,
}

impl Links<'_> {
    /// Whether the link `owner` owns in `folder`, a real path, is the
    /// system's own. Where root runs this, every sandboxed program's links
    /// are root's too, and only the folder tells them apart: one that only
    /// root writes, and that no sandbox does.
    fn systems(&self, folder: &Path, owner: u32) -> bool {
        use std::os::unix::fs::MetadataExt;
        owner == self.system
            && (self.runner != self.system
                || (self.unwritten)(folder)
                    && std::fs::symlink_metadata(folder)
                        .is_ok_and(|meta| meta.uid() == self.system && meta.mode() & 0o022 == 0))
    }

    /// Whether `folder`, a real path, is this user's own and closed to
    /// them.
    fn closed(&self, folder: &Path) -> bool {
        use std::os::unix::fs::MetadataExt;
        std::fs::symlink_metadata(folder).is_ok_and(|meta| {
            meta.is_dir() && meta.uid() == self.runner && meta.mode() & 0o100 == 0
        })
    }

    /// [`resolve_grant`], following these.
    fn resolved(&self, path: &Path) -> Result<PathBuf, GrantRefused> {
        use std::os::unix::fs::MetadataExt;
        use std::path::Component;
        let refuse = |at: PathBuf, why: Untrusted| GrantRefused {
            grant: path.to_path_buf(),
            target: std::fs::read_link(&at).ok(),
            at,
            why,
            real: Some(resolve(path)).filter(|real| real != path),
        };
        let mut real = PathBuf::from("/");
        // What's left to walk: a link's target takes its place in it, so
        // each link that leads on to another is judged too.
        let mut rest = path.to_path_buf();
        // Once a component isn't there, nothing below it is either: the
        // rest is the program's to make, under the real parent, with no
        // link to follow.
        let mut missing = false;
        'walk: loop {
            let mut parts = rest.components();
            while let Some(part) = parts.next() {
                let part = match part {
                    Component::Normal(part) => part,
                    Component::ParentDir => {
                        real.pop();
                        // Back above what isn't there, links count again.
                        missing = false;
                        continue;
                    }
                    Component::RootDir => {
                        real = PathBuf::from("/");
                        continue;
                    }
                    Component::Prefix(_) | Component::CurDir => continue,
                };
                let next = real.join(part);
                if missing {
                    real = next;
                    continue;
                }
                match std::fs::symlink_metadata(&next) {
                    Ok(meta) if meta.file_type().is_symlink() => {
                        if self.systems(&real, meta.uid()) {
                            // One that leads nowhere, or round to itself,
                            // is refused, never made what it names.
                            let target = next
                                .canonicalize()
                                .and_then(|_| std::fs::read_link(&next))
                                .map_err(|_| refuse(next, Untrusted::Nowhere))?;
                            rest = target.join(parts.as_path());
                            continue 'walk;
                        }
                        // Homebrew's own link, into its own prefix.
                        let Some(followed) = self.homebrew.followed(&next, meta.uid()) else {
                            let why = match meta.uid() == self.system {
                                true => Untrusted::Planted,
                                false => Untrusted::Others,
                            };
                            return Err(refuse(next, why));
                        };
                        real = followed;
                    }
                    Ok(_) => real = next,
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                        real = next;
                        missing = true;
                    }
                    // Closed to its own owner, as its program may leave
                    // it: taken as named, and looked at again once it's
                    // open ([`crate::reopen`]).
                    Err(e)
                        if e.kind() == std::io::ErrorKind::PermissionDenied
                            && self.closed(&real) =>
                    {
                        real = next;
                        missing = true;
                    }
                    Err(_) => return Err(refuse(next, Untrusted::Others)),
                }
            }
            return Ok(real);
        }
    }
}

/// A path that's hidden, as one look found it. Every later step goes by
/// this, so none can be about another moment than the rest.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Found {
    /// Where it really is, every link on the way followed.
    pub(crate) at: PathBuf,
    pub(crate) seen: Seen,
}

/// What a sandbox is given, which nothing hidden by a link may cover.
pub(crate) struct Given<'a> {
    pub(crate) write: &'a [PathBuf],
    /// What it sees beside.
    pub(crate) seen: &'a [&'a [PathBuf]],
}

impl Given<'_> {
    fn any(&self, is: impl FnMut(&PathBuf) -> bool) -> bool {
        let mut all = self.seen.iter().copied().chain([self.write]).flatten();
        all.any(is)
    }
}

/// Finds each of `hide`, for a sandbox `given` this. A link on the way is
/// followed, but it may be one a program made, to have a run hide its own
/// project or point it away from what it hid. So an error is one, in a folder
/// some sandbox may write, that leads to what this one is given, into it or
/// above it. One that leads nowhere hides nothing yet.
pub(crate) fn hidden(hide: &[PathBuf], given: &Given<'_>) -> anyhow::Result<Vec<Found>> {
    let unwritten = |folder: &Path| only_roots(folder) || Unwritten::holds_here(folder);
    let one = |path: &PathBuf| hidden_one(path, given, unwritten);
    hide.iter().map(one).collect()
}

/// Whether `folder`, a real path, is root's to change alone, where another
/// user runs this: none of that user's sandboxes made a link there.
fn only_roots(folder: &Path) -> bool {
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::fs::MetadataExt;
    // SAFETY: geteuid has no preconditions.
    if unsafe { libc::geteuid() } == 0 {
        return false;
    }
    folder.ancestors().all(|at| {
        let Ok(name) = std::ffi::CString::new(at.as_os_str().as_bytes()) else {
            return false;
        };
        // SAFETY: a NUL-ended path.
        let writes = || unsafe { libc::access(name.as_ptr(), libc::W_OK) } == 0;
        at.symlink_metadata().is_ok_and(|is| is.uid() == 0) && !writes()
    })
}

fn hidden_one(
    path: &Path,
    given: &Given<'_>,
    unwritten: impl Fn(&Path) -> bool,
) -> anyhow::Result<Found> {
    let looking = || format!("looking at {}; target not started", path.display());
    let walked = walk(path).with_context(looking)?;
    let found = walked.found;
    if walked.links.is_empty() || matches!(found.seen, Seen::Theirs | Seen::Closed(_)) {
        return Ok(found);
    }
    let written = |link: &Link| given.write.iter().any(|at| link.folder.starts_with(at));
    let planted = walked.links.iter().find(|link| written(link));
    if found.seen == Seen::Missing {
        // Made as a folder where it leads, it would be another path's.
        let at = planted.map_or(found.at, |link| link.path.clone());
        return Ok(Found { at, ..found });
    }
    let above = given.any(|at| at.starts_with(&found.at));
    if !above && !given.any(|at| found.at.starts_with(at)) {
        return Ok(found);
    }
    let others = || walked.links.iter().find(|link| !unwritten(&link.folder));
    let Some(link) = planted.or_else(others) else {
        return Ok(found);
    };
    let instead = match above {
        true => "Hide what you mean by its own name instead or, if the link isn't yours, remove it",
        false => "Hide that by its own name instead or, if the link isn't yours, remove it",
    };
    anyhow::bail!(
        "{} is hidden from the sandbox, but {} is a link in a folder a sandbox may write, where a \
         program can make one lead anywhere. It leads to {}. {instead}: {}",
        path.display(),
        link.at.display(),
        found.at.display(),
        link_format::cmd!("rm {}", link.at.display().to_string().as_str()).text()
    )
}

/// A link followed on the way to a path.
struct Link {
    at: PathBuf,
    /// The real folder it's in.
    folder: PathBuf,
    /// The path as it reads by this link's own name.
    path: PathBuf,
}

/// Where a path leads, and by which links.
struct Walked {
    found: Found,
    links: Vec<Link>,
    /// Each place looked at on the way, what isn't there among them.
    passed: Vec<PathBuf>,
}

/// What a path leads through: whoever writes one of these chooses what it
/// comes to.
pub struct Way {
    /// Each link on it, by its own place.
    pub links: Vec<PathBuf>,
    /// Each folder on it, and what isn't there yet.
    pub passed: Vec<PathBuf>,
    /// Where it ends, there or not.
    pub end: PathBuf,
}

/// The way `path` leads, one link at a time, each place spelled as it is on
/// disk.
pub fn way(path: &Path) -> std::io::Result<Way> {
    let walked = walk(path)?;
    let link = |link: &Link| match link.at.file_name() {
        Some(name) => resolve(&link.folder).join(name),
        None => link.at.clone(),
    };
    Ok(Way {
        links: walked.links.iter().map(link).collect(),
        passed: walked.passed.iter().map(|at| resolve(at)).collect(),
        end: resolve(&walked.found.at),
    })
}

/// Where `path` leads as far as this user may look, no link refused.
pub(crate) fn leads(path: &Path) -> std::io::Result<PathBuf> {
    walk(path).map(|walked| walked.found.at)
}

/// Follows `path` from `/`, looking at each part of the way once.
fn walk(path: &Path) -> std::io::Result<Walked> {
    use std::io::ErrorKind::{NotADirectory, NotFound, PermissionDenied};
    use std::path::Component;
    let mut links: Vec<Link> = Vec::new();
    let mut passed = Vec::new();
    let mut real = PathBuf::from("/");
    let mut rest = path.to_path_buf();
    // What `real` is; None until it's looked at.
    let mut seen = None;
    'walk: loop {
        let mut parts = rest.components();
        while let Some(part) = parts.next() {
            let at = match part {
                Component::Normal(name) => real.join(name),
                // Back above what isn't there, links count again.
                Component::RootDir => {
                    (real, seen) = (PathBuf::from("/"), None);
                    continue;
                }
                Component::ParentDir => {
                    real.pop();
                    seen = None;
                    continue;
                }
                Component::Prefix(_) | Component::CurDir => continue,
            };
            // Nothing is in what isn't there, or can't be told.
            if !matches!(seen, None | Some(Seen::There(_))) {
                passed.push(at.clone());
                real = at;
                continue;
            }
            seen = Some(match at.symlink_metadata() {
                Ok(meta) if meta.is_symlink() => {
                    let path: PathBuf = at.join(parts.as_path()).components().collect();
                    if links.len() == LINKS_FOLLOWED {
                        let found = Found {
                            at: path,
                            seen: Seen::Missing,
                        };
                        return Ok(Walked {
                            found,
                            links,
                            passed,
                        });
                    }
                    rest = std::fs::read_link(&at)?.join(parts.as_path());
                    links.push(Link {
                        at,
                        folder: real.clone(),
                        path,
                    });
                    seen = None;
                    continue 'walk;
                }
                Ok(meta) => Seen::There(Is::of(&meta)),
                Err(err) if matches!(err.kind(), NotFound | NotADirectory) => Seen::Missing,
                Err(err) if err.kind() == PermissionDenied => closed_at(&real)?,
                Err(err) => return Err(err),
            });
            passed.push(at.clone());
            real = at;
        }
        let seen = match seen {
            Some(seen) => seen,
            None => look(&real)?,
        };
        let found = Found { at: real, seen };
        return Ok(Walked {
            found,
            links,
            passed,
        });
    }
}

#[cfg(test)]
pub(crate) mod tests;
