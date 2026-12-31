//! Every panic of a command, said once. [`catch`] makes the command's own
//! its report. Any other, on another thread or caught further in as a
//! runtime catches a task's, is said on standard error, in the form this
//! process logs in: a daemon's log line, an agent log's record or an
//! [`aside`](crate::aside). One a command raises again from another thread
//! is both: said there as it happened, then the command's report, with the
//! place it was met at.
//!
//! One hook does it, set once for the process and never taken off, so
//! commands side by side or one inside another never lose it. It can't
//! know whether a panic on a command's own thread will reach [`catch`],
//! so it holds that one: `catch` takes it, or says it once the command
//! ends or [`PANIC_UNWINDS_WITHIN`] passes, and where Ctrl-C is answered
//! ([`crate::stop`]: a command that counts its steps, or undoes its work),
//! it says it as it ends the process ([`say_held`]). Elsewhere Ctrl-C is
//! the system's, and one still held is lost: answering it takes a thread,
//! which a command that forks, or enters a namespace, can't have. Nothing
//! here panics, since a panic inside a hook ends the process.

use std::any::Any;
use std::cell::Cell;
use std::panic::{AssertUnwindSafe, PanicHookInfo, catch_unwind};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard, Once};
use std::time::{Duration, Instant};

use crate::constants::{PANIC_UNWINDS_WITHIN, PANICS_HELD};
use crate::{Done, Report, Step, clean};

/// What the standard library says as it ends the process at a panic that
/// can't unwind. Nothing runs after it.
const LAST_WORDS: [&str; 2] = [
    "panic in a function that cannot unwind",
    "panic in a destructor during cleanup",
];

/// One panic, as the hook met it.
#[derive(Clone, Debug, PartialEq)]
struct Panic {
    /// Its message, none when it was raised with a value that isn't text.
    message: Option<String>,
    at: String,
    thread: String,
}

/// A panic on the thread of the command `command`, which may be its own.
struct Held {
    command: u64,
    since: Instant,
    panic: Panic,
    /// Said already, and kept in case the command is still unwinding.
    said: bool,
}

/// The panics held, and whether a thread waits to say them.
struct Holding {
    held: Vec<Held>,
    waited_on: bool,
    /// The last panic said on a thread of no command: a command that
    /// raises it again reports its place.
    elsewhere: Option<Panic>,
}

static HOLDING: Mutex<Holding> = Mutex::new(Holding {
    held: Vec::new(),
    waited_on: false,
    elsewhere: None,
});

/// How many commands run in this process: the hook leaves a panic to the
/// one before it while none does.
static RUNNING: AtomicUsize = AtomicUsize::new(0);

thread_local! {
    /// The command whose [`catch`] is innermost on this thread.
    static COMMAND: Cell<Option<u64>> = const { Cell::new(None) };
}

fn holding() -> MutexGuard<'static, Holding> {
    HOLDING.lock().unwrap_or_else(|e| e.into_inner())
}

/// A command running, until dropped: every panic of the process is said
/// here meanwhile.
pub(crate) struct Running(());

impl Running {
    pub(crate) fn start() -> Self {
        static HOOKED: Once = Once::new();
        HOOKED.call_once(|| {
            let before = std::panic::take_hook();
            std::panic::set_hook(Box::new(move |info| match RUNNING.load(Ordering::SeqCst) {
                0 => before(info),
                _ => met(info),
            }));
        });
        RUNNING.fetch_add(1, Ordering::SeqCst);
        Running(())
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        RUNNING.fetch_sub(1, Ordering::SeqCst);
    }
}

/// Runs `command`, its own panic made a report.
pub(crate) fn catch(command: impl FnOnce() -> Result<Done, Report>) -> Result<Done, Report> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let _running = Running::start();
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    let outer = COMMAND.replace(Some(id));
    let result = catch_unwind(AssertUnwindSafe(command));
    COMMAND.set(outer);
    let own = result
        .as_ref()
        .err()
        .map(|payload| message(payload.as_ref()));
    let (own, others) = holding().ended(id, own);
    others.iter().for_each(say);
    result.unwrap_or_else(|payload| {
        let mut r = Report::bug(crate::sentence!("Something inside Link went wrong."))
            .why(crate::prose!("It's a bug in Link, not in what you did."));
        let message = message(payload.as_ref()).unwrap_or_default();
        r.trace.steps = vec![Step {
            what: clean(&message),
            at: own.map(|panic| panic.at),
            program: None,
        }];
        Err(r)
    })
}

