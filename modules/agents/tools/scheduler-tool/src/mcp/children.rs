//! A message to a subagent (`message`), by its task's ID: each
//! refusal says what to do instead, as a model reads it.

use super::*;

pub(super) fn message(
    tool: &Tool,
    made: &Made,
    args: &Value,
    id: &str,
    hops: u32,
) -> anyhow::Result<Job> {
    let target = args["id"].as_str().with_context(|| {
        format!("Not sent: 'id' is a subagent's task ID, as {LIST_CALL} gives it.")
    })?;
    let child = mine(&tool.store, made)?
        .into_iter()
        .find(|job| job.kind == Kind::Task && job.id == target)
        .with_context(|| {
            format!(
                "Not sent: {} isn't a subagent of this conversation's. {LIST_CALL} shows them: \
                 message one of those, or start a new one.",
                link_format::clean(target)
            )
        })?;
    ensure!(
        !matches!(
            child.outcome.as_ref().map(|ended| &ended.how),
            Some(crate::How::Cancelled { .. })
        ),
        "Not sent: subagent {target} was cancelled. Start a new one instead."
    );
    Ok(Job {
        number: made.number,
        owners: made.owners(),
        made: made.call(id),
        firing: None,
        occurrence: None,
        portable: None,
        id: id.into(),
        kind: Kind::ChildMessage,
        thread: child.thread,
        text: super::making::message(args, "message")?,
        answer: AnswerTo::Nowhere,
        due: now(),
        cron: None,
        zone: None,
        untimed: false,
        origin: None,
        hops,
        created: now(),
        tries: 0,
        tools: None,
        standing: made.standing()?,
        model: None,
        to: None,
        parent: super::making::coordinator(&tool.store, made),
        after: Vec::new(),
        description: None,
        outcome: None,
        failed: None,
        delayed: None,
    })
}
