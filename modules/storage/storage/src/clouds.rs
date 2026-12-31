//! `~/.lnk/safe/storage/clouds.toml`: the clouds you connected. Their
//! keys are in the engine's own config beside it (`rclone.conf`), also
//! readable only by you.

use link_files::nofollow::Dir;
use link_format::WithinExt;
use std::collections::BTreeMap;
use std::path::PathBuf;

use anyhow::{anyhow, bail};
use serde::{Deserialize, Serialize};

use crate::drives;

/// A kind of cloud `lnk storage create` knows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// Amazon S3.
    Aws,
    /// Google Cloud Storage.
    Gcp,
    /// Any other S3-compatible storage: R2, Backblaze, Wasabi, MinIO.
    S3,
    /// A folder on a drive, such as an external one.
    Drive,
    /// Any other storage rclone supports (Backblaze B2, Dropbox, Drive,
    /// OneDrive, SFTP, ...), set up by rclone's own questions. Its rclone
    /// type is [`Cloud::backend`].
    Rclone,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Kind::Aws => "aws",
            Kind::Gcp => "gcp",
            Kind::S3 => "s3",
            Kind::Drive => "drive",
            Kind::Rclone => "rclone",
        }
    }

    /// The storage class `push --archive` asks for, where there is one.
    pub fn archive_class(self) -> Option<&'static str> {
        match self {
            Kind::Aws => Some("DEEP_ARCHIVE"),
            Kind::Gcp => Some("ARCHIVE"),
            Kind::S3 | Kind::Drive | Kind::Rclone => None,
        }
    }

    /// Whether its buckets sign links that expire (`lnk storage link create`):
    /// S3 and what speaks it. Google Cloud Storage's signed URLs need a
    /// service account's private key, which the engine can't use for them.
    pub fn signs_links(self) -> bool {
        matches!(self, Kind::Aws | Kind::S3)
    }

    /// The order `pull` reads from, cheapest first: a folder costs
    /// nothing, then other S3-compatible storage (R2 and Backblaze charge
    /// little or nothing to download), then the big clouds.
    pub fn read_order(self) -> u8 {
        match self {
            Kind::Drive => 0,
            Kind::S3 | Kind::Rclone => 1,
            Kind::Gcp | Kind::Aws => 2,
        }
    }
}

/// Whether `class` (as a cloud reports it) is an archive tier.
pub fn is_archive(class: &str) -> bool {
    matches!(
        class,
        "DEEP_ARCHIVE" | "GLACIER" | "GLACIER_IR" | "ARCHIVE" | "COLDLINE"
    )
}

/// Whether reading `class` needs a restore first (S3's Glacier tiers).
pub fn needs_restore(class: &str) -> bool {
    matches!(class, "DEEP_ARCHIVE" | "GLACIER")
}

/// Which connected clouds a command acts on: `--cloud` names `lnk cloud`
/// accounts (aws, gcp), `--remote` the others (s3, a folder, rclone's).
/// Neither names every one.
#[derive(Debug, Clone, Default)]
pub struct Only {
    pub clouds: Vec<String>,
    pub remotes: Vec<String>,
}

impl Only {
    pub fn is_empty(&self) -> bool {
        self.clouds.is_empty() && self.remotes.is_empty()
    }
}

