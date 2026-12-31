//! The harness's own install outside Link, for `lnk agent migrate --to`,
//! behind the adapter boundary.
use super::*;
use link_harness_contract::harness::traces::NativeInstall;

impl Adapter {
    /// What the harness's own program and service for home `home` outside
    /// Link would be, its profile or agent `profile` when the home holds
    /// several, and why it can't install them (`native --check`, for an
    /// adapter whose contract says so). Changes nothing, and reads nothing
    /// in the home.
    pub fn native_check(
        &self,
        home: &Path,
        profile: Option<&str>,
    ) -> anyhow::Result<NativeInstall> {
        let mut command = link_secretive::process::command(&self.program);
        command.arg("native").arg(home).arg("--check");
        if let Some(profile) = profile {
            command.args(["--profile", profile]);
        }
        let out = command
            .stdin(Stdio::null())
            .output()
            .within(format!("running {}", self.program.display()))?;
        anyhow::ensure!(
            out.status.success(),
            "{} couldn't say what it installs for {} ({})",
            self.program.display(),
            home.display(),
            crate::answered::why_failed(&out)
        );
        Ok(serde_json::from_slice(&out.stdout)?)
    }

    /// The harness's own program and service installed for home `home`
    /// outside Link, its profile or agent `profile` when the home holds
    /// several, reaching `model` with its key (`native`). Its installer
    /// writes to this terminal.
    pub fn native_install(
        &self,
        home: &Path,
        profile: Option<&str>,
        model: Option<&link_harness_contract::harness::Model>,
    ) -> anyhow::Result<()> {
        let mut command = link_secretive::process::command(&self.program);
        command.arg("native").arg(home);
        if let Some(profile) = profile {
            command.args(["--profile", profile]);
        }
        // Ended with this process: left behind, it would turn the service on
        // beside whatever starts the agent next.
        let mut child = link_secretive::process::ends_with_parent(&mut command, libc::SIGTERM)
            .stdin(Stdio::piped())
            .spawn()
            .within(format!("running {}", self.program.display()))?;
        // The model it reaches, with its key, on stdin: never an argument.
        hand(&mut child, &serde_json::to_vec(&model)?)?;
        let status = child.wait()?;
        anyhow::ensure!(
            status.success(),
            "{} couldn't install its own program for {} ({status})",
            self.program.display(),
            home.display()
        );
        Ok(())
    }
}
