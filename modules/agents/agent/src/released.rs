//! The agents Local Link makes, from their release: what
//! `lnk agent create <name> --from <agent>` starts from here. Each is an
//! archive, `link-<agent>.tar.gz`, in a release whose `SHA256SUMS` is
//! signed as Link's programs are, so it is checked as `lnk module add`
//! checks a module before anything of it is read. Where the release is,
//! and how its archives are named, is [`Released`]'s (`released.toml`).

use std::path::{Path, PathBuf};

use anyhow::Context;
use link_core::release::{Release, Source};
use serde::Deserialize;

/// Where the agents' release is, and how an agent's archive is named.
#[derive(Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Released {
    releases: String,
    prefix: String,
    suffix: String,
}

impl Released {
    /// `released.toml`, read once.
    pub fn get() -> &'static Released {
        static READ: std::sync::OnceLock<Released> = std::sync::OnceLock::new();
        READ.get_or_init(|| {
            toml::from_str(include_str!("released.toml")).expect("released.toml reads")
        })
    }

    /// The archive of agent `name` in a release: `link-vibe-coder.tar.gz`.
    pub fn asset(&self, name: &str) -> String {
        format!("{}{name}{}", self.prefix, self.suffix)
    }

    /// The agent an asset of a release holds, if it is an agent's archive.
    pub fn agent<'a>(&self, asset: &'a str) -> Option<&'a str> {
        asset
            .strip_prefix(&self.prefix)?
            .strip_suffix(&self.suffix)
            .filter(|name| agent_name(name))
    }

    /// The releases the agents are read from: those `LNK_RELEASES_URL` or
    /// this `lnk`'s bundle names, which hold them beside the programs,
    /// else the agents' own.
    fn source(&self) -> anyhow::Result<Source> {
        Ok(match Source::followed()? {
            Some(followed) => followed,
            None => Source::Web(
                self.releases
                    .parse()
                    .map_err(|e: String| anyhow::anyhow!(e))?,
            ),
        })
    }
}

