//! The keys a harness keeps in a store of its own, behind the adapter
//! boundary: what `lnk agent migrate` makes Link's beside a `.env`'s.
use super::*;

impl Adapter {
    /// The variables a store of its own keeps in an install's home `home`
    /// (`secrets`, for an adapter whose contract says `stored`), each by
    /// name; none for one that keeps none.
    pub fn stored(&self, home: &Path) -> anyhow::Result<Vec<(String, link_secretive::Secret)>> {
        if !self.contract()?.stored {
            return Ok(Vec::new());
        }
        let out = link_secretive::process::command(&self.program)
            .arg("secrets")
            .arg(home)
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
            .within(format!("running {}", self.program.display()))?;
        anyhow::ensure!(
            out.status.success(),
            "{} couldn't name the secrets its store keeps in {} ({})",
            self.program.display(),
            home.display(),
            out.status
        );
        let stored: link_harness_contract::harness::traces::Stored =
            serde_json::from_slice(&out.stdout)?;
        Ok(stored
            .variables
            .into_iter()
            .map(|v| (v.name, v.value))
            .collect())
    }
}
