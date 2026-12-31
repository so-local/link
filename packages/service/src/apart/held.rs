//! A process held before it runs its program, until whoever starts it has
//! written it down. One whose starter fails, or dies, ends there, having
//! run nothing.

use std::io::{Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt;
use std::process::{Child, Command};

use anyhow::Context;

/// What the held process is told: run the program, or end.
const GO: u8 = 1;
const END: u8 = 0;

/// How often a held process looks whether its starter still lives, in
/// milliseconds: a starter that lives tells it well within one.
const LOOK: libc::c_int = 100;

/// Tells the held process to end, unless it was told to go: whatever way
/// its starter leaves, it's never left waiting.
struct Held {
    told: UnixStream,
    gone: bool,
}

impl Held {
    fn go(&mut self) -> std::io::Result<()> {
        self.told.write_all(&[GO])?;
        self.gone = true;
        Ok(())
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        if !self.gone {
            link_format::Reported::reported(
                self.told.write_all(&[END]),
                "end a program that isn't to run",
            );
        }
    }
}

/// Starts `command` in a session of its own. Its process runs the program
/// only once `keep`, given its number, is done; when that fails, the
/// process has ended and been waited for.
pub(super) fn spawn(
    command: &mut Command,
    keep: impl FnOnce(u32) -> anyhow::Result<()>,
) -> anyhow::Result<Child> {
    let (ours, theirs) = UnixStream::pair().context("holding it as it starts")?;
    let mut starts = theirs.try_clone().context("holding it as it starts")?;
    let starter = libc::pid_t::try_from(std::process::id())?;
    // SAFETY: `hold` calls only what's async-signal-safe, and `theirs`
    // lives as long as the closure that owns it.
    unsafe {
        command.pre_exec(move || {
            if libc::setsid() == -1 {
                return Err(std::io::Error::last_os_error());
            }
            hold(theirs.as_raw_fd(), starter)
        });
    }
    // Starting a program waits until its process runs it, so another
    // thread waits for that while this one writes the process down.
    std::thread::scope(|scope| {
        let mut held = Held {
            told: ours,
            gone: false,
        };
        let starting = scope.spawn(move || {
            let child = command.spawn();
            // Its number was read by now, unless it never came to say it.
            let nobody = starts.write_all(&0_i32.to_ne_bytes());
            (child, nobody)
        });
        let mut said = [0; 4];
        let kept = held
            .told
            .read_exact(&mut said)
            .context("hearing from its process")
            .and_then(|()| match u32::try_from(i32::from_ne_bytes(said))? {
                0 => Ok(false),
                pid => keep(pid).map(|()| true),
            })
            .and_then(|known| match known {
                true => held
                    .go()
                    .context("letting its process go on")
                    .map(|()| true),
                false => Ok(false),
            });
        // Told to end unless it goes on. One that does keeps this end
        // open, for the other thread to write to.
        let _going = matches!(kept, Ok(true)).then_some(held);
        let (child, nobody) = starting
            .join()
            .map_err(|_| anyhow::anyhow!("the thread starting it panicked"))?;
        match (kept, child) {
            (Ok(true), Ok(child)) => {
                nobody.context("ending its start")?;
                Ok(child)
            }
            // Never held: it couldn't start, or was killed first.
            (Ok(_), Err(why)) => Err(why.into()),
            (Ok(false), Ok(child)) => {
                ended(child);
                anyhow::bail!("its process ended as it started")
            }
            (Err(why), Ok(child)) => {
                ended(child);
                Err(why)
            }
            (Err(why), Err(_told_to_end)) => Err(why),
        }
    })
}

/// Reaps `child`, which runs no program: told to end, or killed as it
/// was held.
fn ended(mut child: Child) {
    link_format::Reported::reported(
        child.kill().and_then(|()| child.wait()),
        "end a program that isn't to run",
    );
}

/// In the new process: says its number on `with`, and returns once told
/// to go. An error once told to end, and an end at once where `starter`,
/// which started it, is gone.
fn hold(with: libc::c_int, starter: libc::pid_t) -> std::io::Result<()> {
    // SAFETY: a plain getter.
    let number = unsafe { libc::getpid() }.to_ne_bytes();
    // SAFETY: the bytes written are `number`'s own.
    let wrote = unsafe { libc::write(with, number.as_ptr().cast(), number.len()) };
    if wrote != number.len() as isize {
        return Err(std::io::Error::last_os_error());
    }
    loop {
        let mut look = libc::pollfd {
            fd: with,
            events: libc::POLLIN,
            revents: 0,
        };
        // SAFETY: one pollfd, `look`, alive across the call.
        let ready = unsafe { libc::poll(&mut look, 1, LOOK) };
        // SAFETY: a plain getter.
        if unsafe { libc::getppid() } != starter {
            // SAFETY: ends this process, which has run nothing, at once.
            unsafe { libc::_exit(1) };
        }
        if ready == 0 {
            continue;
        }
        let mut told = END;
        // SAFETY: one byte, read into `told`.
        let read = match ready {
            1 => unsafe { libc::read(with, (&raw mut told).cast(), 1) },
            _ => -1,
        };
        match read {
            1 if told == GO => return Ok(()),
            0 | 1 => return Err(std::io::Error::from_raw_os_error(libc::ECANCELED)),
            _ => {
                let why = std::io::Error::last_os_error();
                if why.raw_os_error() != Some(libc::EINTR) {
                    return Err(why);
                }
            }
        }
    }
}
