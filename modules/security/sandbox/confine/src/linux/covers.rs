//! What's hidden or kept read only, covered again when it's replaced while
//! its sandbox runs.
//!
//! Linux drops a mount once what's under it is replaced, as most editors
//! replace a file they save. So the stage in front of bubblewrap has a
//! helper of its own ([`Covers::hold`]), `lnk-sandbox cover`: it joins the
//! sandbox's mounts as their owner, watches the folders above each path that
//! was covered, and mounts over what's put there. It looks at the state of
//! every path, never at what an event says of one, so events lost to a full
//! queue lose nothing. Each folder is watched before it's looked in, and
//! what's covered is the very file that was found, held open by its
//! folder's descriptor. A program that reads all the while may still read
//! one before it's covered.
//!
//! Which paths those are is what the start's one look decided
//! ([`super::mounts::Paths`]), read from the command: what a look here found
//! would be about another moment. A hidden path that isn't there yet is among
//! them, and a disk mounted over one, or above it, is covered as a file put
//! there is.
//!
//! Linux gives each user so many watches, and another program may have taken
//! them. Each path is then looked at on a timer until there's one again. So
//! only a machine that can't mount what this needs is let run on without it,
//! which is said, and whatever else the helper can't do stops the program.

use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::io::{ErrorKind, Read, Write};
use std::os::fd::{AsRawFd, OwnedFd};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::sync::mpsc;
use std::time::Instant;

use anyhow::{Context, bail};
use link_sandbox_contract::bubblewrap::{Part, join};
use serde::{Deserialize, Serialize};

use super::session::{exited, pidfd};
use crate::constants::{HELPER_STARTS, HELPER_TRIES};

mod calls;
mod names;
mod replaced;
mod watch;
mod words;
use calls::{checked, looked, named, only_mounts, over, put};
use names::Named;
use watch::{Heard, Watch};
use words::{Said, Tells, Word};

/// How long a process that's ending may take to be gone.
const ENDING_MILLIS: i32 = 500;

/// What a path was covered with.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
enum Gets {
    Hidden,
    Kept,
    /// Bound over itself, so that it can't be moved.
    Pinned,
}

/// A path to cover again.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Covered {
    at: PathBuf,
    gets: Gets,
    /// The outermost folder of the machine's that's shown with it inside.
    /// Those above are the sandbox's own.
    shown: PathBuf,
    /// Whether it wasn't there as the run started, so nothing covers it yet.
    later: bool,
    /// The outermost folder a program may give it a second name in.
    linked: Option<PathBuf>,
    /// Its disk and number, where it had a second name as the run started.
    twice: Option<(u64, u64)>,
    /// Whether it held anything as the run started.
    holds: bool,
}

/// What the helper is given, on its input.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Given {
    /// The sandbox's first process.
    pid: u32,
    covered: Vec<Covered>,
}

/// What a sandbox about to start covers in folders that others may change.
#[derive(Debug, Default)]
pub(super) struct Covers {
    program: PathBuf,
    covered: Vec<Covered>,
    /// Where the first program inside is told that it may go on.
    go: Option<OwnedFd>,
}

