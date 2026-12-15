//! Homebrew's own links ([`Homebrew`]), which a grant follows though a
//! non-root user owns them ([`crate::resolve_grant`]): Homebrew's prefix
//! belongs to whoever installed it, so `/opt/homebrew/bin/python3`, a
//! link into its Cellar, is theirs, not root's. A link is Homebrew's when
//! it lies inside a prefix Homebrew manages, its owner installed Homebrew
//! there, and it leads into that same prefix's Cellar or `opt`.

use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use serde::Deserialize;

/// `homebrew.toml`, as read: Homebrew's prefixes, and the folders inside
/// each its links lead into.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Homebrew {
    /// The folders inside a prefix its links may lead into.
    pub targets: Vec<PathBuf>,
    pub prefixes: Vec<Prefix>,
}

/// One place Homebrew installs to.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Prefix {
    /// Where Homebrew links its programs (`bin`, `opt`) and keeps them.
    pub path: PathBuf,
    /// Homebrew's own library: there only where Homebrew manages the
    /// prefix, and owned by the user who installed it.
    pub library: PathBuf,
}

impl Homebrew {
    /// `homebrew.toml`, read once.
    pub fn here() -> &'static Self {
        static READ: std::sync::OnceLock<Homebrew> = std::sync::OnceLock::new();
        READ.get_or_init(|| {
            toml::from_str(include_str!("homebrew.toml")).expect("homebrew.toml reads")
        })
    }

    /// Where `link`, owned by `owner`, really leads, when it's Homebrew's
    /// own: inside a prefix Homebrew manages, owned by the user who
    /// installed Homebrew there, and leading into that prefix's
    /// [`Homebrew::targets`]. None for any other link.
    pub fn followed(&self, link: &Path, owner: u32) -> Option<PathBuf> {
        let prefix = self
            .prefixes
            .iter()
            .find(|prefix| link.starts_with(&prefix.path))?;
        let library = std::fs::symlink_metadata(&prefix.library).ok()?;
        if !library.is_dir() || library.uid() != owner {
            return None;
        }
        let real = link.canonicalize().ok()?;
        let root = prefix.path.canonicalize().ok()?;
        self.targets
            .iter()
            .any(|target| real.starts_with(root.join(target)))
            .then_some(real)
    }
}

#[cfg(test)]
mod tests {
    use super::Homebrew;

    #[test]
    fn homebrew_toml_reads() {
        let homebrew = Homebrew::here();
        assert!(!homebrew.prefixes.is_empty());
        assert!(homebrew.prefixes.iter().all(|p| p.path.is_absolute()
            && p.library.is_absolute()
            && p.library.starts_with(&p.path)));
        assert!(homebrew.targets.iter().all(|t| t.is_relative()));
    }
}
