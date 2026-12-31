//! `~/.lnk/safe/storage/manifest-<folder>.json`, one per folder, by
//! its key name-safe ([`crate::files::safe`]): what
//! went where. A cache, never the truth (the clouds are): `tree` reads
//! it so it's instant and works offline, and `clean` checks the clouds
//! again, taking from it only what an earlier clean proved of a copy the
//! cloud says is unchanged ([`Proven`]).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::constants::SAVING_SHARE;
use link_format::WithinExt;
use serde::{Deserialize, Serialize};

/// A folder's manifest, naming its schema.
#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Manifest {
    #[serde(default)]
    pub files: BTreeMap<String, Entry>,
}

link_files::specification!(Manifest, include_str!("manifest.schema.toml"));

/// The storage manifest, which an upgrade converts.
pub fn saved() -> link_files::upgrade::Saved {
    link_files::upgrade::Saved::of::<Manifest>()
}

/// One file in the bucket, by its path.
#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    /// The file's size and modification time here when it was last
    /// checked; a local file that differs from them changed since.
    pub size: u64,
    #[serde(default)]
    pub modified: u64,
    /// The nanoseconds of that modification time, where the file system
    /// keeps them: with the size, what push compares to skip a file.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub nanos: u32,
    /// The copies, by cloud name.
    #[serde(default)]
    pub clouds: BTreeMap<String, Copy>,
}

fn is_zero(n: &u32) -> bool {
    *n == 0
}

/// A version of a file: the file here as it was when a check proved a
/// copy the same.
#[derive(Debug, Clone, Copy, Eq, Serialize, Deserialize)]
pub struct Version {
    pub size: u64,
    pub modified: u64,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub nanos: u32,
    /// When it was checked.
    pub checked: u64,
}

/// The same file, whenever each was checked.
impl PartialEq for Version {
    fn eq(&self, other: &Self) -> bool {
        self.is(other.size, other.modified, other.nanos)
    }
}

impl Version {
    /// Whether a file so long, last written then, is this one. A time may
    /// lack its nanoseconds, where a file system or a cloud keeps none.
    pub fn is(&self, size: u64, modified: u64, nanos: u32) -> bool {
        (self.size, self.modified) == (size, modified)
            && (self.nanos == nanos || self.nanos == 0 || nanos == 0)
    }
}

/// Which versions the copies are, which every command that reads one,
/// deletes one, or counts on one asks here.
impl Entry {
    /// The version `cloud`'s copy is: none for one no check ever proved,
    /// or written again since. It's then no other's, however long it is.
    pub fn version(&self, cloud: &str) -> Option<Version> {
        let copy = self.clouds.get(cloud)?;
        match copy.checked {
            Some(checked) => Some(Version {
                size: self.size,
                modified: self.modified,
                nanos: self.nanos,
                checked,
            }),
            // Known only while a listing would tell it was written again.
            None => copy.older.filter(|_| copy.stamp.is_some()),
        }
    }

    /// The clouds whose copy is the latest version any of them is known to
    /// have: none when no copy's version is known.
    pub fn current(&self) -> Vec<&str> {
        let known = || {
            self.clouds
                .iter()
                .filter_map(|(name, copy)| Some((name, copy, self.version(name)?)))
        };
        // One checked is of the file as it was last here, so of the latest.
        let latest = known().max_by_key(|(_, copy, version)| {
            let written = (version.modified, version.nanos);
            (copy.checked.is_some(), version.checked, written)
        });
        let Some((_, _, latest)) = latest else {
            return Vec::new();
        };
        known()
            .filter(|(_, _, version)| *version == latest)
            .map(|(name, ..)| name.as_str())
            .collect()
    }

    /// Whether another cloud's copy, in none of `unseen`, is what
    /// `cloud`'s is.
    pub fn has_another(&self, cloud: &str, unseen: &[&str]) -> bool {
        self.version(cloud).is_some_and(|version| {
            self.clouds.keys().any(|name| {
                name != cloud
                    && !unseen.contains(&name.as_str())
                    && self.version(name) == Some(version)
            })
        })
    }

    /// Takes the file here as so long, last written then. A copy that was
    /// checked against another keeps the version it was checked as.
    pub fn becomes(&mut self, size: u64, modified: u64, nanos: u32) {
        if (self.size, self.modified, self.nanos) != (size, modified, nanos) {
            let names: Vec<String> = self.clouds.keys().cloned().collect();
            for name in names {
                self.uncheck(&name);
            }
        }
        (self.size, self.modified, self.nanos) = (size, modified, nanos);
    }

