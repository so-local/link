//! Running rclone: each command gets a config file of only the sections it
//! reaches, the Keychain's settings and the account's sign-ins, and nothing
//! of the shell's own setup; the files of runs that died are swept.

use super::*;
use link_files::nofollow::Dir;
use link_format::WithinExt;

/// How a run waits on a cloud a command can go on without: seconds to
/// connect and for an answer, and tries in all.
const BRIEF: [&str; 8] = [
    "--contimeout",
    "5s",
    "--timeout",
    "20s",
    "--retries",
    "2",
    "--low-level-retries",
    "2",
];

/// `output`, or what it said when it didn't succeed.
fn done(output: Output) -> anyhow::Result<Output> {
    if !output.status.success() {
        bail!("{}", said(&output));
    }
    Ok(output)
}

/// `command`'s child holds `lock` open until it ends, and with it the
/// `flock` on it. Only that child does: it stays closed on exec here.
pub(super) fn holding(command: &mut Command, lock: &std::fs::File) -> anyhow::Result<()> {
    use std::os::fd::AsRawFd;
    use std::os::unix::process::CommandExt;
    let lock = lock.try_clone().within("holding a lock for rclone")?;
    // SAFETY: in the child, before it runs the program: only fcntl, on a
    // descriptor the closure owns.
    unsafe {
        command.pre_exec(
            move || match libc::fcntl(lock.as_raw_fd(), libc::F_SETFD, 0) {
                0 => Ok(()),
                _ => Err(std::io::Error::last_os_error()),
            },
        );
    }
    Ok(())
}

impl Rclone {
    /// rclone with `args`, and the sign-in of each account the clouds
    /// they name sign in as.
    pub(super) fn command(&self, args: &[&str]) -> anyhow::Result<Command> {
        self.command_on(args, None, None)
    }

    /// [`Rclone::command`] for a run that writes or deletes in `cloud`: on
    /// a drive, held to the bucket's own folder ([`only_in`]), which a
    /// link put there meanwhile leads out of.
    pub(super) fn command_writing(&self, cloud: &There, args: &[&str]) -> anyhow::Result<Command> {
        self.command_on(args, None, cloud.folder()?.as_ref())
    }

    /// [`Rclone::command`], its config file `setup` where that's given, and
    /// writing only in `folder` where that is.
    pub(super) fn command_on(
        &self,
        args: &[&str],
        setup: Option<&Path>,
        folder: Option<&Dir>,
    ) -> anyhow::Result<Command> {
        let mut command = match folder {
            Some(folder) => only_in::command(&self.program, folder)?,
            None => link_secretive::process::command(&self.program),
        };
        // Ended with this process, however it ends (killed outright too):
        // never left sending on its own. Each run is started and waited
        // for on one thread.
        link_secretive::process::ends_with_parent(&mut command, libc::SIGTERM);
        let sign_ins = self.sign_ins_for(args)?;
        for (key, _) in std::env::vars_os() {
            let name = key.to_string_lossy();
            let theirs = !sign_ins.is_empty()
                && (name.starts_with("AWS_") || name == "GOOGLE_APPLICATION_CREDENTIALS");
            if name.starts_with("RCLONE_") || theirs {
                command.env_remove(key);
            }
        }
        // Only the sections this run reaches, secrets and all, in a file
        // of its own: never another cloud's or folder's key, and none in
        // its environment. rclone's own setup writes the config file.
        let config = match (setup, args.first()) {
            (Some(config), _) => config.to_path_buf(),
            (None, Some(&"config")) => self.config.clone(),
            (None, _) => self.run_config(args, &sign_ins)?,
        };
        let mut set: BTreeMap<String, Secret> = BTreeMap::new();
        for (_, sign_in) in sign_ins {
            for (var, value) in &sign_in.env {
                ensure!(
                    set.get(var).is_none_or(|v| v == value),
                    "these clouds sign in as different accounts in a way that can't mix in one \
                     run: one at a time"
                );
                set.insert(var.clone(), value.duplicate());
                // A cloud's sign-in, as rclone's cloud reads it: from its
                // environment (AWS's keys, Google's credentials file).
                link_secretive::process::give(&mut command, var, value);
            }
        }
        command.arg("--config").arg(&config);
        command.arg("--ask-password=false");
        if self.brief {
            command.args(BRIEF);
        }
        command.args(args);
        Ok(command)
    }