/// A connected cloud: an account and its keys, with one bucket per
/// folder Link backs up (your files, each owner's), so each can have its
/// own settings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Account {
    /// What you call it (`aws`, or `--name`); also its keys' section in
    /// the engine's config.
    pub name: String,
    pub kind: Kind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub region: Option<String>,
    /// A `folder` cloud's folder.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// The ID on a drive, which says it's the one connected
    /// ([`crate::drives`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub drive: Option<String>,
    /// An `rclone` cloud's rclone type (`b2`, `drive`, ...).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub backend: Option<String>,
    /// The bucket for each folder, by its key (`personal`, or an owner's
    /// ID).
    #[serde(default)]
    pub buckets: BTreeMap<String, Bucket>,
    /// The `lnk cloud` account it signs in as (`--cloud`), which labels
    /// owners' buckets and makes keys for them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,
    /// Only for the owner with this ID: its key reaches that owner's
    /// bucket and nothing else (a box's, from `lnk storage adopt`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub only_for: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Bucket {
    /// Its ID, minted when Link adds the bucket here and reserved in its
    /// ledger ([`crate::ids`]), or the one it brought with an owner's
    /// move; written `bucket:<id>` in output ([`Bucket::resource`]). One
    /// without it is refused as the file is read ([`Clouds::load_from`]).
    #[serde(default)]
    pub id: String,
    /// The bucket, or on storage with folders, the folder.
    pub name: String,
    /// Files are encrypted before they leave this machine (the engine's
    /// crypt layer, in the section `<cloud>-<folder>-crypt`, the folder's
    /// key name-safe: [`crate::files::safe`]).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub encrypted: bool,
    /// The cloud's own account it's in, as its adapter said when a key was
    /// made for it: an AWS account's number, a Google Cloud project's ID.
    /// The account connected under the same name can become another, which
    /// can't say that key is gone. None for one never given a key.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cloud_account: Option<String>,
}

/// The kind a bucket's ID is written with in output: `bucket:<id>`.
pub const BUCKET_KIND: &str = "bucket";

impl Bucket {
    /// Its ID as output writes it, `bucket:<id>`.
    pub fn resource(&self) -> String {
        format!("{BUCKET_KIND}:{}", self.id)
    }

    /// The ID `text` writes as `bucket:<id>`: none when it's bare or of
    /// another kind.
    pub fn id_of(text: &str) -> Option<&str> {
        link_id::candidate_of(BUCKET_KIND, text)
    }
}

impl Account {
    /// Whether `folder` can have a bucket in this cloud: every folder, but
    /// in a cloud only for one owner.
    pub fn serves(&self, folder: &str) -> bool {
        self.only_for.as_deref().is_none_or(|id| id == folder)
    }

    /// The folders it has a bucket for, by key: your files first, then
    /// each owner's by its ID, as `clouds.toml` keeps them. A key that's
    /// neither is left out: no folder Link backs up has it.
    pub fn folders(&self) -> Vec<&str> {
        let personal = self
            .buckets
            .keys()
            .filter(|key| *key == crate::files::PERSONAL);
        let owners = self
            .buckets
            .keys()
            .filter(|key| crate::files::parse_owner(key).is_ok());
        personal.chain(owners).map(String::as_str).collect()
    }

    /// `folder`'s bucket in this cloud, for the engine to work with: an
    /// error while its drive isn't there, whose empty mount point would
    /// take what's sent and answer for what it holds.
    pub fn cloud(&self, folder: &str) -> anyhow::Result<Option<Cloud>> {
        let Some(cloud) = self.recorded(folder) else {
            return Ok(None);
        };
        cloud.there()?;
        Ok(Some(cloud))
    }

    /// [`Account::cloud`] as the settings record it, there or not: for
    /// what's said of it, and for what goes on without it.
    pub fn recorded(&self, folder: &str) -> Option<Cloud> {
        let bucket = self.buckets.get(folder)?;
        Some(Cloud {
            name: self.name.clone(),
            kind: self.kind,
            folder: folder.to_string(),
            bucket: bucket.name.clone(),
            region: self.region.clone(),
            path: self.path.clone(),
            drive: self.drive.clone(),
            backend: self.backend.clone(),
            encrypted: bucket.encrypted,
        })
    }

    /// An error while it's a drive that isn't there ([`Self::absent`]), or
    /// one where a folder of its buckets has become a link.
    pub fn there(&self) -> anyhow::Result<()> {
        if let Some(drive) = there(&self.name, self.on_drive())? {
            for bucket in self.buckets.values() {
                drive.folder(&bucket.name, false)?;
            }
        }
        Ok(())
    }

