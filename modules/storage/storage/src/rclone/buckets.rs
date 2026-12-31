//! A cloud's bucket: made, tested and deleted, its password checked, its
//! files compared and hashed, and its objects named.

use std::ffi::OsStr;

use super::*;
use crate::clouds::COLLECTIONS;
use crate::constants::PASSWORD_TRIES;
use link_format::WithinExt;

/// What rclone says of a file that arrived and didn't decrypt.
const UNDECRYPTED: &[&str] = &[
    "bad password",
    "not an encrypted file",
    "too short to be encrypted",
];

/// What rclone, or the cloud, says of a file that can't be read before
/// it's restored: S3's archive tiers, and Azure's.
const ARCHIVED: &[&str] = &["restore first", "InvalidObjectState", "BlobArchived"];

/// What every file rclone encrypted begins with.
const ENCRYPTED: &[u8] = b"RCLONE\0\0";

/// Whether each part of the path `name` is as rclone encrypts one: whole
/// blocks of 16 bytes, in lowercase base32 with no padding.
fn encrypted_name(name: &str) -> bool {
    name.split('/').all(|part| {
        let bytes = part.len() * 5 / 8;
        bytes > 0
            && bytes.is_multiple_of(16)
            && part.len() == (bytes * 8).div_ceil(5)
            && part.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'v'))
    })
}

/// What a check found of each file.
type Answers = Vec<(String, Found)>;

impl Rclone {
    /// Whether `cloud`'s encryption password opens what its bucket already
    /// holds: yes when it holds nothing, or when a stored file's first
    /// block, which is authenticated, decrypts. A stored name decrypting is
    /// no proof: under a wrong password about one name in 256 still does,
    /// its padding right by chance. So a name counts alone only when no
    /// file it names has a block to read (each is empty). A stray file
    /// that isn't encrypted doesn't count against it, however many there
    /// are: the engine leaves out each name that doesn't decrypt.
    ///
    /// An archived file can't be read before it's restored, which says
    /// nothing of the password. It's then taken, and said, where it names
    /// most of what's stored, by more than one name, which a wrong one does
    /// by no chance worth counting. A read that fails otherwise is an error, not a no.
    pub fn password_opens(&self, cloud: &Cloud) -> anyhow::Result<bool> {
        cloud.while_there(|cloud| {
            let list = |remote: &str| {
                self.listed(&["-R", "--files-only", "--no-mimetype", "--fast-list", remote])
            };
            let decrypted = list(&cloud.remote())?;
            if decrypted.is_empty() {
                return Ok(list(&cloud.plain_remote())?.is_empty());
            }
            let mut readable = decrypted.iter().filter(|(_, size)| *size > 0).peekable();
            // Each is empty, so has no block.
            if readable.peek().is_none() {
                return Ok(true);
            }
            let (mut arrived, mut archived) = (false, false);
            for (name, _) in readable.take(PASSWORD_TRIES) {
                let read = self.output(&["cat", "--count", "1", &object(cloud, name)])?;
                if read.status.success() {
                    return Ok(true);
                }
                let why = said(&read);
                if UNDECRYPTED.iter().any(|says| why.contains(says)) {
                    arrived = true;
                } else if ARCHIVED.iter().any(|says| why.contains(says)) {
                    archived = true;
                } else {
                    bail!("couldn't read {name} in {} to check the password: {why}", cloud.name);
                }
            }
            if arrived || !archived {
                return Ok(false);
            }
            let stored = list(&cloud.plain_remote())?;
            let stored = stored.iter().filter(|(name, _)| !name.starts_with(".link/"));
            let (named, all) = (decrypted.len(), stored.count());
            ensure!(
                named * 2 > all,
                "the password can't be checked: the files it names in {} are archived, and \
                 those are {named} of {all}. Restore one of them there, then try again",
                cloud.name
            );
            // Each part of a path is encrypted alone, so each is a proof.
            let parts: std::collections::BTreeSet<&str> =
                decrypted.iter().flat_map(|(name, _)| name.split('/')).collect();
            ensure!(
                parts.len() > 1,
                "the password can't be checked: {} holds one file, which is archived, and a \
                 wrong password names one by chance. Restore it there, then try again",
                cloud.name
            );
            crate::said::note(link_format::sentence!(
                "The files in {} are archived, so the password was checked by their names alone. A pull asks for them back.",
                link_format::Name::new("storage", cloud.name.clone())
            ));
            Ok(true)
        })
    }

