//! A tool in an agent's sandbox file: put in, taken out, or there.
use super::*;

/// Whether `sandbox` lets its agent call `tool` here.
pub(super) fn has_tool(sandbox: &Sandbox, tool: &str) -> bool {
    sandbox
        .spec
        .covers(&tool_spec(tool), link_sandbox_contract::spec::Os::here())
        .unwrap_or(false)
}

/// `tool` put in agent `agent`'s sandbox file: whether it hadn't it.
pub(super) fn given(settings: &mut Settings, tool: &str) -> Result<bool, Report> {
    let agent = settings.name.clone();
    let change = |read| {
        let mut sandbox = sandbox_file::or_warn(&agent, read);
        if has_tool(&sandbox, tool) {
            return Ok((None, false));
        }
        sandbox.spec = sandbox.spec.join(&tool_spec(tool));
        Ok::<_, Report>((Some(sandbox), true))
    };
    Ok(settings.regrant(false, change)?.0)
}

/// `tool` taken out of agent `agent`'s sandbox file: whether it had it.
pub(super) fn taken(settings: &mut Settings, tool: &str) -> Result<bool, Report> {
    let agent = settings.name.clone();
    let change = |read| {
        let mut sandbox = sandbox_file::or_warn(&agent, read);
        if !has_tool(&sandbox, tool) {
            return Ok((None, false));
        }
        if let Some(why) = sandbox.spec.widened_by_taking(&tool_spec(tool))? {
            return Err(Report::error(sentence!(
                "{} is still allowed, since taking it away would widen.",
                Name::new("tool", tool)
            ))
            .why(Sentence::adopt(&why.to_string())));
        }
        sandbox.spec = sandbox.spec.without(&tool_spec(tool));
        Ok::<_, Report>((Some(sandbox), true))
    };
    Ok(settings.regrant(true, change)?.0)
}