    /// The folder of a drive that isn't there now, or is another's or none:
    /// nothing then says what its buckets hold.
    pub fn absent(&self) -> anyhow::Result<Option<PathBuf>> {
        absent(self.on_drive())
    }

    /// Where it's a drive, and which.
    fn on_drive(&self) -> Option<Drive<'_>> {
        let path = self.path.as_deref().filter(|_| self.kind == Kind::Drive)?;
        Some((path, self.drive.as_deref()))
    }
}

/// A drive's folder, and the ID of the one connected.
type Drive<'a> = (&'a str, Option<&'a str>);

/// The folder of `drive` while the drive there isn't the one connected.
fn absent(drive: Option<Drive>) -> anyhow::Result<Option<PathBuf>> {
    let Some((path, id)) = drive else {
        return Ok(None);
    };
    let path = PathBuf::from(path);
    Ok((!drives::is(&path, id)?).then_some(path))
}

/// Cloud `name`'s `drive`, opened, when it's on one: an error while it
/// isn't there, with what to do when its disk is unmounted, and when it
/// was emptied or is another.
fn there(name: &str, drive: Option<Drive>) -> anyhow::Result<Option<drives::Drive>> {
    let Some((path, id)) = drive else {
        return Ok(None);
    };
    if let Some(drive) = drives::Drive::known(path.as_ref(), id)? {
        return Ok(Some(drive));
    }
    Err(link_format::refused(anyhow!(
        "{path} isn't the drive {name} was connected with, so its disk may not be mounted: \
         mount it, then try again. If it's mounted, and was emptied or is another disk, \
         lnk storage disconnect {name}, then lnk storage create drive --path {path} --name {name}"
    )))
}

/// Where in an agent's bucket its conversations, memory and jobs are kept
/// (the store that keeps them there writes them): no file of its folder,
/// so no push, pull, clean or listing of files touches them.
pub const COLLECTIONS: &str = ".link/agent/";

/// One folder's bucket in one cloud: what every command works with.
#[derive(Debug, Clone, PartialEq)]
pub struct Cloud {
    /// The cloud's name (`aws`); copies are recorded under it.
    pub name: String,
    pub kind: Kind,
    /// The folder this bucket backs up, by its key (`personal`, an
    /// owner's ID).
    pub folder: String,
    /// The bucket in that cloud, or the folder on storage with folders.
    pub bucket: String,
    pub region: Option<String>,
    pub path: Option<String>,
    /// The ID on its drive ([`Account::drive`]).
    pub drive: Option<String>,
    pub backend: Option<String>,
    pub encrypted: bool,
}

impl Cloud {
    /// It, to work with: an error while it's on a drive that isn't there,
    /// or a folder on the way to it there is a link, which leads off it.
    pub fn there(&self) -> anyhow::Result<There<'_>> {
        let path = self.path.as_deref().filter(|_| self.kind == Kind::Drive);
        let drive = there(&self.name, path.map(|path| (path, self.drive.as_deref())))?;
        if let Some(drive) = &drive {
            drive.folder(&self.bucket, false)?;
        }
        Ok(There { cloud: self, drive })
    }

    /// What `work` does with it, only while it's there, and still there
    /// after: a drive may go meanwhile, and what's left in its place takes
    /// what's written, and holds nothing. What's there can change after
    /// this looked, so what writes or deletes on a drive is held to the
    /// bucket's folder itself ([`There::folder`]).
    pub fn while_there<T>(
        &self,
        work: impl FnOnce(&There) -> anyhow::Result<T>,
    ) -> anyhow::Result<T> {
        let done = work(&self.there()?);
        self.there()?;
        done
    }

    /// The remote it's read and written through, for a person who runs
    /// rclone: a call of Link's asks [`There::remote`].
    pub fn shown_remote(&self) -> String {
        if self.encrypted {
            format!("{}:", self.crypt_section())
        } else {
            self.wrapped_remote()
        }
    }

    /// The bucket itself, under any encryption, as the crypt section over
    /// it names it: a call of Link's asks [`There::plain_remote`].
    pub fn wrapped_remote(&self) -> String {
        format!("{}:{}", self.name, self.bucket)
    }

    /// The section of the engine's config that encrypts this bucket.
    pub fn crypt_section(&self) -> String {
        format!("{}-{}-crypt", self.name, crate::files::safe(&self.folder))
    }

    /// Where it is, for people: `aws (bucket lnk-bucket-a1b2c3, us-east-1)`.
    pub fn describe(&self) -> String {
        let place = match (self.kind, &self.path) {
            (Kind::Drive, Some(path)) => format!("{path}/{}", self.bucket),
            (Kind::Rclone, _) => self.bucket.clone(),
            _ => format!("bucket {}", self.bucket),
        };
        let region = self
            .region
            .as_deref()
            .map(|r| format!(", {r}"))
            .unwrap_or_default();
        let encrypted = if self.encrypted { ", encrypted" } else { "" };
        let kind = match (self.kind, &self.backend) {
            (Kind::Rclone, Some(backend)) if *backend != self.name => format!("{backend}, "),
            (Kind::Rclone, _) => String::new(),
            (kind, _) if self.name == kind.name() => String::new(),
            (kind, _) => format!("{}, ", kind.name()),
        };
        format!("{} ({kind}{place}{region}{encrypted})", self.name)
    }
}