    /// A file in `cloud`'s bucket that's encrypted as Link encrypts, where
    /// one is found: named as one, and beginning as one, or archived, so
    /// that its name alone says.
    pub fn encrypted_file(&self, cloud: &Cloud) -> anyhow::Result<Option<String>> {
        cloud.while_there(|cloud| {
            let remote = cloud.plain_remote();
            let all = self.listed(&[
                "-R",
                "--files-only",
                "--no-mimetype",
                "--fast-list",
                &remote,
            ])?;
            let named = all.into_iter().filter(|(name, _)| encrypted_name(name));
            for (name, _) in named.take(PASSWORD_TRIES) {
                let read = self.output(&["cat", "--count", "8", &object(cloud, &name)])?;
                let why = said(&read);
                let archived = ARCHIVED.iter().any(|says| why.contains(says));
                ensure!(
                    read.status.success() || archived,
                    "couldn't read {name} in {} to see if it's encrypted: {why}",
                    cloud.name
                );
                if archived || read.stdout == ENCRYPTED {
                    return Ok(Some(name));
                }
            }
            Ok(None)
        })
    }

    /// Creates the bucket (or folder) if it isn't there. A drive cloud's
    /// folder is made readable only by you.
    pub fn make_bucket(&self, cloud: &Cloud) -> anyhow::Result<()> {
        cloud.while_there(|cloud| {
            // On a drive, making its folder is all there is to do.
            if cloud.folder()?.is_some() {
                return Ok(());
            }
            self.run(&["mkdir", &cloud.remote()])?;
            Ok(())
        })
    }

    /// Whether the bucket (or folder) is there.
    pub fn exists(&self, cloud: &Cloud) -> anyhow::Result<bool> {
        cloud.while_there(|cloud| self.found(cloud))
    }

    /// [`Self::exists`], of a cloud that's there.
    fn found(&self, cloud: &There) -> anyhow::Result<bool> {
        let output = self.output(&["lsf", "--max-depth", "1", &cloud.plain_remote()])?;
        if output.status.success() {
            return Ok(true);
        }
        let said = said(&output);
        ensure!(
            said.contains("directory not found") || said.contains("NoSuchBucket"),
            "couldn't look for {} in {}: {said}",
            cloud.bucket,
            cloud.name
        );
        Ok(false)
    }

    /// Whether anything of an agent's is in the bucket beside its files
    /// ([`COLLECTIONS`]): an error when nothing says.
    pub fn keeps_collections(&self, cloud: &Cloud) -> anyhow::Result<bool> {
        cloud.while_there(|cloud| {
            let at = object(cloud, COLLECTIONS);
            let found = self.listed(&["--max-depth", "1", "--no-mimetype", &at])?;
            Ok(!found.is_empty())
        })
    }

