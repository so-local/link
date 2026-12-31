//! Ctrl-C during a counted flow: the step it stopped at, a Next to start
//! again, exit 130 and no record. A stop (SIGTERM, as `kill` sends) or a
//! hang-up (SIGHUP, as a closed terminal sends) says the same, and ends
//! with 128 and its number, as that signal would. A flow arms it at each
//! step; a command that has finished, or lends the terminal to another
//! program, disarms it, and each signal is what it was before: the
//! system's, or the program's own. A signal the process was started
//! ignoring (a background job's Ctrl-C, `nohup`'s hang-up) stays ignored.
//!
//! Work that undoes itself when stopped ([`cleanup`]) changes that, and says
//! so at once: the first Ctrl-C writes what happens now, stops the progress
//! lines and spinners, and answers any question no; the command then undoes
//! its work and ends. A second Ctrl-C writes what's left undone and ends the
//! process with 130. A hang-up is a first Ctrl-C and never a second.

use std::os::fd::IntoRawFd;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::{Mutex, Once};

/// What to say if Ctrl-C comes now: none outside a flow.
static SAYING: Mutex<Option<String>> = Mutex::new(None);
/// The write end of the pipe the signal handler wakes the watcher through.
static WAKE: AtomicI32 = AtomicI32::new(-1);
static INSTALLED: Once = Once::new();
/// The signals a flow answers: Ctrl-C, a stop and a hang-up.
const SIGNALS: [libc::c_int; 3] = [libc::SIGINT, libc::SIGTERM, libc::SIGHUP];
/// What each of [`SIGNALS`] did before this installed its own: none for
/// one the process was started ignoring, which stays so.
static OLD: Mutex<[Option<libc::sigaction>; 3]> = Mutex::new([None; 3]);

/// While work undoes itself when stopped: what the first Ctrl-C says, and
/// what a second says as it ends the process.
static CLEANUP: Mutex<Option<(String, String)>> = Mutex::new(None);
/// Set by the first Ctrl-C during [`cleanup`]: the work is being undone.
static STOPPING: AtomicBool = AtomicBool::new(false);

/// Work that undoes itself when stopped, until dropped: the first Ctrl-C
/// writes `now` at once and the work sees [`stopping`]; a second writes
/// `again` and ends the process with 130.
/// Returns what Ctrl-C said before, for work held inside other work that
/// undoes itself, so [`cleaned`] gives Ctrl-C back to that outer work.
pub(crate) fn cleanup(now: String, again: String) -> Option<(String, String)> {
    INSTALLED.call_once(install);
    CLEANUP
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .replace((now, again))
}

/// The work is done, or undone: Ctrl-C is the outer work's again, as
/// `outer` says, or a step's when there's none. A Ctrl-C that came stays
/// seen by the outer work, which undoes itself in turn.
pub(crate) fn cleaned(outer: Option<(String, String)>) {
    let none = outer.is_none();
    *CLEANUP.lock().unwrap_or_else(|e| e.into_inner()) = outer;
    if none {
        STOPPING.store(false, Ordering::SeqCst);
    }
}

/// Whether a Ctrl-C came during [`cleanup`]: the work stops and undoes
/// itself, saying nothing more of its progress.
pub fn stopping() -> bool {
    STOPPING.load(Ordering::SeqCst)
}

/// Ctrl-C now writes `text` to stderr and ends the process with 130.
pub(crate) fn arm(text: String) {
    INSTALLED.call_once(install);
    *SAYING.lock().unwrap_or_else(|e| e.into_inner()) = Some(text);
}

