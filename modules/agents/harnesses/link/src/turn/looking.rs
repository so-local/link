//! A question answered from what a chat's next turn would be sent,
//! without taking a turn or keeping anything: `/chat:ask`.

use super::*;

/// What a turn walking on from `mark` sends of `events`, at most `full`
/// ([`Ask::full`]).
fn shown(events: &[Event], mark: &window::Mark, full: (usize, bool)) -> Vec<Event> {
    let mut start = window::walk(events, mark).0;
    let head = compact::head(events);
    if let Some(covers) = head.map(|h| h.covers)
        && let Some(after) = events.iter().position(|e| e.seq >= covers)
    {
        start = start.max(after);
    }
    refit::Refit::default().window(events, head, start, mark, full)
}

/// The question `/chat:ask` asks, after the conversation as it stands.
pub const BTW: &str = "[Link: your owner asks this on the side, while the conversation goes on. \
Answer it from what you know and the conversation above, briefly. You can't call tools for it, \
and neither it nor your answer is kept.]";

impl Harness {
    /// `/chat:ask`'s answer to `question`: the model asked with the
    /// conversation as it stands and the question after it, no tool
    /// callable, while a turn runs too. Nothing is kept.
    pub(crate) async fn btw(
        &self,
        agent: &Agent,
        thread: &Thread,
        question: &str,
    ) -> anyhow::Result<String> {
        let (config, read) = self.conversing_read(agent, thread)?;
        let toolbox = self.toolbox(agent, &config).await;
        let prompt = match self.instructions(agent, thread, &config, &toolbox) {
            Ok(prompt) => prompt,
            Err(err) => {
                toolbox.close().await;
                return Err(err);
            }
        };
        let prepared = self
            .prepare(agent, thread, &config, &prompt, &toolbox, Some(&read))
            .await;
        toolbox.close().await;
        let prepared = prepared?;
        let mut said = window_of(&prepared);
        said.push(Event {
            seq: said.last().map_or(1, |e| e.seq + 1),
            ..Event::user(&format!("{BTW}\n\n{question}"))
        });
        let parts = |part: &event::Part| self.store.part(agent, thread, &part.file);
        let ask = &prepared.ask;
        let project = |room| {
            let mut digests = model::Digests::default();
            off_runtime(|| model::projected_within(&said, false, &parts, room, &mut digests))
        };
        let newest = model::fitting::newest(&said);
        let whose = model::fitting::chat(agent, thread);
        let room = self.off.room(&ask.config.model, &whose, newest);
        let projection = project(room.clone());
        // Kept apart from the chat's own calls, as its work.
        let chat = format!("{}/btw", thread.name());
        let prompt = model::Prompt {
            system: ask.instructions,
            messages: &projection.messages,
            tools: &[],
            answer: ask.answer,
            window: ask.window,
            price: ask.price,
            above: &ask.above,
            offers: &ask.offers,
            thinking: ask.thinking,
            fast: ask.fast,
            chat: Some(&chat),
            spans: ask.spans,
            parent: Some(thread.name()),
            data: None,
            cache: link_model_contract::chat::Cache::Unasked,
        };
        let (unread, _) = mpsc::channel(1);
        let (_, cancelled) = watch::channel(false);
        let shown = model::fitting::Shown {
            projection: &projection,
            room,
            newest,
            chat: &whose,
            project: &project,
        };
        let (answer, _) = crate::fallback::answer(
            &self.client,
            &ask.config.model,
            ask.second.as_ref(),
            &self.off,
            (&prompt, &shown),
            &mut None,
            &unread,
            false,
            cancelled,
            None,
        )
        .await?;
        Ok(answer.text)
    }
}

/// What `prepared` would send of its conversation.
fn window_of(prepared: &Prepared<'_>) -> Vec<Event> {
    let full = prepared.ask.full(prepared.budget);
    let mark = prepared.mark.clone().or_else(|| {
        prepared
            .events
            .first()
            .map(|first| window::Mark::at(first, prepared.budget))
    });
    match &mark {
        Some(mark) => shown(&prepared.events, mark, full),
        None => Vec::new(),
    }
}
