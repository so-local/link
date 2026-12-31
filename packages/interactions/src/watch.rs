//! A folder watched by the kernel, so a program that waits on it sleeps
//! until a name in it comes or goes. Where the kernel can't, it's looked
//! at each [`UNWATCHED_LOOK`] instead, and [`Watch::unwatched`] says why.
//!
//! A program has one watch with the kernel, on one thread, however many
//! folders it waits on and however many wait on each: a system lets a
//! person's programs have only so many.
//!
//! A caller makes its watch first and looks in the folder second, so
//! nothing falls between.

use std::collections::HashMap;
use std::io;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError, Weak};
use std::time::{Duration, Instant};

use crate::constants::{LONGEST_SLEEP, UNWATCHED_LOOK};

#[cfg(any(target_os = "linux", target_os = "android"))]
#[path = "watch/inotify.rs"]
mod kernel;
#[cfg(any(target_os = "macos", target_os = "ios"))]
#[path = "watch/kqueue.rs"]
mod kernel;

/// Why a [`Watch::wait`] ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Woke {
    /// Something may have changed: look again.
    Changed,
    /// The time given passed.
    Time,
    /// A [`Waker`] was called.
    Called,
}

/// What the kernel says of a folder it was given, by its number.
enum Noted {
    Changed(u64),
    /// It was removed or moved, so nothing more is said of it.
    Gone(u64),
    /// Some notices were lost. A Mac's keeps one for each folder, so it
    /// loses none.
    #[cfg(any(target_os = "linux", target_os = "android"))]
    Any,
}

/// The program's one watch with the kernel.
struct Shared {
    kernel: kernel::Kernel,
    folders: Mutex<HashMap<u64, Weak<Folder>>>,
}

static SHARED: Mutex<Option<Arc<Shared>>> = Mutex::new(None);

/// A folder that at least one [`Watch`] waits on.
struct Folder {
    /// Its number with the kernel, if that watches it.
    watched: Option<(Arc<Shared>, u64)>,
    state: Mutex<State>,
    changed: Condvar,
}

#[derive(Default)]
struct State {
    changes: u64,
    unwatched: Option<String>,
}

/// A folder watched until it's dropped.
pub struct Watch {
    folder: Arc<Folder>,
    /// How many of its changes this one was told of.
    seen: u64,
    called: Arc<AtomicBool>,
}

/// Ends a [`Watch::wait`] from another thread.
#[derive(Clone)]
pub struct Waker {
    folder: Arc<Folder>,
    called: Arc<AtomicBool>,
}

/// Nothing here is left half changed by a thread that ends.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Waker {
    pub fn wake(&self) {
        // Under the lock, so it never falls between a wait's look and its
        // sleep.
        let _state = lock(&self.folder.state);
        self.called.store(true, Ordering::Relaxed);
        self.folder.changed.notify_all();
    }
}

impl Shared {
    fn get() -> io::Result<Arc<Self>> {
        let mut shared = lock(&SHARED);
        if let Some(shared) = &*shared {
            return Ok(shared.clone());
        }
        let new = Arc::new(Self {
            kernel: kernel::Kernel::new()?,
            folders: Mutex::default(),
        });
        let listens = new.clone();
        std::thread::Builder::new()
            .name("folder-watch".into())
            .spawn(move || listens.listen())?;
        *shared = Some(new.clone());
        Ok(new)
    }

    /// Tells each folder what the kernel says of it, for as long as the
    /// program runs.
    fn listen(self: Arc<Self>) {
        loop {
            match self.kernel.wait() {
                Ok(noted) => noted.into_iter().for_each(|noted| self.tell(noted)),
                Err(err) => {
                    // The next watch starts again with a new one.
                    *lock(&SHARED) = None;
                    let folders: Vec<_> = lock(&self.folders).drain().collect();
                    let why = format!("the system stopped saying what changes: {err}");
                    unwatched(&why);
                    for folder in folders.into_iter().filter_map(|(_, one)| one.upgrade()) {
                        folder.note(Some(why.clone()));
                    }
                    return;
                }
            }
        }
    }

    fn tell(&self, noted: Noted) {
        // Gathered under the lock and told outside it: the last to let go
        // of a folder takes that lock.
        let told: Vec<Arc<Folder>> = {
            let mut folders = lock(&self.folders);
            match noted {
                Noted::Changed(id) => folders
                    .get(&id)
                    .and_then(Weak::upgrade)
                    .into_iter()
                    .collect(),
                Noted::Gone(id) => {
                    self.kernel.remove(id);
                    folders
                        .remove(&id)
                        .and_then(|one| one.upgrade())
                        .into_iter()
                        .collect()
                }
                #[cfg(any(target_os = "linux", target_os = "android"))]
                Noted::Any => folders.values().filter_map(Weak::upgrade).collect(),
            }
        };
        let gone = matches!(noted, Noted::Gone(_)).then(|| "it was removed or moved".to_string());
        if let Some(why) = &gone
            && !told.is_empty()
        {
            unwatched(why);
        }
        told.iter().for_each(|folder| folder.note(gone.clone()));
    }

