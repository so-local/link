//! The conversations whose reply this bridge waits for. A harness keeps a
//! reply's answers before it hands the reply over, so whoever asks what's
//! kept finds them there a moment before they're written down here.
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, MutexGuard};

#[derive(Default)]
pub(super) struct Expected(Mutex<Now>);

#[derive(Default)]
struct Now {
    replies: BTreeMap<String, usize>,
    /// Those that ended during a look, which may have asked before they did.
    ended: BTreeSet<String>,
    looks: usize,
}

impl Expected {
    fn now(&self) -> MutexGuard<'_, Now> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// `thread`'s reply is waited for, until what this gives is dropped.
    pub(super) fn reply(self: &Arc<Self>, thread: &str) -> Reply {
        *self.now().replies.entry(thread.into()).or_default() += 1;
        Reply(self.clone(), thread.into())
    }

    /// A look at what the harness keeps, begun before it's asked.
    pub(super) fn look(self: &Arc<Self>) -> Look {
        self.now().looks += 1;
        Look(self.clone())
    }
}

pub(super) struct Reply(Arc<Expected>, String);

impl Drop for Reply {
    fn drop(&mut self) {
        let mut now = self.0.now();
        if let Some(waiting) = now.replies.get_mut(&self.1) {
            *waiting -= 1;
            if *waiting == 0 {
                now.replies.remove(&self.1);
            }
        }
        if now.looks > 0 {
            now.ended.insert(std::mem::take(&mut self.1));
        }
    }
}

pub(super) struct Look(Arc<Expected>);

impl Look {
    /// Whether `thread`'s reply was waited for at any time since it began.
    pub(super) fn saw(&self, thread: &str) -> bool {
        let now = self.0.now();
        now.replies.contains_key(thread) || now.ended.contains(thread)
    }
}

impl Drop for Look {
    fn drop(&mut self) {
        let mut now = self.0.now();
        now.looks -= 1;
        if now.looks == 0 {
            now.ended.clear();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_look_sees_a_reply_that_ends_during_it_and_the_next_doesnt() {
        let expected = Arc::new(Expected::default());
        let first = expected.reply("telegram:42");
        let look = expected.look();
        let second = expected.reply("telegram:42");
        drop(first);
        drop(second);
        assert!(look.saw("telegram:42"));
        assert!(!look.saw("telegram:43"));
        drop(look);
        assert!(!expected.look().saw("telegram:42"));
    }
}