    /// The file here is `version`, as a copy of it was: so is every other
    /// copy of it, whatever time the file here was given.
    pub fn arrived(&mut self, version: Version) {
        for copy in self.clouds.values_mut() {
            if copy.checked.is_none() && copy.older == Some(version) && copy.stamp.is_some() {
                copy.checked = copy.older.take().map(|older| older.checked);
                copy.differs = false;
            }
        }
    }

    /// `cloud`'s copy is no longer known to be what's here, only what it
    /// was when it was last checked, while its cloud lists it so.
    pub fn uncheck(&mut self, cloud: &str) {
        let version = self.version(cloud);
        if let Some(copy) = self.clouds.get_mut(cloud) {
            copy.older = version;
            copy.checked = None;
            copy.proven = None;
        }
    }
}

/// A copy in one cloud.
#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
pub struct Copy {
    pub size: u64,
    /// When its checksum last matched the file here (seconds since 1970).
    /// `None` for a copy only seen in a listing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checked: Option<u64>,
    /// Its checksum didn't match the file here, the last time.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub differs: bool,
    /// Its storage class (`DEEP_ARCHIVE`), when the cloud has them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub class: Option<String>,
    /// How its cloud listed it when a check last proved it the same as
    /// the file here ([`crate::engine::Engine::stamps`]): listed with
    /// another since, it was written again behind Link's back, and is
    /// no longer what was checked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stamp: Option<String>,
    /// The version it was last checked as, once the file here is another.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub older: Option<Version>,
    /// What the last check `clean` takes proved, in a cloud whose
    /// checksums can be its uploader's: while the file here and the copy
    /// are both as they were then, the copy isn't read back again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proven: Option<Proven>,
}

impl Copy {
    /// Written again behind Link's back, or not what a check of it said:
    /// of no version known.
    pub fn written_again(&mut self) {
        self.differs = true;
        (self.checked, self.older, self.proven) = (None, None, None);
    }
}

/// A file here and its copy, as they were when a check proved them the
/// same.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Proven {
    /// The file here: its size, inode, and modification time in
    /// nanoseconds.
    pub size: u64,
    pub inode: u64,
    pub nanos: u64,
    /// Its change time, in nanoseconds; 0 in a proof kept before it was,
    /// which then holds no more.
    #[serde(default)]
    pub changed: u64,
    /// The copy, as its cloud listed it.
    pub copy: crate::engine::Written,
}

/// The manifest, held while one `lnk storage` command runs: a second one
/// waits, so they can't overwrite each other's changes.
pub struct Locked {
    pub manifest: Manifest,
    path: PathBuf,
    _lock: std::fs::File,
}

impl Manifest {
    /// The manifest of the folder whose key is `folder` (`personal`, an
    /// owner's ID).
    pub fn open(folder: &str) -> anyhow::Result<Locked> {
        Self::open_in(&crate::files::config_dir()?, folder)
    }

    pub fn open_in(dir: &Path, folder: &str) -> anyhow::Result<Locked> {
        let folder = crate::files::safe(folder);
        link_files::create_private_dir(dir).within(format!("creating {}", dir.display()))?;
        let lock = crate::files::waited_lock(&dir.join(format!("lock-{folder}")))?;
        let path = dir.join(format!("manifest-{folder}.json"));
        Ok(Locked {
            manifest: read_at(&path)?,
            path,
            _lock: lock,
        })
    }

    /// The manifest of the folder whose key is `folder` as it was last
    /// saved, to read: a command that holds it meanwhile isn't waited for.
    pub fn read(folder: &str) -> anyhow::Result<Self> {
        let name = format!("manifest-{}.json", crate::files::safe(folder));
        read_at(&crate::files::config_dir()?.join(name))
    }

    /// Whether any file was last seen in `cloud`.
    pub fn holds(&self, cloud: &str) -> bool {
        self.files
            .values()
            .any(|entry| entry.clouds.contains_key(cloud))
    }

    /// Forgets `cloud`'s copies, and files left with no copy anywhere.
    pub fn forget_cloud(&mut self, cloud: &str) {
        for entry in self.files.values_mut() {
            entry.clouds.remove(cloud);
        }
        self.files.retain(|_, entry| !entry.clouds.is_empty());
    }
}