    /// The files in encrypted `cloud`'s bucket that its password doesn't
    /// name, as they're stored, and that aren't Link's own: another
    /// program's, which no listing of the cloud shows.
    pub fn unread(&self, cloud: &Cloud) -> anyhow::Result<Vec<String>> {
        if !cloud.encrypted {
            return Ok(Vec::new());
        }
        cloud.while_there(|cloud| {
            let (remote, stored) = (cloud.remote(), cloud.plain_remote());
            let args = ["lsjson", "-R", "--files-only", "--no-mimetype"];
            let more = ["--no-modtime", "--fast-list", "--encrypted", &remote];
            let output = self.run(&[&args[..], &more].concat())?;
            let items: Vec<serde_json::Value> =
                serde_json::from_slice(&output.stdout).within("reading rclone's listing")?;
            let read: std::collections::HashSet<&str> = items
                .iter()
                .filter_map(|item| item["EncryptedPath"].as_str())
                .collect();
            let all = self.listed(&[&args[1..], &["--fast-list", &stored]].concat())?;
            Ok(all
                .into_iter()
                .map(|(name, _)| name)
                .filter(|name| !read.contains(name.as_str()) && !name.starts_with(".link/"))
                .collect())
        })
    }

    /// Deletes the bucket (or folder) and everything in it: false when it
    /// isn't there. On a drive Link deletes it, not rclone, which empties
    /// what a link put in its place leads to.
    pub fn delete_bucket(&self, cloud: &Cloud) -> anyhow::Result<bool> {
        cloud.while_there(|cloud| {
            if let Some(drive) = cloud.drive() {
                return drive.remove(&cloud.bucket, true);
            }
            let there = self.found(cloud)?;
            if there {
                self.run(&["purge", &cloud.plain_remote()])?;
            }
            Ok(there)
        })
    }

    /// Deletes the bucket (or folder) when it's empty, such as one just
    /// made: no listing needed, which a key may not be allowed.
    pub fn remove_empty(&self, cloud: &Cloud) -> anyhow::Result<()> {
        cloud.while_there(|cloud| {
            if let Some(drive) = cloud.drive() {
                drive.remove(&cloud.bucket, false)?;
                return Ok(());
            }
            self.run(&["rmdir", &cloud.plain_remote()])?;
            Ok(())
        })
    }

    /// Writes a small object, reads it back and deletes it: proof the
    /// keys can do what `lnk storage` needs.
    pub fn test(&self, cloud: &Cloud) -> anyhow::Result<()> {
        cloud.while_there(|cloud| {
            let object = object(cloud, ".link/connect-test");
            let text = "lnk storage connect\n";
            let mut child = self
                .command_writing(cloud, &["rcat", &object])?
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .within("running rclone")?;
            child
                .stdin
                .take()
                .within("no stdin")?
                .write_all(text.as_bytes())?;
            let output = child.wait_with_output()?;
            ensure!(
                output.status.success(),
                "couldn't write to {}: {}",
                cloud.name,
                said(&output)
            );
            let read = self
                .run(&["cat", &object])
                .within(format!("couldn't read from {}", cloud.name))?;
            ensure!(
                read.stdout == text.as_bytes(),
                "{} returned something else than was written",
                cloud.name
            );
            self.run_writing(cloud, &["deletefile", &object])
                .within(format!("couldn't delete from {}", cloud.name))?;
            // Storage with real folders keeps an empty `.link`; buckets don't.
            link_format::Reported::reported(
                self.output_writing(cloud, &["rmdir", &object_dir(cloud)]),
                "remove the test bucket's folder",
            );
            Ok(())
        })
    }

