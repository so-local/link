//! The features Claude Code honors ([`link_harness_contract::harness::features`]): its
//! persona from the agent's spec, in its `CLAUDE.md`; its own repository
//! instructions, skills and tools; and the groups and streaming of the
//! connections Link carries to its endpoint, and the schedules Link's
//! scheduler fires into it, as the agent's spec says.

use link_harness_contract::harness::features::{Feature, Honor, Honors};

/// What its contract says it honors.
pub fn honors() -> Honors {
    use Feature::*;
    let native = [
        RepoInstructions,
        Skills,
        Subagents,
        Shell,
        FileRead,
        FileEdit,
        CodeSearch,
        Diffs,
    ];
    let native = native.into_iter().map(|feature| (feature, Honor::Native));
    // Its schedules are Link's scheduler's, fired into it as a prompt
    // from them.
    let carried = [Persona, Groups, Streaming, Schedules, Proactive]
        .into_iter()
        .map(|f| (f, Honor::Spec));
    native.chain(carried).collect()
}
