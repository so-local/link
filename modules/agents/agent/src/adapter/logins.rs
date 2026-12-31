//! Which providers a harness could reach with a login of its own, behind
//! the adapter boundary: what Link's proxy never judges.
use super::*;
use link_harness_contract::harness::logins::Logins;

impl Adapter {
    /// The providers the harness keeps a login of its own for in its home
    /// `home` (`logins`), or none where its adapter doesn't answer that,
    /// which says nothing of whether it keeps one.
    pub fn logins(&self, home: &Path) -> anyhow::Result<Option<Logins>> {
        if !self.contract()?.logins {
            return Ok(None);
        }
        let out = link_secretive::process::command(&self.program)
            .arg("logins")
            .arg(home)
            .stdin(Stdio::null())
            .output()
            .within(format!("running {}", self.program.display()))?;
        anyhow::ensure!(
            out.status.success(),
            "lnk-{} logins failed ({}): {}",
            self.name,
            out.status,
            link_format::said(&out.stderr)
        );
        Ok(Some(
            Logins::read(&out.stdout).within(format!("reading lnk-{} logins", self.name))?,
        ))
    }
}
