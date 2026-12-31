//! rclone as the [`Engine`]: files sent and checked, listed, downloaded,
//! restored, deleted and shared.

use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::constants::{COPIED_AT_ONCE, LISTED_AT_ONCE, SMALL_AT_ONCE, SMALL_FILE};
use link_files::nofollow::Dir;
use link_format::WithinExt;

/// Whether `a` and `b` are the same file on disk (links followed).
fn same_file(a: &Path, b: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        match (std::fs::metadata(a), std::fs::metadata(b)) {
            (Ok(a), Ok(b)) => a.dev() == b.dev() && a.ino() == b.ino(),
            _ => false,
        }
    }
    #[cfg(not(unix))]
    {
        matches!((a.canonicalize(), b.canonicalize()), (Ok(a), Ok(b)) if a == b)
    }
}

/// What has the engine send or get `small` files many at once in `cloud`,
/// since each request takes as long however small its file. The user's own
/// flags come after, and win. None is read ahead of what's sent, which
/// would hold each whole in memory and gains nothing on one so small.
fn at_once(cloud: &There, small: bool) -> Vec<String> {
    match compared_at_once(cloud).filter(|_| small) {
        Some(checkers) => vec![
            checkers,
            format!("--transfers={SMALL_AT_ONCE}"),
            "--buffer-size=0".to_string(),
        ],
        None => Vec::new(),
    }
}

/// What has the engine compare many files at once in `cloud`: only a
/// bucket takes so many, where other storage may refuse that many sign-ins.
pub(super) fn compared_at_once(cloud: &There) -> Option<String> {
    let bucket = cloud.kind == Kind::Gcp || uploader_hashes(cloud);
    bucket.then(|| format!("--checkers={SMALL_AT_ONCE}"))
}

/// What has a listing of files by name ask for them many at once: each by
/// its own name then, as the engine otherwise lists their folders and asks
/// a bucket for one object's time or checksum after another's.
pub(super) fn named_at_once(cloud: &There) -> Vec<String> {
    let checkers = compared_at_once(cloud);
    let named = checkers.is_some().then(|| "--no-traverse".to_string());
    named.into_iter().chain(checkers).collect()
}

/// The flag that has the engine ask `cloud` for each of `files`' copies by
/// name, where listing the folders they're in, a thousand names a request,
/// a folder's one after another, would take as long: a few files, or a
/// folder larger than any. A bucket's folder is taken to hold what the one
/// here, in `root`, does.
pub(super) fn named_if_crowded(
    cloud: &There,
    root: &Path,
    files: &[String],
) -> Option<&'static str> {
    compared_at_once(cloud)?;
    let folders: std::collections::BTreeSet<&str> = files
        .iter()
        .map(|file| file.rsplit_once('/').map_or("", |(folder, _)| folder))
        .collect();
    let (mut most, mut all) = (0, 0);
    for folder in folders {
        // One that isn't here yet has nothing to tell by.
        let held = std::fs::read_dir(root.join(folder)).map_or(0, Iterator::count);
        let requests = held / LISTED_AT_ONCE + 1;
        most = most.max(requests);
        all += requests;
    }
    let listing = most.max(all.div_ceil(SMALL_AT_ONCE));
    (listing >= files.len().div_ceil(SMALL_AT_ONCE)).then_some("--no-traverse")
}

/// `files` of `cloud`'s bucket copied from `drive` to the folder `root` by
/// Link, not rclone, which opens each by its path: whoever else writes on
/// the drive could have it follow a link to a file of this computer's, and
/// the next push would send that. An encrypted drive has no such file:
/// what isn't encrypted with its password doesn't open.
fn copy_from(
    drive: &crate::drives::Drive,
    cloud: &There,
    root: &Path,
    files: &[String],
    options: &Download,
) -> anyhow::Result<()> {
    if options.keeping.none {
        return Ok(());
    }
    if !options.flags.is_empty() {
        crate::said::note(link_format::sentence!(
            "Link copies the files from {} itself, so these do nothing: {}.",
            link_format::Name::new("storage", cloud.name.clone()),
            link_format::Foreign::new(&options.flags.join(" "))
        ));
    }
    let to = Dir::open(root).within(format!("opening {}", root.display()))?;
    // A few at once: on a drive reached over a network, each waits.
    let next = AtomicUsize::new(0);
    let copy = || {
        let mut all_came = true;
        while let Some(file) = files.get(next.fetch_add(1, Ordering::Relaxed)) {
            if let Err(err) = drive.copy_out(&cloud.bucket, file, &to) {
                all_came = false;
                crate::said::warn(
                    link_format::sentence!("{} didn't come.", link_format::Foreign::new(file)),
                    &err,
                );
            }
        }
        all_came
    };
    let all_came = std::thread::scope(|scope| {
        let copying: Vec<_> = (0..COPIED_AT_ONCE.min(files.len()))
            .map(|_| scope.spawn(copy))
            .collect();
        // One that stopped unexpectedly brought not all it took.
        let came: Vec<bool> = copying
            .into_iter()
            .map(|one| one.join().unwrap_or(false))
            .collect();
        came.into_iter().all(|came| came)
    });
    ensure!(
        all_came,
        "some files didn't come back from {} (above)",
        cloud.name
    );
    Ok(())
}

