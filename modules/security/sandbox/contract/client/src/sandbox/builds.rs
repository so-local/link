//! What a sandbox runs of the folders it writes.

use std::path::{Path, PathBuf};

use link_sandbox_contract::Programs;

use super::Confinement;

impl Confinement {
    /// Leaves out what it runs of a folder it no longer writes: its build
    /// folders there, and the variables and programs that name one.
    pub fn builds_written(&mut self) {
        let under = |path: &Path, folders: &[PathBuf]| folders.iter().any(|f| path.starts_with(f));
        let (kept, left): (Vec<PathBuf>, Vec<PathBuf>) = std::mem::take(&mut self.builds)
            .into_iter()
            .partition(|build| under(build, &self.write));
        self.builds = kept;
        self.variables
            .retain(|_, folder| under(folder, &self.builds));
        if let Programs::Only(programs) = &mut self.commands {
            programs.retain(|program| !left.contains(program));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_no_longer_written_takes_what_runs_there() {
        let mut sandbox: Confinement = serde_json::from_value(serde_json::json!({
            "name": "left", "write": ["/notes"], "read": [], "net": "closed",
            "commands": { "only": ["/usr/bin/cc", "/app/", "/notes"] },
            "builds": ["/app/", "/notes"],
            "variables": { "GOTMPDIR": "/app/.go-build/tmp" }
        }))
        .unwrap();
        sandbox.builds_written();
        assert_eq!(sandbox.builds, [PathBuf::from("/notes")]);
        assert!(sandbox.variables.is_empty());
        let runs = sandbox.commands.listed().unwrap();
        assert_eq!(runs, ["/usr/bin/cc", "/notes"].map(PathBuf::from));
    }
}
