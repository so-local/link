//! Authenticated release assets, read through the owner's existing GitHub CLI login.

use anyhow::{bail, ensure};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Github {
    repository: String,
    path: String,
}

impl Github {
    pub(super) fn parse(rest: &str) -> Result<Self, String> {
        let parts: Vec<_> = rest.trim_end_matches('/').split('/').collect();
        let named = |name: &str| {
            !name.is_empty()
                && name != "."
                && name != ".."
                && !name.starts_with('-')
                && name
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
        };
        if parts.len() < 2
            || !named(parts[0])
            || !named(parts[1])
            || !parts[2..].iter().all(|p| super::source::part(p))
        {
            return Err("a GitHub release source is github://<owner>/<repository>".into());
        }
        Ok(Self {
            repository: format!("{}/{}", parts[0], parts[1]),
            path: parts[2..].join("/"),
        })
    }

    pub(super) fn join(&self, path: &str) -> Self {
        Self {
            repository: self.repository.clone(),
            path: match self.path.is_empty() {
                true => path.into(),
                false => format!("{}/{path}", self.path),
            },
        }
    }

    fn arguments(&self, name: &str) -> anyhow::Result<Vec<String>> {
        ensure!(super::source::part(name), "{name:?} isn't a release asset");
        let mut args: Vec<String> = [
            "release",
            "download",
            "--repo",
            &self.repository,
            "--pattern",
            name,
            "--output",
            "-",
        ]
        .map(String::from)
        .into();
        let parts: Vec<_> = self.path.split('/').collect();
        match parts.as_slice() {
            ["latest", "download"] => {}
            ["download", tag] if tag.starts_with('v') => args.push((*tag).into()),
            _ => bail!("{self} isn't a release folder: name a version or latest/download"),
        }
        Ok(args)
    }

    pub(super) async fn read(&self, name: &str, max: u64) -> anyhow::Result<Option<Vec<u8>>> {
        let args = self.arguments(name)?;
        tokio::task::spawn_blocking(move || {
            let mut command = link_secretive::process::command("gh");
            for name in ["GH_TOKEN", "GITHUB_TOKEN"] {
                if let Some(secret) = link_secretive::Secret::from_env(name) {
                    link_secretive::process::give(&mut command, name, &secret);
                }
            }
            command.args(args);
            super::source::read_output(command, max)
        })
        .await?
    }
}

impl std::fmt::Display for Github {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "github://{}", self.repository)?;
        if !self.path.is_empty() {
            write!(f, "/{}", self.path)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_version_reads_its_exact_asset_without_a_shell() {
        let source = Github::parse("example/builds")
            .unwrap()
            .join("download/v0.0.1-staging.1");
        let args = source.arguments("SHA256SUMS").unwrap();
        assert_eq!(
            args,
            [
                "release",
                "download",
                "--repo",
                "example/builds",
                "--pattern",
                "SHA256SUMS",
                "--output",
                "-",
                "v0.0.1-staging.1"
            ]
        );
        assert_eq!(
            source.to_string(),
            "github://example/builds/download/v0.0.1-staging.1"
        );
    }

    #[test]
    fn only_a_repository_and_safe_release_paths_are_read() {
        for refused in [
            "example",
            "/builds",
            "example/",
            "../builds",
            "-owner/builds",
            "example/builds/../other",
            "example/builds?token=value",
            "example/builds/download//v1",
        ] {
            assert!(Github::parse(refused).is_err(), "{refused}");
        }
        let source = Github::parse("example/builds").unwrap();
        assert!(source.arguments("VERSION").is_err());
        let latest = source.join("latest/download");
        assert!(
            !latest
                .arguments("VERSION")
                .unwrap()
                .iter()
                .any(|a| a.starts_with('v'))
        );
        assert!(latest.arguments("../secret").is_err());
    }
}
