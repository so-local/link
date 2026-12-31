//! The owner's answers to the questions an agent keeps as files of its own.

use link_interactions::questions::{Ending, Found, How, Open, Questions, Said, Shown};
use link_interactions::{
    Ingress, InputKind, QuestionSet, ResponseValue, TransportEventId, approval, now, reply, sources,
};

use super::{Heard, answer_sent, only_refused};

/// The chat an answer came on.
pub(super) struct Chat<'a> {
    /// The agent's name, for the commands the owner is told of.
    pub agent: &'a str,
    pub thread: &'a str,
    pub surface: &'a str,
}

impl<'a> Chat<'a> {
    pub fn of(agent: &'a str, thread: &'a str) -> Self {
        Self {
            agent,
            thread,
            surface: crate::connection_of(thread).unwrap_or(thread),
        }
    }

    /// What the owner is told of `parsed`, a message that starts with a
    /// code: none, no question asked here has it. `message` is its ID,
    /// where its connection gives one.
    pub fn coded(
        &self,
        questions: &Questions,
        parsed: &reply::CodeReply<'_>,
        message: Option<&str>,
    ) -> anyhow::Result<Option<Heard>> {
        // Made from the message, so one delivered twice is known.
        let event = message.map(|id| format!("message:{}:{id}", self.surface));
        let code = &parsed.code;
        let Some(open) = questions.find(code)? else {
            return Ok(questions
                .settled(code)?
                .filter(|settled| self.asked(settled.places.iter().map(|place| &place.route)))
                .map(|settled| Heard::Said(self.late(&settled.ending, event.as_deref()))));
        };
        if !self.asked(open.places()?.iter().map(|place| &place.route)) {
            return Ok(None);
        }
        let value = reply::parse(
            open.asked.question(),
            parsed.body,
            parsed.body.is_empty() && !parsed.deny && !parsed.dismiss,
            parsed.deny,
            parsed.dismiss,
        );
        let event = match event {
            Some(event) => event,
            None => link_files::random_token()?,
        };
        Ok(Some(self.answer(&open, value, event, parsed.body)))
    }

    /// What the owner is told of `text`, their reply to `message`: none, it
    /// asked no question. A reply that names another question's code
    /// answers neither.
    pub fn replied(
        &self,
        questions: &Questions,
        message: &str,
        text: &str,
        event: &str,
    ) -> anyhow::Result<Option<Heard>> {
        let Some(found) = questions.asked_by(self.thread, message)? else {
            return Ok(None);
        };
        let own = match &found {
            Found::Open(open) => &open.code,
            Found::Settled(settled) => &settled.code,
        };
        let another = another_code(text, |code| Ok(code != own && self.has(questions, code)?))?;
        if let Some(code) = another {
            return Ok(Some(Heard::Said(others_code(&code))));
        }
        let event = format!("reply:{}:{event}", self.surface);
        let open = match found {
            Found::Settled(settled) => {
                return Ok(Some(Heard::Said(self.late(&settled.ending, Some(&event)))));
            }
            Found::Open(open) => open,
        };
        let dismiss = text.trim() == "/dismiss";
        let value = reply::parse(open.asked.question(), text, false, false, dismiss);
        Ok(Some(self.answer(&open, value, event, text)))
    }

    /// Whether `code` is a question of these that was asked here.
    pub fn has(&self, questions: &Questions, code: &str) -> anyhow::Result<bool> {
        Ok(match questions.find(code)? {
            Some(open) => self.asked(open.places()?.iter().map(|place| &place.route)),
            None => questions
                .settled(code)?
                .is_some_and(|one| self.asked(one.places.iter().map(|place| &place.route))),
        })
    }

    /// What the owner is told of an answer to a question that's settled
    /// with `ending`: that it counted, if this is the one that did,
    /// delivered again.
    fn late(&self, ending: &Ending, event: Option<&str>) -> String {
        match &ending.how {
            How::Answered {
                by, event: first, ..
            } if by.route == self.thread && Some(first.as_str()) == event => {
                "Your answer counted.".into()
            }
            _ => over(ending),
        }
    }

