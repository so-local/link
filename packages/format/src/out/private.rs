//! An answer that holds a credential: only ever another program's.

use super::Out;
use crate::Report;

impl Out {
    /// What `--json` prints on success, when it holds a credential (an
    /// access token), refused to a terminal ([`Out::check_private`]).
    pub fn reply_private(&mut self, reply: &impl serde::Serialize) -> Result<(), Report> {
        self.check_private()?;
        self.json = true;
        self.reply(reply);
        Ok(())
    }

    /// Whether [`Out::reply_private`] would answer: never to a terminal,
    /// where scrollback or a shared screen would keep it. A command that
    /// makes the credential asks this first, so a refusal makes none.
    pub fn check_private(&self) -> Result<(), Report> {
        if self.out_tty {
            return Err(Report::refusal(
                crate::Refuser::Policy("credentials".into()),
                crate::sentence!(
                    "This prints a credential, so only to another program, never to a terminal."
                ),
            ));
        }
        Ok(())
    }
}