    /// The sections `args` name (`aws:bucket`, or its encryption's,
    /// `aws-personal-crypt:`) that sign in as an account, each with that
    /// account's sign-in.
    pub(super) fn sign_ins_for(
        &self,
        args: &[&str],
    ) -> anyhow::Result<Vec<(String, link_cloud_contract::Reply)>> {
        let named = named_sections(args);
        if named.is_empty() {
            return Ok(Vec::new());
        }
        let accounts = self.accounts()?;
        // A section is the cloud's whose name it starts with the longest:
        // `aws-job-personal-crypt` is cloud `aws-job`'s, not `aws`'s.
        let mut clouds: Vec<String> =
            Clouds::load_from(&self.config.with_file_name("clouds.toml"))?
                .clouds
                .into_iter()
                .map(|c| c.name)
                .chain(accounts.keys().cloned())
                .collect();
        clouds.sort_by_key(|c| std::cmp::Reverse(c.len()));
        let whose = |section: &str| clouds.iter().find(|c| is_of(section, c)).cloned();
        let mut found = Vec::new();
        for (cloud, account) in accounts {
            if !named
                .iter()
                .any(|section| whose(section).as_deref() == Some(cloud.as_str()))
            {
                continue;
            }
            let sign_in = self
                .sign_in(&account)
                .within(format!("signing {cloud} in as the account {account}"))?;
            found.push((cloud, sign_in));
        }
        Ok(found)
    }

    /// A config file for one run with `args`: the sections they name, and
    /// each remote one of those wraps (`remote = <section>:...`), with
    /// their secrets from the config file and the Keychain and the keys
    /// `sign_ins` give, written private beside the config file. Read back
    /// once the run is done ([`Rclone::settle_runs`]).
    fn run_config(
        &self,
        args: &[&str],
        sign_ins: &[(String, link_cloud_contract::Reply)],
    ) -> anyhow::Result<PathBuf> {
        self.settle_runs();
        let keychain = self.keychain_settings()?;
        let mut wanted: Vec<String> = named_sections(args)
            .into_iter()
            .map(str::to_string)
            .collect();
        let mut written: Vec<(String, Vec<(String, String)>)> = Vec::new();
        while let Some(name) = wanted.pop() {
            if written.iter().any(|(n, _)| *n == name) {
                continue;
            }
            let Some(mut settings) = file_section(&self.config, &name)? else {
                continue;
            };
            for (section, key, value) in &keychain {
                if *section == name {
                    settings.push((key.clone(), value.expose_owned()));
                }
            }
            for (key, value) in &settings {
                if key == "remote" || key == "upstreams" {
                    wanted.extend(
                        value
                            .split_whitespace()
                            .filter_map(|part| part.split_once(':'))
                            .map(|(section, _)| section.to_string())
                            .filter(|section| !section.is_empty()),
                    );
                }
            }
            written.push((name, settings));
        }
        let mut given = written.clone();
        let mut added = Vec::new();
        for (section, sign_in) in sign_ins {
            let Some((_, settings)) = given.iter_mut().find(|(n, _)| n == section) else {
                continue;
            };
            for (key, value) in sign_in.credential.iter() {
                if key != "type" {
                    settings.retain(|(k, _)| k != key);
                    settings.push((key.clone(), value.expose_owned()));
                    added.push((section.clone(), key.clone()));
                }
            }
        }
        let mut text = String::new();
        for (name, settings) in &given {
            text += &format!("[{name}]\n");
            for (key, value) in settings {
                ensure!(
                    !key.contains(['\n', '\r', '=']) && !value.contains(['\n', '\r']),
                    "a setting can't span lines"
                );
                text += &format!("{key} = {value}\n");
            }
            text.push('\n');
        }
        let path = self.run_path("conf")?;
        if let Some(dir) = path.parent() {
            link_files::create_private_dir(dir)?;
        }
        link_files::write_private(&path, text.as_bytes())?;
        self.runs.borrow_mut().push(Run {
            path: path.clone(),
            written,
            added,
        });
        Ok(path)
    }

