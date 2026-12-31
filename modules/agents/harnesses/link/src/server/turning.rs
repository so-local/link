//! A message's turn, as every way into the harness runs it: the message
//! made an event, with its images and documents kept, and its turn
//! started, its reply read as it comes.

use std::sync::Arc;

use tokio::sync::mpsc;

use super::Server;
use crate::agent::{Agent, Thread};
use crate::event::{Event, Media};
use crate::store::Owing;
use crate::turn::{Asked, Harness, Heard, Telling};

/// The owner's, or `from`'s, message on `thread`: `text`, with `media`
/// its spec takes (`[connections] images`, `documents` and `voice`) kept
/// beside the conversation's events before its event names them, each
/// voice note's words heard, after its text; what isn't taken, couldn't
/// be heard or couldn't be kept is said in its text.
#[expect(
    clippy::too_many_arguments,
    reason = "each part of a message as the server receives it"
)]
pub async fn message(
    server: &Server,
    agent: &Agent,
    thread: &Thread,
    text: String,
    media: Vec<Media>,
    from: Option<String>,
    from_name: Option<String>,
    hops: u32,
) -> Result<Event, String> {
    let config = server
        .harness
        .config(agent)
        .map_err(|err| format!("{err:#}"))?;
    let (media, untaken): (Vec<_>, Vec<_>) = media
        .into_iter()
        .partition(|media| config.takes(thread.name(), media.kind));
    let voices: Vec<Media> = media
        .iter()
        .filter(|media| media.kind == crate::event::Kind::Voice)
        .cloned()
        .collect();
    let (heard, unheard) = server.harness.heard(&config, &voices).await;
    let (parts, left) = server.harness.keep(agent, thread, media);
    let untaken = untaken.iter().map(|media| {
        let kind = media.kind.word();
        format!(
            "{} was left out: this agent takes no {kind}s",
            media.named()
        )
    });
    let left: Vec<String> = untaken.chain(unheard).chain(left).collect();
    let left = (!left.is_empty()).then(|| left.join("\n"));
    let text = match heard.is_empty() {
        true => text,
        false if text.is_empty() => heard.join("\n"),
        false => format!("{text}\n\n{}", heard.join("\n")),
    };
    let text = match left {
        Some(left) if text.is_empty() => left,
        Some(left) => format!("{text}\n\n{left}"),
        None => text,
    };
    Ok(Event {
        from,
        from_name,
        hops,
        parts,
        ..Event::user(&text)
    })
}

/// How a message's turn began.
pub enum Started {
    /// Steered into a turn already running, whose answer, on the message
    /// that started it, answers this one too.
    Steered,
    /// It was handed over before, and nothing answers it now.
    Repeated,
    /// None now, and why.
    NotStarted(link_connection_contract::acp::NotStarted),
    /// A turn of its own, its reply to read, and what keeps its answer
    /// should nobody take it.
    Running(Box<Reply>, Untaken),
}

/// Starts `message`'s turn. The turn runs to its end even if the caller
/// goes: the answer is kept either way. One that summarizes after its
/// answer tells it first, and the reply ends there. `busy`: what its
/// sender asked it to do while another turn runs.
pub async fn start(
    server: &Arc<Server>,
    agent: &Agent,
    thread: &Thread,
    message: Event,
    busy: Option<link_agent_spec::Busy>,
) -> Started {
    let (pieces, received) = mpsc::channel::<String>(64);
    let (begun, begins) = tokio::sync::oneshot::channel();
    let (told, answer) = tokio::sync::oneshot::channel();
    let heard = Heard::default();
    let telling = Telling::new(told, heard.clone());
    let mut turn = tokio::spawn({
        let (server, agent, thread) = (server.clone(), agent.clone(), thread.clone());
        async move {
            server
                .harness
                .ask_told(
                    &agent,
                    &thread,
                    message,
                    pieces,
                    Some(begun),
                    Some(telling),
                    busy,
                )
                .await
        }
    });
    let steered = tokio::select! {
        Ok(()) = begins => None,
        ended = &mut turn => Some(ended),
    };
    let turn = match steered {
        None => turn,
        Some(Ok(Ok(Asked::Steered))) => return Started::Steered,
        Some(Ok(Ok(Asked::Repeated))) => return Started::Repeated,
        Some(Ok(Ok(Asked::NotStarted(why)))) => return Started::NotStarted(why),
        Some(ended) => tokio::spawn(async move { ended.map_err(anyhow::Error::from)? }),
    };
    let reply = Reply {
        received,
        answer: Some(answer),
        told: None,
        turn,
    };
    let untaken = Untaken {
        server: server.clone(),
        agent: agent.clone(),
        thread: thread.clone(),
        heard,
    };
    Started::Running(Box::new(reply), untaken)
}