/// `files` but those `linked` says a link stands in the way of.
fn unlinked(files: &[String], linked: &std::collections::HashMap<String, String>) -> Vec<String> {
    let reached = files.iter().filter(|file| !linked.contains_key(*file));
    reached.cloned().collect()
}

/// The folder `under` of `remote`, as rclone names it: "" for all of it.
fn below(remote: String, under: &str) -> String {
    match (under, remote.ends_with(':')) {
        ("", _) => remote,
        (_, true) => format!("{remote}{under}"),
        (_, false) => format!("{remote}/{under}"),
    }
}

/// The path in the bucket of `listed`, by a listing of the folder `under`.
fn in_bucket(under: &str, listed: &str) -> String {
    match under {
        "" => listed.to_string(),
        _ => format!("{under}/{listed}"),
    }
}

/// What `rclone lsjson` says of a copy that changes whenever it's written
/// again: its modification time, and each checksum it lists.
fn stamp_of(item: &serde_json::Value) -> Option<String> {
    let mut stamp = item["ModTime"]
        .as_str()
        .filter(|t| !t.is_empty())?
        .to_string();
    for (kind, sum) in item["Hashes"].as_object().into_iter().flatten() {
        if let Some(sum) = sum.as_str().filter(|s| !s.is_empty()) {
            stamp.push_str(&format!(" {kind}:{sum}"));
        }
    }
    Some(stamp)
}

impl Rclone {
    /// Whether a listing of `remote` gives its checksums without reading
    /// each file: it has some, and they're kept, not computed (a drive
    /// computes them, reading every file).
    fn hashes_listed(&self, remote: &str) -> anyhow::Result<bool> {
        let slow = self.features(remote)?["Features"]["SlowHash"].as_bool() == Some(true);
        Ok(!slow && !self.hashes(remote)?.is_empty())
    }
}

impl Rclone {
    /// Of `files`, those `cloud` has no copy of, each asked for by name:
    /// none when it wouldn't say of one.
    fn lacking(&self, cloud: &There, files: &[String]) -> anyhow::Result<Option<Vec<String>>> {
        let list = self.file_list(files)?;
        let (listed, remote) = (list.path.to_string_lossy(), cloud.remote());
        let mut args = vec!["lsjson", "-R", "--files-only", "--no-mimetype"];
        args.extend(["--no-modtime", "--files-from-raw", &*listed]);
        let named = named_at_once(cloud);
        args.extend(named.iter().chain(&self.pace).map(String::as_str));
        // Listing the folder instead always does: no long wait for this.
        args.extend(["--low-level-retries", "2", &remote]);
        let output = self.output(&args)?;
        if !output.status.success() {
            return Ok(None);
        }
        let items: Vec<serde_json::Value> =
            serde_json::from_slice(&output.stdout).within("reading rclone's listing")?;
        let there: std::collections::HashSet<&str> = items
            .iter()
            .filter_map(|item| item["Path"].as_str())
            .collect();
        let lacking = files.iter().filter(|file| !there.contains(file.as_str()));
        Ok(Some(lacking.cloned().collect()))
    }