    /// A path of its own in `runs`, beside the config file, for what a
    /// run is given: named by the lock this engine holds, so one it leaves
    /// is swept once it's gone ([`sweep_runs`]).
    pub(super) fn run_path(&self, extension: &str) -> anyhow::Result<PathBuf> {
        static RUNS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let runs = self.config.with_file_name("runs");
        let mut held = self.held.borrow_mut();
        let held = match &mut *held {
            Some(held) => held,
            none => none.insert(std::sync::Arc::new(Held::new(&runs)?)),
        };
        Ok(runs.join(format!(
            "rclone-{}-{}.{extension}",
            held.name,
            RUNS.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        )))
    }

    /// Where a push gathers the files it sends
    /// ([`crate::ops::Push::gather`]), and a pull those that arrive.
    pub fn gathering(&self) -> anyhow::Result<PathBuf> {
        self.run_path("files")
    }

    /// `files` listed for one run's `--files-from-raw`.
    pub(super) fn file_list(&self, files: &[String]) -> anyhow::Result<FileList> {
        FileList::new(self.run_path("txt")?, files)
    }

    /// Each run's config file read back and removed: a section rclone
    /// changed (a token it refreshed) saved to the config file, each key a
    /// sign-in gave as the section had it. One removed since stays so.
    pub(super) fn settle_runs(&self) {
        for run in self.runs.borrow_mut().drain(..) {
            for (name, before) in &run.written {
                let after = match file_section(&run.path, name) {
                    Ok(Some(after)) => after,
                    Ok(None) => continue,
                    Err(err) => {
                        crate::said::warn(
                            link_format::sentence!(
                                "The settings rclone may have changed for {} could not be read.",
                                name.as_str()
                            ),
                            &err,
                        );
                        continue;
                    }
                };
                // A key a sign-in gave is the section's own as it was, or
                // none: never saved.
                let given = |k: &str| run.added.iter().any(|(s, a)| s == name && a == k);
                let mut after: Vec<(String, String)> =
                    after.into_iter().filter(|(k, _)| !given(k)).collect();
                after.extend(before.iter().filter(|(k, _)| given(k)).cloned());
                let mut sorted_before = before.clone();
                sorted_before.sort();
                let mut sorted_after = after.clone();
                sorted_after.sort();
                if sorted_after != sorted_before {
                    let after: Vec<(&str, &str)> = after
                        .iter()
                        .map(|(k, v)| (k.as_str(), v.as_str()))
                        .collect();
                    if let Err(err) = update_section(&self.config, name, &after) {
                        crate::said::warn(
                            link_format::sentence!(
                                "The settings rclone changed for {} could not be saved.",
                                name.as_str()
                            ),
                            &err,
                        );
                    }
                }
            }
            link_format::aside_unless_missing(&run.path, std::fs::remove_file(&run.path));
        }
    }

    /// Each cloud that signs in as a `lnk cloud` account, by its section,
    /// with that account.
    fn accounts(&self) -> anyhow::Result<BTreeMap<String, String>> {
        let mut accounts = self.signing_in.borrow().clone();
        let clouds = self.config.with_file_name("clouds.toml");
        for cloud in Clouds::load_from(&clouds)?.clouds {
            if let (Some(account), None) = (&cloud.account, &cloud.only_for) {
                accounts.insert(cloud.name.clone(), account.clone());
            }
        }
        Ok(accounts)
    }

    /// `account`'s sign-in for its buckets (its adapter's `storage`), asked
    /// once a command.
    fn sign_in(&self, account: &str) -> anyhow::Result<link_cloud_contract::Reply> {
        if let Some(known) = self.sign_ins.borrow().get(account) {
            return Ok(known.duplicate());
        }
        let sign_in = crate::connect::call_cloud(account, "storage", &serde_json::json!({}))?;
        self.sign_ins
            .borrow_mut()
            .insert(account.to_string(), sign_in.duplicate());
        Ok(sign_in)
    }

    /// Why cloud `name` reads only, when it signs in as a `lnk cloud`
    /// account whose storage says it can't write (an account past what it
    /// may keep): the account and its cloud's message.
    pub fn reads_only(&self, name: &str) -> anyhow::Result<Option<(String, String)>> {
        let Some(account) = self.accounts()?.get(name).cloned() else {
            return Ok(None);
        };
        let sign_in = self.sign_in(&account)?;
        if sign_in.writes != Some(false) {
            return Ok(None);
        }
        let message = sign_in
            .message
            .clone()
            .unwrap_or_else(|| format!("{account} reads only: delete some, or make room there"));
        Ok(Some((account, link_format::clean(&message))))
    }