/// A bucket that is there now, its drive the one connected
/// ([`Cloud::there`]): only this gives the engine's names for it, so no
/// call reaches what's left in a drive's place.
#[derive(Debug)]
pub struct There<'a> {
    cloud: &'a Cloud,
    drive: Option<drives::Drive>,
}

impl There<'_> {
    /// The engine's name for the bucket: `aws:lnk-bucket-a1b2c3`, or for
    /// an encrypted one, its crypt section: `aws-personal-crypt:`.
    pub fn remote(&self) -> String {
        self.cloud.shown_remote()
    }

    /// The bucket itself, under any encryption: `aws:lnk-bucket-a1b2c3`.
    pub fn plain_remote(&self) -> String {
        self.cloud.wrapped_remote()
    }

    /// Its own folder when it's on a drive, opened and never through a
    /// link, made where it's missing: what writes there does it in this
    /// one, whatever takes its place meanwhile.
    pub fn folder(&self) -> anyhow::Result<Option<Dir>> {
        match &self.drive {
            Some(drive) => drive.folder(&self.cloud.bucket, true),
            None => Ok(None),
        }
    }

    /// The drive it's on, as it was opened to see that it's there.
    pub fn drive(&self) -> Option<&drives::Drive> {
        self.drive.as_ref()
    }
}

impl std::ops::Deref for There<'_> {
    type Target = Cloud;
    fn deref(&self) -> &Cloud {
        self.cloud
    }
}