/// Keeps the answers of a turn whose caller went before it had them all
/// (its bridge stopped), for the bridge to send when it's back.
pub struct Untaken {
    server: Arc<Server>,
    agent: Agent,
    thread: Thread,
    heard: Heard,
}

impl Untaken {
    /// The answers its caller heard and was never given, kept: each that
    /// it didn't hear was as it was written.
    pub fn keep_unheard(self) {
        let heard = self.heard.take();
        tokio::task::spawn_blocking(move || {
            for kept in heard {
                self.server.harness.untaken(&self.agent, &self.thread, kept);
            }
        });
    }
}

impl Untaken {
    /// Keeps each answer its caller heard, but `cut`, until it says it went
    /// where it goes: the ids they're let go by, in order.
    pub fn receipts(&self, cut: Option<u64>) -> Vec<String> {
        let keep = |kept: Owing| {
            self.server.harness.untaken(&self.agent, &self.thread, kept);
            kept.id(&self.thread)
        };
        self.heard.takes(cut).into_iter().map(keep).collect()
    }

    /// Where its chat is shown some of the answers its caller heard, as the
    /// answers to other messages, the text of the rest, `last` the one
    /// that ended the turn ([`own`]).
    pub fn own(&self, last: &Event) -> Option<String> {
        let harness = &self.server.harness;
        own(&self.heard.so_far(), last, |kept| {
            harness.texts_of(&self.agent, &self.thread, &[kept]).pop()
        })
    }

    /// Whether the turn's answer is for the chat too, wherever its
    /// caller's goes: it read a person's message.
    pub fn is_for_chat(&self) -> bool {
        self.heard.is_for_chat()
    }
}

/// Of the answers `heard`, the text of those their chat isn't shown as the
/// answers to other messages; none where it's shown none of them. `last`'s
/// words are at hand, few or none where it was cut off; another that `read`
/// can't give leaves the whole: shown twice, never lost.
fn own(heard: &[Owing], last: &Event, read: impl Fn(Owing) -> Option<String>) -> Option<String> {
    if !heard.iter().any(|kept| kept.along()) {
        return None;
    }
    let its = heard.iter().filter(|kept| !kept.along());
    let texts: Option<Vec<_>> = its
        .map(|kept| match kept.seq == last.seq {
            true => Some(last.text.trim().to_string()),
            false => read(*kept),
        })
        .collect();
    let mut texts = texts?;
    texts.retain(|text| !text.is_empty());
    Some(texts.join("\n\n"))
}

/// How a turn ended.
pub type Ended = Result<anyhow::Result<Asked>, tokio::task::JoinError>;

/// A turn's reply: its pieces as they come, then how it ended. A turn
/// that summarizes after its answer tells it first, and the reply ends
/// then, without waiting for the summary.
pub struct Reply {
    received: mpsc::Receiver<String>,
    answer: Option<tokio::sync::oneshot::Receiver<Event>>,
    told: Option<Event>,
    turn: tokio::task::JoinHandle<anyhow::Result<Asked>>,
}

impl Reply {
    /// The next piece; none once the turn ended, or told its answer
    /// and every piece before it was taken.
    pub async fn next(&mut self) -> Option<String> {
        loop {
            // Every piece was sent before it was told.
            if self.told.is_some() {
                return self.received.try_recv().ok();
            }
            let Some(answer) = &mut self.answer else {
                return self.received.recv().await;
            };
            tokio::select! {
                biased;
                piece = self.received.recv() => return piece,
                told = answer => {
                    // Not told: the turn's end says.
                    self.answer = None;
                    self.told = told.ok();
                }
            }
        }
    }

    /// Whoever it was read for has gone: the turn keeps each answer from
    /// here on for the chat.
    pub fn unheard(&mut self) {
        self.received.close();
    }

