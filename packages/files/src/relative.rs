//! A path relative to the folder it's in, the only kind of path Link
//! stores: a stored path never names where a folder is, so the folder
//! can move, be copied or migrated and every path in it still holds. A
//! bare absolute path, or one that climbs out (`..`), is refused when
//! read.

use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// A path relative to its folder: never absolute, never out of it.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Relative(String);

impl Relative {
    /// `text` as a relative path, or why it isn't one.
    pub fn new(text: &str) -> anyhow::Result<Self> {
        let path = Path::new(text);
        anyhow::ensure!(!text.is_empty(), "a stored path can't be empty");
        anyhow::ensure!(
            !path.is_absolute(),
            "{text} is an absolute path: Link stores a path relative to its folder"
        );
        let mut parts = Vec::new();
        for component in path.components() {
            match component {
                Component::Normal(part) => parts.push(
                    part.to_str()
                        .ok_or_else(|| anyhow::anyhow!("{text} isn't UTF-8"))?,
                ),
                Component::CurDir => {}
                _ => anyhow::bail!("{text} leaves its folder: Link stores a path inside it"),
            }
        }
        anyhow::ensure!(!parts.is_empty(), "{text} names no path in its folder");
        Ok(Self(parts.join("/")))
    }

    /// `path`, inside folder `base`, as a path relative to it; None when
    /// it isn't inside.
    pub fn within(base: &Path, path: &Path) -> Option<Self> {
        let rest = path.strip_prefix(base).ok()?;
        Self::new(rest.to_str()?).ok()
    }

    /// Where it is in folder `base`.
    pub fn under(&self, base: &Path) -> PathBuf {
        base.join(&self.0)
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for Relative {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl Serialize for Relative {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for Relative {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        Relative::new(&text).map_err(serde::de::Error::custom)
    }
}

/// A path a person picked, stored as Link stores paths: relative to the
/// Link folder when it's inside it (`Agents/main/home`), so it holds when
/// that folder moves; `~/...` when it's elsewhere in the home folder, so
/// it holds when the home folder's path changes (another machine, another
/// user); absolute only when it's outside both, where no folder of Link's
/// or the person's holds it. An absolute one into either, as a file
/// written by hand holds, is read as it is and written relative the next
/// time. For `#[serde(with = "...")]` on an `Option<PathBuf>`.
pub mod in_link {
    use std::path::{Path, PathBuf};

    use serde::{Deserialize, Deserializer, Serializer};

    /// The folders a stored path is relative to: the home folder and the
    /// Link folder in it.
    pub struct Bases {
        pub home: PathBuf,
        pub link: PathBuf,
    }

    impl Bases {
        /// This user's, as this machine's map places the Link folder.
        pub fn here() -> anyhow::Result<Bases> {
            Ok(Bases {
                home: crate::try_home_dir()?,
                link: crate::try_link_dir()?,
            })
        }
    }

    pub fn serialize<S: Serializer>(
        path: &Option<PathBuf>,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        match path {
            None => serializer.serialize_none(),
            Some(path) => {
                let bases = Bases::here().map_err(serde::ser::Error::custom)?;
                serializer.serialize_str(&to_text(path, &bases))
            }
        }
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Option<PathBuf>, D::Error> {
        Option::<String>::deserialize(deserializer)?
            .map(|text| {
                Bases::here()
                    .and_then(|bases| from_text(&text, &bases))
                    .map_err(serde::de::Error::custom)
            })
            .transpose()
    }

    /// `path` as it's stored, for `bases`.
    pub fn to_text(path: &Path, bases: &Bases) -> String {
        if let Some(inside) = super::Relative::within(&bases.link, path) {
            return inside.as_str().to_string();
        }
        match path.strip_prefix(&bases.home) {
            Ok(rest) if rest.as_os_str().is_empty() => "~".into(),
            Ok(rest) => format!("~/{}", rest.display()),
            Err(_) => path.display().to_string(),
        }
    }

    /// The path `text` stores, for `bases`.
    pub fn from_text(text: &str, bases: &Bases) -> anyhow::Result<PathBuf> {
        if text == "~" {
            return Ok(bases.home.clone());
        }
        if let Some(rest) = text.strip_prefix("~/") {
            return Ok(super::Relative::new(rest)?.under(&bases.home));
        }
        let path = PathBuf::from(text);
        match path.is_absolute() {
            true => Ok(path),
            false => Ok(super::Relative::new(text)?.under(&bases.link)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_paths_inside_their_folder_are_relative() {
        for good in ["Link", "Documents/Link", "./a/b", "a//b"] {
            assert!(Relative::new(good).is_ok(), "{good}");
        }
        assert_eq!(Relative::new("./a//b").unwrap().as_str(), "a/b");
        for bad in ["", "/home/me/Link", "../Link", "a/../../b", "."] {
            assert!(Relative::new(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_picked_path_is_stored_relative_to_the_link_folder_or_home() {
        let bases = |home: &str, link: &str| in_link::Bases {
            home: home.into(),
            link: link.into(),
        };
        let me = bases("/home/me", "/home/me/Link");
        for (path, text) in [
            ("/home/me/Link/Agents/main/home", "Agents/main/home"),
            ("/home/me/Documents/x", "~/Documents/x"),
            ("/home/me", "~"),
            ("/srv/repo", "/srv/repo"),
        ] {
            assert_eq!(in_link::to_text(Path::new(path), &me), text);
            assert_eq!(in_link::from_text(text, &me).unwrap(), Path::new(path));
        }
        // The Link folder moved, or another user's: each path into it
        // follows it, and one elsewhere in the home folder follows that.
        let moved = bases("/home/you", "/home/you/Documents/Link");
        assert_eq!(
            in_link::from_text("Agents/main/home", &moved).unwrap(),
            Path::new("/home/you/Documents/Link/Agents/main/home")
        );
        assert_eq!(
            in_link::from_text("~/x", &moved).unwrap(),
            Path::new("/home/you/x")
        );
        // Written by hand: read, and written as Link writes it.
        for (by_hand, text) in [
            ("/home/me/Documents", "~/Documents"),
            ("/home/me/Link/Drive", "Drive"),
        ] {
            let read = in_link::from_text(by_hand, &me).unwrap();
            assert_eq!(in_link::to_text(&read, &me), text);
        }
        for bad in ["~/../etc", "../etc", "Agents/../../etc"] {
            assert!(in_link::from_text(bad, &me).is_err(), "{bad}");
        }
    }

    #[test]
    fn an_absolute_path_is_refused_when_read() {
        #[derive(Deserialize)]
        struct Stored {
            #[expect(
                dead_code,
                reason = "only deserialized, to show an absolute path is refused"
            )]
            place: Relative,
        }
        let error = toml::from_str::<Stored>("place = \"/home/me/Link\"")
            .err()
            .unwrap();
        assert!(error.to_string().contains("absolute"), "{error}");
        assert!(toml::from_str::<Stored>("place = \"Documents/Link\"").is_ok());
    }

    #[test]
    fn a_path_inside_a_folder_is_stored_relative_to_it() {
        let home = Path::new("/home/me");
        let place = Relative::within(home, Path::new("/home/me/Documents/Link")).unwrap();
        assert_eq!(place.as_str(), "Documents/Link");
        assert_eq!(
            place.under(Path::new("/home/you")),
            Path::new("/home/you/Documents/Link")
        );
        assert!(Relative::within(home, Path::new("/srv/Link")).is_none());
        assert!(Relative::within(home, home).is_none());
    }
}
