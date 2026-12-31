//! The grants a tool needs, as its owner reviews them at the terminal they
//! type in. Their yes or no there is the only answer, so nothing is asked
//! anywhere else.
use super::*;

/// What was reviewed, which a yes saves and nothing else.
pub(super) struct GrantsApproval {
    agent: String,
    expected: Sandbox,
    replacement: Sandbox,
}

impl GrantsApproval {
    pub fn new(agent: &str, expected: Sandbox, replacement: Sandbox) -> Self {
        Self {
            agent: agent.into(),
            expected,
            replacement,
        }
    }

    /// Saves what was reviewed, unless the file changed since.
    pub fn save(self) -> anyhow::Result<()> {
        sandbox_file::save_if(&self.agent, &self.expected, &self.replacement, || Ok(()))
    }
}

#[cfg(test)]
mod tests;