    fn asked<'r>(&self, mut routes: impl Iterator<Item = &'r String>) -> bool {
        routes.any(|route| route == self.thread)
    }

    /// What comes of answering `open` with `value`, read from `words`.
    fn answer(
        &self,
        open: &Open,
        value: anyhow::Result<ResponseValue>,
        event: String,
        words: &str,
    ) -> Heard {
        let question = open.asked.question();
        let answered = || -> anyhow::Result<(Said, How)> {
            let value = value?;
            only_refused(question, self.surface, self.agent, &value)?;
            let by = Ingress {
                actor: sources::owner(),
                route: self.thread.into(),
                surface: self.surface.into(),
                input_kind: InputKind::Typed,
            };
            let event = TransportEventId::new(event).map_err(anyhow::Error::msg)?;
            let said = open.answer(by.clone(), value.clone(), event.clone(), Shown::InChat)?;
            Ok((said, How::Answered { by, value, event }))
        };
        Heard::Said(match answered() {
            Ok((Said::Unclear, _)) => {
                return Heard::Unclear {
                    words: words.trim().into(),
                };
            }
            Ok((Said::Counted, how)) => counted(question, how),
            Ok((Said::Ended(ending), _)) => over(&ending),
            Ok((Said::Unconfirmed(why), _)) => {
                format!("Your answer is saved. Whether it counted couldn't be confirmed: {why}")
            }
            Err(err) => format!("Response not accepted: {err:#}"),
        })
    }
}

/// The first word of `text` that's a code `is_another` takes.
fn another_code(
    text: &str,
    is_another: impl Fn(&str) -> anyhow::Result<bool>,
) -> anyhow::Result<Option<String>> {
    let words = text.split(|c: char| !c.is_ascii_alphanumeric());
    for word in words.filter(|word| reply::is_code(word)) {
        let code = word.to_ascii_lowercase();
        if is_another(&code)? {
            return Ok(Some(code));
        }
    }
    Ok(None)
}

/// What the owner is told of a reply that names another question's `code`.
fn others_code(code: &str) -> String {
    format!(
        "{code} is another question's code, so nothing was answered. To answer that one, \
         send its code without replying."
    )
}

/// Whether `code`, or what `reply` replies to, is a question that waits.
pub(super) fn is_open(
    questions: &Questions,
    code: Option<&str>,
    reply: Option<&super::super::Reply<'_>>,
) -> anyhow::Result<bool> {
    let of_code = match code {
        Some(code) => questions.find(code)?,
        None => None,
    };
    let open = |open: &Open| now() < open.asked.question().expires_at;
    if of_code.is_some_and(|found| open(&found)) {
        return Ok(true);
    }
    let Some(reply) = reply else {
        return Ok(false);
    };
    Ok(match questions.asked_by(&reply.route, reply.to)? {
        Some(Found::Open(found)) => open(&found),
        _ => false,
    })
}

/// What the owner is told of the answer they just gave, which counts.
pub fn counted(question: &QuestionSet, how: How) -> String {
    let ending = Ending {
        question: question.id.clone(),
        how,
        at: now(),
    };
    match ending.allows(question) {
        approval::EffectState::Authorized => {
            "Allowed; awaiting source checks and application.".into()
        }
        approval::EffectState::Denied => "Refused.".into(),
        _ => answer_sent(&question.requester, ending.words()),
    }
}

/// What the owner is told of an answer to a question that had ended so.
pub fn over(ending: &Ending) -> String {
    match &ending.how {
        How::Answered { by, .. } => format!("Already answered on {}.", by.surface),
        How::TimedOut => "No longer waiting: the question expired.".into(),
        how => format!("No longer waiting: {}.", how.why()),
    }
}

#[cfg(test)]
mod tests;