    /// Of `files`, each that a link stands in the way of on `cloud`'s
    /// drive, with why: in place of a folder it's in, or, with `itself`, of
    /// the copy. What such a link leads to is no copy, and isn't Link's.
    pub(super) fn linked(
        &self,
        cloud: &There,
        files: &[String],
        itself: bool,
    ) -> anyhow::Result<std::collections::HashMap<String, String>> {
        let mut found = std::collections::HashMap::new();
        let Some(drive) = cloud.drive().filter(|_| !files.is_empty()) else {
            return Ok(found);
        };
        // By folder, so each is opened once, whatever it holds, and one at
        // a time: there may be more than this process may hold open.
        let mut held: BTreeMap<&str, Vec<&String>> = BTreeMap::new();
        for file in files {
            let above = file.rsplit_once('/').map_or("", |(above, _)| above);
            held.entry(above).or_default().push(file);
        }
        let folders: Vec<String> = held.keys().map(|folder| folder.to_string()).collect();
        for (folder, files) in self
            .stored_names(cloud, &folders)?
            .iter()
            .zip(held.values())
        {
            match drive.folder(&format!("{}/{folder}", cloud.bucket), false) {
                Err(err) => {
                    let why = format!("{err:#}");
                    found.extend(files.iter().map(|file| (file.to_string(), why.clone())));
                }
                Ok(Some(folder)) if itself => {
                    let is_link = |name: &OsStr| {
                        matches!(folder.kind(name), Ok(link_files::nofollow::Kind::Link))
                    };
                    // Its files' names there are asked for only where there
                    // is a link: rclone names each, a run at a time.
                    if cloud.encrypted {
                        let names = folder.readable().and_then(|folder| folder.names());
                        let names = names.within("listing a folder on the drive")?;
                        if !names.iter().any(|name| is_link(name)) {
                            continue;
                        }
                    }
                    let own: Vec<String> = files.iter().map(|file| file.to_string()).collect();
                    for (file, name) in own.iter().zip(self.stored_names(cloud, &own)?) {
                        let last = name.rsplit('/').next().unwrap_or(&name);
                        // One that isn't there, or can't be told, is rclone's
                        // to say.
                        if is_link(OsStr::new(last)) {
                            let why = format!(
                                "{} is a link, and no copy: put the copy back in its place, or \
                                 remove the link, then try again",
                                drive.shown(&format!("{}/{name}", cloud.bucket)).display()
                            );
                            found.insert(file.clone(), why);
                        }
                    }
                }
                Ok(_) => {}
            }
        }
        Ok(found)
    }

    /// `paths` as they're named in `cloud`'s bucket: its own folder is ``.
    fn stored_names(&self, cloud: &There, paths: &[String]) -> anyhow::Result<Vec<String>> {
        if !cloud.encrypted {
            return Ok(paths.to_vec());
        }
        let named: Vec<String> = paths.iter().filter(|p| !p.is_empty()).cloned().collect();
        let mut encoded = self.encrypted_names(cloud, &named)?.into_iter();
        let stored = paths.iter().map(|path| match path.is_empty() {
            true => String::new(),
            false => encoded.next().unwrap_or_default(),
        });
        Ok(stored.collect())
    }

    /// `files` as they're named in the storage under an encrypted cloud.
    pub(super) fn encrypted_names(
        &self,
        cloud: &There,
        files: &[String],
    ) -> anyhow::Result<Vec<String>> {
        for file in files {
            ensure!(
                !file.contains(['\n', '\r']),
                "{file:?}: a name with a line break can't be restored"
            );
        }
        let remote = cloud.remote();
        let mut encoded = Vec::with_capacity(files.len());
        // A batch at a time: every name of a large folder on one command
        // line passes the system's limit (2 MB on Linux, 1 MB on a Mac).
        for batch in files.chunks(ENCODE_BATCH) {
            // `--`: what follows are names, never rclone's options.
            let mut args = vec!["backend", "encode", remote.as_str(), "--"];
            args.extend(batch.iter().map(String::as_str));
            let output = self.run(&args)?;
            let said = String::from_utf8(output.stdout)?;
            let before = encoded.len();
            encoded.extend(said.lines().map(str::to_string));
            ensure!(
                encoded.len() - before == batch.len(),
                "rclone didn't encode every name"
            );
        }
        Ok(encoded)
    }

