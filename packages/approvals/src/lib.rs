//! Authorization rules: what a question to allow something must hold, and
//! what an answer allows.

use anyhow::ensure;
use link_interactions_contract::{approval::*, *};

pub fn review_digest(review: &PermissionReview) -> anyhow::Result<String> {
    Ok(link_digest::sha256(&serde_json::to_vec(review)?))
}

pub fn validate(question: &QuestionSet) -> anyhow::Result<()> {
    let Effect::Authorize(operation) = &question.effect else {
        ensure!(
            question.review.is_none(),
            "information questions have no permission review"
        );
        return Ok(());
    };
    ensure!(
        operation.source == question.requester.source,
        "wrong operation source"
    );
    ensure!(
        operation.schema == crate::constants::OPERATION_SCHEMA,
        "unsupported operation schema"
    );
    ensure!(
        operation.payload_digest.len() == crate::constants::DIGEST_LENGTH
            && operation
                .payload_digest
                .bytes()
                .all(|b| b.is_ascii_hexdigit()),
        "invalid payload digest"
    );
    ensure!(
        question.questions.len() == 1
            && matches!(
                question.questions[0].answer_shape,
                AnswerShape::Confirmation
            ),
        "permissions require one confirmation"
    );
    ensure!(
        question
            .timeout
            .item_fallbacks
            .values()
            .all(|f| *f == Fallback::Expire),
        "permissions cannot have automatic answers"
    );
    ensure!(
        question
            .questions
            .iter()
            .all(|q| q.default_answer.is_none()),
        "permissions cannot have defaults"
    );
    let review = question
        .review
        .as_ref()
        .ok_or_else(|| anyhow::anyhow!("missing full review"))?;
    ensure!(
        !review.capability.trim().is_empty()
            && !review.lifetime.trim().is_empty()
            && !review.exact_operation.trim().is_empty()
            && !review.targets.is_empty()
            && review.targets.iter().all(|t| !t.trim().is_empty()),
        "incomplete permission review"
    );
    ensure!(
        review_digest(review)? == operation.review_digest,
        "changed permission review"
    );
    Ok(())
}

/// What `response` allows of `question`. Only a plain yes allows it and
/// only a no refuses it: a yes with a condition, or words with neither,
/// has to be asked about again.
pub fn decision(question: &QuestionSet, response: &ResponseValue) -> EffectState {
    if matches!(question.effect, Effect::ReplyOnly) {
        return EffectState::None;
    }
    let ResponseValue::Submit(submission) = response else {
        return EffectState::Denied;
    };
    let mut said = submission
        .answers
        .values()
        .filter_map(|answer| match answer {
            ItemAnswer::Confirmation { yes } => Some(*yes),
            _ => None,
        });
    match said.next() {
        Some(true) => {}
        Some(false) => return EffectState::Denied,
        None => return EffectState::RequiresClarification,
    }
    if submission
        .comment
        .as_ref()
        .is_some_and(|s| !s.trim().is_empty())
    {
        return EffectState::RequiresClarification;
    }
    EffectState::Authorized
}

mod constants;
/// The operation schema a bound operation names, which [`validate`]
/// reads.
pub use constants::OPERATION_SCHEMA;

#[cfg(test)]
link_test_kit::program!(unit);
