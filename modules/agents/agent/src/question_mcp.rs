//! The question tool: each call asks in its agent's own question files and
//! waits there, so response ingress stays independent.
use anyhow::{Context, ensure};
use link_agent::settings::Settings;
use link_connection_contract::access::{CALL_META, THREAD_META};
use link_interactions::{
    questions::{Asked, Call, Ending, How, Limits, Outcome, Questions, Waiting},
    sources, *,
};
use serde_json::Value;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

pub(crate) fn offered() -> Value {
    serde_json::json!({"name":"question_create",
        "description":"Ask the owner one related set of confirmation, text or choice questions and wait for its exact typed result. Ordinary answers and automatic fallbacks grant no execution authority.",
        "inputSchema": QuestionProposal::schema()})
}

fn create(agent: &Settings, args: Value, meta: &Value) -> anyhow::Result<Waiting> {
    let proposal: QuestionProposal = serde_json::from_value(args)?;
    let said = |key: &str| meta[key].as_str().filter(|said| !said.is_empty());
    let thread = said(THREAD_META);
    ensure!(
        thread.is_none_or(|t| t.len() <= 512 && !t.chars().any(char::is_control)),
        "the question's conversation has no name a chat could have"
    );
    let spec = agent.spec()?.spec;
    let connections = spec.connections.as_ref();
    let wait = connections
        .and_then(|c| c.ask_wait)
        .context("agent has no question wait")?;
    let limits = Limits {
        waiting: connections
            .and_then(|c| c.ask_waiting)
            .context("agent has no [connections] ask_waiting")? as usize,
        per_day: connections
            .and_then(|c| c.ask_per_day)
            .context("agent has no [connections] ask_per_day")? as usize,
    };
    let asker = sources::Asker {
        service: agent
            .service
            .as_deref()
            .context("this agent acts as no service, so it asks nothing")?,
        label: &agent.name,
        call: said(CALL_META),
    };
    ask(
        &Questions::machine(&agent.key())?.limited(limits),
        thread,
        &asker,
        proposal,
        (&spec.approvals.unwrap_or_default(), wait.get()),
        now(),
    )
}

/// Asks `proposal` among `questions`, its agent's own, from conversation
/// `thread`. A call that its harness names asks once.
fn ask(
    questions: &Questions,
    thread: Option<&str>,
    asker: &sources::Asker<'_>,
    proposal: QuestionProposal,
    (opinions, wait): (&InteractionOpinions, std::time::Duration),
    now: u64,
) -> anyhow::Result<Waiting> {
    let (requester, draft) = sources::asks(asker, proposal, opinions, wait)?;
    let call = thread
        .zip(asker.call)
        .map(|(thread, call)| Call::named(thread, call));
    let question = sources::question(
        requester,
        sources::owner(),
        DomainId::new("question").map_err(anyhow::Error::msg)?,
        draft,
        approval::Effect::ReplyOnly,
        None,
        now,
    )?;
    questions.ask_once(match call {
        Some(call) => Asked::of_call(question, call),
        None => Asked::to_reply(question, thread.map(str::to_owned))?,
    })
}

/// Where answers are written, one at a time.
pub(crate) type Output = std::sync::Arc<std::sync::Mutex<dyn std::io::Write + Send>>;
const MAX_PENDING: usize = 32;

/// How the thread that waits on a question is told its caller left.
struct Leaver {
    left: Arc<AtomicBool>,
    waker: link_interactions::watch::Waker,
}
impl Leaver {
    fn leave(&self) {
        self.left.store(true, Ordering::Relaxed);
        self.waker.wake();
    }
}

/// The answers to `waiting`'s question, once it ends: by an answer, at its
/// time, or because its caller `left`. Settles it.
fn answer(mut waiting: Waiting, left: &AtomicBool) -> anyhow::Result<Value> {
    let ended = (|| -> anyhow::Result<Ending> {
        loop {
            if let Some(ending) = waiting.wait()? {
                return Ok(ending);
            }
            if left.load(Ordering::Relaxed) {
                return waiting.end(How::CallerLeft);
            }
        }
    })();
    let ending = ended.inspect_err(|err| {
        // Dropped unsettled, so the next sweep settles it.
        link_format::aside_failed("wait for a question's answer", &format!("{err:#}"));
    })?;
    let resolution = ending.resolution(waiting.asked().question());
    if let Err(err) = waiting.settle(Outcome::NoCall) {
        link_format::aside_failed("settle a question", &format!("{err:#}"));
    }
    Ok(serde_json::to_value(resolution)?)
}

#[derive(Default)]
pub(crate) struct Waits {
    pending: std::collections::BTreeMap<String, Leaver>,
    workers: Vec<(String, std::thread::JoinHandle<()>)>,
}
impl Waits {
    /// Return from admission immediately; each original MCP call has its own waiter.
    pub fn start(
        &mut self,
        agent: &Settings,
        args: Value,
        meta: &Value,
        call: Value,
        output: Output,
    ) -> anyhow::Result<()> {
        let mut active = Vec::new();
        for (key, worker) in self.workers.drain(..) {
            if worker.is_finished() {
                if worker.join().is_err() {
                    link_format::aside_failed("wait for a thread in start", &"it panicked");
                }
                self.pending.remove(&key);
            } else {
                active.push((key, worker));
            }
        }
        self.workers = active;
        let key = call.to_string();
        if self.pending.contains_key(&key) {
            return Ok(());
        }
        ensure!(
            self.pending.len() < MAX_PENDING,
            "too many pending questions in this session"
        );
        let waiting = create(agent, args, meta)?;
        self.wait_on(key, waiting, call, output);
        Ok(())
    }

    /// Answers `call` from a thread of its own, as `waiting`'s question ends.
    fn wait_on(&mut self, key: String, waiting: Waiting, call: Value, output: Output) {
        let left = Arc::new(AtomicBool::new(false));
        let leaver = Leaver {
            left: left.clone(),
            waker: waiting.waker(),
        };
        self.pending.insert(key.clone(), leaver);
        self.workers.push((key, std::thread::spawn(move || {
            let reply = match answer(waiting, &left) {
                Ok(answer) => serde_json::json!({"jsonrpc":"2.0","id":call,"result":{
                    "content":[{"type":"text","text":answer.to_string()}],"structuredContent":answer}}),
                Err(err) => serde_json::json!({"jsonrpc":"2.0","id":call,"error":{"code":-32603,"message":format!("Question failed: {err:#}")}}),
            };
            match output.lock() {
                Ok(mut output) => {
                    link_format::Reported::reported(writeln!(output, "{reply}"), "write the answer to the question tool's caller");
                    link_format::Reported::reported(output.flush(), "flush a stream");
                }
                Err(err) => link_format::aside_failed("write the answer to the question tool's caller", &err.to_string()),
            }
        })));
    }
    pub fn cancel(&self, call: &Value) {
        if let Some(leaver) = self.pending.get(&call.to_string()) {
            leaver.leave();
        }
    }
}
impl Drop for Waits {
    fn drop(&mut self) {
        for leaver in self.pending.values() {
            leaver.leave();
        }
        for (_, worker) in self.workers.drain(..) {
            if worker.join().is_err() {
                link_format::aside_failed("wait for a thread in drop", &"it panicked");
            }
        }
    }
}

#[cfg(test)]
mod tests;
