//! One recording path for ordinary and summary tool requests.

use super::*;
use link_harness_wire::evidence::{CallRef, Evidence, Phase, Proposal, ProposedCall, Record};
use std::collections::BTreeMap;

#[derive(Clone, Copy)]
pub(super) struct Clock {
    started: std::time::Instant,
    unix_ms: u64,
}

impl Clock {
    pub fn new() -> Self {
        Self {
            started: std::time::Instant::now(),
            unix_ms: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_millis().min(u64::MAX as u128) as u64),
        }
    }

    fn offset(self) -> u64 {
        self.started.elapsed().as_nanos().min(u64::MAX as u128) as u64
    }

    pub fn proposal(
        self,
        turn: &Turn<'_>,
        answer: &Event,
        provider_ids: Vec<String>,
        phase: Phase,
    ) -> Evidence {
        Evidence::new(Record::Proposed(Proposal {
            phase,
            attempt: turn.begun.name.clone(),
            started_unix_ms: self.unix_ms,
            calls: answer
                .calls
                .iter()
                .cloned()
                .zip(provider_ids)
                .map(|(call, provider_id)| ProposedCall { provider_id, call })
                .collect(),
        }))
    }
}

pub(super) enum Policy {
    Turn { unfinished: bool },
    Summary { save: bool },
}

impl Policy {
    fn refusal(&self, call: &event::Call) -> Option<&'static str> {
        match self {
            Self::Turn { unfinished: true } => Some(link_model_contract::chat::CUT_SHORT),
            Self::Summary { save: false } => Some(compact::NOT_WHILE_SUMMARIZING),
            Self::Summary { save: true } if call.name != compact::REMEMBER => {
                Some(compact::NOT_WHILE_SAVING)
            }
            _ => None,
        }
    }
}

pub(super) struct Batch<'a> {
    pub origin: u64,
    pub clock: Clock,
    pub phase: Phase,
    pub calls: &'a [event::Call],
    /// The most of them that run at once.
    pub at_once: usize,
    /// The last event its model had read as it wrote them. None for calls
    /// that answer no message, so none that comes since holds them back.
    pub seen: Option<u64>,
    pub meta: serde_json::Value,
    pub policy: Policy,
}

