//! bubblewrap, which makes the sandbox on Linux: found only in the places
//! `bubblewrap/places.toml` declares, never on `PATH`, and taken only from
//! a place no one but its owners could have put it.

use std::ffi::OsString;
use std::os::unix::fs::MetadataExt;
use std::path::{Component, Path, PathBuf};
use std::sync::{LazyLock, OnceLock};

/// Where Link's AppArmor profile for bubblewrap goes, which the sandbox adds
/// and `lnk uninstall` removes.
pub const APPARMOR_PROFILE: &str = "/etc/apparmor.d/lnk-bwrap";

/// One place bubblewrap may be, and who may own it.
#[derive(Debug, Clone, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Place {
    pub path: String,
    pub owners: Owners,
}

/// Who may own a place's program, each link to it and every folder on
/// its way.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Owners {
    /// Root alone: a system package manager's place.
    Root,
    /// Root or the user running Link: a package manager the user owns.
    RootOrYou,
}

impl Owners {
    /// The user IDs these are, where `you` runs Link.
    fn ids(self, you: u32) -> Vec<u32> {
        match self {
            Owners::Root => vec![0],
            Owners::RootOrYou => vec![0, you],
        }
    }
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Places {
    places: Vec<Place>,
}

/// The places, in the order they're looked in.
pub static PLACES: LazyLock<Vec<Place>> = LazyLock::new(|| {
    let places = toml::from_str::<Places>(include_str!("bubblewrap/places.toml"))
        .expect("the built-in places of bubblewrap")
        .places;
    assert!(
        places.iter().all(|p| Path::new(&p.path).is_absolute()),
        "every place of bubblewrap is absolute"
    );
    places
});

/// Why a place was passed over.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal {
    /// Nothing is there.
    Missing,
    /// `path`, on the way, is owned by user `owner`, none of the place's
    /// owners.
    Owner { path: PathBuf, owner: u32 },
    /// `path`, on the way, is written by others than its owner.
    Written { path: PathBuf },
    /// What's there isn't a program: a folder, a pipe, or a file no one
    /// may run.
    NotAProgram { path: PathBuf },
    /// Its links lead on too long, or in a circle.
    Links,
    /// It couldn't be read: the error's words.
    Unread { path: PathBuf, error: String },
}

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Refusal::Missing => write!(f, "isn't there"),
            Refusal::Owner { path, owner } => write!(
                f,
                "isn't trusted: {} is owned by user {owner}",
                path.display()
            ),
            Refusal::Written { path } => write!(
                f,
                "isn't trusted: others than its owner write {}",
                path.display()
            ),
            Refusal::NotAProgram { path } => write!(f, "{} isn't a program", path.display()),
            Refusal::Links => write!(f, "its links lead on too long"),
            Refusal::Unread { path, error } => {
                write!(f, "{} can't be read: {error}", path.display())
            }
        }
    }
}

/// No place held a bubblewrap it could take: each place looked in, with
/// why it was passed over.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Missing {
    pub looked: Vec<(String, Refusal)>,
}

impl std::fmt::Display for Missing {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "no bubblewrap Link trusts was found; it looked in ")?;
        for (n, (path, why)) in self.looked.iter().enumerate() {
            if n > 0 {
                write!(f, "; ")?;
            }
            write!(f, "{path}, which {why}")?;
        }
        Ok(())
    }
}

impl std::error::Error for Missing {}

/// bubblewrap, which makes the sandbox on Linux: the real path of the
/// first of [`PLACES`] whose program it can trust, never one found on
/// `PATH`, which another program may have put first. Every check of it
/// and every sandbox run the same one; once found, it's kept for this
/// process, and until then each call looks again, so one installed
/// meanwhile is found.
pub fn bubblewrap() -> Result<&'static str, Missing> {
    static FOUND: OnceLock<String> = OnceLock::new();
    if let Some(found) = FOUND.get() {
        return Ok(found);
    }
    // SAFETY: geteuid has no failure and touches no memory.
    let you = unsafe { libc::geteuid() };
    let found = search(&PLACES, |owners| owners.ids(you))?;
    Ok(FOUND.get_or_init(|| found))
}

