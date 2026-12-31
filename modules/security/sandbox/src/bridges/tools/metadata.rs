//! Trusted source bindings and execution admission.
use super::{Tool, load, route::Tools, session::Session, session::Started, stopping};
use crate::bridges::asks::{Application, Reviewed};
use crate::constants::{CALL_LOCKS, CALL_LOOK, GRANT_FRESH};
use anyhow::ensure;
use serde_json::Value;
use std::time::Instant;

/// A lock held until a call is made.
pub(super) type Fence = Box<dyn Send>;

/// Whether the caller may still reach the tool, asked now, or why not.
pub(super) type Granted<'a> =
    Box<dyn Fn() -> futures_util::future::BoxFuture<'a, Result<(), String>> + Send + Sync + 'a>;

/// What the call `message` to `tool`, of a session `started`, has to pass
/// at the moment it's made: its work, the tool and its rules are as they
/// were when it was asked about, and nothing here is stopped or held.
pub(super) struct Admission<'a> {
    pub(super) tools: &'a Tools,
    pub(super) tool: &'a Tool,
    pub(super) started: &'a Started,
    /// What its rules go by, where they ask at all.
    pub(super) asked: Option<&'a str>,
    pub(super) message: &'a Value,
    /// Its owner's yes, spent as it's made.
    pub(super) reviewed: Option<Reviewed>,
    /// Whether it's asked about for whose it may be, as was found when it
    /// was held to its turn.
    pub(super) others: bool,
    pub(super) granted: Granted<'a>,
    /// When what its caller may reach was last asked, before it was.
    pub(super) since: Instant,
}

impl Admission<'_> {
    /// Refuses it if it wouldn't pass now. It takes nothing, and passing
    /// says nothing of later.
    pub(super) fn look(&self) -> anyhow::Result<()> {
        self.current()
    }

    /// Lets the call to `session` be made now, or
    /// refuses it: gives the locks to hold until its last byte is written,
    /// and what to report its outcome to. What its caller may reach is asked
    /// again where its owner was asked or it took a while, so taken back
    /// meanwhile, it runs nothing. Nothing waits once the locks are taken.
    pub(super) async fn admit(
        &mut self,
        session: &Session,
    ) -> anyhow::Result<(Vec<Fence>, Option<Application>)> {
        let until = Instant::now() + CALL_LOCKS;
        let mut asks = self.reviewed.is_some();
        let mut asked = self.since;
        let mut fences = loop {
            if asks || asked.elapsed() > GRANT_FRESH {
                (self.granted)().await.map_err(anyhow::Error::msg)?;
                asked = Instant::now();
                asks = false;
            }
            let fences = self.locks(until).await?;
            if asked.elapsed() <= GRANT_FRESH {
                break fences;
            }
        };
        self.current()?;
        // Before its yes is spent on a server that can't answer.
        ensure!(!session.has_ended(), session.gone("its session ended"));
        let mut application = None;
        if stopping::is_call(self.message) {
            let named = stopping::named(self.tools, self.message)?;
            let out = match self.reviewed.take() {
                // Its yes is spent, and its agent's stops looked at once.
                Some(reviewed) => {
                    let payload = serde_json::to_vec(self.message)?;
                    let made = application.insert(reviewed.claim(&payload, true)?);
                    made.going_out()
                }
                None => stopping::go_out(self.tools, &named)?,
            };
            if let Some(out) = out {
                fences.push(Box::new(out));
            }
        }
        Ok((fences, application))
    }

    /// The locks its call is made under: none is waited for on a thread.
    #[expect(
        clippy::disallowed_methods,
        reason = "another program's lock tells nobody"
    )]
    async fn locks(&self, until: Instant) -> anyhow::Result<Vec<Fence>> {
        loop {
            // Shared: a call holds up who changes a tool, and no other call.
            if let Some(fence) = super::try_policy_shared(&self.tools.dir)? {
                return Ok(vec![Box::new(fence)]);
            }
            ensure!(
                Instant::now() < until,
                "another program has held the lock on Link's tools for {} seconds, so nothing \
                 ran: try again",
                CALL_LOCKS.as_secs()
            );
            tokio::time::sleep(CALL_LOOK).await;
        }
    }

    /// Nothing was made of it, for the reason `why`: its owner's yes, not
    /// spent, is settled so.
    pub(super) fn never_made(self, why: &str) {
        if let Some(reviewed) = self.reviewed {
            reviewed.never_made(why);
        }
    }

    /// Whether the tool, its rules and the sandbox still let it be made.
    fn current(&self) -> anyhow::Result<()> {
        let Self { tools, message, .. } = self;
        let current = load(&tools.dir, &self.tool.name)?;
        ensure!(
            current.id == self.tool.id
                && *self.started == Started::of(&current)
                && (self.reviewed.is_some()
                    || self.asked.is_none_or(|name| !current.asks_given_by(
                        name,
                        &message["params"]["arguments"],
                        tools.by,
                        self.others
                    ))),
            "the tool or its approval rules changed before the call was made; review the current operation again"
        );
        ensure!(
            !link_sandbox_proxy::wire::is_stopped(&tools.dir)
                && !link_sandbox_proxy::wire::paused(&tools.dir)
                    .iter()
                    .any(|(name, _)| name == &tools.sandbox),
            "sandbox stopped or paused before dispatch"
        );
        Ok(())
    }
}