    /// Deletes `files` from `cloud` through its account's adapter
    /// (`delete-objects`), by their names in the bucket (encrypted on an
    /// encrypted cloud), a batch at a time: an account that reads only
    /// frees space this way. What the adapter said when it refused the
    /// first batch (one that doesn't answer `delete-objects`), leaving it
    /// to rclone.
    pub(super) fn delete_through(
        &self,
        account: &str,
        cloud: &There,
        files: &[String],
    ) -> anyhow::Result<Option<anyhow::Error>> {
        let names = match cloud.encrypted {
            true => self.encrypted_names(cloud, files)?,
            false => files.to_vec(),
        };
        for (n, batch) in names
            .chunks(link_cloud_contract::MAX_DELETE_OBJECTS)
            .enumerate()
        {
            let request = serde_json::json!({"bucket": cloud.bucket, "objects": batch});
            match crate::connect::call_cloud(account, "delete-objects", &request) {
                Ok(_) => {}
                Err(err) if n == 0 => return Ok(Some(err)),
                Err(err) => {
                    return Err(
                        err.context(format!("deleting from {} through {account}", cloud.name))
                    );
                }
            }
        }
        Ok(None)
    }

    /// Runs rclone with `args`, its output captured; fails with what it
    /// said unless it succeeds.
    pub(super) fn run(&self, args: &[&str]) -> anyhow::Result<Output> {
        done(self.output(args)?)
    }

    /// [`Self::run`] of what writes in `cloud` ([`Self::command_writing`]).
    pub(super) fn run_writing(&self, cloud: &There, args: &[&str]) -> anyhow::Result<Output> {
        done(self.output_writing(cloud, args)?)
    }

    /// [`Self::output`] of what writes in `cloud`.
    pub(super) fn output_writing(&self, cloud: &There, args: &[&str]) -> anyhow::Result<Output> {
        self.command_writing(cloud, args)?
            .stdin(Stdio::null())
            .output()
            .within("running rclone")
    }

    pub(super) fn output(&self, args: &[&str]) -> anyhow::Result<Output> {
        self.command(args)?
            .stdin(Stdio::null())
            .output()
            .within("running rclone")
    }

    /// Runs rclone with `args` and a list of `files` for
    /// `--files-from-raw`, its output shown (progress, errors): each line
    /// after its cloud's name when sending beside others. `writes` is the
    /// cloud it writes in, none when it only reads ([`Self::command_writing`]).
    pub(super) fn run_shown(
        &self,
        writes: Option<&There>,
        args: &[&str],
        files: &[String],
    ) -> anyhow::Result<bool> {
        let list = self.file_list(files)?;
        let mut command = match writes {
            Some(cloud) => self.command_writing(cloud, args)?,
            None => self.command(args)?,
        };
        command.arg("--files-from-raw").arg(&list.path);
        command.stdin(Stdio::null());
        let terminal = link_format::streams::stderr_is_terminal();
        let Some(name) = &self.beside else {
            if terminal {
                command.arg("--progress");
            }
            return Ok(command.status().within("running rclone")?.success());
        };
        // Progress redraws its lines, which clouds side by side would
        // mix: a line of it every few seconds instead.
        if terminal {
            command.args([
                "--stats",
                "3s",
                "--stats-one-line",
                "--stats-log-level",
                "NOTICE",
                "--log-format",
                "",
            ]);
        }
        let mut child = command
            .stderr(Stdio::piped())
            .spawn()
            .within("running rclone")?;
        let said = child.stderr.take().within("no stderr")?;
        for line in std::io::BufRead::split(std::io::BufReader::new(said), b'\n') {
            let line = line?;
            let line = String::from_utf8_lossy(&line);
            let line = line.trim_start_matches("NOTICE:").trim();
            if !line.is_empty() {
                crate::said::note(link_format::Sentence::adopt(&format!("{name}: {line}")));
            }
        }
        Ok(child.wait().within("running rclone")?.success())
    }