/// The real path of the first of `places` that [`trusted_program`]
/// takes, with `ids` the user IDs of each kind of owners.
pub fn search(places: &[Place], ids: impl Fn(Owners) -> Vec<u32>) -> Result<String, Missing> {
    let mut looked = Vec::new();
    for place in places {
        match trusted_program(Path::new(&place.path), &ids(place.owners)) {
            Ok(real) => match real.into_os_string().into_string() {
                Ok(real) => return Ok(real),
                Err(real) => looked.push((
                    place.path.clone(),
                    Refusal::NotAProgram {
                        path: PathBuf::from(real),
                    },
                )),
            },
            Err(why) => looked.push((place.path.clone(), why)),
        }
    }
    Err(Missing { looked })
}

/// How many links one path may pass through, as the kernel allows.
const MAX_LINKS: usize = 40;

/// The real path of the program at `path`, an absolute path, walked one
/// name at a time from `/`: refused unless every folder it passes
/// through, each link on the way and the program itself are owned by one
/// of `owners` and written by no one else, a folder others write passing
/// only with its sticky bit (so no one can rename or remove another's
/// entry in it). So no one but `owners` could have put what it runs
/// there, or turned a link on the way elsewhere.
pub fn trusted_program(path: &Path, owners: &[u32]) -> Result<PathBuf, Refusal> {
    let mut pending: Vec<OsString> = Vec::new();
    push_components(&mut pending, path);
    let mut real = PathBuf::from("/");
    folder(&real, owners)?;
    let mut links = 0;
    while let Some(name) = pending.pop() {
        if name == ".." {
            real.pop();
            continue;
        }
        let next = real.join(&name);
        let meta = match std::fs::symlink_metadata(&next) {
            Ok(meta) => meta,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Err(Refusal::Missing);
            }
            Err(error) => {
                return Err(Refusal::Unread {
                    path: next,
                    error: error.to_string(),
                });
            }
        };
        owned(&next, &meta, owners)?;
        if meta.file_type().is_symlink() {
            links += 1;
            if links > MAX_LINKS {
                return Err(Refusal::Links);
            }
            let target = std::fs::read_link(&next).map_err(|error| Refusal::Unread {
                path: next.clone(),
                error: error.to_string(),
            })?;
            if target.is_absolute() {
                real = PathBuf::from("/");
            }
            push_components(&mut pending, &target);
        } else if meta.is_dir() {
            folder(&next, owners)?;
            real = next;
        } else if pending.is_empty() && meta.is_file() {
            if meta.mode() & 0o022 != 0 {
                return Err(Refusal::Written { path: next });
            }
            if meta.mode() & 0o111 == 0 {
                return Err(Refusal::NotAProgram { path: next });
            }
            return Ok(next);
        } else {
            return Err(Refusal::NotAProgram { path: next });
        }
    }
    Err(Refusal::NotAProgram { path: real })
}

/// `path`'s names, pushed so the first is popped first.
fn push_components(pending: &mut Vec<OsString>, path: &Path) {
    let names: Vec<OsString> = path
        .components()
        .filter_map(|c| match c {
            Component::Normal(name) => Some(name.to_os_string()),
            Component::ParentDir => Some("..".into()),
            Component::RootDir | Component::CurDir | Component::Prefix(_) => None,
        })
        .collect();
    pending.extend(names.into_iter().rev());
}

fn owned(path: &Path, meta: &std::fs::Metadata, owners: &[u32]) -> Result<(), Refusal> {
    match owners.contains(&meta.uid()) {
        true => Ok(()),
        false => Err(Refusal::Owner {
            path: path.to_path_buf(),
            owner: meta.uid(),
        }),
    }
}

/// A folder on the way: owned by `owners`, and written by others only
/// with its sticky bit.
fn folder(path: &Path, owners: &[u32]) -> Result<(), Refusal> {
    let meta = std::fs::symlink_metadata(path).map_err(|error| Refusal::Unread {
        path: path.to_path_buf(),
        error: error.to_string(),
    })?;
    owned(path, &meta, owners)?;
    let sticky = meta.mode() & 0o1000 != 0;
    match meta.mode() & 0o022 != 0 && !sticky {
        true => Err(Refusal::Written {
            path: path.to_path_buf(),
        }),
        false => Ok(()),
    }
}

#[cfg(test)]
mod tests;
