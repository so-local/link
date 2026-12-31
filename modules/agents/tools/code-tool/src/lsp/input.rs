//! What's sent to a language server: queued, and written by a thread of
//! its own, so a server that stops reading holds up no caller, no stop and
//! no reader of what it says.

use std::collections::VecDeque;
use std::io::Write;
use std::sync::{Condvar, Mutex, MutexGuard};
use std::time::Instant;

use crate::limits::limits;

/// The messages not yet written, bounded by `unread-max`.
#[derive(Default)]
pub(super) struct Input {
    queue: Mutex<Queue>,
    changed: Condvar,
}

#[derive(Default)]
struct Queue {
    messages: VecDeque<Vec<u8>>,
    bytes: usize,
    /// Nothing more is written: it was stopped, or a write failed.
    closed: bool,
}

/// Why a message wasn't taken.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Refused {
    /// Nothing more is written to it.
    Closed,
    /// It left too much unread, and still did when the time ran out.
    Unread,
}

impl Input {
    fn queue(&self) -> MutexGuard<'_, Queue> {
        self.queue.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Takes `message`, framed, to write in its turn, waiting until `until`
    /// for room. One larger than the bound waits for the queue to empty.
    pub(super) fn push(&self, message: Vec<u8>, until: Instant) -> Result<(), Refused> {
        let mut queue = self.queue();
        loop {
            if queue.closed {
                return Err(Refused::Closed);
            }
            if queue.bytes == 0 || queue.bytes + message.len() <= limits().unread_max {
                queue.bytes += message.len();
                queue.messages.push_back(message);
                self.changed.notify_all();
                return Ok(());
            }
            let now = Instant::now();
            if now >= until {
                return Err(Refused::Unread);
            }
            queue = self
                .changed
                .wait_timeout(queue, until - now)
                .unwrap_or_else(|e| e.into_inner())
                .0;
        }
    }

    /// Writes each message to `out` in turn until it's closed; an error
    /// closes it, and is given back.
    pub(super) fn write_to(&self, mut out: impl Write) -> std::io::Result<()> {
        loop {
            let message = {
                let mut queue = self.queue();
                loop {
                    if queue.closed {
                        return Ok(());
                    }
                    match queue.messages.pop_front() {
                        Some(message) => break message,
                        None => {
                            queue = self.changed.wait(queue).unwrap_or_else(|e| e.into_inner());
                        }
                    }
                }
            };
            let written = out.write_all(&message).and_then(|()| out.flush());
            // Its bytes count until they're written: they're held till then.
            self.queue().bytes -= message.len();
            self.changed.notify_all();
            if let Err(err) = written {
                self.close();
                return Err(err);
            }
        }
    }

    /// Writes nothing more, dropping what's left.
    pub(super) fn close(&self) {
        self.queue().closed = true;
        self.changed.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Messages wait their turn up to the bound; past it, one is refused
    /// once its time runs out, and a closed one takes none.
    #[test]
    fn what_waits_to_be_written_is_bounded() {
        let input = Input::default();
        let now = Instant::now();
        // One past the bound alone is still sent: a large file.
        assert_eq!(input.push(vec![b'a'; limits().unread_max + 1], now), Ok(()));
        assert_eq!(input.push(b"b".to_vec(), now), Err(Refused::Unread));
        input.close();
        assert_eq!(input.push(b"c".to_vec(), now), Err(Refused::Closed));
    }

    #[test]
    fn a_failed_write_closes_it() {
        struct Broken;
        impl Write for Broken {
            fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
                Err(std::io::ErrorKind::BrokenPipe.into())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        let input = Input::default();
        let now = Instant::now();
        input.push(b"a".to_vec(), now).unwrap();
        assert!(input.write_to(Broken).is_err());
        assert_eq!(input.push(b"b".to_vec(), now), Err(Refused::Closed));
    }
}