impl Covers {
    /// Of bubblewrap's own command, `argv`: each path covered in a folder
    /// it shows, and each that's hidden there once it's made.
    pub(super) fn of(argv: &[String]) -> anyhow::Result<Self> {
        let options = super::pins::options(argv)?;
        let inside = argv.iter().position(|word| word == "--");
        let inside = &argv[inside.map_or(argv.len(), |at| at + 1)..];
        let [program, verb, told @ ..] = inside else {
            return Ok(Self::default());
        };
        if verb != "confine" {
            return Ok(Self::default());
        }
        // A worker's mounts have sources of their own, so what's hidden is
        // told by what the first program inside is.
        let ends = told.iter().position(|word| word == "--");
        let closed: Vec<&str> = told[..ends.unwrap_or(told.len())]
            .windows(2)
            .filter(|pair| pair[0] == "--closed")
            .filter_map(|pair| pair[1].splitn(3, ':').nth(2))
            .collect();
        let mut mounts = BTreeMap::new();
        for at in options {
            let word = argv[at].as_str();
            let gets = match word {
                "--bind" | "--bind-try" => Gets::Pinned,
                "--ro-bind" | "--ro-bind-try" if argv[at + 1] != super::bwrap::NOTHING => {
                    Gets::Kept
                }
                "--ro-bind" | "--ro-bind-try" => Gets::Hidden,
                "--tmpfs" => {
                    mounts.insert(Path::new(&argv[at + 1]), (Gets::Hidden, false));
                    continue;
                }
                _ => continue,
            };
            let dest = Path::new(&argv[at + 2]);
            // Another run's sweep may take one of these away for good: what
            // the program puts there next is its own.
            let gone = |err: std::io::Error| err.kind() == ErrorKind::NotFound;
            if word.ends_with("-try") && dest.symlink_metadata().is_err_and(gone) {
                continue;
            }
            mounts.insert(dest, (gets, false));
        }
        for path in closed {
            let known = mounts.entry(Path::new(path));
            known
                .and_modify(|(gets, _)| *gets = Gets::Hidden)
                .or_insert((Gets::Hidden, true));
        }
        let mut covered = Vec::new();
        for (at, (gets, later)) in &mounts {
            let mut above = at.ancestors().skip(1).filter_map(|above| {
                let (gets, _) = mounts.get(above)?;
                Some((above, *gets))
            });
            let Some((nearest, holds)) = above.next() else {
                continue;
            };
            // Nothing the machine puts in a hidden folder shows, and what's
            // new in a folder that's read only is.
            if holds == Gets::Hidden || holds == Gets::Kept && *gets != Gets::Hidden {
                continue;
            }
            let writes = |above: &&Path| mounts[*above].0 == Gets::Pinned;
            let around = at.ancestors().skip(1);
            let around = around.filter(|above| mounts.contains_key(above));
            let linked = around.take_while(writes).last();
            let shown = above.take_while(|(_, gets)| *gets != Gets::Hidden);
            let shown = shown.last().map_or(nearest, |(above, _)| above);
            covered.push(Covered {
                at: at.to_path_buf(),
                gets: *gets,
                shown: shown.to_path_buf(),
                later: *later,
                linked: linked.map(Path::to_path_buf),
                twice: (*gets == Gets::Hidden).then(|| twice(at)).flatten(),
                holds: *gets != Gets::Pinned && holds_any(at),
            });
        }
        Ok(Self {
            program: program.into(),
            covered,
            go: None,
        })
    }

    /// Has the first program inside, of bubblewrap's own command `argv`, wait
    /// until these are watched ([`super::pins::watched`]), where there are any:
    /// what the sandbox's process is to be passed for that.
    pub(super) fn waited(&mut self, argv: &mut Vec<String>) -> anyhow::Result<Option<OwnedFd>> {
        if self.covered.is_empty() {
            return Ok(None);
        }
        let (waits, go) = super::session::pipe()?;
        let inside = argv.iter().position(|word| word == "--");
        // After the program and its verb, which [`Self::of`] found there.
        let at = inside.context("the sandbox's command has no --")? + 3;
        let told = ["--covered-fd".to_string(), waits.as_raw_fd().to_string()];
        argv.splice(at..at, told);
        self.go = Some(go);
        Ok(Some(waits))
    }

    /// Runs the helper for the sandbox whose first process is `pid`, held by
    /// `leader`, until that ends. The sandbox is stopped where the helper
    /// couldn't do its work. Blocks, on the thread that waits for both, until
    /// all there was to say is said.
    pub(super) fn hold(self, pid: u32, leader: &OwnedFd) {
        if self.covered.is_empty() {
            return;
        }
        let (tells, told) = mpsc::channel::<Tells>();
        let teller = std::thread::Builder::new();
        let teller = teller.spawn(move || told.into_iter().for_each(|says| says()));
        match teller {
            Ok(teller) => {
                self.held(pid, leader, tells, Ok(()));
                if teller.join().is_err() {
                    let why = "the thread that says it ended";
                    link_format::aside_failed("say how the sandbox went", &why);
                }
            }
            Err(err) => self.held(pid, leader, tells, Err(err)),
        }
    }

    /// [`Self::hold`], what there is to say given to `tells`. Where that isn't
    /// `heard`, nothing starts.
    fn held(
        mut self,
        pid: u32,
        leader: &OwnedFd,
        tells: mpsc::Sender<Tells>,
        heard: std::io::Result<()>,
    ) {
        let mut said = Said::telling(self.go.take(), tells);
        let ended = match heard {
            Ok(()) => self.helped(pid, leader, &mut said),
            Err(err) => Err(err).context("starting a thread"),
        };
        // The sandbox ended, and the helper with it. One that ended before the
        // helper was in it may not be gone yet.
        let ending = if said.ready { 0 } else { ENDING_MILLIS };
        if exited(leader, ending).unwrap_or(false) {
            return;
        }
        let why = match ended {
            Err(err) => format!("{err:#}"),
            Ok(status) => (said.why.take()).unwrap_or(format!("its helper ended ({status})")),
        };
        // Never once it was ready: a program runs from then on.
        if said.unable && !said.ready {
            said.tell(move || {
                link_format::aside_failed(
                    "watch for files you replace while the sandbox runs, so a hidden one opens \
                     once it's replaced",
                    &why,
                );
            });
            return;
        }
        // Before a word of it: the terminal may be the program's to hold still.
        // SAFETY: a signal to the process this descriptor holds.
        let stopped = unsafe {
            libc::syscall(
                libc::SYS_pidfd_send_signal,
                leader.as_raw_fd(),
                libc::SIGKILL,
                std::ptr::null::<libc::siginfo_t>(),
                0,
            )
        };
        let stopped = checked(stopped);
        let what = match said.ready {
            true => {
                "cover a path again that was replaced while the sandbox ran, so its program was \
                 stopped"
            }
            false => {
                "watch for files you replace while the sandbox runs, so nothing ran in it: start \
                 it again"
            }
        };
        // This process waits for it to be said ([`super::session::Covering`]).
        said.tell(move || {
            link_format::aside_failed(what, &why);
            link_format::Reported::reported(stopped, "stop the sandboxed program");
        });
    }