    /// `check` of `files` against `cloud`: by checksum (through the
    /// encryption, for an encrypted cloud), or by reading every copy back.
    pub(super) fn compare(
        &self,
        cloud: &There,
        root: &Path,
        files: &[String],
        download: bool,
        proof: Proof,
    ) -> anyhow::Result<Vec<(String, Found)>> {
        let (mut found, unsummed) = self.compared(cloud, root, files, download)?;
        if unsummed == Some(0) {
            return Ok(found);
        }
        // Copies without a checksum (sent by another program in parts)
        // would count as the same by size: those are read back instead.
        let same = found.iter().filter(|(_, how)| *how == Found::Same);
        let same: Vec<String> = same.map(|(file, _)| file.clone()).collect();
        let summed = self.with_a_sum(cloud, &same)?;
        let mut read: Vec<String> = same.clone();
        read.retain(|file| !summed.contains(file));
        // Fewer than rclone counted: which they are isn't known.
        if unsummed.is_none_or(|unsummed| read.len() < unsummed) {
            read = same;
        }
        let by_bytes = match proof {
            Proof::Reported => {
                let untold = |file| (file, Found::Error("it has no checksum".into()));
                read.into_iter().map(untold).collect()
            }
            _ => self.compared(cloud, root, &read, true)?.0,
        };
        let mut by_bytes: std::collections::HashMap<String, Found> = by_bytes.into_iter().collect();
        for (file, how) in &mut found {
            if let Some(now) = by_bytes.remove(file) {
                *how = now;
            }
        }
        Ok(found)
    }

    /// One run of [`Self::compare`], and how many of the copies it says
    /// are the same it compared by size alone, as they have no checksum:
    /// none when it doesn't say how many.
    fn compared(
        &self,
        cloud: &There,
        root: &Path,
        files: &[String],
        download: bool,
    ) -> anyhow::Result<(Answers, Option<usize>)> {
        let command = match cloud.encrypted && !download {
            true => "cryptcheck",
            false => "check",
        };
        let named = super::transfers::named_if_crowded(cloud, root, files);
        let list = self.file_list(files)?;
        let (root, listed) = (root.to_string_lossy(), list.path.to_string_lossy());
        let remote = cloud.remote();
        let mut args = vec![command, &*root, &remote, "--one-way", "--combined", "-"];
        args.extend(["--files-from-raw", &*listed]);
        // Reading copies back holds a part of each in memory: a few at once.
        let together = super::transfers::compared_at_once(cloud).filter(|_| !download);
        args.extend(named);
        args.extend(together.iter().chain(&self.pace).map(String::as_str));
        if download {
            args.push("--download");
        }
        let output = self.output(&args)?;
        let stdout = String::from_utf8_lossy(&output.stdout);
        if stdout.trim().is_empty() && !output.status.success() {
            bail!("couldn't check {}: {}", cloud.name, said(&output));
        }
        let unsummed = match download {
            true => Some(0),
            false => unsummed(&String::from_utf8_lossy(&output.stderr)),
        };
        Ok((parse_combined(&stdout, files), unsummed))
    }

    /// Which of `files` have a checksum in `cloud`, whoever computed it.
    pub(super) fn with_a_sum(
        &self,
        cloud: &There,
        files: &[String],
    ) -> anyhow::Result<std::collections::HashSet<String>> {
        self.listed_sums(cloud, files, &[], |sums| {
            sums.values()
                .any(|sum| sum.as_str().is_some_and(|sum| !sum.is_empty()))
        })
    }

    /// Which of `files` have, in S3 `cloud`, a checksum S3 computed rather
    /// than one their uploader set. rclone takes an object's MD5 from its
    /// `md5chksum` metadata, which S3 never checks against the contents,
    /// whenever the ETag isn't an MD5 (an upload in parts, SSE-KMS).
    /// Listed treating no ETag as an MD5, so an object's MD5 shows only
    /// when it is in that metadata: one HEAD request per file, nothing
    /// read. A file the listing leaves out isn't trusted.
    pub(super) fn hashed_by_storage(
        &self,
        cloud: &There,
        files: &[String],
    ) -> anyhow::Result<std::collections::HashSet<String>> {
        let only_theirs = ["--hash-type", "md5", "--s3-directory-bucket"];
        self.listed_sums(cloud, files, &only_theirs, |sums| {
            sums.get("md5")
                .and_then(serde_json::Value::as_str)
                .is_none_or(str::is_empty)
        })
    }