    /// The settings in the Keychain, fetched once per process unless
    /// which they are changes: each fetch asks the Keychain once per key.
    pub(super) fn keychain_settings(&self) -> anyhow::Result<Settings> {
        if !keychain(&self.config) {
            return Ok(Vec::new());
        }
        let listed = std::fs::read_to_string(keychain_list_path(&self.config)).unwrap_or_default();
        let mut cached = self.keychain.borrow_mut();
        match &*cached {
            Some((list, settings)) if *list == listed => Ok(settings.duplicate()),
            _ => {
                let settings = keychain_settings(&self.config)?;
                *cached = Some((listed, settings.duplicate()));
                Ok(settings)
            }
        }
    }

    /// Forgets what's cached about the config: it changed.
    pub(super) fn changed(&self) {
        self.keychain.take();
        self.features.borrow_mut().clear();
    }

    /// `rclone backend features` of `remote`, asked once.
    pub(super) fn features(&self, remote: &str) -> anyhow::Result<serde_json::Value> {
        if let Some(features) = self.features.borrow().get(remote) {
            return Ok(features.clone());
        }
        let output = self.run(&["backend", "features", remote])?;
        let features: serde_json::Value =
            serde_json::from_slice(&output.stdout).within("reading rclone's features")?;
        self.features
            .borrow_mut()
            .insert(remote.to_string(), features.clone());
        Ok(features)
    }

    /// The checksums `remote` has (`md5`, `sha1`, ...).
    pub(super) fn hashes(&self, remote: &str) -> anyhow::Result<Vec<String>> {
        let features = self.features(remote)?;
        Ok(features["Hashes"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|h| h.as_str().map(str::to_string))
            .collect())
    }
}

/// Whether config section `section` is cloud `cloud`'s own, or the
/// encryption of one of its buckets (`<cloud>-<folder>-crypt`: your files',
/// or an owner's, by its ID name-safe).
fn is_of(section: &str, cloud: &str) -> bool {
    if section == cloud {
        return true;
    }
    let folder = section
        .strip_prefix(cloud)
        .and_then(|rest| rest.strip_prefix('-'))
        .and_then(|rest| rest.strip_suffix("-crypt"));
    folder.is_some_and(|folder| {
        folder == crate::files::PERSONAL || crate::files::from_safe(folder).is_some()
    })
}

/// How long a run's config file is kept at most, its process alive or
/// not: past any run's.
const RUN_MOST: Duration = Duration::from_secs(24 * 60 * 60);

/// The longest a file is being written before it has its name.
const STAGED_MOST: Duration = Duration::from_secs(60);

/// What says an engine still uses its files in `runs`: a lock file named
/// as they are, held until it's dropped, or its process ends in any way.
/// A process's number says no such thing: another program has it later.
pub(super) struct Held {
    name: String,
    at: PathBuf,
    _lock: std::fs::File,
}

impl Held {
    fn new(runs: &Path) -> anyhow::Result<Self> {
        use std::os::unix::fs::MetadataExt;
        link_files::create_private_dir(runs)?;
        loop {
            let name = format!("{}x{}", std::process::id(), crate::files::now_nanos());
            let at = lock_of(runs, &name);
            let opening = || format!("opening {}", at.display());
            let lock = std::fs::File::create_new(&at).within(opening())?;
            lock.lock().within(opening())?;
            // One swept before it was held says nothing: another is made.
            let there = std::fs::symlink_metadata(&at)
                .is_ok_and(|there| lock.metadata().is_ok_and(|held| there.ino() == held.ino()));
            if there {
                return Ok(Self {
                    name,
                    at,
                    _lock: lock,
                });
            }
        }
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        link_format::aside_unless_missing(&self.at, std::fs::remove_file(&self.at));
    }
}

/// The lock file of the engine that names its files in `runs` `name`.
fn lock_of(runs: &Path, name: &str) -> PathBuf {
    runs.join(format!("rclone-{name}.lock"))
}

/// Removes what a killed run left in `runs`, each once no engine holds
/// its lock: config files it never read back (secrets, from the Keychain
/// too), any past [`RUN_MOST`] among them, lists of files, and the files
/// a push gathered.
pub(super) fn sweep_runs(runs: &Path) {
    sweep_with(runs, &mut |_| {});
}