/// The manifest saved at `path`, an empty one when none is. Each save
/// replaces the file whole, so what's read is always one save's.
fn read_at(path: &Path) -> anyhow::Result<Manifest> {
    match std::fs::read(path) {
        Ok(bytes) => {
            link_files::saved::parse_json(&bytes).within(format!("reading {}", path.display()))
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Manifest::default()),
        Err(e) => Err(e).within(format!("reading {}", path.display())),
    }
}

impl Locked {
    /// Writes it back, atomically, as compact JSON (one written pretty
    /// reads the same).
    pub fn save(&self) -> anyhow::Result<()> {
        self.saver()(&self.manifest)
    }

    /// What saves the manifest it's given in this one's place, while this
    /// one is being changed, no more often than keeps it to its share of
    /// the time ([`SAVING_SHARE`]): [`Self::save`] saves the last of it.
    pub fn saving(&self) -> impl Fn(&Manifest) -> anyhow::Result<()> + use<> {
        let save = self.saver();
        let next = std::cell::Cell::new(None);
        move |manifest| {
            let now = std::time::Instant::now();
            if next.get().is_some_and(|next| now < next) {
                return Ok(());
            }
            save(manifest)?;
            next.set(Some(now + now.elapsed() * SAVING_SHARE));
            Ok(())
        }
    }

    fn saver(&self) -> impl Fn(&Manifest) -> anyhow::Result<()> + use<> {
        let path = self.path.clone();
        move |manifest| {
            let json = link_files::saved::print_json(manifest)?;
            link_files::write_private(&path, &json).within(format!("writing {}", path.display()))
        }
    }
}

impl std::ops::Deref for Locked {
    type Target = Manifest;
    fn deref(&self) -> &Manifest {
        &self.manifest
    }
}

impl std::ops::DerefMut for Locked {
    fn deref_mut(&mut self) -> &mut Manifest {
        &mut self.manifest
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saves_and_loads() {
        let dir = link_test_kit::TempDir::new("manifest");
        {
            let mut m = Manifest::open_in(&dir, "personal").unwrap();
            m.files.insert(
                "a.txt".into(),
                Entry {
                    size: 3,
                    modified: 10,
                    nanos: 0,
                    clouds: [(
                        "aws".to_string(),
                        Copy {
                            size: 3,
                            checked: Some(20),
                            ..Copy::default()
                        },
                    )]
                    .into(),
                },
            );
            m.save().unwrap();
        }
        let mut m = Manifest::open_in(&dir, "personal").unwrap();
        assert_eq!(m.files["a.txt"].clouds["aws"].checked, Some(20));
        m.forget_cloud("aws");
        assert!(m.files.is_empty());
    }

    /// A push cut off (Ctrl-C, kill -9, the machine off) never reaches its
    /// save, so the manifest on disk is what the last finished run wrote:
    /// no file the cut run was sending is marked checked, and the rerun
    /// sends it.
    #[test]
    fn a_run_cut_off_before_its_save_leaves_the_manifest_it_began_with() {
        let dir = link_test_kit::TempDir::new("manifest-cut");
        {
            let mut m = Manifest::open_in(&dir, "personal").unwrap();
            m.files.insert("done.txt".into(), checked("aws", 3));
            m.save().unwrap();
        }
        let before = std::fs::read(dir.join("manifest-personal.json")).unwrap();
        {
            // A run that marked a second file checked in memory, then was cut.
            let mut m = Manifest::open_in(&dir, "personal").unwrap();
            m.files.insert("big.bin".into(), checked("aws", 40));
            assert!(m.files.contains_key("big.bin"));
        }
        assert_eq!(
            std::fs::read(dir.join("manifest-personal.json")).unwrap(),
            before,
            "the manifest changed without a save"
        );
        let m = Manifest::open_in(&dir, "personal").unwrap();
        assert!(!m.files.contains_key("big.bin"));
        assert_eq!(m.files["done.txt"].clouds["aws"].checked, Some(20));
        // The lock the cut run held is let go with it, and a save leaves
        // no half-written file beside the manifest.
        m.save().unwrap();
        let mut names: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        assert_eq!(names, ["lock-personal", "manifest-personal.json"]);
    }

    fn checked(cloud: &str, size: u64) -> Entry {
        Entry {
            size,
            clouds: [(
                cloud.to_string(),
                Copy {
                    size,
                    checked: Some(20),
                    ..Copy::default()
                },
            )]
            .into(),
            ..Entry::default()
        }
    }
}
