//! Notes another thread writes while a command holds its [`Out`].

use std::sync::Arc;

use super::{Ctx, Note, Sentence, Sink, render};

/// Notes from another thread: see [`Out::notes`].
#[derive(Clone)]
pub struct Notes {
    pub(super) err: Sink,
    pub(super) ctx: Ctx,
    pub(super) said: Arc<std::sync::atomic::AtomicBool>,
}

impl Notes {
    pub fn note(&self, says: Sentence) {
        let text = render::block(&Note(says).into(), &self.ctx);
        let mut err = self.err.lock().unwrap_or_else(|e| e.into_inner());
        super::terminal::shown(err.write_all(text.as_bytes()));
        self.said.store(true, std::sync::atomic::Ordering::Relaxed);
    }
}