/// The hook: holds a panic that may be the command's own, and says any
/// other.
fn met(info: &PanicHookInfo<'_>) {
    let panic = Panic {
        message: message(info.payload()),
        at: info.location().map(crate::trace::place).unwrap_or_default(),
        thread: std::thread::current()
            .name()
            .unwrap_or("without a name")
            .to_string(),
    };
    let last = panic
        .message
        .as_deref()
        .is_some_and(|message| LAST_WORDS.contains(&message));
    if last {
        say_held();
        return say(&panic);
    }
    let Some(command) = COMMAND.get() else {
        say(&panic);
        holding().elsewhere = Some(panic);
        return;
    };
    let wait = {
        let mut holding = holding();
        holding.hold(command, panic, Instant::now());
        !std::mem::replace(&mut holding.waited_on, true)
    };
    if wait
        && let Err(why) = std::thread::Builder::new()
            .name("lnk-panics".into())
            .spawn(say_those_caught)
    {
        // With no thread to wait, `catch` says it as the command ends.
        holding().waited_on = false;
        crate::aside_failed("watch for a panic caught inside the command", &why);
    }
}

/// Says each panic held, for a process about to end with no command's end
/// to say it.
pub(crate) fn say_held() {
    let held = holding().unsaid(|_| true);
    held.iter().for_each(say);
}

/// How long a panic is held: [`PANIC_UNWINDS_WITHIN`], unless a test sets
/// [`PANICS_HELD`].
fn held_for() -> Duration {
    let set = link_secretive::test_var(PANICS_HELD);
    set.and_then(|ms| ms.to_str()?.parse().map(Duration::from_millis).ok()) // no number is unset
        .unwrap_or(PANIC_UNWINDS_WITHIN)
}

/// Says each panic held past its time, until none is held.
fn say_those_caught() {
    let held_for = held_for();
    loop {
        let next = {
            let mut holding = holding();
            let next = holding.next();
            holding.waited_on = next.is_some();
            next
        };
        let Some(since) = next else {
            return;
        };
        #[expect(
            clippy::disallowed_methods,
            reason = "a panic says nothing when it's caught, so only time tells"
        )]
        std::thread::sleep(held_for.saturating_sub(since.elapsed()));
        let now = Instant::now();
        let late = holding().unsaid(|since| now.duration_since(since) >= held_for);
        late.iter().for_each(say);
    }
}

impl Holding {
    /// Holds `panic` for `command`. Those already said were caught long
    /// ago, so a command that catches many keeps few.
    fn hold(&mut self, command: u64, panic: Panic, since: Instant) {
        self.held.retain(|h| h.command != command || !h.said);
        self.held.push(Held {
            command,
            since,
            panic,
            said: false,
        });
    }

    /// When the first panic still to be said was met.
    fn next(&self) -> Option<Instant> {
        let unsaid = self.held.iter().filter(|h| !h.said);
        unsaid.map(|h| h.since).min()
    }

    /// The panics to say now, of those met when `due` says, marked said.
    fn unsaid(&mut self, due: impl Fn(Instant) -> bool) -> Vec<Panic> {
        let unsaid = self.held.iter_mut().filter(|h| !h.said && due(h.since));
        unsaid
            .map(|h| {
                h.said = true;
                h.panic.clone()
            })
            .collect()
    }

    /// `command` ended, in a panic with the message `own` when it did: that
    /// panic, the last met with the message, here or else on another
    /// thread, and the others still to say.
    fn ended(&mut self, command: u64, own: Option<Option<String>>) -> (Option<Panic>, Vec<Panic>) {
        let mut ended: Vec<Held> = self.held.extract_if(.., |h| h.command == command).collect();
        let own =
            own.and_then(
                |message| match ended.iter().rposition(|h| h.panic.message == message) {
                    Some(at) => Some(ended.remove(at).panic),
                    None => self.elsewhere.take_if(|panic| panic.message == message),
                },
            );
        ended.retain(|h| !h.said);
        (own, ended.into_iter().map(|h| h.panic).collect())
    }
}

/// The text a panic was raised with.
fn message(payload: &(dyn Any + Send)) -> Option<String> {
    let text = payload.downcast_ref::<&str>().map(|s| s.to_string());
    text.or_else(|| payload.downcast_ref::<String>().cloned())
}

/// Says `panic` on standard error, in the form this process logs in.
fn say(panic: &Panic) {
    let text = said(panic, &crate::scrub::Scrub::here());
    // A daemon's log can be asked to leave out even its errors.
    match tracing::dispatcher::has_been_set() && tracing::enabled!(tracing::Level::ERROR) {
        true => tracing::error!("{text}"),
        false => crate::log::say(crate::log::Level::Error, &text, crate::log::Ids::default()),
    }
}

