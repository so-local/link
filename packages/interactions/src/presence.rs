//! Live owner routes, separate from question decisions. Kernel locks expire on exit.
use crate::constants::MAX_TEXT_BYTES;
use std::path::{Path, PathBuf};

pub struct Presence {
    path: PathBuf,
    _held: std::fs::File,
}
impl Drop for Presence {
    fn drop(&mut self) {
        link_format::aside_unless_missing(&self.path, std::fs::remove_file(&self.path));
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    key: String,
    route: Option<String>,
}

/// Where the owner can be asked, as files in the approvals folder.
#[derive(Clone, Debug)]
pub struct Presences {
    approvals: PathBuf,
}

impl Presences {
    /// Those in the approvals folder `approvals`.
    pub fn at(approvals: impl Into<PathBuf>) -> Self {
        Self {
            approvals: approvals.into(),
        }
    }

    /// Those on this machine.
    pub fn machine() -> anyhow::Result<Self> {
        Ok(Self::at(link_files::layout::Hidden::Approvals.try_path()?))
    }

    /// The approvals folder they're in.
    pub fn approvals(&self) -> &Path {
        &self.approvals
    }

    /// Says that the owner of `key` can be asked, on `route`, for as long
    /// as it's held.
    pub fn presence(&self, key: &str, route: Option<&str>) -> anyhow::Result<Presence> {
        link_files::create_private_dir(&self.approvals)?;
        let dir = self.approvals.join("presence");
        link_files::create_private_dir(&dir)?;
        let path = dir.join(link_files::random_token()?);
        let held = link_files::lock_file(&path)?;
        let bytes = serde_json::to_vec(&Entry {
            key: key.into(),
            route: route.map(str::to_string),
        })?;
        std::io::Write::write_all(&mut &held, &bytes)?;
        Ok(Presence { path, _held: held })
    }

    /// The routes on which the owner of `key` can be asked now.
    pub fn active_routes(&self, key: &str) -> anyhow::Result<Vec<String>> {
        let dir = self.approvals.join("presence");
        let entries = match std::fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(e.into()),
        };
        let folder = link_files::nofollow::Dir::open(&dir)?;
        let mut routes = Vec::new();
        for entry in entries {
            let entry = entry?;
            let file = folder.open_file(&entry.file_name(), libc::O_RDONLY, 0)?;
            match file.try_lock() {
                Err(std::fs::TryLockError::WouldBlock) => {
                    let bytes = folder.read(&entry.file_name(), MAX_TEXT_BYTES as u64)?;
                    let entry: Entry = serde_json::from_slice(&bytes)?;
                    if entry.key == key {
                        routes.push(entry.route.unwrap_or_default());
                    }
                }
                Ok(()) => {
                    folder.remove_file(&entry.file_name())?;
                }
                Err(e) => return Err(e.into()),
            }
        }
        routes.sort();
        routes.dedup();
        Ok(routes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_route_is_active_only_while_its_presence_is_held() {
        let dir = link_test_kit::TempDir::new("presence");
        let presences = Presences::at(dir.join("approvals"));
        assert!(presences.active_routes("turn:main").unwrap().is_empty());
        let held = presences.presence("turn:main", Some("chat:1")).unwrap();
        assert_eq!(presences.active_routes("turn:main").unwrap(), ["chat:1"]);
        assert!(presences.active_routes("turn:other").unwrap().is_empty());
        drop(held);
        assert!(presences.active_routes("turn:main").unwrap().is_empty());
    }
}
