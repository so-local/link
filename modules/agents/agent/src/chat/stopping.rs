//! Ctrl-C while an answer comes: the turn stopped as `/stop` stops it, and
//! the person told which of the two came true, that it stopped or that it
//! goes on.

use link_agent_contract::action_registry::{Surface, command_name};

use super::*;

/// The owner's command that ends a conversation's turn.
const STOP: &str = "/stop";

/// How long a stop may take, and how long the turn may then take to end,
/// before the person is told that it goes on.
const STOP_WAIT: Duration = Duration::from_secs(10);
const END_WAIT: Duration = Duration::from_secs(2);

/// How long a stop goes on unsaid, and what the person is told of it then.
const UNSAID: Duration = Duration::from_secs(1);
const STOPPING: &str = "Stopping it. Press Ctrl-C again to stop waiting.";

/// What they're told once they pressed it again.
const NOT_WAITED: &str = "Stopped waiting. It was told to stop, and may go on for now, so it may \
                          still act. An answer it gives comes at your next message.";

/// What they see of a question on the side or a command, which runs beside
/// the conversation's own turn: that one is never stopped for it.
const NOT_ITS_TURN: &str =
    "Stopped waiting. It may still be done, and nothing else in the chat was stopped.";

/// The commands that take a turn of their own, which a stop ends.
const TURNS: [&str; 3] = ["chat goal", "chat compact", "skill write"];

/// Whether `text` is a command that takes no turn of its own: a question on
/// the side, or one that changes or shows the chat.
fn beside(text: &str) -> bool {
    let text = text.trim();
    let Some(name) = text
        .strip_prefix('/')
        .and_then(|text| text.split_whitespace().next())
    else {
        return false;
    };
    if work::is_command(text) {
        return !work::gives_a_message(text);
    }
    let mut commands = link_agent_contract::actions();
    commands.extend(link_model_contract::actions());
    commands.iter().any(|(path, action)| {
        let aliases = action.aliases.iter();
        action.on(Surface::Command)
            && !TURNS.contains(&path.as_str())
            && (command_name(path) == name
                || aliases
                    .map(|alias| alias.trim_start_matches('/'))
                    .any(|alias| alias == name))
    })
}

/// What the person at a chat sees of a turn that a stop didn't end.
const GOES_ON: &str =
    "It goes on for now, so it may still act. Its answer comes at your next message.";

/// What they see of a turn elsewhere, which Ctrl-C here doesn't reach.
const GOES_ON_THERE: &str = "Stopped waiting. It goes on where it runs, so it may still act. Its \
                             answer will be in its conversation there.";

impl Chat {
    /// Whether Ctrl-C here stops what the agent is doing, or only the wait
    /// for its answer.
    pub fn stops(&self) -> bool {
        matches!(self.way, Way::Here { .. })
    }

    /// Stops the turn that `text` asked for, whose answer `asking` waits
    /// for: what it answered where it ended, to be shown, and what the
    /// person at the chat is told. Another of `stop` ends the wait at once.
    #[expect(
        clippy::disallowed_methods,
        reason = "how long a stop goes on unsaid is the chat's own period"
    )]
    pub(super) async fn stop_turn(
        &self,
        text: &str,
        asking: impl Future<Output = anyhow::Result<Answered>>,
        out: &mut dyn Screen,
        stop: &mut tokio::sync::mpsc::Receiver<()>,
    ) -> anyhow::Result<(Option<Answered>, String)> {
        if !self.stops() {
            return Ok((None, GOES_ON_THERE.into()));
        }
        if beside(text) {
            return Ok((None, NOT_ITS_TURN.into()));
        }
        // The turn's end is heard whenever it comes: it may end the moment
        // it's told to.
        let mut ended = None;
        let told = {
            let stopping = self.stopped(asking, &mut ended);
            tokio::pin!(stopping);
            let mut unsaid = std::pin::pin!(tokio::time::sleep(UNSAID));
            let mut said = false;
            loop {
                tokio::select! {
                    biased;
                    told = &mut stopping => break told,
                    Some(()) = stop.recv() => break NOT_WAITED.into(),
                    () = &mut unsaid, if !said => {
                        said = true;
                        out.tell(STOPPING)?;
                    }
                }
            }
        };
        Ok((ended.and_then(Result::ok), told)) // A turn stopped is one that ends with an error.
    }

    /// Tells the harness to stop, and waits for `asking` to end, its end
    /// put in `ended`: what the person is told.
    async fn stopped(
        &self,
        asking: impl Future<Output = anyhow::Result<Answered>>,
        ended: &mut Option<anyhow::Result<Answered>>,
    ) -> String {
        let (quiet, _) = tokio::sync::watch::channel(Default::default());
        let stopping = tokio::time::timeout(STOP_WAIT, self.ask(STOP, &quiet));
        tokio::pin!(asking, stopping);
        let said = loop {
            tokio::select! {
                biased;
                asked = &mut asking, if ended.is_none() => *ended = Some(asked),
                said = &mut stopping => break said,
            }
        };
        let said = match said {
            Ok(Ok(said)) => said.text,
            Ok(Err(err)) => return format!("It couldn't be stopped: {err:#}. {GOES_ON}"),
            Err(_) => return format!("Its harness hasn't answered the stop. {GOES_ON}"),
        };
        if ended.is_none() {
            *ended = tokio::time::timeout(END_WAIT, asking).await.ok(); // Still running: said below.
        }
        match ended {
            Some(_) => said,
            None => format!("{said} {GOES_ON}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A question on the side and a chat's commands run beside its turn; a
    /// goal, a skill's own command, and a message take one.
    #[test]
    fn only_what_takes_a_turn_is_stopped() {
        for text in [
            "/chat:ask why?",
            "/btw why?",
            "/model:set fast",
            "/chat:rename Plans",
            "/work list",
        ] {
            assert!(beside(text), "{text}");
        }
        for text in [
            "/chat:goal the tests pass",
            "/compact",
            "/learn it",
            "/tides now",
            "/chat:queue the tests",
            "/chat:steer the tests",
            "/work redirect the tests",
            "Hello /btw",
        ] {
            assert!(!beside(text), "{text}");
        }
    }
}