    /// Runs the helper to its end: how it ended, and what it `said`.
    fn helped(
        self,
        pid: u32,
        leader: &OwnedFd,
        said: &mut Said,
    ) -> anyhow::Result<std::process::ExitStatus> {
        let mut helper = self.started(leader).context("starting its helper")?;
        let given = serde_json::to_vec(&Given {
            pid,
            covered: self.covered,
        })?;
        let told = helper.stdin.take().context("no input to its helper")?;
        let told = { told }.write_all(&given);
        let says = helper.stdout.take().context("no output of its helper")?;
        let heard = heard(says, said);
        if heard.is_err() {
            helper.kill().context("ending its helper")?;
        }
        let status = helper.wait()?;
        heard?;
        told.context("telling its helper what to watch")?;
        Ok(status)
    }

    /// The helper, started. This user may have as many programs as Linux lets
    /// them for a moment, so it's tried again for a while, as long as the
    /// sandbox runs.
    fn started(&self, leader: &OwnedFd) -> anyhow::Result<Child> {
        let mut command = link_secretive::process::command(&self.program);
        command.arg("cover");
        command.stdin(Stdio::piped()).stdout(Stdio::piped());
        // The terminal's stops are the program's to answer.
        command.process_group(0);
        link_secretive::process::ends_with_parent(&mut command, libc::SIGKILL);
        let until = Instant::now() + HELPER_STARTS;
        loop {
            match command.spawn() {
                Err(err) if err.kind() == ErrorKind::WouldBlock && Instant::now() < until => {
                    if exited(leader, HELPER_TRIES.as_millis() as i32)? {
                        return Err(err.into());
                    }
                }
                started => return Ok(started?),
            }
        }
    }
}

/// Hears what the helper `says` until it ends.
fn heard(mut says: impl Read, said: &mut Said) -> anyhow::Result<()> {
    let mut some = [0; 512];
    loop {
        match says.read(&mut some)? {
            0 => return said.end(),
            read => said.hear(&some[..read])?,
        }
    }
}

/// `lnk-sandbox cover`: covers what it's given on its input until the
/// sandbox ends, and says on its output how that goes, a [`Word`] at a time,
/// with why it stopped as the last.
pub fn run() -> anyhow::Result<()> {
    let mut out = link_format::streams::protocol();
    let mut say = |word: Word| {
        out.write_all(&word.sent()?)?;
        out.flush()
    };
    if let Err(why) = cover(&mut say) {
        say(Word::Why(format!("{why:#}")))?;
    }
    Ok(())
}

/// Whether `why` is that this machine refuses what the helper asks, whoever
/// asks and whatever else runs: a kernel too old, or a policy of its own. The
/// kernel answers a missing right with EPERM, and so does seccomp in most
/// containers; SELinux, and AppArmor of a mount, answer EACCES. All that's
/// asked is of a sandbox in which nothing has run yet, and of `/dev/null`: its
/// program waits for this, and another's can change neither. What another
/// program may take away, as memory, processes and open files are, is answered
/// with other errors.
fn unable(why: &anyhow::Error) -> bool {
    let mut causes = why.chain();
    let failed = causes.find_map(|why| why.downcast_ref::<std::io::Error>()?.raw_os_error());
    matches!(
        failed,
        Some(libc::ENOSYS | libc::EPERM | libc::EACCES | libc::EINVAL)
    )
}