    fn folder(self: &Arc<Self>, dir: &Path) -> io::Result<Arc<Folder>> {
        let mut folders = lock(&self.folders);
        let id = self.kernel.add(dir)?;
        if let Some(folder) = folders.get(&id).and_then(Weak::upgrade) {
            return Ok(folder);
        }
        let folder = Arc::new(Folder {
            watched: Some((self.clone(), id)),
            state: Mutex::default(),
            changed: Condvar::new(),
        });
        folders.insert(id, Arc::downgrade(&folder));
        Ok(folder)
    }
}

impl Folder {
    fn note(&self, unwatched: Option<String>) {
        let mut state = lock(&self.state);
        state.changes += 1;
        if unwatched.is_some() {
            state.unwatched = unwatched;
        }
        self.changed.notify_all();
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        if let Some((shared, id)) = &self.watched {
            let mut folders = lock(&shared.folders);
            // Another may watch the same folder again already.
            if folders.get(id).is_some_and(|one| one.strong_count() == 0) {
                folders.remove(id);
                shared.kernel.remove(*id);
            }
        }
    }
}

/// Says on this program's log, once, that a folder isn't watched.
fn unwatched(why: &str) {
    static SAID: AtomicBool = AtomicBool::new(false);
    if !SAID.swap(true, Ordering::Relaxed) {
        link_format::aside_failed(
            "watch a folder, so it's looked at each second instead",
            &why,
        );
    }
}

impl Watch {
    /// Watches the folder at `dir`.
    pub fn on(dir: &Path) -> Self {
        let folder = Shared::get()
            .and_then(|shared| shared.folder(dir))
            .unwrap_or_else(|err| {
                let why = format!("{} can't be watched: {err}", dir.display());
                unwatched(&why);
                Arc::new(Folder {
                    watched: None,
                    state: Mutex::new(State {
                        changes: 0,
                        unwatched: Some(why),
                    }),
                    changed: Condvar::new(),
                })
            });
        Self::of(folder)
    }

    fn of(folder: Arc<Folder>) -> Self {
        let seen = lock(&folder.state).changes;
        Self {
            folder,
            seen,
            called: Arc::default(),
        }
    }

    /// Why the folder is looked at each second instead, if it is. One
    /// that was removed or moved is too, and whoever waits on it for long
    /// opens it again.
    pub fn unwatched(&self) -> Option<String> {
        lock(&self.folder.state).unwatched.clone()
    }

    pub fn waker(&self) -> Waker {
        Waker {
            folder: self.folder.clone(),
            called: self.called.clone(),
        }
    }

    /// Sleeps until the folder changes, it's woken, or `most` has passed.
    /// With no `most`, it's [`LONGEST_SLEEP`], and then the caller looks
    /// again: a notice may be lost, and a removed folder that a program
    /// holds open gives none.
    pub fn wait(&mut self, most: Option<Duration>) -> Woke {
        let start = Instant::now();
        let mut state = lock(&self.folder.state);
        loop {
            if self.called.swap(false, Ordering::Relaxed) {
                return Woke::Called;
            }
            if state.changes != self.seen {
                self.seen = state.changes;
                return Woke::Changed;
            }
            let (limit, then) = limit(most, state.unwatched.is_some());
            let left = limit.saturating_sub(start.elapsed());
            if left.is_zero() {
                return then;
            }
            (state, _) = self
                .folder
                .changed
                .wait_timeout(state, left)
                .unwrap_or_else(PoisonError::into_inner);
        }
    }
}

/// How long a wait of `most` sleeps, and what it says then.
fn limit(most: Option<Duration>, unwatched: bool) -> (Duration, Woke) {
    let look = match unwatched {
        true => UNWATCHED_LOOK,
        false => LONGEST_SLEEP,
    };
    match most {
        Some(most) if most <= look => (most, Woke::Time),
        _ => (look, Woke::Changed),
    }
}

/// `fd` owned from here, or why the system gave none.
fn owned(fd: libc::c_int) -> io::Result<std::os::fd::OwnedFd> {
    use std::os::fd::FromRawFd;
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: a new descriptor the system just gave, which nothing else
    // owns.
    Ok(unsafe { std::os::fd::OwnedFd::from_raw_fd(fd) })
}

#[cfg(test)]
mod tests {
    use super::*;
    use link_test_kit::TempDir;

    const LONG: Duration = Duration::from_secs(20);

