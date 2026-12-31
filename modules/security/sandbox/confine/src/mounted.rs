//! Where a folder is on its own disk, whatever paths lead to it (Linux).
//!
//! A bind mount shows one folder at a second path, and one of only a part
//! of the system's, such as `/usr/share`, is no folder a name tells. The
//! kernel says which file system each mount shows, and from where in it.
//! Elsewhere there are no bind mounts, and nothing is listed.

use std::path::{Path, PathBuf};

/// What's mounted here, in the order it was.
#[derive(Default)]
pub(crate) struct Mounts(Vec<Mount>);

struct Mount {
    /// Where it's mounted.
    at: PathBuf,
    /// What it shows there.
    shows: Place,
}

/// A folder on its file system: the same by every path to it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Place {
    pub device: String,
    pub path: PathBuf,
}

impl Mounts {
    /// This process's.
    #[cfg(target_os = "linux")]
    pub fn here() -> anyhow::Result<Self> {
        use anyhow::Context;
        let table = std::fs::read(MOUNTINFO)
            .with_context(|| format!("reading what is mounted here ({MOUNTINFO})"))?;
        Ok(Self::of(&table))
    }

    #[cfg(not(target_os = "linux"))]
    pub fn here() -> anyhow::Result<Self> {
        Ok(Self::default())
    }

    /// From the kernel's table: a line each, its third value the device,
    /// its fourth the folder there it shows, its fifth where it's mounted.
    /// One that shows no folder (a namespace's file) is left out.
    #[cfg(target_os = "linux")]
    fn of(table: &[u8]) -> Self {
        let mount = |line: &[u8]| {
            let mut values = line.split(|c| *c == b' ').skip(2);
            let device = String::from_utf8_lossy(values.next()?).into_owned();
            let (path, at) = (unescaped(values.next()?), unescaped(values.next()?));
            (path.is_absolute() && at.is_absolute()).then_some(Mount {
                at,
                shows: Place { device, path },
            })
        };
        Self(table.split(|c| *c == b'\n').filter_map(mount).collect())
    }

    /// Where `path`, a real path, is on its file system.
    pub fn place(&self, path: &Path) -> Option<Place> {
        // The nearest above it, the last made where there are several.
        let mount = self
            .0
            .iter()
            .filter(|mount| path.starts_with(&mount.at))
            .max_by_key(|mount| mount.at.components().count())?;
        let rest = path.strip_prefix(&mount.at).ok()?; // it starts with it
        Some(Place {
            device: mount.shows.device.clone(),
            path: mount.shows.path.join(rest),
        })
    }

    /// Each mount inside `folder`, never the one it is.
    pub fn inside(&self, folder: &Path) -> impl Iterator<Item = (&Path, &Place)> {
        self.0
            .iter()
            .filter(move |mount| mount.at != folder && mount.at.starts_with(folder))
            .map(|mount| (mount.at.as_path(), &mount.shows))
    }
}

/// The kernel's table of this process's mounts.
#[cfg(target_os = "linux")]
const MOUNTINFO: &str = "/proc/self/mountinfo";

/// A path of the kernel's table, its spaces, tabs, new lines and
/// backslashes written there as `\` and three octal digits.
#[cfg(target_os = "linux")]
fn unescaped(text: &[u8]) -> PathBuf {
    let mut out = Vec::with_capacity(text.len());
    let mut rest = text;
    while let [first, left @ ..] = rest {
        rest = left;
        match (first, left) {
            (
                b'\\',
                [
                    a @ b'0'..=b'3',
                    b @ b'0'..=b'7',
                    c @ b'0'..=b'7',
                    after @ ..,
                ],
            ) => {
                out.push((a - b'0') * 64 + (b - b'0') * 8 + (c - b'0'));
                rest = after;
            }
            _ => out.push(*first),
        }
    }
    PathBuf::from(<std::ffi::OsString as std::os::unix::ffi::OsStringExt>::from_vec(out))
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    /// A folder is where its nearest mount shows it, the last made of two
    /// at one path, and a namespace's file is no folder.
    #[test]
    fn a_folder_is_placed_by_its_nearest_mount() {
        let mounts = Mounts::of(
            b"21 1 8:1 / / rw - ext4 /dev/a rw\n\
              22 21 8:1 /usr/share /srv/my\\040app/lib rw shared:1 - ext4 /dev/a rw\n\
              23 21 8:2 / /srv/twice rw - ext4 /dev/b rw\n\
              24 21 8:3 /@/data /srv/twice rw - btrfs /dev/c rw\n\
              25 21 0:4 net:[4026532177] /run/netns/a rw - nsfs nsfs rw\n",
        );
        for (path, device, place) in [
            ("/usr/bin", "8:1", "/usr/bin"),
            ("/srv/my app", "8:1", "/srv/my app"),
            ("/srv/my app/lib/doc", "8:1", "/usr/share/doc"),
            ("/srv/twice/x", "8:3", "/@/data/x"),
            ("/run/netns/a", "8:1", "/run/netns/a"),
        ] {
            let found = mounts.place(Path::new(path)).unwrap();
            assert_eq!(
                (&found.device[..], found.path.as_path()),
                (device, Path::new(place))
            );
        }
        let inside = |folder: &str| mounts.inside(Path::new(folder)).count();
        assert_eq!((inside("/srv"), inside("/srv/my app/lib")), (3, 0));
    }
}