/// `panic` in words, on one line, its message scrubbed as a line from
/// elsewhere is: one that looks like it holds a secret is left out whole.
fn said(panic: &Panic, scrub: &crate::scrub::Scrub) -> String {
    let message = match &panic.message {
        Some(message) => {
            let lines = message.lines().map(|line| clean(line).trim().to_string());
            let lines: Vec<_> = lines.filter(|line| !line.is_empty()).collect();
            scrub
                .line(&lines.join(" / "))
                .unwrap_or_else(|| "<left out>".into())
        }
        None => "no message".into(),
    };
    format!(
        "Something inside Link went wrong on the thread {}, at {}: {message}",
        clean(&panic.thread),
        panic.at,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn panic(message: &str) -> Panic {
        Panic {
            message: Some(message.into()),
            at: "a.rs:1".into(),
            thread: "main".into(),
        }
    }

    #[test]
    fn a_panic_is_a_report_with_its_place() {
        let r = catch(|| panic!("index out of bounds")).unwrap_err();
        assert_eq!(r.headline.to_string(), "Something inside Link went wrong.");
        assert_eq!(r.trace.steps[0].what, "index out of bounds");
        let at = r.trace.steps[0].at.as_deref().unwrap();
        assert!(at.contains("panics.rs:"), "{at}");
    }

    /// Each keeps its own panic, whichever ends first.
    #[test]
    fn commands_side_by_side_each_report_their_own_panic() {
        let together = std::sync::Barrier::new(8);
        std::thread::scope(|scope| {
            for n in 0..8 {
                let together = &together;
                scope.spawn(move || {
                    for round in 0..50 {
                        together.wait();
                        let r = catch(|| panic!("command {n}, {round}")).unwrap_err();
                        assert_eq!(r.trace.steps[0].what, format!("command {n}, {round}"));
                        assert!(r.trace.steps[0].at.is_some());
                    }
                });
            }
        });
    }

    #[test]
    fn a_held_panic_is_said_once_when_its_time_is_up() {
        let mut holding = Holding {
            held: Vec::new(),
            waited_on: false,
            elsewhere: None,
        };
        let met = Instant::now();
        holding.hold(1, panic("caught"), met);
        assert_eq!(holding.next(), Some(met));
        assert_eq!(holding.unsaid(|since| since > met), []);
        assert_eq!(holding.unsaid(|since| since <= met), [panic("caught")]);
        assert_eq!(holding.unsaid(|_| true), []);
        assert_eq!(holding.next(), None);
        // A command still unwinding then has its place all the same.
        let own = Some(Some("caught".to_string()));
        assert_eq!(holding.ended(1, own), (Some(panic("caught")), vec![]));
    }

    #[test]
    fn a_command_takes_its_own_panic_and_leaves_anothers() {
        let mut holding = Holding {
            held: Vec::new(),
            waited_on: false,
            elsewhere: None,
        };
        let met = Instant::now();
        for (command, message) in [(1, "outer"), (2, "caught"), (2, "own")] {
            holding.hold(command, panic(message), met);
        }
        let own = Some(Some("own".to_string()));
        assert_eq!(
            holding.ended(2, own),
            (Some(panic("own")), vec![panic("caught")])
        );
        assert_eq!(holding.ended(1, None), (None, vec![panic("outer")]));
    }

    /// The hook says a message, so nothing in one may panic there: words
    /// of what the scrubber looks for, in every order of three.
    #[test]
    fn no_message_makes_the_scrubbing_panic() {
        let home = Some("/home/ada".into());
        let scrub = crate::scrub::Scrub::new(home, Some("ada".into()), Some("box".into()));
        let parts = [
            "",
            "/",
            "~/",
            "//",
            "://",
            ":",
            "@",
            ".",
            "-a",
            "=",
            "'",
            " ",
            "\n",
            "\u{e9}",
            "\u{1F468}\u{200D}",
            "\x1b[",
            "ada",
            "/home/ada",
            "box",
            "[::1]",
            "10.0.0.1",
            "sk-",
        ];
        for a in parts {
            for b in parts {
                for c in parts {
                    said(&panic(&format!("{a}{b}{c}")), &scrub);
                }
            }
        }
    }

    #[test]
    fn a_panic_raised_with_no_text_is_said_and_its_place_kept() {
        let scrub = crate::scrub::Scrub::new(None, None, None);
        let silent = Panic {
            message: None,
            ..panic("")
        };
        assert_eq!(
            said(&silent, &scrub),
            "Something inside Link went wrong on the thread main, at a.rs:1: no message"
        );
    }
}