    #[test]
    fn a_name_that_comes_or_goes_wakes_it() {
        let root = TempDir::new("watch-names");
        let mut watch = Watch::on(root.path());
        assert_eq!(watch.unwatched(), None);
        std::fs::write(root.join("one"), "1").unwrap();
        assert_eq!(watch.wait(Some(LONG)), Woke::Changed);
        while watch.wait(Some(Duration::ZERO)) == Woke::Changed {}
        std::fs::hard_link(root.join("one"), root.join("two")).unwrap();
        assert_eq!(watch.wait(Some(LONG)), Woke::Changed);
        while watch.wait(Some(Duration::ZERO)) == Woke::Changed {}
        std::fs::remove_file(root.join("two")).unwrap();
        assert_eq!(watch.wait(Some(LONG)), Woke::Changed);
    }

    #[test]
    fn one_made_before_the_watch_is_the_callers_to_find() {
        let root = TempDir::new("watch-before");
        std::fs::write(root.join("one"), "1").unwrap();
        let mut watch = Watch::on(root.path());
        assert_eq!(watch.wait(Some(Duration::ZERO)), Woke::Time);
    }

    #[test]
    fn a_waker_ends_a_wait_with_no_limit() {
        let root = TempDir::new("watch-waker");
        let mut watch = Watch::on(root.path());
        let waker = watch.waker();
        std::thread::scope(|scope| {
            let waits = scope.spawn(move || watch.wait(None));
            waker.wake();
            assert_eq!(waits.join().unwrap(), Woke::Called);
        });
    }

    #[test]
    fn a_folder_that_cant_be_watched_says_why_and_is_looked_at() {
        let root = TempDir::new("watch-none");
        let mut watch = Watch::on(&root.join("missing"));
        assert!(watch.unwatched().unwrap().contains("missing"));
        assert_eq!(watch.wait(Some(Duration::ZERO)), Woke::Time);
        assert_eq!(watch.wait(Some(LONG)), Woke::Changed);
    }

    #[test]
    fn a_folder_removed_or_moved_wakes_whoever_waits_and_says_so() {
        for moved in [false, true] {
            let root = TempDir::new("watch-gone");
            let dir = root.join("open");
            std::fs::create_dir(&dir).unwrap();
            let mut watch = Watch::on(&dir);
            match moved {
                true => std::fs::rename(&dir, root.join("away")).unwrap(),
                false => std::fs::remove_dir(&dir).unwrap(),
            }
            assert_eq!(watch.wait(Some(LONG)), Woke::Changed);
            assert!(watch.unwatched().unwrap().contains("removed or moved"));
            // One made there again is watched as any other.
            std::fs::create_dir(&dir).unwrap();
            let mut again = Watch::on(&dir);
            std::fs::write(dir.join("one"), "1").unwrap();
            assert_eq!(again.wait(Some(LONG)), Woke::Changed);
            assert_eq!(again.unwatched(), None);
        }
    }

    #[test]
    fn no_wait_is_so_long_that_a_lost_notice_is_never_made_up_for() {
        let (short, long) = (Duration::from_millis(5), 2 * LONGEST_SLEEP);
        for (most, unwatched, sleeps) in [
            (None, false, (LONGEST_SLEEP, Woke::Changed)),
            (Some(long), false, (LONGEST_SLEEP, Woke::Changed)),
            (Some(short), false, (short, Woke::Time)),
            (None, true, (UNWATCHED_LOOK, Woke::Changed)),
            (Some(short), true, (short, Woke::Time)),
        ] {
            assert_eq!(limit(most, unwatched), sleeps, "{most:?} {unwatched}");
        }
    }

    /// The kernel keeps only so many for a program that's slow to read.
    #[cfg(any(target_os = "linux", target_os = "android"))]
    #[test]
    fn notices_that_were_dropped_wake_all_who_wait() {
        let (one, two) = (TempDir::new("watch-full"), TempDir::new("watch-full"));
        // Its own, so that no other test's watch is told.
        let shared = Arc::new(Shared {
            kernel: kernel::Kernel::new().unwrap(),
            folders: Mutex::default(),
        });
        let mut both = [&one, &two].map(|dir| Watch::of(shared.folder(dir.path()).unwrap()));
        let mut dropped = [0u8; 16];
        dropped[..4].copy_from_slice(&(-1i32).to_ne_bytes());
        dropped[4..8].copy_from_slice(&libc::IN_Q_OVERFLOW.to_ne_bytes());
        for noted in kernel::noted(&dropped) {
            shared.tell(noted);
        }
        for watch in &mut both {
            assert_eq!(watch.wait(Some(Duration::ZERO)), Woke::Changed);
        }
    }

    #[test]
    fn all_who_wait_on_one_folder_wake_and_no_one_elses_does() {
        let (root, other) = (TempDir::new("watch-all"), TempDir::new("watch-other"));
        let mut many: Vec<_> = (0..50).map(|_| Watch::on(root.path())).collect();
        let mut apart = Watch::on(other.path());
        many.truncate(40);
        std::fs::write(root.join("one"), "1").unwrap();
        for watch in &mut many {
            assert_eq!(watch.wait(Some(LONG)), Woke::Changed);
        }
        assert_eq!(apart.wait(Some(Duration::ZERO)), Woke::Time);
    }
}
