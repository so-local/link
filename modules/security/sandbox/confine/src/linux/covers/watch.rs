//! The folders above what's covered, watched for what's put in them.

use std::collections::{HashMap, HashSet};
use std::ffi::{CString, OsStr, OsString};
use std::fs::File;
use std::hash::{Hash, Hasher};
use std::os::fd::{AsRawFd, OwnedFd};
use std::os::unix::ffi::OsStrExt;
use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime};

use anyhow::{Context, bail};
use link_format::Reported;

use super::calls::{Shows, checked, looked, named, over, owned, put};
use super::names::{Named, Names};
use super::replaced::Replaced;
use super::{Covered, Gets};
use crate::constants::{LOOKS_AGAIN, LOOKS_AT_REST};

/// A look takes no more than this part of the time to the next, up to
/// [`LOOKS_AT_REST`]: a busy machine makes each long. Where one hears of a
/// change, up to [`LOOKS_AGAIN`], which a path replaced meanwhile waits.
const RESTS: u32 = 10;

/// How long before its first look a sandbox may have been started.
const STARTED: Duration = Duration::from_secs(5);

/// The folders watched, and the names in each that matter.
pub(super) struct Watch {
    /// None while Linux gives this user no more of them.
    events: Option<OwnedFd>,
    pub(super) names: HashMap<i32, HashSet<OsString>>,
    /// The sandbox's mounts, which it's told of when one comes or goes.
    mounts: File,
    /// The sandbox's `/dev/null`.
    nothing: OwnedFd,
    /// Which file or folder covers each path.
    covers: HashMap<PathBuf, (u32, u32, u64)>,
    /// What the kernel wouldn't cover last.
    refused: Option<(u32, u32, u64)>,
    /// Whether it has looked yet.
    begun: bool,
    /// Why a folder isn't watched, as of the last look: Linux gives each user
    /// so many watches, which another program may take. Each path is then
    /// looked at after `pace`, and the watch asked for again.
    unheard: Option<std::io::Error>,
    pace: Duration,
    /// When the next look may be, whatever is heard: a program can change a
    /// folder all the while. A change after a quiet moment waits for nothing.
    rests: Instant,
    /// The folders as the last look found them.
    folders: u64,
    pub(super) second: Names,
    replaced: Replaced,
}

/// What [`Watch::wait`] waited for.
pub(super) enum Heard {
    /// Something may have been put where it matters.
    Changed,
    /// The sandbox has.
    Ended,
    Named(Named),
}

/// What's found open: what it's to get and where it was, itself, and what it
/// is.
pub(super) type Open = (Covered, OwnedFd, Shows);

impl Watch {
    /// `mounts`: the sandbox's `mountinfo`.
    pub(super) fn of(mounts: File, nothing: OwnedFd) -> anyhow::Result<Self> {
        Ok(Self {
            events: None,
            names: HashMap::new(),
            mounts,
            nothing,
            covers: HashMap::new(),
            refused: None,
            begun: false,
            unheard: None,
            pace: LOOKS_AGAIN,
            rests: Instant::now(),
            folders: 0,
            second: Names::new(SystemTime::now() - STARTED)?,
            replaced: Replaced::default(),
        })
    }

    /// Why each path is looked at on a timer, where it is.
    pub(super) fn unheard(&self) -> Option<&std::io::Error> {
        self.unheard.as_ref()
    }

    /// Each of `covered` that has something at it and no cover over it.
    /// Only the outermost where one is in another, since what covers that
    /// may hide or change what's in it.
    pub(super) fn look(&mut self, covered: &[Covered]) -> anyhow::Result<Vec<Open>> {
        let began = Instant::now();
        self.unheard = None;
        if self.events.is_none() {
            // SAFETY: returns a new descriptor.
            let made = unsafe { libc::inotify_init1(libc::IN_NONBLOCK | libc::IN_CLOEXEC) };
            match owned(made.into()) {
                Ok(events) => self.events = Some(events),
                Err(err) => self.unheard = Some(err),
            }
        }
        let mut folders = std::hash::DefaultHasher::new();
        let mut open: Vec<Open> = Vec::new();
        for one in covered {
            if open.iter().any(|(above, ..)| one.at.starts_with(&above.at)) {
                continue;
            }
            open.extend(self.open_at(one, &mut folders)?);
        }
        if !self.begun {
            for one in covered {
                if let Some(is) = one.twice {
                    // Said where it's found, and nothing is decided by it.
                    let looks = self.second.known(one, is);
                    Reported::reported(looks, "look for a hidden file's second name");
                }
            }
        }
        self.begun = true;
        // As with a watch, another program may have taken what this needs.
        if let Err(err) = self.second.look_again() {
            self.unheard = Some(err);
        }
        let folders = folders.finish();
        self.pace = match folders != self.folders || !open.is_empty() {
            true => LOOKS_AGAIN,
            false => (self.pace * 2).min(LOOKS_AT_REST),
        };
        let rests = began.elapsed() * RESTS;
        self.pace = self.pace.max(rests.min(LOOKS_AT_REST));
        self.rests = Instant::now() + rests.min(LOOKS_AGAIN);
        self.folders = folders;
        Ok(open)
    }