    /// `files` but those whose copy in `cloud` has a checksum, which the
    /// engine compared: it had a reason to leave them. An encrypted
    /// cloud's show it none.
    fn without_a_sum(&self, cloud: &There, files: Vec<String>) -> anyhow::Result<Vec<String>> {
        let remote = cloud.plain_remote();
        if cloud.encrypted || files.is_empty() || self.hashes(&remote)?.is_empty() {
            return Ok(files);
        }
        // Those it would compute by reading each, it has of every copy.
        if !self.hashes_listed(&remote)? {
            return Ok(Vec::new());
        }
        let summed = self.with_a_sum(cloud, &files)?;
        Ok(files.into_iter().filter(|f| !summed.contains(f)).collect())
    }

    /// Asks what each thread that uses `cloud` would otherwise ask again:
    /// an error is asked again, and said, there.
    fn asked_first(&self, cloud: &Cloud) {
        let asked = cloud.while_there(|cloud| {
            self.sign_ins_for(&[&cloud.remote()])?;
            self.hashes(&cloud.plain_remote())
        });
        link_format::Reported::reported(asked, "ask a cloud's sign-in and checksums");
    }
}

impl Engine for Rclone {
    /// Clouds side by side, each in a thread with an engine of its own,
    /// after asking here, one at a time, what each would otherwise ask
    /// again: the Keychain, sign-ins, and which checksums a cloud has.
    fn send_and_check(&self, root: &Path, sending: &[Sending]) -> Vec<Sent> {
        if sending.len() < 2 {
            return sending
                .iter()
                .map(|one| send_and_check_one(self, root, one))
                .collect();
        }
        // An error here is asked again, and said, in each thread.
        link_format::Reported::reported(self.keychain_settings(), "read the keychain's settings");
        for one in sending {
            self.asked_first(one.cloud);
        }
        std::thread::scope(|scope| {
            let threads: Vec<_> = sending
                .iter()
                .map(|one| {
                    let mut engine = self.duplicate();
                    engine.beside = Some(one.cloud.name.clone());
                    scope.spawn(move || send_and_check_one(&engine, root, one))
                })
                .collect();
            threads
                .into_iter()
                .zip(sending)
                .map(|(thread, one)| {
                    thread.join().unwrap_or_else(|_| Sent {
                        failed: None,
                        checked: Err(anyhow::anyhow!(
                            "sending to {} stopped unexpectedly",
                            one.cloud.name
                        )),
                    })
                })
                .collect()
        })
    }

    fn linked(
        &self,
        cloud: &Cloud,
        files: &[String],
    ) -> anyhow::Result<std::collections::HashMap<String, String>> {
        cloud.while_there(|cloud| Rclone::linked(self, cloud, files, true))
    }

    /// As [`Engine::send_and_check`]: each cloud in a thread with an
    /// engine of its own, what every cloud asks for warmed once first. A
    /// cloud whose thread stops unexpectedly is left out.
    fn each_cloud(&self, clouds: &[Cloud], each: &(dyn Fn(&dyn Engine, usize) + Sync)) {
        if clouds.len() < 2 {
            for i in 0..clouds.len() {
                each(self, i);
            }
            return;
        }
        // An error here is asked again, and said, in each thread.
        link_format::Reported::reported(self.keychain_settings(), "read the keychain's settings");
        for cloud in clouds {
            self.asked_first(cloud);
        }
        std::thread::scope(|scope| {
            let threads: Vec<_> = clouds
                .iter()
                .enumerate()
                .map(|(i, cloud)| {
                    let mut engine = self.duplicate();
                    engine.beside = Some(cloud.name.clone());
                    scope.spawn(move || each(&engine, i))
                })
                .collect();
            for thread in threads {
                if thread.join().is_err() {
                    link_format::aside_failed("wait for a thread in each cloud", &"it panicked");
                }
            }
        });
    }