/// [`sweep_runs`], `took` told of each lock it takes.
fn sweep_with(runs: &Path, took: &mut dyn FnMut(&std::fs::File)) {
    // Each engine's lock, taken once and held until all of its files are
    // looked at, so none is taken for a new engine's. Taken again for
    // each file, it could still be held by a program started meanwhile,
    // which has a copy of the handle for a moment.
    let mut engines = std::collections::BTreeMap::new();
    for entry in std::fs::read_dir(runs).into_iter().flatten().flatten() {
        let name = entry.file_name();
        let engine = name
            .to_str()
            .and_then(|n| n.strip_prefix("rclone-"))
            .and_then(|n| n.split(['-', '.']).next());
        let age = entry
            .metadata()
            .and_then(|m| m.modified())
            .ok() // gone since it was listed, or it has no time: not old
            .and_then(|at| at.elapsed().ok()); // ahead of this clock: not old
        let older = |most| age.is_some_and(|age| age > most);
        let Some(engine) = engine else {
            // Another's file, being written beside where it goes: one of a
            // killed run is only told from it by its age.
            if older(STAGED_MOST) {
                crate::gathered::remove(&entry.path());
            }
            continue;
        };
        let gone = {
            let (gone, _) = engines.entry(engine.to_string()).or_insert_with(|| {
                match std::fs::File::open(lock_of(runs, engine)) {
                    Ok(lock) => {
                        let gone = lock.try_lock().is_ok();
                        took(&lock);
                        (gone, Some(lock))
                    }
                    // One that can't be opened is left, as if held.
                    Err(err) => (err.kind() == std::io::ErrorKind::NotFound, None),
                }
            });
            *gone
        };
        let config = entry.path().extension().is_some_and(|e| e == "conf");
        if gone || (config && older(RUN_MOST)) {
            crate::gathered::remove(&entry.path());
        }
    }
}