/// A name for a cloud: lowercase letters, digits and `-`, starting with a
/// letter, not ending in `-crypt` (Link's, for encrypted buckets).
pub fn check_name(name: &str) -> anyhow::Result<()> {
    let ok = name.len() <= 32
        && name.starts_with(|c: char| c.is_ascii_lowercase())
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        && !name.ends_with("-crypt");
    if !ok {
        bail!(
            "{name:?} can't name a cloud: start with a letter, use up to 32 lowercase letters, digits and -, like aws or my-drive, and don't end in -crypt, which Link keeps for encrypted buckets"
        );
    }
    Ok(())
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Clouds {
    #[serde(default, rename = "cloud")]
    pub clouds: Vec<Account>,
}

/// A cloud whose drive isn't there, and what to say of it.
#[derive(Debug)]
pub struct Away {
    pub name: String,
    pub why: anyhow::Error,
}

link_files::specification!(Clouds, include_str!("clouds.schema.toml"));

/// The storage clouds, which an upgrade converts.
pub fn saved() -> link_files::upgrade::Saved {
    link_files::upgrade::Saved::of::<Clouds>()
}

impl Clouds {
    pub fn path() -> anyhow::Result<PathBuf> {
        Ok(crate::files::config_dir()?.join("clouds.toml"))
    }

    pub fn load() -> anyhow::Result<Self> {
        Self::load_from(&Self::path()?)
    }

    pub fn load_from(path: &std::path::Path) -> anyhow::Result<Self> {
        match std::fs::read_to_string(path) {
            Ok(text) => {
                let clouds: Self = link_files::saved::parse(&text)
                    .within(format!("reading {}", path.display()))?;
                let mut seen = std::collections::BTreeSet::new();
                for account in &clouds.clouds {
                    if account.kind == Kind::Drive && account.path.is_none() {
                        return Err(link_format::refused(anyhow::anyhow!(
                            "in {}: {} is a drive with no path: remove the [[cloud]] entry named {} \
                             from that file, then connect it again with lnk storage create",
                            path.display(),
                            account.name,
                            account.name
                        )));
                    }
                    for bucket in account.buckets.values() {
                        anyhow::ensure!(
                            link_id::is_candidate(&bucket.id),
                            "in {}: {}'s bucket {} has no ID Link minted: remove the [[cloud]] \
                             entry named {} from that file, then connect it again with lnk \
                             storage create",
                            path.display(),
                            account.name,
                            bucket.name,
                            account.name
                        );
                        anyhow::ensure!(
                            seen.insert(bucket.id.as_str()),
                            "in {}: bucket:{} names two buckets",
                            path.display(),
                            bucket.id
                        );
                    }
                }
                Ok(clouds)
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e).within(format!("reading {}", path.display())),
        }
    }

    pub fn save(&self) -> anyhow::Result<()> {
        let path = Self::path()?;
        link_files::write_private(&path, link_files::saved::print(self)?.as_bytes())
            .within(format!("writing {}", path.display()))
    }

    pub fn get(&self, name: &str) -> Option<&Account> {
        self.clouds.iter().find(|c| c.name == name)
    }

    /// The clouds `only` names, or all of them: an error while the drive
    /// of one isn't mounted.
    pub fn pick(&self, only: &Only) -> anyhow::Result<Vec<Account>> {
        let picked = self.picked(only)?;
        for account in &picked {
            account.there()?;
        }
        Ok(picked)
    }

    /// [`Clouds::pick`] for a command that goes on without a drive that
    /// isn't mounted: the clouds that are there, and why each other isn't.
    /// One named in `only` is still asked for, and an error, as is none
    /// being there.
    pub fn pick_there(&self, only: &Only) -> anyhow::Result<(Vec<Account>, Vec<Away>)> {
        let (mut there, mut away) = (Vec::new(), Vec::new());
        for account in self.picked(only)? {
            match account.there() {
                Ok(()) => there.push(account),
                Err(why) if !only.is_empty() => return Err(why),
                Err(why) => away.push(Away {
                    name: account.name,
                    why,
                }),
            }
        }
        match away.pop() {
            Some(last) if there.is_empty() => Err(last.why),
            last => {
                away.extend(last);
                Ok((there, away))
            }
        }
    }

    fn picked(&self, only: &Only) -> anyhow::Result<Vec<Account>> {
        if self.clouds.is_empty() {
            return Err(link_format::refused(anyhow!(
                "no clouds yet: lnk storage create aws (or gcp, s3, drive --path <folder>)"
            )));
        }
        if only.is_empty() {
            return Ok(self.clouds.clone());
        }
        let named = |accounts: bool| -> Vec<&str> {
            self.clouds
                .iter()
                .filter(|c| c.account.is_some() == accounts)
                .map(|c| c.name.as_str())
                .collect()
        };
        let clouds = only.clouds.iter().map(|name| {
            self.clouds
                .iter()
                .find(|c| c.account.as_deref() == Some(name.as_str()))
                .cloned()
                .ok_or_else(|| {
                    link_format::refused(anyhow!(
                        "no cloud account {name:?} connected (lnk cloud list); connected: {}",
                        named(true).join(", ")
                    ))
                })
        });
        let remotes = only.remotes.iter().map(|name| {
            self.clouds
                .iter()
                .find(|c| c.account.is_none() && c.name == *name)
                .cloned()
                .ok_or_else(|| {
                    link_format::refused(anyhow!(
                        "no remote {name:?} (lnk storage list); connected: {}",
                        named(false).join(", ")
                    ))
                })
        });
        clouds.chain(remotes).collect()
    }

    /// `folder`'s bucket in each of `accounts` that has one
    /// ([`Account::cloud`]).
    pub fn buckets(accounts: &[Account], folder: &str) -> anyhow::Result<Vec<Cloud>> {
        let found = accounts.iter().filter_map(|a| a.cloud(folder).transpose());
        found.collect()
    }

    /// The same as the settings record them, there or not
    /// ([`Account::recorded`]).
    pub fn recorded_buckets(accounts: &[Account], folder: &str) -> Vec<Cloud> {
        accounts.iter().filter_map(|a| a.recorded(folder)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A drive written by hand with no path has nowhere to be looked for.
    #[test]
    fn a_drive_with_no_path_is_refused() {
        let dir = link_test_kit::TempDir::new("clouds-no-path");
        let at = dir.join("clouds.toml");
        let cloud = "schema = 1\n[[cloud]]\nname = \"disk\"\nkind = \"drive\"\n";
        std::fs::write(&at, cloud).unwrap();
        let refused = Clouds::load_from(&at).unwrap_err().to_string();
        assert!(
            refused.contains("disk is a drive with no path"),
            "{refused}"
        );
    }

    /// What's done with a drive that goes meanwhile isn't done.
    #[test]
    fn a_drive_gone_after_the_work_fails_it() {
        let dir = link_test_kit::TempDir::new("clouds-goes");
        let path = dir.join("disk");
        std::fs::create_dir(&path).unwrap();
        let drive = drives::identify(&path).unwrap();
        let at = dir.join("clouds.toml");
        let cloud = format!(
            "schema = 1\n[[cloud]]\nname = \"disk\"\nkind = \"drive\"\npath = \"{}\"\n\
             drive = \"{drive}\"\n[cloud.buckets.personal]\nid = \"kkkkkkkkkkkk\"\n\
             name = \"bucket\"\n",
            path.display()
        );
        std::fs::write(&at, cloud).unwrap();
        let clouds = Clouds::load_from(&at).unwrap();
        let cloud = clouds.clouds[0].recorded("personal").unwrap();
        assert!(cloud.while_there(|_| Ok(())).is_ok());
        let gone = cloud.while_there(|_| Ok(std::fs::remove_dir_all(&path)?));
        assert!(gone.is_err());
        let mut asked = false;
        let never = cloud.while_there(|_| {
            asked = true;
            Ok(())
        });
        assert!(never.is_err() && !asked);
    }

    #[test]
    fn names() {
        assert!(check_name("aws").is_ok());
        assert!(check_name("my-drive2").is_ok());
        assert!(check_name("AWS").is_err());
        assert!(check_name("2aws").is_err());
        assert!(check_name("a b").is_err());
        assert!(check_name("x:y").is_err());
        assert!(check_name("aws-crypt").is_err());
        assert!(check_name("").is_err());
    }

    /// Work that ends well while its bucket's folder becomes a link isn't
    /// done either.
    #[test]
    fn a_folder_that_becomes_a_link_during_the_work_fails_it() {
        let dir = link_test_kit::TempDir::new("clouds-linked");
        let bucket = dir.join("local-link/personal");
        std::fs::create_dir_all(&bucket).unwrap();
        let cloud = Cloud {
            name: "disk".into(),
            kind: Kind::Drive,
            folder: "personal".into(),
            bucket: "local-link/personal".into(),
            region: None,
            path: Some(dir.display().to_string()),
            drive: Some(drives::identify(&dir).unwrap()),
            backend: None,
            encrypted: false,
        };
        cloud.while_there(|_| Ok(())).unwrap();
        let done = cloud.while_there(|_| {
            std::fs::remove_dir(&bucket)?;
            Ok(std::os::unix::fs::symlink("/", &bucket)?)
        });
        let said = done.unwrap_err().to_string();
        assert!(said.contains("personal is a link"), "{said}");
    }

    #[test]
    fn remotes() {
        let mut account = Account {
            name: "aws".into(),
            kind: Kind::Aws,
            region: Some("eu-west-1".into()),
            path: None,
            drive: None,
            backend: None,
            buckets: BTreeMap::new(),
            account: None,
            only_for: None,
        };
        assert_eq!(account.recorded("personal"), None);
        account.buckets.insert(
            "personal".into(),
            Bucket {
                id: "a1b2c3d4e5f7".into(),
                name: "lnk-bucket-abc123".into(),
                encrypted: false,
                cloud_account: None,
            },
        );
        account.buckets.insert(
            "job:a1b2c3d4e5f6".into(),
            Bucket {
                id: "a1b2c3d4e5f6".into(),
                name: "lnk-bucket-def456".into(),
                encrypted: true,
                cloud_account: None,
            },
        );
        account.buckets.insert(
            "../elsewhere".into(),
            Bucket {
                id: "a1b2c3d4e5f8".into(),
                name: "lnk-bucket-ghi789".into(),
                encrypted: false,
                cloud_account: None,
            },
        );
        // Your files first, then each owner's; a key that's neither, never.
        assert_eq!(account.folders(), ["personal", "job:a1b2c3d4e5f6"]);
        account.buckets.remove("../elsewhere");
        let personal = account.cloud("personal").unwrap().unwrap();
        assert_eq!(personal.shown_remote(), "aws:lnk-bucket-abc123");
        assert_eq!(
            personal.describe(),
            "aws (bucket lnk-bucket-abc123, eu-west-1)"
        );
        let owned = account.cloud("job:a1b2c3d4e5f6").unwrap().unwrap();
        assert_eq!(owned.shown_remote(), "aws-job-a1b2c3d4e5f6-crypt:");
        assert_eq!(owned.wrapped_remote(), "aws:lnk-bucket-def456");
        let text = toml::to_string(&Clouds {
            clouds: vec![account.clone()],
        })
        .unwrap();
        let back: Clouds = toml::from_str(&text).unwrap();
        assert_eq!(back.clouds, [account]);
    }

    #[test]
    fn cloud_names_an_account_and_remote_names_the_rest() {
        let connected = |name: &str, kind, account: Option<&str>| Account {
            name: name.into(),
            kind,
            region: None,
            path: None,
            drive: None,
            backend: None,
            buckets: BTreeMap::new(),
            account: account.map(str::to_string),
            only_for: None,
        };
        let clouds = Clouds {
            clouds: vec![
                connected("gcp-ci", Kind::Gcp, Some("gcp-ci")),
                connected("drive", Kind::Drive, None),
            ],
        };
        let only = |clouds: &[&str], remotes: &[&str]| Only {
            clouds: clouds.iter().map(|c| (*c).to_string()).collect(),
            remotes: remotes.iter().map(|r| (*r).to_string()).collect(),
        };
        let names =
            |picked: Vec<Account>| -> Vec<String> { picked.into_iter().map(|a| a.name).collect() };
        assert_eq!(
            names(clouds.pick(&Only::default()).unwrap()),
            ["gcp-ci", "drive"]
        );
        assert_eq!(
            names(clouds.pick(&only(&["gcp-ci"], &[])).unwrap()),
            ["gcp-ci"]
        );
        assert_eq!(
            names(clouds.pick(&only(&[], &["drive"])).unwrap()),
            ["drive"]
        );
        // Each flag names only its own kind of cloud.
        assert!(clouds.pick(&only(&["drive"], &[])).is_err());
        assert!(clouds.pick(&only(&[], &["gcp-ci"])).is_err());
    }
}
