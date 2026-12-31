//! Work that undoes itself when stopped: what Ctrl-C says at once, and
//! what a second Ctrl-C says as it quits ([`crate::stop`]).

use super::{Block, Out, Steps, render};

impl Out {
    /// Work that undoes itself when stopped, until the [`OnStop`] is
    /// dropped: the first Ctrl-C writes `now` at once (what stops, what's
    /// undone and that a second Ctrl-C quits), the progress lines and
    /// spinners stop, a question reads no, and the work sees
    /// [`crate::stopping`] and undoes itself; a second Ctrl-C writes
    /// `again` (what's left undone) and ends `lnk` with 130.
    pub fn on_stop(&self, now: impl Into<Block>, again: impl Into<Block>) -> OnStop {
        let held = self.process && !self.inner;
        let outer = match held {
            true => crate::stop::cleanup(self.stop_text(now.into()), self.stop_text(again.into())),
            false => None,
        };
        OnStop { held, outer }
    }

    /// The counted flow is over, its steps done: Ctrl-C, a stop or a
    /// hang-up is the system's again, never a stop at its last step.
    pub fn flow_over(&self) {
        crate::stop::disarm();
    }

    /// What a Ctrl-C says, rendered whole for the watcher to write.
    fn stop_text(&self, block: Block) -> String {
        stop_text(self.err_tty, &self.err_ctx, &block)
    }
}

/// `block` as the watcher writes it, over a spinner's row on a terminal.
fn stop_text(terminal: bool, ctx: &render::Ctx, block: &Block) -> String {
    let lead = if terminal { "\r\x1b[2K" } else { "" };
    format!("{lead}\n{}\n", render::block(block, ctx).trim_end())
}

/// Work that undoes itself when stopped ([`Out::on_stop`]): Ctrl-C is a
/// step's again once dropped.
#[must_use = "Ctrl-C undoes the work only while it's held"]
pub struct OnStop {
    /// Whether this process's Ctrl-C was given to the work at all.
    held: bool,
    /// What Ctrl-C said before: the work this is held inside, given back
    /// when this is dropped.
    outer: Option<(String, String)>,
}

impl OnStop {
    /// [`crate::on_stop`], what it says rendered for `ctx`.
    pub(crate) fn holding(terminal: bool, ctx: &render::Ctx, now: &Block, again: &Block) -> OnStop {
        let outer = crate::stop::cleanup(
            stop_text(terminal, ctx, now),
            stop_text(terminal, ctx, again),
        );
        OnStop { held: true, outer }
    }

    /// What a Ctrl-C says from now, as the work changes what undoing it
    /// means (a box made, say).
    pub fn say(&self, out: &Out, now: impl Into<Block>, again: impl Into<Block>) {
        if out.process && !out.inner {
            // What Ctrl-C said before this work began stays this work's
            // outer, given back when it's dropped: what this replaces is
            // only this work's own earlier words.
            drop(crate::stop::cleanup(
                out.stop_text(now.into()),
                out.stop_text(again.into()),
            ));
        }
    }
}

impl Drop for OnStop {
    fn drop(&mut self) {
        if self.held {
            crate::stop::cleaned(self.outer.take());
        }
    }
}

impl Steps {
    /// A counted flow begun before and carried on: `done` of its `total`
    /// steps were done then, so its next step is `done + 1`.
    pub fn resumed(done: usize, total: usize) -> Self {
        Steps { at: done, total }
    }
}