    /// Which of `files` are in `cloud` with checksums that are `right`, as
    /// a listing with `more` options gives them.
    fn listed_sums(
        &self,
        cloud: &There,
        files: &[String],
        more: &[&str],
        right: impl Fn(&serde_json::Map<String, serde_json::Value>) -> bool,
    ) -> anyhow::Result<std::collections::HashSet<String>> {
        let stored = if cloud.encrypted {
            self.encrypted_names(cloud, files)?
        } else {
            files.to_vec()
        };
        let list = self.file_list(&stored)?;
        let (listed, remote) = (list.path.to_string_lossy(), cloud.plain_remote());
        let mut args = vec![
            "lsjson",
            "-R",
            "--files-only",
            "--no-mimetype",
            "--no-modtime",
        ];
        args.push("--hash");
        args.extend(more);
        let named = super::transfers::named_at_once(cloud);
        args.extend(named.iter().chain(&self.pace).map(String::as_str));
        args.extend(["--files-from-raw", &*listed, &remote]);
        let output = self.run(&args)?;
        let items: Vec<serde_json::Value> =
            serde_json::from_slice(&output.stdout).within("reading rclone's listing")?;
        let none = serde_json::Map::new();
        let found: std::collections::HashSet<&str> = items
            .iter()
            .filter(|item| right(item["Hashes"].as_object().unwrap_or(&none)))
            .filter_map(|item| item["Path"].as_str())
            .collect();
        Ok(stored
            .iter()
            .zip(files)
            .filter(|(name, _)| found.contains(name.as_str()))
            .map(|(_, file)| file.clone())
            .collect())
    }
}

/// How many copies rclone's check, which `said` this, compared by size
/// alone: none when it says some were, and not how many.
fn unsummed(said: &str) -> Option<usize> {
    let mut lines = said.lines();
    let Some((before, _)) = lines.find_map(|line| line.split_once(" hashes could not be checked"))
    else {
        return Some(0);
    };
    before.rsplit(' ').next()?.parse().ok()
}

/// Of `stored` (names in the bucket), those `listed` (what `rclone
/// backend list-multipart-uploads` prints: each bucket's uploads, each
/// with its `Key`, the bucket's path to it) has an upload begun on. A
/// key under a folder the cloud keeps its files in ends with the name.
/// None for what isn't such a listing.
pub(super) fn pending_in(
    listed: &str,
    stored: &[String],
) -> Option<std::collections::HashSet<String>> {
    let listed: serde_json::Value = serde_json::from_str(listed).ok()?;
    let keys: Vec<&str> = listed
        .as_object()?
        .values()
        .filter_map(serde_json::Value::as_array)
        .flatten()
        .filter_map(|upload| upload["Key"].as_str())
        .collect();
    Some(
        stored
            .iter()
            .filter(|name| {
                keys.iter()
                    .any(|key| key == name || key.ends_with(&format!("/{name}")))
            })
            .cloned()
            .collect(),
    )
}

/// Whether `cloud` is S3 storage, whose checksums can be what an
/// object's uploader set rather than computed from what it holds.
pub(super) fn uploader_hashes(cloud: &Cloud) -> bool {
    match cloud.kind {
        Kind::Aws | Kind::S3 => true,
        Kind::Rclone => cloud.backend.as_deref() == Some("s3"),
        Kind::Gcp | Kind::Drive => false,
    }
}

/// The file `path` in `cloud`, as rclone names it.
pub(super) fn object(cloud: &There, path: &str) -> String {
    let remote = cloud.remote();
    if remote.ends_with(':') {
        format!("{remote}{path}")
    } else {
        format!("{remote}/{path}")
    }
}

/// Link's folder in `cloud`, as rclone names it.
fn object_dir(cloud: &There) -> String {
    object(cloud, ".link")
}