impl<F> crate::tools::Observer for F
where
    F: Fn(crate::tools::Dispatch<'_>) -> anyhow::Result<()> + Send + Sync,
{
    fn dispatching(&self, request: crate::tools::Dispatch<'_>) -> anyhow::Result<()> {
        self(request)
    }
}

struct CallObserver<D, F> {
    dispatch: D,
    finish: F,
    result: std::sync::Mutex<Option<Event>>,
}

impl<D, F> crate::tools::Observer for CallObserver<D, F>
where
    D: Fn(crate::tools::Dispatch<'_>) -> anyhow::Result<()> + Send + Sync,
    F: Fn(&mut Answered) -> anyhow::Result<Event> + Send + Sync,
{
    fn dispatching(&self, request: crate::tools::Dispatch<'_>) -> anyhow::Result<()> {
        (self.dispatch)(request)
    }
    fn received(&self, answer: &mut Answered) -> anyhow::Result<()> {
        let mut result = self
            .result
            .lock()
            .map_err(|_| anyhow::anyhow!("tool receipt lock poisoned"))?;
        if result.is_none() {
            *result = Some((self.finish)(answer)?);
        }
        Ok(())
    }
}

impl Harness {
    pub(super) async fn execute<'b>(
        &self,
        turn: &Turn<'_>,
        toolbox: &Toolbox<'_>,
        batch: Batch<'b>,
        events: &mut Vec<Event>,
    ) -> anyhow::Result<Vec<Event>> {
        let events = std::sync::Mutex::new(events);
        let record = |mut event: Event| -> anyhow::Result<Event> {
            let mut held = events
                .lock()
                .map_err(|_| anyhow::anyhow!("execution recorder lock poisoned"))?;
            off_runtime(|| {
                self.append_by(turn.agent, turn.thread, turn.begun, &mut event, &mut held)
            })?;
            turn.wrote(&event);
            Ok(event)
        };
        // Sent, unless the owner said something its model hadn't read.
        let sending = |event: Event, seen: Option<u64>| -> anyhow::Result<()> {
            let Some(seen) = seen else {
                return record(event).map(|_| ());
            };
            let mut event = event;
            let mut held = events
                .lock()
                .map_err(|_| anyhow::anyhow!("execution recorder lock poisoned"))?;
            off_runtime(|| {
                self.append_unsteered(
                    turn.agent,
                    turn.thread,
                    turn.begun,
                    &mut event,
                    &mut held,
                    seen,
                )
            })?;
            turn.wrote(&event);
            Ok(())
        };
        let run = |ordinal: usize, call: &'b event::Call| {
            let (record, sending, batch) = (&record, &sending, &batch);
            async move {
                let reference = CallRef {
                    proposal: batch.origin,
                    ordinal: ordinal.try_into()?,
                };
                let started = std::time::Instant::now();
                let observer = CallObserver {
                    dispatch: |request: crate::tools::Dispatch<'_>| {
                        let sent = Event {
                            // One that only reads may be made again.
                            lasts: !toolbox.known_to_read(&call.name),
                            ..beginning::evidence(Record::Dispatched {
                                call: reference,
                                offset_ns: batch.clock.offset(),
                                request: crate::tools::dispatch(request),
                            })
                        };
                        sending(sent, batch.seen)
                    },
                    finish: |answered: &mut Answered| {
                        let ended = batch.clock.offset();
                        let latency_ms = started.elapsed().as_millis().min(u64::MAX as u128) as u64;
                        let (mut parts, mut media, mut left) =
                            (Vec::new(), BTreeMap::new(), Vec::new());
                        let mut saved = Vec::new();
                        let mut sent = std::mem::take(&mut answered.media_sent);
                        for (n, (index, image)) in answered
                            .media_sources
                            .iter()
                            .copied()
                            .zip(std::mem::take(&mut answered.media))
                            .enumerate()
                        {
                            let bytes = sent.remove(&n);
                            let bytes = bytes.as_deref().unwrap_or(&image.bytes);
                            saved.push(self.save_for_owner(turn.agent, turn.thread, &image, bytes));
                            let (kept, omission) = self.keep(turn.agent, turn.thread, vec![image]);
                            match kept.into_iter().next() {
                                Some(part) => {
                                    media.insert(index, Ok(part.clone()));
                                    parts.push(part);
                                }
                                None => {
                                    let why =
                                        omission.unwrap_or_else(|| "media was not stored".into());
                                    left.push(why.clone());
                                    media.insert(index, Err(why));
                                }
                            }
                        }
                        left.extend(saved);
                        let text = if left.is_empty() {
                            answered.text.clone()
                        } else {
                            format!("{}\n{}", answered.text, left.join("\n"))
                        };
                        let mut outcome = crate::tools::captured(answered, &text, &parts, &media);
                        let skill = match crate::tools::loaded(answered, reference, &text) {
                            Ok(load) => load,
                            Err(_) => {
                                if let link_harness_wire::evidence::Outcome::Completed { reply } =
                                    &mut outcome
                                {
                                    reply
                                        .model
                                        .omissions
                                        .push("skill read receipt could not be verified".into());
                                }
                                None
                            }
                        };
                        let result = record(Event {
                            role: if batch.phase == Phase::Turn {
                                event::TOOL
                            } else {
                                event::EVIDENCE
                            }
                            .into(),
                            text,
                            call: Some(call.id.clone()),
                            tool: Some(call.name.clone()),
                            failed: answered.failed,
                            at: event::now(),
                            latency_ms: Some(latency_ms),
                            parts,
                            evidence: Some(
                                Evidence::new(Record::Finished {
                                    call: reference,
                                    offset_ns: Some(ended),
                                    outcome,
                                })
                                .into(),
                            ),
                            ..Event::default()
                        })?;
                        self.ended(turn.agent, turn.thread, &turn.begun.name, reference);
                        if let Some(load) = skill {
                            record(Event {
                                role: event::EVIDENCE.into(),
                                at: event::now(),
                                evidence: Some(
                                    Evidence::new(Record::SkillLoaded {
                                        load: Box::new(load),
                                    })
                                    .into(),
                                ),
                                ..Event::default()
                            })?;
                        }
                        Ok::<Event, anyhow::Error>(result)
                    },
                    result: std::sync::Mutex::new(None),
                };
                let mut answered = match batch.policy.refusal(call) {
                    Some(why) => Answered::failed(why),
                    None => {
                        let mut meta = batch.meta.clone();
                        meta[link_connection_contract::access::CALL_META] =
                            serde_json::json!(stops::named(&turn.begun.name, reference));
                        toolbox
                            .call_observed(call, turn.cancelled.clone(), &meta, &observer)
                            .await?
                    }
                };
                // Its conversation was stopped, and nobody told this
                // harness yet: the turn ends.
                if let Some(news) = answered.held.take() {
                    self.hears(turn.agent, turn.thread, news);
                }
                crate::tools::Observer::received(&observer, &mut answered)?;
                observer
                    .result
                    .into_inner()
                    .map_err(|_| anyhow::anyhow!("tool receipt lock poisoned"))?
                    .ok_or_else(|| anyhow::anyhow!("tool result was not recorded"))
            }
        };
        // A step's calls in order: those that only read, side by side, run
        // at once, and one that changes something runs alone, after every
        // call before it has ended and before any after it starts. The
        // results stay in the order the model asked for them. At most
        // `at_once` run together.
        let calls = batch.calls;
        let mut made = Vec::with_capacity(calls.len());
        for step in steps(calls, batch.at_once, |call| toolbox.reads_only(&call.name)) {
            let ran = futures_util::future::join_all(step.map(|n| run(n, &calls[n]))).await;
            for result in ran {
                made.push(result?);
            }
        }
        Ok(made)
    }
}

