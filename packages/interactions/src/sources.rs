//! Trusted source constructors. Model drafts cannot supply authority or recipients.
use crate::{approval::*, constants::*, *};
use std::collections::BTreeMap;

pub fn owner() -> Actor {
    Actor::Owner
}

pub fn requester(source: &str, principal: &str, label: &str) -> anyhow::Result<Requester> {
    Ok(Requester {
        source: SourceId::new(source).map_err(anyhow::Error::msg)?,
        actor: principal.parse()?,
        label: label.into(),
        routing_agent: None,
        tool_call: None,
    })
}

pub fn timeout(wait: std::time::Duration) -> EffectiveTimeout {
    EffectiveTimeout {
        after_secs: wait.as_secs().clamp(1, MAX_WAIT_SECS),
        item_fallbacks: BTreeMap::new(),
        policy_revision: POLICY_REVISION.into(),
    }
}

pub fn confirmation(
    title: String,
    prompt: String,
    key: String,
    wait: std::time::Duration,
) -> QuestionDraft {
    QuestionDraft {
        title,
        questions: vec![QuestionItem {
            id: ItemId::new(CONFIRM_ITEM).expect("item ID"),
            prompt,
            answer_shape: AnswerShape::Confirmation,
            default_answer: None,
        }],
        caller_idempotency_key: key,
        requested_timeout: Some(timeout(wait)),
    }
}

/// The question `draft` is, from `requester` to `recipient`, as of `now`.
pub fn question(
    requester: Requester,
    recipient: Actor,
    domain: DomainId,
    draft: QuestionDraft,
    effect: Effect,
    review: Option<PermissionReview>,
    now: u64,
) -> anyhow::Result<QuestionSet> {
    let timeout = draft
        .requested_timeout
        .unwrap_or_else(|| timeout(std::time::Duration::from_secs(DEFAULT_WAIT_SECS)));
    Ok(QuestionSet {
        version: PROTOCOL.current,
        id: RequestId::new(link_files::random_token()?).map_err(anyhow::Error::msg)?,
        revision: 1,
        domain,
        requester,
        recipient,
        title: draft.title,
        questions: draft.questions,
        effect,
        review,
        expires_at: now
            .checked_add(timeout.after_secs)
            .ok_or_else(|| anyhow::anyhow!("deadline overflow"))?,
        timeout,
        created_at: now,
    })
}

pub fn operation(
    source: SourceId,
    payload: &[u8],
    review: &PermissionReview,
    scope: Scope,
) -> anyhow::Result<BoundOperation> {
    Ok(BoundOperation {
        source,
        schema: link_approvals::OPERATION_SCHEMA,
        id: OperationId::new(link_files::random_token()?).map_err(anyhow::Error::msg)?,
        payload_digest: link_digest::sha256(payload),
        review_digest: link_approvals::review_digest(review)?,
        scope,
    })
}

/// The agent that asks a question through its question tool.
pub struct Asker<'a> {
    /// The service the agent acts as, its bare ID: the question's
    /// requester.
    pub service: &'a str,
    pub label: &'a str,
    /// Its call's name, where its harness gives one.
    pub call: Option<&'a str>,
}

/// Who asks `proposal`, and what they ask: for as long as `opinions` say,
/// and without one, for `wait`.
pub fn asks(
    asker: &Asker<'_>,
    proposal: QuestionProposal,
    opinions: &InteractionOpinions,
    wait: std::time::Duration,
) -> anyhow::Result<(Requester, QuestionDraft)> {
    let size = serde_json::to_vec(&proposal)?.len();
    anyhow::ensure!(
        size <= MAX_PROPOSAL_BYTES,
        "this question is too large: {size} bytes, of at most {MAX_PROPOSAL_BYTES}. Ask a shorter one, \
         and put what it's about in the conversation"
    );
    let service = format!("service:{}", asker.service);
    let mut requester = requester(AGENT_SOURCE, &service, asker.label)?;
    requester.routing_agent = Some(asker.label.into());
    requester.tool_call = asker.call.map(str::to_owned);
    let domain = DomainId::new("question").map_err(anyhow::Error::msg)?;
    let timeout = effective_timeout(
        opinions,
        &domain,
        &proposal.questions,
        proposal.requested_timeout.as_ref(),
        wait,
    )?;
    let draft = QuestionDraft {
        title: proposal.title,
        questions: proposal.questions,
        caller_idempotency_key: asker.call.unwrap_or_default().into(),
        requested_timeout: Some(timeout),
    };
    Ok((requester, draft))
}

/// Follow registered parentage, then freeze the owner's effective opinion.
pub fn effective_timeout(
    opinions: &InteractionOpinions,
    domain: &DomainId,
    items: &[QuestionItem],
    requested: Option<&EffectiveTimeout>,
    fallback_wait: std::time::Duration,
) -> anyhow::Result<EffectiveTimeout> {
    let descriptors = crate::render::domains();
    let mut chain = Vec::new();
    let mut current = Some(domain);
    while let Some(id) = current {
        let descriptor = descriptors
            .iter()
            .find(|d| d.id == *id)
            .ok_or_else(|| anyhow::anyhow!("unregistered interaction domain"))?;
        chain.push(descriptor);
        current = descriptor.parent.as_ref();
    }
    let mut opinion = DomainOpinion::default();
    for descriptor in chain.iter().rev() {
        if let Some(next) = opinions.domains.get(&descriptor.id) {
            if next.wait_secs.is_some() {
                opinion.wait_secs = next.wait_secs;
            }
            if next.confirmation.is_some() {
                opinion.confirmation = next.confirmation;
            }
            if next.text.is_some() {
                opinion.text = next.text;
            }
            if next.choice.is_some() {
                opinion.choice = next.choice;
            }
            if next.allow_request_overrides.is_some() {
                opinion.allow_request_overrides = next.allow_request_overrides;
            }
        }
    }
    let mut timeout = timeout(fallback_wait);
    if let Some(wait) = opinion.wait_secs {
        timeout.after_secs = wait;
    }
    for item in items {
        let fallback = match item.answer_shape {
            AnswerShape::Confirmation => &opinion.confirmation,
            AnswerShape::Text { .. } => &opinion.text,
            AnswerShape::Choice { .. } => &opinion.choice,
        };
        if let Some(fallback) = fallback {
            timeout.item_fallbacks.insert(item.id.clone(), *fallback);
        }
    }
    if opinion.allow_request_overrides == Some(true)
        && let Some(requested) = requested
    {
        timeout.after_secs = requested.after_secs;
        timeout.item_fallbacks = requested.item_fallbacks.clone();
    }
    anyhow::ensure!(
        timeout.after_secs > 0 && timeout.after_secs <= MAX_WAIT_SECS,
        "invalid interaction wait"
    );
    if chain.iter().any(|d| d.authorization) {
        anyhow::ensure!(
            timeout
                .item_fallbacks
                .values()
                .all(|f| *f == Fallback::Expire),
            "permissions cannot have automatic answers"
        );
    }
    timeout.policy_revision =
        link_digest::sha256(&serde_json::to_vec(&(opinions, domain, &timeout))?);
    Ok(timeout)
}

#[cfg(test)]
mod tests;