    /// What's at `one`, where nothing covers it, reached a name at a time.
    /// None where nothing is. Each folder it's in is watched first, so
    /// what's put there after is heard of. A link on the way is what's open.
    fn open_at(
        &mut self,
        one: &Covered,
        folders: &mut impl Hasher,
    ) -> anyhow::Result<Option<Open>> {
        let mut path = PathBuf::from("/");
        let mut at = named(libc::AT_FDCWD, OsStr::new("/"))?;
        for name in one.at.iter().skip(1) {
            let watched = match path.starts_with(&one.shown) {
                true => self.watch(&at, name),
                false => Ok(()),
            };
            path.push(name);
            let next = named(at.as_raw_fd(), name);
            let shut = |err: &std::io::Error| err.raw_os_error() == Some(libc::EACCES);
            match watched {
                // Gone since: what's put in its place is heard of above it.
                Err(err) if err.raw_os_error() == Some(libc::ENOENT) => {}
                Err(err) if !next.as_ref().is_err_and(shut) => self.unheard = Some(err),
                _ => {}
            }
            at = match next {
                Ok(next) => next,
                Err(err) => match err.raw_os_error() {
                    // Another user's folder is closed to the program too.
                    Some(libc::ENOENT | libc::ENOTDIR | libc::EACCES) => return Ok(None),
                    _ => return Err(err).with_context(|| format!("opening {}", path.display())),
                },
            };
            let shows = looked(&at).with_context(|| format!("looking at {}", path.display()))?;
            if shows.kind == libc::S_IFLNK && one.later {
                // Its own to make: what it leads to shows by its own name.
                return Ok(None);
            }
            let ends = path == one.at;
            if shows.kind == libc::S_IFLNK || ends && !self.covers(one, &shows) {
                self.watch_file(name);
                let one = Covered {
                    at: path,
                    ..one.clone()
                };
                return Ok(Some((one, at, shows)));
            }
            if !ends {
                (shows.which, shows.changed).hash(folders);
            }
        }
        Ok(None)
    }

    /// Whether what `shows` at `one` covers it: what the sandbox was started
    /// with, or what this put there. A disk mounted there since doesn't.
    fn covers(&mut self, one: &Covered, shows: &Shows) -> bool {
        if !self.begun && !one.later && shows.mounted {
            self.covers.insert(one.at.clone(), shows.which);
        }
        let ours = || self.covers.get(&one.at) == Some(&shows.which);
        shows.mounted && (one.gets == Gets::Pinned || ours())
    }

    /// Hears of what's put at `name` in the folder `at`, and of its being
    /// opened to this user.
    fn watch(&mut self, at: &OwnedFd, name: &OsStr) -> std::io::Result<()> {
        let Some(events) = &self.events else {
            return Ok(());
        };
        // By the folder this holds: `.` is it, whatever its name is now.
        // SAFETY: a descriptor this holds.
        checked(unsafe { libc::fchdir(at.as_raw_fd()) }.into())?;
        let put = libc::IN_CREATE | libc::IN_MOVED_TO | libc::IN_ATTRIB | libc::IN_ONLYDIR;
        // SAFETY: a descriptor this owns and a NUL-ended path.
        let id = unsafe { libc::inotify_add_watch(events.as_raw_fd(), c".".as_ptr(), put) };
        checked(id.into())?;
        let names = self.names.entry(id).or_default();
        names.insert(name.to_os_string());
        Ok(())
    }

    /// Hears of a second name being given to what's at `name`, in the folder
    /// [`Self::watch`] was last in: that may be done far from here.
    fn watch_file(&mut self, name: &OsStr) {
        let (Some(events), Ok(path)) = (&self.events, CString::new(name.as_bytes())) else {
            return;
        };
        let given = libc::IN_ATTRIB | libc::IN_DONT_FOLLOW;
        // SAFETY: a descriptor this owns and a NUL-ended path.
        let id = unsafe { libc::inotify_add_watch(events.as_raw_fd(), path.as_ptr(), given) };
        match checked(id.into()) {
            // Its events are of no name in it.
            Ok(_) => _ = self.names.entry(id).or_default().insert(OsString::new()),
            Err(err) if err.raw_os_error() == Some(libc::ENOENT) => {}
            Err(err) => self.unheard = Some(err),
        }
    }