fn cover(say: &mut dyn FnMut(Word) -> std::io::Result<()>) -> anyhow::Result<()> {
    // SAFETY: nothing here owns a descriptor past the standard three yet:
    // what's open is what the stage was passed for others.
    let closed = unsafe { libc::syscall(libc::SYS_close_range, 3, libc::c_uint::MAX, 0) };
    checked(closed).context("closing what it doesn't use")?;
    // It ends as the sandbox does, once the stop has gone where it's meant.
    for signal in [libc::SIGTERM, libc::SIGHUP, libc::SIGINT] {
        // SAFETY: ignores a signal.
        unsafe { libc::signal(signal, libc::SIG_IGN) };
    }
    // It holds no secret, and memory kept locked would end it at a user's
    // limit once it gives its rights up.
    // SAFETY: a call without arguments.
    checked(unsafe { libc::munlockall() }.into()).context("unlocking its memory")?;
    let mut given = Vec::new();
    std::io::stdin().read_to_end(&mut given)?;
    let given: Given = serde_json::from_slice(&given)?;
    let leader = pidfd(given.pid).context("the sandbox's first process")?;
    // By the machine's `/proc`, before the sandbox's own is what shows.
    let mounts = format!("/proc/{}/mountinfo", given.pid);
    let mounts = std::fs::File::open(&mounts).with_context(|| mounts)?;
    let joined = join(given.pid, Part::Mounts);
    // It was there all along, so the number named it.
    if exited(&leader, 0)? {
        return Ok(());
    }
    let nothing = match joined.and_then(|()| prepared()) {
        Err(why) if unable(&why) => {
            say(Word::Unable)?;
            return Err(
                why.context("this machine can't cover a path again (Linux 5.12 or newer can)")
            );
        }
        nothing => nothing?,
    };
    let mut watch = Watch::of(mounts, nothing)?;
    let mut open = watch.look(&given.covered)?;
    let (mut ready, mut timed) = (false, false);
    loop {
        if watch.unheard().is_some() && !timed {
            timed = true;
            say(Word::Timed)?;
        }
        // What's in one just covered is looked at next.
        for one in &open {
            if let Some(why) = watch.cover(one)? {
                say(Word::Replaced(why))?;
            }
        }
        if !ready {
            ready = true;
            say(Word::Ready)?;
        }
        if open.is_empty() {
            match watch.wait(&leader)? {
                Heard::Ended => {
                    for why in watch.last(&given.covered)? {
                        say(Word::Replaced(why))?;
                    }
                    for Named::Before(name) | Named::Since(name) in watch.second.last()? {
                        say(Word::Named(name))?;
                    }
                    return Ok(());
                }
                Heard::Changed => {}
                Heard::Named(Named::Before(name)) => {
                    say(Word::Named(name))?;
                }
                Heard::Named(Named::Since(why)) => bail!(why),
            }
        }
        open = watch.look(&given.covered)?;
    }
}

/// Whether there's anything in what's at `at`. Only said of once it's gone
/// ([`replaced`]): nothing is decided by this look.
fn holds_any(at: &Path) -> bool {
    let is = at.symlink_metadata();
    is.is_ok_and(|is| is.is_file() && is.len() > 0)
        || at.read_dir().is_ok_and(|mut in_it| in_it.next().is_some())
}

/// Which file `at` is, where it has a second name. Only said of
/// ([`Named::Before`]): nothing is decided by this look.
fn twice(at: &Path) -> Option<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    let there = at.symlink_metadata().ok()?; // gone or closed: nothing to say
    (there.is_file() && there.nlink() > 1).then(|| (there.dev(), there.ino()))
}

/// Whether what's at `path` shows with no mount of its own over it. False
/// where the kernel can't say.
pub(super) fn bare(path: &Path) -> std::io::Result<bool> {
    match named(libc::AT_FDCWD, path.as_os_str()).and_then(|there| looked(&there)) {
        Ok(shows) => Ok(!shows.mounted),
        Err(err) if matches!(err.raw_os_error(), Some(libc::ENOENT | libc::ENOSYS)) => Ok(false),
        Err(err) => Err(err),
    }
}

/// The sandbox's `/dev/null`, once this has only the rights it needs, and the
/// kernel has been asked for each thing it's needed for.
fn prepared() -> anyhow::Result<OwnedFd> {
    only_mounts()?;
    let nothing = named(libc::AT_FDCWD, OsStr::new(super::bwrap::NOTHING))?;
    looked(&over(&nothing, Gets::Hidden, false)?).context("asking what's mounted")?;
    // An empty folder is made by other calls, which a policy may refuse alone.
    over(&nothing, Gets::Hidden, true)?;
    // As it is, over itself: a policy may refuse that alone.
    let same = over(&nothing, Gets::Pinned, false)?;
    put(&same, &nothing).context("mounting over a file")?;
    // SAFETY: a NUL-ended path, reached in the sandbox's own mounts.
    let taken = unsafe { libc::umount2(c"/dev/null".as_ptr(), libc::MNT_DETACH) };
    // Left there, it's the same file still.
    checked(taken.into()).or_else(|_| anyhow::Ok(()))?;
    Ok(nothing)
}

#[cfg(test)]
mod tests;