/// A file listing paths for `--files-from-raw`, deleted when dropped.
pub(super) struct FileList {
    pub(super) path: PathBuf,
}

impl FileList {
    /// `files`, listed in the file `path`, readable by you alone.
    pub(super) fn new(path: PathBuf, files: &[String]) -> anyhow::Result<Self> {
        for file in files {
            ensure!(
                !file.contains(['\n', '\r']),
                "{file:?}: a name with a line break can't be sent"
            );
        }
        if let Some(dir) = path.parent() {
            link_files::create_private_dir(dir)?;
        }
        link_files::write_private(&path, files.join("\n").as_bytes())?;
        Ok(Self { path })
    }
}

impl Drop for FileList {
    fn drop(&mut self) {
        link_format::aside_unless_missing(&self.path, std::fs::remove_file(&self.path));
    }
}

/// rclone's flag for `class` on `cloud`.
pub(super) fn class_flag(cloud: &Cloud, class: &str) -> anyhow::Result<String> {
    Ok(match cloud.kind {
        Kind::Aws => format!("--s3-storage-class={class}"),
        Kind::Gcp => format!("--gcs-storage-class={class}"),
        Kind::S3 | Kind::Drive | Kind::Rclone => bail!("{} has no storage classes", cloud.name),
    })
}

/// Reads `check --combined` output: `= path` same, `+ path` only here
/// (missing there), `* path` differs, `! path` an error.
fn parse_combined(stdout: &str, files: &[String]) -> Vec<(String, Found)> {
    let mut found = std::collections::HashMap::new();
    for line in stdout.lines() {
        let Some((mark, path)) = line.split_once(' ') else {
            continue;
        };
        let result = match mark {
            "=" => Found::Same,
            "+" => Found::Missing,
            "*" => Found::Differs,
            "!" => Found::Error("couldn't read or hash it".into()),
            _ => continue,
        };
        found.insert(path.to_string(), result);
    }
    files
        .iter()
        .map(|file| {
            let result = found
                .remove(file)
                .unwrap_or_else(|| Found::Error("not checked".into()));
            (file.clone(), result)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uploads_begun_are_read_from_the_listing() {
        let listed = r#"{"bucket": [{"Key": "personal/photos/a.jpg", "UploadId": "x"},
            {"Key": "other.jpg"}], "empty": []}"#;
        let stored = [
            "photos/a.jpg".to_string(),
            "photos/b.jpg".into(),
            "other.jpg".into(),
        ];
        let found = pending_in(listed, &stored).unwrap();
        assert!(found.contains("photos/a.jpg") && found.contains("other.jpg"));
        assert!(!found.contains("photos/b.jpg"));
        assert!(pending_in("{}", &stored).unwrap().is_empty());
        assert!(pending_in("not json", &stored).is_none());
    }

    #[test]
    fn reads_check_output() {
        let files: Vec<String> = ["a", "b c", "d", "e", "f"].map(String::from).into();
        let out = "= a\n+ b c\n* d\n! e\n- only-there\n";
        assert_eq!(
            parse_combined(out, &files),
            [
                ("a".into(), Found::Same),
                ("b c".into(), Found::Missing),
                ("d".into(), Found::Differs),
                ("e".into(), Found::Error("couldn't read or hash it".into())),
                ("f".into(), Found::Error("not checked".into())),
            ]
        );
    }

    #[test]
    fn names_objects() {
        let mut cloud = Cloud {
            name: "aws".into(),
            kind: Kind::Aws,
            folder: "personal".into(),
            bucket: "b".into(),
            region: None,
            path: None,
            drive: None,
            backend: None,
            encrypted: false,
        };
        assert_eq!(object(&cloud.there().unwrap(), ".link/x"), "aws:b/.link/x");
        cloud.encrypted = true;
        assert_eq!(
            object(&cloud.there().unwrap(), ".link/x"),
            "aws-personal-crypt:.link/x"
        );
    }
}