    /// Waits until something may have been put where it matters, or the sandbox
    /// whose first process `leader` holds has ended, or a second name is found.
    pub(super) fn wait(&mut self, leader: &OwnedFd) -> anyhow::Result<Heard> {
        let mut buffer = [0u8; 16 << 10];
        let until = self.unheard.as_ref().map(|_| Instant::now() + self.pace);
        loop {
            let of = |fd, events| libc::pollfd {
                fd,
                events,
                revents: 0,
            };
            // One below 0 is passed over.
            let events = self.events.as_ref().map_or(-1, AsRawFd::as_raw_fd);
            let mut polled = [
                of(leader.as_raw_fd(), libc::POLLIN),
                of(self.mounts.as_raw_fd(), libc::POLLPRI),
                of(events, libc::POLLIN),
                of(self.second.waited(), libc::POLLIN),
            ];
            let left = until.map(|until| until.saturating_duration_since(Instant::now()));
            let left = left.map_or(-1, |left| left.as_millis().max(1) as i32);
            // SAFETY: four initialized records.
            match checked(unsafe { libc::poll(polled.as_mut_ptr(), 4, left) }.into()) {
                Err(err) if err.kind() == std::io::ErrorKind::Interrupted => continue,
                polled => polled.context("waiting")?,
            }
            if polled[0].revents != 0 {
                return Ok(Heard::Ended);
            }
            if polled[3].revents != 0 {
                return Ok(Heard::Named(self.second.next()?));
            }
            if polled[1].revents != 0 || until.is_some_and(|until| Instant::now() >= until) {
                return Ok(self.rested());
            }
            if polled[2].revents == 0 {
                continue;
            }
            let (into, len) = (buffer.as_mut_ptr().cast(), buffer.len());
            // SAFETY: a buffer this owns, read to its length at most.
            let read = unsafe { libc::read(events, into, len) };
            match checked(read as i64) {
                Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => continue,
                read => read.context("hearing of changes")?,
            }
            if self.matters(&buffer[..read as usize]) {
                return Ok(self.rested());
            }
        }
    }

    /// Something changed, said once the last look is long enough ago.
    #[expect(
        clippy::disallowed_methods,
        reason = "waits for a moment, not for anything that would tell of itself"
    )]
    fn rested(&self) -> Heard {
        std::thread::sleep(self.rests.saturating_duration_since(Instant::now()));
        Heard::Changed
    }

    /// Whether one of `events` may be of a name that matters: any may be
    /// where some were lost.
    pub(super) fn matters(&self, events: &[u8]) -> bool {
        let header = std::mem::size_of::<libc::inotify_event>();
        let mut at = 0;
        while let Some(event) = events.get(at..at + header) {
            // SAFETY: as many bytes as it is, which the kernel wrote.
            let event: libc::inotify_event =
                unsafe { std::ptr::read_unaligned(event.as_ptr().cast()) };
            let ends = at + header + event.len as usize;
            let name = events.get(at + header..ends).unwrap_or_default();
            let name = name.split(|byte| *byte == 0).next().unwrap_or_default();
            let known = self.names.get(&event.wd);
            if event.mask & libc::IN_Q_OVERFLOW != 0
                || known.is_some_and(|names| names.contains(OsStr::from_bytes(name)))
            {
                return true;
            }
            at = ends;
        }
        false
    }

    /// What there is to say of `one`, found with no cover over it, where it had
    /// one: a path that's new was never replaced.
    fn note(&mut self, one: &Covered) -> Option<String> {
        let had = !one.later || self.covers.contains_key(&one.at);
        had.then(|| self.replaced.note(one)).flatten()
    }

    /// What there is to say of `covered` once the sandbox has ended, with what
    /// was put there last, which nothing has covered yet.
    pub(super) fn last(&mut self, covered: &[Covered]) -> anyhow::Result<Vec<String>> {
        for (one, ..) in self.look(covered)? {
            self.note(&one);
        }
        Ok(self.replaced.last(covered))
    }

    /// Covers `there`, which was found at `one`: that file or folder and no
    /// other, whatever has its name by now. One replaced again meanwhile is
    /// left: that's heard of too. What there is to say of it, where it was
    /// covered before.
    pub(super) fn cover(&mut self, (one, there, shows): &Open) -> anyhow::Result<Option<String>> {
        if shows.kind == libc::S_IFLNK {
            bail!(
                "{} is a link now, which nothing can cover",
                one.at.display()
            );
        }
        let failed = || format!("covering {}", one.at.display());
        let from = if one.gets == Gets::Hidden {
            &self.nothing
        } else {
            there
        };
        let folder = shows.kind == libc::S_IFDIR;
        let tree = over(from, one.gets, folder).with_context(failed)?;
        let which = looked(&tree).with_context(failed)?.which;
        match put(&tree, there) {
            Err(err) if err.raw_os_error() == Some(libc::ENOENT) => Ok(None),
            // On a disk that was unmounted meanwhile, once.
            Err(err)
                if err.raw_os_error() == Some(libc::EINVAL)
                    && self.refused.replace(shows.which) != Some(shows.which) =>
            {
                Ok(None)
            }
            done => {
                done.with_context(failed)?;
                let why = self.note(one);
                self.covers.insert(one.at.clone(), which);
                self.second.hold(one, there)?;
                Ok(why)
            }
        }
    }
}