    fn upload(
        &self,
        cloud: &Cloud,
        root: &Path,
        files: &[String],
        options: &Upload,
    ) -> anyhow::Result<()> {
        cloud.while_there(|cloud| {
            // Said of each by the check after: nothing goes where they lead.
            let linked = self.linked(cloud, files, false)?;
            let mut files = unlinked(files, &linked);
            if options.whatever {
                files = self.without_a_sum(cloud, files)?;
            }
            if files.is_empty() {
                return Ok(());
            }
            // One that's gone by now is rclone's to say.
            let is_small = |file: &String| {
                let there = root.join(file).metadata();
                there.is_ok_and(|there| there.len() <= SMALL_FILE)
            };
            let (small, large): (Vec<String>, Vec<String>) = files.into_iter().partition(is_small);
            let folder = root;
            let root = root.to_string_lossy();
            let remote = cloud.remote();
            let mut args = vec!["copy", &*root, &remote];
            if options.whatever {
                args.push("--ignore-times");
            } else if !options.replace {
                args.extend(["--checksum", "--immutable"]);
            } else if !cloud.encrypted {
                // An encrypted cloud shows rclone no checksum, so it would
                // compare sizes alone and keep a copy whose size didn't
                // change: a replace compares times and sizes there instead.
                args.push("--checksum");
            }
            let flag;
            if let Some(class) = &options.class {
                flag = class_flag(cloud, class)?;
                args.push(&flag);
            }
            let mut sent = true;
            // Asked for by name, a copy its cloud won't answer for is taken
            // for none, and written over.
            let any_goes = options.replace && !crate::keeping::leaves(&options.flags);
            for (mut files, small) in [(small, true), (large, false)] {
                if files.is_empty() {
                    continue;
                }
                let together = at_once(cloud, small);
                let mut args = args.clone();
                let mut named = named_if_crowded(cloud, folder, &files);
                if named.is_some() && !any_goes {
                    let lacking = match options.replace {
                        true => None,
                        false => self.lacking(cloud, &files)?,
                    };
                    match lacking {
                        // One that's there stays: the check says whether
                        // it's the same.
                        Some(lacking) => files = lacking,
                        // Listed, each is seen.
                        None => named = None,
                    }
                    if files.is_empty() {
                        continue;
                    }
                }
                if let Some(named) = named {
                    // With no listing to say the bucket is there, the engine
                    // would make it, which a key may not be allowed.
                    args.extend([named, "--s3-no-check-bucket", "--gcs-no-check-bucket"]);
                }
                args.extend(together.iter().map(String::as_str));
                args.extend(options.flags.iter().map(String::as_str));
                sent &= self.run_shown(Some(cloud), &args, &files)?;
            }
            ensure!(sent, "some files didn't reach {} (above)", cloud.name);
            Ok(())
        })
    }

    fn pending(
        &self,
        cloud: &Cloud,
        files: &[String],
    ) -> anyhow::Result<Option<std::collections::HashSet<String>>> {
        cloud.while_there(|cloud| {
            if !uploader_hashes(cloud) || files.is_empty() {
                return Ok(Some(Default::default()));
            }
            let stored = if cloud.encrypted {
                self.encrypted_names(cloud, files)?
            } else {
                files.to_vec()
            };
            let output =
                self.output(&["backend", "list-multipart-uploads", &cloud.plain_remote()])?;
            let listed = match output.status.success() {
                true => String::from_utf8_lossy(&output.stdout).into_owned(),
                // rclone's own S3 server answers a bucket with none so.
                false if said(&output).contains("NoSuchUpload") => "{}".into(),
                false => return Ok(None),
            };
            Ok(pending_in(&listed, &stored).map(|keys| {
                stored
                    .iter()
                    .zip(files)
                    .filter(|(name, _)| keys.contains(name.as_str()))
                    .map(|(_, file)| file.clone())
                    .collect()
            }))
        })
    }

    fn check(
        &self,
        cloud: &Cloud,
        root: &Path,
        files: &[String],
        proof: Proof,
    ) -> anyhow::Result<Vec<(String, Found)>> {
        cloud.while_there(|cloud| {
            if files.is_empty() {
                return Ok(Vec::new());
            }
            let linked = self.linked(cloud, files, true)?;
            let (all, unlinked) = (files, unlinked(files, &linked));
            let files = &unlinked[..];
            // No checksums where the copies are stored: read them back. To
            // delete on, also those whose checksum their uploader set.
            let (read, by_sum): (Vec<String>, Vec<String>) =
                if self.hashes(&cloud.plain_remote())?.is_empty() {
                    match proof {
                        Proof::Reported => (Vec::new(), Vec::new()),
                        _ => (files.to_vec(), Vec::new()),
                    }
                } else if proof == Proof::ToDelete && uploader_hashes(cloud) {
                    let trusted = self.hashed_by_storage(cloud, files)?;
                    files
                        .iter()
                        .cloned()
                        .partition(|file| !trusted.contains(file))
                } else {
                    (Vec::new(), files.to_vec())
                };
            let mut found = std::collections::HashMap::new();
            for (names, download) in [(by_sum, false), (read, true)] {
                if !names.is_empty() {
                    found.extend(self.compare(cloud, root, &names, download, proof)?);
                }
            }
            found.extend(
                linked
                    .into_iter()
                    .map(|(file, why)| (file, Found::Error(why))),
            );
            let mut results: Vec<(String, Found)> = all
                .iter()
                .map(|file| {
                    let result = found
                        .remove(file)
                        .unwrap_or_else(|| Found::Error("not checked".into()));
                    (file.clone(), result)
                })
                .collect();
            // A "copy" in a drive cloud that is this very file (a second
            // name of it) is no copy at all.
            if let (Kind::Drive, false, Some(path)) = (cloud.kind, cloud.encrypted, &cloud.path) {
                let stored = Path::new(path).join(&cloud.bucket);
                for (file, found) in &mut results {
                    if *found == Found::Same && same_file(&root.join(&*file), &stored.join(&*file))
                    {
                        *found = Found::Error("the copy is this same file, by another name".into());
                    }
                }
            }
            Ok(results)
        })
    }