/// The config sections `args` name (`aws:bucket`, or its encryption's,
/// `aws-personal-crypt:`): a file here whose name has a `:` is no
/// section.
fn named_sections<'a>(args: &[&'a str]) -> Vec<&'a str> {
    args.iter()
        .filter(|arg| !arg.starts_with(['/', '.', '-']) && std::fs::symlink_metadata(arg).is_err())
        .filter_map(|arg| arg.split_once(':').map(|(section, _)| section))
        .filter(|section| !section.is_empty())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A run's config file left by a process that's gone (killed before it
    /// read its file back) is removed at the next start; a live one's
    /// stays.
    #[test]
    fn a_killed_runs_config_is_swept_at_the_next_start() {
        let dir = link_test_kit::TempDir::new("rclone-sweep");
        let runs = dir.join("runs");
        std::fs::create_dir_all(&runs).unwrap();
        // Its process's number is another program's now: this one's.
        let killed = format!("{}x1", std::process::id());
        std::fs::write(lock_of(&runs, &killed), "").unwrap();
        let dead = runs.join(format!("rclone-{killed}-0.conf"));
        let other = Held::new(&runs).unwrap();
        let live = runs.join(format!("rclone-{}-0.conf", other.name));
        std::fs::write(&dead, "[a]\npassword = theirs\n").unwrap();
        std::fs::write(&live, "[a]\n").unwrap();
        // The list of files of a run that was killed, and the copies it
        // was to send.
        let list = runs.join(format!("rclone-{killed}-1.txt"));
        std::fs::write(&list, "taxes.pdf").unwrap();
        let gathered = runs.join(format!("rclone-{killed}-2.files"));
        std::fs::create_dir_all(gathered.join("work")).unwrap();
        std::fs::write(gathered.join("work/a.md"), "a").unwrap();
        let rclone = Rclone::with(dir.join("rclone"), &dir).unwrap();
        for left in [&dead, &list, &gathered, &lock_of(&runs, &killed)] {
            assert!(!left.exists(), "{}", left.display());
        }
        assert!(live.exists());
        drop(other);
        drop(Rclone::with(dir.join("rclone"), &dir).unwrap());
        assert!(!live.exists());
        // A list of its own is where the next start would find it.
        let list = rclone.file_list(&["taxes.pdf".into()]).unwrap();
        assert_eq!(list.path.parent(), Some(runs.as_path()));
    }

    /// Whether an engine is gone is asked once a sweep: its lock held for a
    /// moment by a program started as the sweep goes on, which has a copy
    /// of every handle, leaves none of its files.
    #[test]
    fn a_lock_held_as_a_sweep_goes_on_leaves_nothing() {
        let dir = link_test_kit::TempDir::new("rclone-sweep-held");
        let runs = dir.join("runs");
        std::fs::create_dir_all(&runs).unwrap();
        let lock = lock_of(&runs, "gone");
        std::fs::write(&lock, "").unwrap();
        for n in 0..3 {
            std::fs::write(runs.join(format!("rclone-gone-{n}.txt")), "x").unwrap();
        }
        // Copies of each lock the sweep takes, as those programs have.
        let mut copies = Vec::new();
        sweep_with(&runs, &mut |lock| copies.push(lock.try_clone().unwrap()));
        assert_eq!(copies.len(), 1);
        assert_eq!(std::fs::read_dir(&runs).unwrap().count(), 0);
    }

    /// A file another engine is writing, not yet at its name, is no killed
    /// run's; one that's been there a while is.
    #[test]
    fn a_file_being_written_is_not_swept() {
        let runs = link_test_kit::TempDir::new("rclone-staged");
        let (fresh, left) = (runs.join(".fresh"), runs.join(".left"));
        for at in [&fresh, &left] {
            std::fs::write(at, "[a]\npassword = theirs\n").unwrap();
        }
        let long_ago = std::time::SystemTime::now() - STAGED_MOST * 2;
        let file = std::fs::File::options().write(true).open(&left).unwrap();
        file.set_modified(long_ago).unwrap();
        sweep_runs(&runs);
        assert!(fresh.exists() && !left.exists());
    }

    /// A run is handed the sections it reaches alone, in a private file
    /// of its own: the bucket it names and the cloud that bucket is on,
    /// never another folder's bucket or its password, and none of it in its
    /// environment. A token rclone refreshed in that file is saved.
    #[test]
    fn a_run_is_given_only_the_sections_it_reaches() {
        let dir = link_test_kit::TempDir::new("rclone-run-config");
        let seen = dir.join("seen");
        let program = dir.join("rclone");
        link_test_kit::write_program(
            &program,
            format!(
                "#!/bin/sh\nenv > '{seen}.env'\nwhile [ $# -gt 0 ]; do\n  \
                 if [ \"$1\" = --config ]; then cp \"$2\" '{seen}.conf'; \
                 sed -i 's/^type = local$/type = local\\ntoken = fresh/' \"$2\"; fi\n  \
                 shift\ndone\necho x\n",
                seen = seen.display()
            ),
        )
        .unwrap();
        let config_dir = dir.join("config");
        std::fs::create_dir_all(&config_dir).unwrap();
        let rclone = Rclone::with(program, &config_dir).unwrap();
        std::fs::write(
            config_in(&config_dir),
            "[drive]\ntype = local\n\n[drive-a1-crypt]\ntype = crypt\nremote = drive:a1\n\
             password = mine\n\n[drive-b2-crypt]\ntype = crypt\nremote = drive:b2\n\
             password = theirs\n",
        )
        .unwrap();
        rclone.object_get("drive-a1-crypt:x", 10).unwrap();
        let given = std::fs::read_to_string(dir.join("seen.conf")).unwrap();
        assert!(given.contains("[drive-a1-crypt]") && given.contains("password = mine"));
        assert!(given.contains("[drive]"), "{given}");
        assert!(
            !given.contains("theirs") && !given.contains("drive-b2"),
            "{given}"
        );
        let env = std::fs::read_to_string(dir.join("seen.env")).unwrap();
        assert!(!env.contains("RCLONE_CONFIG_"), "{env}");
        assert!(!env.contains("mine"), "{env}");
        // Read back once done: the token saved, the file gone.
        drop(rclone);
        assert_eq!(
            section(&config_in(&config_dir), "drive").unwrap().unwrap(),
            [
                ("type".to_string(), "local".to_string()),
                ("token".to_string(), "fresh".to_string())
            ]
        );
        assert_eq!(
            std::fs::read_dir(config_dir.join("runs")).unwrap().count(),
            0
        );
    }
}