/// Whether `name` is an agent's name as `--from` takes it.
fn agent_name(name: &str) -> bool {
    let mut chars = name.chars();
    chars.next().is_some_and(|c| c.is_ascii_lowercase())
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

/// The latest release of the agents, its signed checksum list verified.
pub struct Agents {
    release: Release,
}

impl Agents {
    /// The latest release, as this `lnk` trusts its signer.
    pub async fn latest() -> anyhow::Result<Self> {
        let released = Released::get();
        let at = link_core::release::base(&released.source()?, None)?;
        let release = Release::open(&at, &link_core::release::trusted_signers())
            .await
            .context("reading the release of Local Link's agents")?;
        Ok(Self { release })
    }

    /// The agents it holds, by name, in order.
    pub fn names(&self) -> Vec<String> {
        let released = Released::get();
        let mut names: Vec<String> = self
            .release
            .assets()
            .filter_map(|asset| released.agent(asset))
            .map(str::to_string)
            .collect();
        names.sort();
        names.dedup();
        names
    }

    /// Whether it holds agent `name`.
    pub fn has(&self, name: &str) -> bool {
        self.release.has(&Released::get().asset(name))
    }

    /// Agent `name`'s archive, its checksum the signed one, written into
    /// `dir`: the path written.
    pub async fn save(&self, name: &str, dir: &Path) -> anyhow::Result<PathBuf> {
        let asset = Released::get().asset(name);
        let bytes = self.release.get(&asset).await?;
        let path = dir.join(&asset);
        std::fs::write(&path, bytes).with_context(|| format!("writing {}", path.display()))?;
        Ok(path)
    }
}

/// How an archive brings agent `name`: as itself, as part of a team, or
/// not at all.
#[derive(Debug, PartialEq, Eq)]
pub enum Holds {
    /// The archive holds the agent `name`.
    Agent,
    /// The archive holds a team, and no agent named `name`: it is imported
    /// whole, with `lnk archive import`.
    Team,
    /// The archive holds neither.
    Neither,
}

/// What archive `archive` holds of agent `name`.
pub fn holds(archive: &Path, name: &str) -> anyhow::Result<Holds> {
    let manifest = link_archive::read_manifest(archive)?;
    let agent = format!("{}.{name}", crate::archives::KIND);
    Ok(if manifest.things.contains_key(&agent) {
        Holds::Agent
    } else if manifest.things.keys().any(|key| key.starts_with("team.")) {
        Holds::Team
    } else {
        Holds::Neither
    })
}

/// Imports agent `name` from `archive` under the name `to`.
pub fn import(archive: &Path, name: &str, to: &str) -> anyhow::Result<link_archive::ImportedThing> {
    let roots = link_archive::Roots::here()?;
    crate::first_agent::import(archive, &roots, name, Some(to))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `released.toml` reads, and names each agent's archive as the
    /// release packs it: `link-<agent>.tar.gz`, one per folder of the
    /// agents' archives.
    #[test]
    fn released_names_each_archive_as_the_release_packs_it() {
        let released = Released::get();
        assert_eq!(released.asset("vibe-coder"), "link-vibe-coder.tar.gz");
        assert_eq!(released.agent("link-vibe-coder.tar.gz"), Some("vibe-coder"));
        assert_eq!(
            released.agent("link-executive-suite.tar.gz"),
            Some("executive-suite")
        );
        assert_eq!(released.agent("SHA256SUMS"), None);
        assert_eq!(
            released.agent("lnk-core-x86_64-unknown-linux-musl.tar.gz"),
            None
        );
        assert_eq!(released.agent("link-Vibe Coder.tar.gz"), None);
    }

    /// A team's archive is told apart from an agent's, so `--from` names
    /// the command that imports a team whole.
    #[test]
    fn holds_tells_an_agent_from_a_team() {
        let dir = link_test_kit::TempDir::new("released");
        let agents = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../agents/readymade");
        let pack = |folder: &str| {
            let archive = dir.path().join(format!("{folder}.tar.gz"));
            link_archive::pack(&agents.join(folder), &archive).unwrap();
            archive
        };
        let coder = pack("vibe-coder");
        assert_eq!(holds(&coder, "vibe-coder").unwrap(), Holds::Agent);
        assert_eq!(holds(&coder, "writer").unwrap(), Holds::Neither);
        let suite = pack("executive-suite");
        assert_eq!(holds(&suite, "executive-suite").unwrap(), Holds::Team);
    }

    /// `--from` takes the pattern `actions.toml` declares, and the names
    /// the release's archives carry are exactly those it accepts: every
    /// folder of the readymade agents makes an asset that reads back as
    /// its own name, and a name the pattern refuses never reads as one.
    #[test]
    fn from_takes_only_the_pattern_actions_toml_declares() {
        let actions: toml::Table = include_str!("../actions.toml").parse().unwrap();
        let from = &actions["actions"]["agent.agent.create"]["args"]["from"];
        assert_eq!(
            from["pattern"].as_str(),
            Some("^([a-z][a-z0-9-]*|transfer:[0-9a-f]{32})$")
        );
        let agents = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../agents/readymade");
        let released = Released::get();
        let mut folders = 0;
        for entry in std::fs::read_dir(agents).unwrap() {
            let entry = entry.unwrap();
            if !entry.file_type().unwrap().is_dir() {
                continue;
            }
            let name = entry.file_name().into_string().unwrap();
            assert!(agent_name(&name), "{name}");
            assert_eq!(released.agent(&released.asset(&name)), Some(name.as_str()));
            folders += 1;
        }
        assert!(folders >= 10, "{folders} readymade agents");
        for refused in [
            "",
            "Vibe-Coder",
            "vibe coder",
            "1coder",
            "-coder",
            "coder_x",
            "coder/x",
            "coder.x",
        ] {
            assert!(!agent_name(refused), "{refused:?}");
            assert_eq!(
                released.agent(&released.asset(refused)),
                None,
                "{refused:?}"
            );
        }
    }
}