/// Ctrl-C ends the process as the system does.
pub(crate) fn disarm() {
    *SAYING.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

extern "C" fn interrupted(signal: libc::c_int) {
    // Every one of SIGNALS fits a byte.
    let byte = signal as u8;
    // SAFETY: write is async-signal-safe, and the byte is on the stack.
    unsafe { libc::write(WAKE.load(Ordering::Relaxed), (&raw const byte).cast(), 1) };
}

fn install() {
    // SAFETY: sigaction with no new action only reads the current one.
    let olds = SIGNALS.map(|signal| unsafe {
        let mut old: libc::sigaction = std::mem::zeroed();
        libc::sigaction(signal, std::ptr::null(), &mut old);
        old
    });
    // A signal the process was started ignoring stays so.
    let taken: Vec<usize> = (0..SIGNALS.len())
        .filter(|&at| olds[at].sa_sigaction != libc::SIG_IGN)
        .collect();
    if taken.is_empty() {
        return;
    }
    // Made close-on-exec as it's made: a child another thread starts
    // between a plain pipe and its fcntl would hold an end for good.
    let Ok((read, write)) = std::io::pipe() else {
        return;
    };
    let ends = [read.into_raw_fd(), write.into_raw_fd()];
    // SAFETY: as above; the handler never blocks on a full pipe.
    unsafe { libc::fcntl(ends[1], libc::F_SETFL, libc::O_NONBLOCK) };
    WAKE.store(ends[1], Ordering::Relaxed);
    let watcher = std::thread::Builder::new()
        .name("lnk-ctrl-c".into())
        .spawn(move || watch(ends[0]));
    if watcher.is_err() {
        return;
    }
    let mut kept = OLD.lock().unwrap_or_else(|e| e.into_inner());
    for at in taken {
        // SAFETY: the handler only writes a byte to the pipe.
        unsafe {
            let mut action: libc::sigaction = std::mem::zeroed();
            action.sa_sigaction = interrupted as extern "C" fn(libc::c_int) as usize;
            action.sa_flags = libc::SA_RESTART;
            libc::sigemptyset(&mut action.sa_mask);
            libc::sigaction(SIGNALS[at], &action, std::ptr::null_mut());
        }
        kept[at] = Some(olds[at]);
    }
}

/// Waits for the handler's byte, the signal that came: during [`cleanup`],
/// the first says what happens now and the work goes on undoing itself;
/// else it ends the process, as that signal would.
fn watch(read: libc::c_int) {
    let signal = loop {
        let Some(signal) = woken(read) else {
            return;
        };
        let cleanup = CLEANUP.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let Some((now, again)) = cleanup else {
            break signal;
        };
        // A closed terminal's hang-up comes twice, from its shell and as
        // its session ends, and no one is there to have meant a second.
        if signal == libc::SIGHUP && STOPPING.load(Ordering::SeqCst) {
            continue;
        }
        if STOPPING.swap(true, Ordering::SeqCst) {
            write_all(&again);
            crate::panics::say_held();
            std::process::exit(i32::from(exit_of(signal).code()));
        }
        write_all(&now);
        // No question waits on its answer now: it reads no.
        if let Ok(null) = std::fs::File::open("/dev/null") {
            // SAFETY: dup2 on descriptors this process holds.
            unsafe { libc::dup2(null.into_raw_fd(), libc::STDIN_FILENO) };
        }
    };
    let text = SAYING.lock().unwrap_or_else(|e| e.into_inner()).take();
    match text {
        Some(text) => {
            write_all(&text);
            crate::panics::say_held();
            std::process::exit(i32::from(exit_of(signal).code()));
        }
        None => {
            let at = SIGNALS.iter().position(|&s| s == signal);
            let old = at.and_then(|at| OLD.lock().unwrap_or_else(|e| e.into_inner())[at]);
            // Nothing says it once the system's own answer ends the process.
            if old.is_none_or(|old| old.sa_sigaction == libc::SIG_DFL) {
                crate::panics::say_held();
            }
            // SAFETY: back to what it was, then the signal again.
            unsafe {
                match old {
                    Some(old) => libc::sigaction(signal, &old, std::ptr::null_mut()),
                    None => libc::signal(signal, libc::SIG_DFL) as libc::c_int,
                };
                libc::raise(signal);
            }
        }
    }
}

/// How the process ends on `signal` during a flow: as a shell says that
/// signal ended it, 128 and its number.
fn exit_of(signal: libc::c_int) -> crate::Exit {
    match signal {
        libc::SIGHUP => crate::Exit::HungUp,
        libc::SIGTERM => crate::Exit::Stopped,
        _ => crate::Exit::Interrupted,
    }
}

/// The signal the handler's byte names, once it comes: none once the pipe
/// is gone.
fn woken(read: libc::c_int) -> Option<libc::c_int> {
    let mut byte = 0u8;
    loop {
        // SAFETY: read fills the one byte it is given.
        let n = unsafe { libc::read(read, (&raw mut byte).cast(), 1) };
        if n > 0 {
            return Some(libc::c_int::from(byte));
        }
        if n == 0 || std::io::Error::last_os_error().kind() != std::io::ErrorKind::Interrupted {
            return None;
        }
    }
}

/// `text` on stderr, whole, from the watcher.
fn write_all(text: &str) {
    let mut bytes = text.as_bytes();
    while !bytes.is_empty() {
        // SAFETY: write reads the bytes it is given.
        let n = unsafe { libc::write(libc::STDERR_FILENO, bytes.as_ptr().cast(), bytes.len()) };
        match usize::try_from(n) {
            Ok(n) if n > 0 => bytes = &bytes[n..],
            _ => break,
        }
    }
}