    fn written(
        &self,
        cloud: &Cloud,
        under: &str,
    ) -> anyhow::Result<Option<std::collections::HashMap<String, Written>>> {
        cloud.while_there(|cloud| {
            if !uploader_hashes(cloud) {
                return Ok(None);
            }
            // The time S3 wrote each object, from the listing: no request per
            // object, nothing read; only the folder the files cleaned are in.
            let remote = cloud.remote();
            let remote = below(remote, under);
            let output = self.run(&[
                "lsjson",
                "-R",
                "--files-only",
                "--no-mimetype",
                "--fast-list",
                "--use-server-modtime",
                &remote,
            ])?;
            let items: Vec<serde_json::Value> =
                serde_json::from_slice(&output.stdout).within("reading rclone's listing")?;
            Ok(Some(
                items
                    .into_iter()
                    .filter_map(|item| {
                        let path = in_bucket(under, item["Path"].as_str()?);
                        let written = Written {
                            size: item["Size"].as_u64()?,
                            at: item["ModTime"]
                                .as_str()
                                .filter(|t| !t.is_empty())?
                                .to_string(),
                        };
                        Some((path, written))
                    })
                    .collect(),
            ))
        })
    }

    fn list(&self, cloud: &Cloud, under: &str) -> anyhow::Result<Vec<Listed>> {
        cloud.while_there(|cloud| {
            let remote = below(cloud.remote(), under);
            let mut args = vec![
                "lsjson",
                "-R",
                "--files-only",
                "--no-mimetype",
                "--fast-list",
            ];
            if self.hashes_listed(&cloud.remote())? {
                args.push("--hash");
            }
            args.extend(self.pace.iter().map(String::as_str));
            args.push(&remote);
            let output = self.run(&args)?;
            let items: Vec<serde_json::Value> =
                serde_json::from_slice(&output.stdout).within("reading rclone's listing")?;
            Ok(items
                .into_iter()
                .filter_map(|item| {
                    let path = in_bucket(under, item["Path"].as_str()?);
                    if path.starts_with(".link/") {
                        return None;
                    }
                    Some(Listed {
                        stamp: stamp_of(&item),
                        path,
                        size: item["Size"].as_u64().unwrap_or(0),
                        class: item["Tier"]
                            .as_str()
                            .filter(|t| !t.is_empty())
                            .map(str::to_string),
                    })
                })
                .collect())
        })
    }

    fn stamps(
        &self,
        cloud: &Cloud,
        files: &[String],
    ) -> anyhow::Result<std::collections::HashMap<String, String>> {
        cloud.while_there(|cloud| {
            if files.is_empty() {
                return Ok(Default::default());
            }
            let remote = cloud.remote();
            let list = self.file_list(files)?;
            let list_path = list.path.to_string_lossy();
            let mut args = vec![
                "lsjson",
                "-R",
                "--files-only",
                "--no-mimetype",
                "--files-from-raw",
                &list_path,
            ];
            if self.hashes_listed(&remote)? {
                args.push("--hash");
            }
            let named = named_at_once(cloud);
            args.extend(named.iter().chain(&self.pace).map(String::as_str));
            args.push(&remote);
            let output = self.run(&args)?;
            let items: Vec<serde_json::Value> =
                serde_json::from_slice(&output.stdout).within("reading rclone's listing")?;
            Ok(items
                .iter()
                .filter_map(|item| Some((item["Path"].as_str()?.to_string(), stamp_of(item)?)))
                .collect())
        })
    }

