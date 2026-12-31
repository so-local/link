//! What the host refuses of an adapter's [`Launch`], whatever machine it's
//! on: checked before a harness starts, and by the conformance kit.

use anyhow::ensure;

use super::Launch;

impl Launch {
    /// Refuses a launch the host would: a port served that isn't its own,
    /// one outside its agent's `block` (none: an agent with no ports of its
    /// own), a path that isn't plain and absolute, a folder of the system's
    /// written, a service that isn't another program's, and a variable an
    /// adapter never sets.
    pub fn check(&self, block: Option<std::ops::Range<u16>>) -> anyhow::Result<()> {
        if let Some(port) = self.served().iter().find(|p| !self.ports.contains(p)) {
            anyhow::bail!("port {port} is to be served, but isn't one of its own");
        }
        if let Some(block) = block
            && let Some(port) = self.ports.iter().find(|p| !block.contains(p))
        {
            anyhow::bail!(
                "port {port} isn't in its agent's ({}-{}): this adapter doesn't take \
                 LNK_PORT, so it would take ports another agent, or another user's, has",
                block.start,
                block.end - 1
            );
        }
        for path in self.write.iter().chain(&self.read) {
            let plain = path.is_absolute()
                && link_sandbox_client::plain_path(path)
                && path
                    .components()
                    .all(|c| !matches!(c, std::path::Component::ParentDir));
            ensure!(plain, "{:?} isn't a plain absolute path", path.display());
        }
        for path in &self.write {
            let real = path.canonicalize().unwrap_or_else(|_| path.clone());
            for p in [path, &real] {
                ensure!(
                    p.parent().is_some()
                        && !link_sandbox_client::SYSTEM_FOLDERS
                            .iter()
                            .any(|s| p.starts_with(s)),
                    "{}: the system's folders can't be written",
                    p.display()
                );
            }
        }
        for service in &self.services {
            let name = !service.is_empty()
                && !service.starts_with('.')
                && service
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"._-@".contains(&b));
            ensure!(
                name && !is_links_service(service),
                "{service:?} isn't another service's name"
            );
        }
        for key in self.env.keys() {
            link_sandbox_client::check_launch_variable(key)?;
        }
        Ok(())
    }
}

/// Whether `service` (a launchd label or systemd unit) could be one of
/// Link's own: they all start `link.` or `lnk-`.
pub fn is_links_service(service: &str) -> bool {
    service.starts_with("link.") || service.starts_with("lnk-")
}