    /// How it ended: told, or the turn's own end.
    pub async fn end(self) -> Ended {
        match self.told {
            Some(told) => Ok(Ok(Asked::Answered(Box::new(told)))),
            None => self.turn.await,
        }
    }
}

/// Pursues `thread`'s goal after a turn of it ended ([`crate::goal`]):
/// while its model judges it doesn't hold and its spec's `[goals]`
/// limits allow, a turn of the agent's own toward it, each answer kept
/// for its chat as an answer nobody waited for is, which its bridge
/// sends. One at a time on a chat; it ends the goal, saying why, when
/// it holds, can't be reached, or its limits are reached.
pub async fn pursue(harness: Arc<Harness>, agent: Agent, thread: Thread) {
    let Some(_pursuing) = harness.pursuing(&agent, &thread) else {
        return;
    };
    let end = |why: String| {
        if let Err(err) = harness.end_goal(&agent, &thread, &why) {
            crate::warn!(crate::said::in_chat(&agent, &thread) => "ending its goal: {err:#}");
        }
    };
    loop {
        let Ok(config) = harness.config(&agent) else {
            return;
        };
        let Some(limits) = crate::goal::limits(&config.opinions()) else {
            return;
        };
        // Found from what the turn added, never by reading the chat whole
        // after every answer.
        let Ok(Some((goal, answer))) = harness.pursued(&agent, &thread) else {
            return;
        };
        // Under the number it was set: a stop above that ends it. Paused,
        // it goes on once its chat is resumed.
        harness
            .stops_known(&agent, std::slice::from_ref(&thread))
            .await;
        let message = Event {
            number: goal.number,
            ..Event::user(&crate::goal::going_on(&goal))
        };
        match harness.holds(&agent, &thread, message.work()) {
            None => {}
            Some(holds) if holds.for_good() => return end("you stopped it".into()),
            Some(_) => return,
        }
        let answer = answer.as_deref().unwrap_or("(none yet)");
        let judged = harness.judged(&agent, &thread, &goal, answer).await;
        // Stopped, cleared or set anew while it was judged: what was judged
        // says nothing of what the chat pursues now.
        match harness.pursued(&agent, &thread) {
            Ok(Some((now, _))) if now.condition == goal.condition => {}
            Ok(Some(_)) => continue,
            Ok(None) => return,
            Err(err) => return end(format!("it couldn't be read: {err:#}")),
        }
        let (verdict, why) = match judged {
            Ok(judged) => judged,
            Err(err) => return end(format!("it couldn't be judged: {err:#}")),
        };
        match verdict {
            crate::goal::Verdict::Holds => return end(format!("it holds: {why}")),
            crate::goal::Verdict::Impossible => {
                return end(format!("it can't be reached: {why}"));
            }
            crate::goal::Verdict::Going => {
                crate::note!(crate::said::in_chat(&agent, &thread) => "its goal goes on: {why}");
            }
        }
        if let Some(spent) = crate::goal::spent(&goal, &limits) {
            return end(spent);
        }
        // Nobody reads it as it's written: its answer is kept for its chat.
        let (pieces, _) = mpsc::channel::<String>(1);
        match harness
            .ask_told(&agent, &thread, message, pieces, None, None, None)
            .await
        {
            Ok(_) => {}
            // Stopped as it failed, it ended already.
            Err(err) if matches!(harness.pursued(&agent, &thread), Ok(None)) => {
                return link_format::aside_failed("take a turn toward a goal that ended", &err);
            }
            Err(err) => return end(format!("its turn failed: {err:#}")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Part;

    /// A schedule's turn that answered its owner's message too, then was
    /// stopped before a word of its own answer, or after a few: the chat
    /// isn't shown the owner's again.
    #[test]
    fn an_answer_cut_off_never_shows_the_owners_again() {
        let heard = [(3, Part::Firing), (6, Part::Whole)].map(|(seq, part)| Owing { seq, part });
        for words in ["", "So far"] {
            let cut = Event {
                seq: 6,
                interrupted: true,
                text: words.into(),
                ..Event::default()
            };
            // Neither can be read.
            assert_eq!(own(&heard, &cut, |_| None).as_deref(), Some(words));
        }
        // One of its own before the last that can't be: the whole is shown.
        let last = Event {
            seq: 9,
            ..Event::default()
        };
        assert_eq!(own(&heard, &last, |_| None), None);
    }
}