    fn aside(&self) -> anyhow::Result<std::path::PathBuf> {
        self.gathering()
    }

    fn download(
        &self,
        cloud: &Cloud,
        root: &Path,
        files: &[String],
        options: &Download,
    ) -> anyhow::Result<()> {
        cloud.while_there(|cloud| {
            if let Some(drive) = cloud.drive().filter(|_| !cloud.encrypted) {
                return copy_from(drive, cloud, root, files, options);
            }
            let folder = root;
            let root = root.to_string_lossy();
            let remote = cloud.remote();
            let mut args = vec!["copy", &*remote, &*root, "--checksum"];
            if !options.replace {
                args.push("--immutable");
            }
            let together = at_once(cloud, options.small);
            args.extend(together.iter().map(String::as_str));
            args.extend(options.flags.iter().map(String::as_str));
            let linked = self.linked(cloud, files, true)?;
            let unlinked = unlinked(files, &linked);
            args.extend(named_if_crowded(cloud, folder, &unlinked));
            let came = unlinked.is_empty() || self.run_shown(None, &args, &unlinked)?;
            if let Some(why) = linked.into_values().min() {
                bail!("{why}");
            }
            ensure!(
                came,
                "some files didn't come back from {} (above)",
                cloud.name
            );
            Ok(())
        })
    }

    fn restore(&self, cloud: &Cloud, files: &[String]) -> anyhow::Result<()> {
        cloud.while_there(|cloud| {
            let (remote, files) = if cloud.encrypted {
                (cloud.plain_remote(), self.encrypted_names(cloud, files)?)
            } else {
                (cloud.remote(), files.to_vec())
            };
            let list = self.file_list(&files)?;
            let list_path = list.path.to_string_lossy();
            self.run(&[
                "backend",
                "restore",
                &remote,
                "--files-from-raw",
                &list_path,
                "-o",
                "priority=Standard",
                "-o",
                "lifetime=7",
            ])?;
            Ok(())
        })
    }

    fn delete(&self, cloud: &Cloud, files: &[String]) -> anyhow::Result<()> {
        cloud.while_there(|cloud| {
            let mut refused = None;
            if let Some((account, _)) = self.reads_only(&cloud.name)? {
                refused = self.delete_through(&account, cloud, files)?;
                if refused.is_none() {
                    return Ok(());
                }
            }
            if let Some(why) = self.linked(cloud, files, false)?.into_values().min() {
                bail!("{why}");
            }
            let remote = cloud.remote();
            if !self.run_shown(Some(cloud), &["delete", &remote], files)? {
                let mut err =
                    anyhow::anyhow!("some files weren't deleted from {} (above)", cloud.name);
                if let Some(said) = refused {
                    err = err.context(format!("its account reads only, and refused: {said:#}"));
                }
                return Err(err);
            }
            Ok(())
        })
    }

    fn link(&self, cloud: &Cloud, file: &str, expires: Duration) -> anyhow::Result<String> {
        cloud.while_there(|cloud| {
            ensure!(
                !cloud.encrypted,
                "{} is encrypted: a link would hand out what only its password reads",
                cloud.name
            );
            let expire = format!("{}s", expires.as_secs());
            // AWS's SDK otherwise signs `x-amz-checksum-mode` into the URL, a
            // header no browser sends: S3 then refuses every visitor.
            let output = self
                .command(&["link", "--expire", &expire, &object(cloud, file)])?
                .env("AWS_RESPONSE_CHECKSUM_VALIDATION", "when_required")
                .stdin(Stdio::null())
                .output()
                .within("running rclone")?;
            ensure!(output.status.success(), "{}", said(&output));
            let stdout = String::from_utf8_lossy(&output.stdout);
            let url = stdout.lines().rev().map(str::trim).find(|l| !l.is_empty());
            match url {
                Some(url) if url.starts_with("https://") || url.starts_with("http://") => {
                    Ok(url.to_string())
                }
                _ => bail!("rclone gave no link for {file} in {}", cloud.name),
            }
        })
    }
}
