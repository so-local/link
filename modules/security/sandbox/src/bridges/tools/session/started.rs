//! What a session's server was started as, and that its input is gone.

use crate::bridges::tools::Tool;
use link_secretive::Duplicate;
use std::collections::BTreeMap;

/// A tool's server whose input is gone: what was sent was never
/// delivered, and the session is ended.
#[derive(Debug)]
pub(in crate::bridges::tools) struct InputGone {
    pub(in crate::bridges::tools) tool: String,
    pub(in crate::bridges::tools) why: String,
}

impl std::fmt::Display for InputGone {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "tool {} ended: {}", self.tool, self.why)
    }
}

impl std::error::Error for InputGone {}

/// A tool's command, folder and environment: what its process runs as.
#[derive(PartialEq)]
pub(in crate::bridges::tools) struct Started {
    pub(super) argv: Vec<String>,
    pub(super) env: BTreeMap<String, link_secretive::Secret>,
    pub(super) shared: bool,
}

impl Started {
    pub(in crate::bridges::tools) fn of(tool: &Tool) -> Self {
        Self {
            argv: tool.argv.clone(),
            env: tool.env.duplicate(),
            shared: tool.shared,
        }
    }
}