/// `calls` cut into the runs that go at once, by index: each run of calls
/// that only read (`reads`), `most` of them at the longest, is one, and
/// each other call is one of its own.
fn steps(
    calls: &[event::Call],
    most: usize,
    reads: impl Fn(&event::Call) -> bool,
) -> Vec<std::ops::Range<usize>> {
    let mut steps: Vec<std::ops::Range<usize>> = Vec::new();
    for (n, call) in calls.iter().enumerate() {
        let read = reads(call);
        match steps.last_mut() {
            Some(last)
                if read && last.end == n && last.len() < most && reads(&calls[last.start]) =>
            {
                last.end = n + 1
            }
            _ => steps.push(n..n + 1),
        }
    }
    steps
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call(name: &str) -> event::Call {
        event::Call {
            id: name.into(),
            name: name.into(),
            arguments: serde_json::json!({}),
        }
    }

    /// Reads side by side share a run; each change has one of its own,
    /// and a read after a change starts a new run.
    #[test]
    fn a_change_runs_alone_and_reads_run_together() {
        let calls: Vec<_> = ["list", "read", "delete", "list", "stop", "delete", "read"]
            .into_iter()
            .map(call)
            .collect();
        let reads = |call: &event::Call| call.name == "list" || call.name == "read";
        assert_eq!(
            steps(&calls, 16, reads),
            [0..2, 2..3, 3..4, 4..5, 5..6, 6..7]
        );
        assert_eq!(
            steps(&calls[..2], 16, reads),
            vec![std::ops::Range { start: 0, end: 2 }]
        );
        assert!(steps(&[], 16, reads).is_empty());
        // Never more at once than asked.
        assert_eq!(steps(&calls[..2], 1, reads), [0..1, 1..2]);
    }
}
