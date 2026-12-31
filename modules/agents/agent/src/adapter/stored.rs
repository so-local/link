//! The keys a harness keeps in a store of its own, behind the adapter
//! boundary: what `lnk agent migrate` makes Link's beside a `.env`'s.
use super::*;
use link_harness_contract::harness::traces::Stored;

/// What a harness's own store keeps, and where its settings send keys.
pub type Kept = (
    Vec<(String, link_secretive::Secret)>,
    Vec<link_harness_contract::harness::traces::Sent>,
);

impl Adapter {
    /// The variables a store of its own keeps in an install's home `home`
    /// (`secrets`, for an adapter whose contract says `stored`), each by
    /// name; none for one that keeps none.
    pub fn stored(&self, home: &Path) -> anyhow::Result<Kept> {
        let stored = self.kept_in(home)?;
        let variables = stored.variables.into_iter().map(|v| (v.name, v.value));
        Ok((variables.collect(), stored.sent))
    }

    /// Each file of its settings in an install's home `home` it can't read.
    pub fn unread(&self, home: &Path) -> anyhow::Result<Vec<PathBuf>> {
        Ok(self.kept_in(home)?.unread)
    }

    fn kept_in(&self, home: &Path) -> anyhow::Result<Stored> {
        if !self.contract()?.stored {
            return Ok(Stored::default());
        }
        let out = link_secretive::process::command(&self.program)
            .arg("secrets")
            .arg(home)
            .stdin(Stdio::null())
            .output()
            .within(format!("running {}", self.program.display()))?;
        anyhow::ensure!(
            out.status.success(),
            "{} couldn't name the secrets its store keeps in {} ({}): {}",
            self.program.display(),
            home.display(),
            out.status,
            link_format::said(&out.stderr)
        );
        Ok(serde_json::from_slice(&out.stdout)?)
    }
}
