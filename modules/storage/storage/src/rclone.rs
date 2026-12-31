//! rclone, the engine: installed by the module (a pinned version, checked
//! against the SHA-256 below), run with its own config file in
//! `~/.lnk/safe/storage`, and with every `RCLONE_*` variable removed so
//! a user's own rclone setup never mixes in.
//!
//! On a Mac the secret settings Link writes ([`SECRET_KEYS`]: cloud keys,
//! encryption passwords) are in the Keychain instead of the config file,
//! `rclone-keychain.toml` beside it listing which, read once per command;
//! each rclone run gets them in the settings file made for it alone
//! ([`Rclone::run_config`]), with only the sections it reaches.
//!
//! An AWS or Google Cloud bucket signs in as its `lnk cloud` account, and
//! nothing of that sign-in is in the config file: each run on it gets the
//! account's (its adapter's `storage`, asked once per command): its
//! settings in that file, its variables in its environment, and nothing from the shell's own `AWS_*` or
//! `GOOGLE_APPLICATION_CREDENTIALS`.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::Duration;

use crate::constants::PACE;
use crate::said;
use anyhow::{anyhow, bail, ensure};
use link_format::{Product, WithinExt, sentence};
use link_secretive::Duplicate;
use link_secretive::Secret;

use crate::clouds::{Cloud, Clouds, Kind, There};
use crate::constants::{READ_AGAIN, READS};
use crate::engine::{
    Download, Engine, Found, Listed, Proof, Sending, Sent, Upload, Written, send_and_check_one,
};

mod buckets;
mod config;
mod merging;
mod objects;
mod only_in;
mod running;
mod setup;
mod transfers;
use buckets::{FileList, class_flag, object, pending_in, uploader_hashes};
pub(crate) use config::file_section;
pub use config::{
    Kept, SECRET_KEYS, config_in, held, kept, keychain_saved, remove_section, section,
};
use config::{keychain, keychain_list_path, keychain_settings, update_section};
use running::sweep_runs;
pub use setup::{Asks, Setting};

// The rclone release `lnk storage` runs. Changing it means updating
// `externals.json` from that release's `SHA256SUMS`, after checking its PGP
// signature (`gpg --verify SHA256SUMS`) against rclone's release key,
// fingerprint FBF737ECE9F8AB18604BD2AC93935E02FF3B54FA (`docs/content/KEYS`
// in rclone's repository). 1.75.1's was checked.
include!(concat!(env!("OUT_DIR"), "/external-pins.rs"));
pub const VERSION: &str = RCLONE_VERSION;
static PIN: std::sync::LazyLock<serde_json::Value> =
    std::sync::LazyLock::new(|| serde_json::from_str(RCLONE_JSON).expect("validated rclone pin"));

/// How many names one `rclone backend encode` is given.
const ENCODE_BATCH: usize = 1000;

/// Where the pinned rclone lives, installed or not: `LNK_RCLONE` when
/// set (a different rclone, for tests), else in `dir`.
pub fn program_in(dir: &Path) -> PathBuf {
    match std::env::var_os("LNK_RCLONE") {
        Some(path) => PathBuf::from(path),
        None => dir.join(format!("rclone-v{VERSION}")),
    }
}

/// The pinned rclone in `dir`, downloaded and checked first if it isn't
/// there. Older versions there are deleted.
pub async fn install(dir: &Path) -> anyhow::Result<PathBuf> {
    let program = program_in(dir);
    if program.is_file() {
        return Ok(program);
    }
    ensure!(
        std::env::var_os("LNK_RCLONE").is_none(),
        "LNK_RCLONE is {}, which isn't a file",
        program.display()
    );
    let platform = format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH);
    let artifact = PIN["platforms"]
        .get(&platform)
        .within("no rclone artifact for this platform")?;
    let sum = artifact["sha256"]
        .as_str()
        .within("rclone pin has no digest")?;
    let url = artifact["url"]
        .as_str()
        .within("rclone pin has no source")?;
    let member = artifact["program"]
        .as_str()
        .within("rclone pin has no archive member")?;
    said::note(sentence!(
        "Installing {}, the engine lnk storage uses (about 25 MB).",
        Product::new(format!("rclone {VERSION}"))
    ));
    let max_bytes = artifact["max_bytes"]
        .as_u64()
        .within("rclone pin has no size bound")?;
    let archive = link_artifact::Cache::shared()?
        .bytes(url, sum, max_bytes)
        .await?;
    let actual = link_digest::sha256(&archive);
    ensure!(
        actual == sum,
        "the rclone download's checksum is wrong; not installing it"
    );
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(archive))
        .within("the rclone download isn't a zip")?;
    let mut entry = zip
        .by_name(member)
        .within("the rclone download has no rclone in it")?;
    link_files::create_private_dir(dir)?;
    let mut bytes = Vec::new();
    std::io::Read::read_to_end(&mut entry, &mut bytes)?;
    // Unique, so two installs at once can't write into each other's file;
    // written as a program never open for writing here, so it runs at once.
    let tmp = dir.join(format!(
        "rclone-download-{}-{}",
        std::process::id(),
        crate::files::now_nanos()
    ));
    let written =
        link_files::write_program(&tmp, &bytes).and_then(|()| std::fs::rename(&tmp, &program));
    if written.is_err() {
        link_format::aside_unless_missing(&tmp, std::fs::remove_file(&tmp));
    }
    written?;
    for old in std::fs::read_dir(dir)?.flatten() {
        let old_name = old.file_name();
        let old_name = old_name.to_string_lossy();
        if old_name.starts_with("rclone-v") && old.path() != program {
            link_format::aside_unless_missing(
                AsRef::<std::path::Path>::as_ref(&old.path()),
                std::fs::remove_file(old.path()),
            );
        }
    }
    Ok(program)
}

#[derive(Duplicate)]
pub struct Rclone {
    program: PathBuf,
    /// The config file: every connected cloud's settings and keys.
    config: PathBuf,
    /// Clouds that sign in as a `lnk cloud` account, by their section,
    /// besides those `clouds.toml` says (one being connected).
    signing_in: RefCell<BTreeMap<String, String>>,
    /// Each account's sign-in, by account, once asked.
    #[duplicate]
    sign_ins: RefCell<BTreeMap<String, link_cloud_contract::Reply>>,
    /// The settings in the Keychain, once fetched, with the list of them
    /// they were fetched for: fetched again when it changes.
    #[duplicate]
    keychain: RefCell<Option<(String, Settings)>>,
    /// `rclone backend features` of each remote, once asked.
    features: RefCell<BTreeMap<String, serde_json::Value>>,
    /// Sending beside other clouds: this one's name, before each line
    /// rclone says.
    beside: Option<String>,
    /// The config files made for each run ([`Rclone::run_config`]), each
    /// read back once its run is done.
    runs: RefCell<Vec<Run>>,
    /// Holds the names of its files in `runs`, from its first.
    held: RefCell<Option<std::sync::Arc<running::Held>>>,
    /// Gives up soon on a cloud that doesn't answer ([`Rclone::brief`]).
    brief: bool,
    /// How fast the user has rclone go ([`Rclone::paced`]).
    pace: Vec<String>,
}

/// A config file made for one run: the sections it was given, as the
/// config file and the Keychain hold them, and the keys a sign-in added.
#[derive(Clone, Debug)]
struct Run {
    path: PathBuf,
    written: Vec<(String, Vec<(String, String)>)>,
    added: Vec<(String, String)>,
}

/// Settings, as (section, key, value).
type Settings = Vec<(String, String, Secret)>;

impl Drop for Rclone {
    fn drop(&mut self) {
        self.settle_runs();
    }
}

/// The moment `text` names, as rclone writes one: RFC 3339, in UTC or at an
/// offset, as Google Cloud Storage keeps the zone of who wrote an object.
/// None for anything else.
fn moment(text: &str) -> Option<std::time::SystemTime> {
    use link_format::time::parse_rfc3339;
    if text.ends_with('Z') {
        return parse_rfc3339(text);
    }
    let (local, offset) = text.split_at_checked(text.len().checked_sub(6)?)?;
    let (hours, minutes) = offset.get(1..)?.split_once(':')?;
    let number = |digits: &str| digits.parse::<u64>().ok(); // not an offset
    let by = std::time::Duration::from_secs(number(hours)? * 3600 + number(minutes)? * 60);
    let local = parse_rfc3339(&format!("{local}Z"))?;
    match offset.as_bytes().first()? {
        b'+' => local.checked_sub(by),
        b'-' => local.checked_add(by),
        _ => None,
    }
}

/// One line of `lsjson`'s.
#[derive(serde::Deserialize)]
struct Item {
    #[serde(rename = "Path")]
    path: String,
    /// Less than 0 where the cloud doesn't say, as a folder's.
    #[serde(rename = "Size", default)]
    size: i64,
    /// Empty when it wasn't asked for.
    #[serde(rename = "ModTime", default)]
    modified: String,
}

impl Item {
    fn size(&self) -> u64 {
        self.size.try_into().unwrap_or(0)
    }

    /// When it was modified, in nanoseconds since 1970, where it says one.
    fn modified(&self) -> Option<i64> {
        let since = moment(&self.modified)?.duration_since(std::time::UNIX_EPOCH);
        // None before 1970, nor past what it holds.
        i64::try_from(since.ok()?.as_nanos()).ok()
    }
}

/// Gives `each` the items of a listing as they're read, so none is held.
struct Items<'a>(&'a mut dyn FnMut(Item));

impl<'de> serde::de::DeserializeSeed<'de> for Items<'_> {
    type Value = ();
    fn deserialize<D: serde::Deserializer<'de>>(self, from: D) -> Result<(), D::Error> {
        from.deserialize_seq(self)
    }
}

impl<'de> serde::de::Visitor<'de> for Items<'_> {
    type Value = ();
    fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("a list of what's there")
    }
    fn visit_seq<A: serde::de::SeqAccess<'de>>(self, mut items: A) -> Result<(), A::Error> {
        while let Some(item) = items.next_element()? {
            (self.0)(item);
        }
        Ok(())
    }
}

/// `data` written by `command`, an `rcat`, which is stopped once `within`
/// passes, where that's given.
fn put(mut command: Command, data: &[u8], within: Option<Duration>) -> anyhow::Result<()> {
    use std::io::Read as _;
    let mut child = command
        .stdin(Stdio::piped())
        // It prints nothing there.
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .within("running rclone")?;
    let stdin = child.stdin.take();
    let mut stderr = child.stderr.take().within("no stderr")?;
    let (ended, end) = std::sync::mpsc::channel::<()>();
    let (read, late) = std::thread::scope(|scope| {
        scope.spawn(move || {
            if let Some(mut stdin) = stdin {
                // rclone says why on stderr if it stops before reading it all.
                link_format::Reported::reported(stdin.write_all(data), "write to a stream");
            }
        });
        // Read to its end, which is the child's.
        let said = scope.spawn(move || {
            let mut said = Vec::new();
            let read = stderr.read_to_end(&mut said).map(|_| said);
            drop(ended);
            read
        });
        let late = within.is_some_and(|within| {
            end.recv_timeout(within) == Err(std::sync::mpsc::RecvTimeoutError::Timeout)
        });
        if late {
            link_format::Reported::reported(child.kill(), "stop rclone");
        }
        (said.join(), late)
    });
    let mut output = child.wait_with_output().within("running rclone")?;
    if late {
        bail!("it took too long, so it was given up");
    }
    output.stderr = read
        .map_err(|_| anyhow!("reading what rclone said"))?
        .within("reading what rclone said")?;
    ensure!(output.status.success(), "{}", said(&output));
    Ok(())
}

impl Rclone {
    /// The engine, installed into `dir` first if needed, with its config
    /// file there.
    pub fn in_dir(dir: &Path) -> anyhow::Result<Self> {
        let program = link_runtime::block_on(install(&dir.join("engine")))?;
        Self::with(program, dir)
    }

    /// `program` as the engine, with its config file in `dir`.
    pub fn with(program: PathBuf, dir: &Path) -> anyhow::Result<Self> {
        let config = config_in(dir);
        if !config.exists() {
            link_files::create_private_dir(dir)?;
            // Another command may be making it, and writing in it.
            let _held = config::locked(&config)?;
            if !config.exists() {
                link_files::write_private(&config, b"")?;
            }
        }
        sweep_runs(&config.with_file_name("runs"));
        Ok(Self {
            program,
            config,
            signing_in: RefCell::default(),
            sign_ins: RefCell::default(),
            keychain: RefCell::default(),
            features: RefCell::default(),
            beside: None,
            runs: RefCell::default(),
            held: RefCell::default(),
            brief: false,
            pace: Vec::new(),
        })
    }

    /// This engine, giving up on a cloud that doesn't answer after one
    /// more try ([`running::BRIEF`]), for a command that goes on without.
    pub fn brief(mut self) -> Self {
        self.brief = true;
        self
    }

    /// This engine, going no faster in its checks and listings too than
    /// `flags`, the user's own for what it sends or gets, say.
    pub fn paced(mut self, flags: &[String]) -> Self {
        let mut flags = flags.iter();
        while let Some(flag) = flags.next() {
            let name = flag.split('=').next().unwrap_or(flag);
            if PACE.contains(&name) {
                self.pace.push(flag.clone());
                if name == flag {
                    self.pace.extend(flags.next().cloned());
                }
            }
        }
        self
    }

    /// The engine for `~/.lnk/safe/storage`.
    pub fn new() -> anyhow::Result<Self> {
        Self::in_dir(&crate::files::config_dir()?)
    }

    /// The engine for `~/.lnk/safe/storage` as it's installed: an error
    /// when it isn't, never installed by a store's call.
    pub fn installed() -> anyhow::Result<Self> {
        let dir = crate::files::config_dir()?;
        let program = program_in(&dir.join("engine"));
        if !program.exists() {
            return Err(link_format::refused(anyhow!(
                "lnk storage's engine isn't installed here: lnk storage create installs it"
            )));
        }
        Self::with(program, &dir)
    }

    /// Object `path` (`aws-personal-crypt:.link/x`): its bytes, at most
    /// `max`, none when there's none.
    #[expect(
        clippy::disallowed_methods,
        reason = "waits for a bucket to say what it holds"
    )]
    pub fn object_get(&self, path: &str, max: u64) -> anyhow::Result<Option<Vec<u8>>> {
        for read in 0..READS {
            if read > 0 {
                std::thread::sleep(READ_AGAIN);
            }
            match self.object_read(path, max)? {
                Read::Held(bytes) => return Ok(Some(bytes)),
                Read::None => return Ok(None),
                // Just written, and its bucket has yet to say what it holds.
                Read::NotYet => {}
            }
        }
        bail!(
            "{} was read as empty {READS} times, and its listing says it isn't",
            link_format::clean(path)
        )
    }

    /// One read of [`Self::object_get`].
    fn object_read(&self, path: &str, max: u64) -> anyhow::Result<Read> {
        // One byte past the most: an object that large is refused.
        let count = max.saturating_add(1).to_string();
        // Named in a list, it's asked for alone. Named in the path, every
        // object beside it is listed first.
        let (folder, name) = path.split_at(path.rfind(['/', ':']).map_or(0, |at| at + 1));
        let output = match name.contains(['\n', '\r']) || folder.is_empty() {
            true => self.output(&["cat", "--count", &count, path])?,
            false => {
                let list = self.file_list(&[name.to_string()])?;
                let listed = list.path.display().to_string();
                let mut args = vec!["cat", "--count", &count, "--files-from-raw", &listed];
                args.extend(objects::NAMED);
                args.push(folder);
                self.output(&args)?
            }
        };
        match output.status.code() {
            // A bucket has no folders to be missing, so one with no such
            // object answers as one with an empty object does.
            Some(0) if output.stdout.is_empty() => {
                let there = self.listed(&["--files-only", "--no-mimetype", path])?;
                Ok(match there.first() {
                    None => Read::None,
                    Some((_, 0)) => Read::Held(Vec::new()),
                    Some(_) => Read::NotYet,
                })
            }
            Some(0) => {
                ensure!(
                    output.stdout.len() as u64 <= max,
                    "{} is larger than {max} bytes",
                    link_format::clean(path)
                );
                Ok(Read::Held(output.stdout))
            }
            // As a bucket says it that was asked for it alone.
            Some(4) if said(&output).ends_with("object not found") => Ok(Read::None),
            _ if nothing_there(&output) => Ok(Read::None),
            _ => Err(unread(&output)),
        }
    }

    /// Writes object `path` of `cloud` with `data`, whole: in place of any
    /// there.
    pub fn object_put(&self, cloud: &There, path: &str, data: &[u8]) -> anyhow::Result<()> {
        let size = data.len().to_string();
        let command = self.command_writing(cloud, &["rcat", "--size", &size, path])?;
        put(command, data, None)
    }

    /// [`Rclone::object_put`], its run holding `lock`, a file locked with
    /// `flock`, for as long as it writes: one that outlives this process
    /// still keeps other writers out. It's stopped, and an error, once
    /// `within` passes, where that's given.
    pub fn object_put_holding(
        &self,
        cloud: &There,
        path: &str,
        data: &[u8],
        lock: &std::fs::File,
        within: Option<Duration>,
    ) -> anyhow::Result<()> {
        let size = data.len().to_string();
        let mut command = self.command_writing(cloud, &["rcat", "--size", &size, path])?;
        running::holding(&mut command, lock)?;
        put(command, data, within)
    }

    /// Removes object `path` of `cloud`; nothing when there's none.
    pub fn object_delete(&self, cloud: &There, path: &str) -> anyhow::Result<()> {
        let output = self.output_writing(cloud, &["deletefile", path])?;
        match output.status.code() {
            Some(0) => Ok(()),
            // None there, as a delete says it.
            Some(4) if said(&output).ends_with("object not found") => Ok(()),
            _ if nothing_there(&output) => Ok(()),
            _ => bail!("{}", said(&output)),
        }
    }

    /// Every object under folder `path` (ending `/`), by its path from
    /// there, and its size: none when there's no such folder.
    pub fn object_list(&self, path: &str) -> anyhow::Result<Vec<(String, u64)>> {
        self.listed(&["-R", "--files-only", "--no-mimetype", path])
    }

    /// Gives `each` what [`Rclone::object_list`] lists, one at a time so a
    /// long listing is never held, and when each object was written, in
    /// nanoseconds since 1970: 0 for one whose listing doesn't say. S3 and
    /// what speaks it say when the server took it, and Google Cloud Storage
    /// the time its writer gave it, all in the listing itself; another cloud
    /// may be asked about each object on its own. After an error, what it
    /// was given is only a part.
    pub fn object_list_timed(
        &self,
        path: &str,
        each: &mut dyn FnMut(String, u64, i64),
    ) -> anyhow::Result<()> {
        let args = [
            "--use-server-modtime",
            "-R",
            "--files-only",
            "--no-mimetype",
            path,
        ];
        self.items(&args, &mut |item| {
            let (size, modified) = (item.size(), item.modified().unwrap_or(0));
            each(item.path, size, modified);
        })
    }

    /// What `lsjson` with `args` lists, each by its path and its size:
    /// nothing when the folder isn't there. No time is asked for, as a
    /// bucket may answer for each object's on its own.
    fn listed(&self, args: &[&str]) -> anyhow::Result<Vec<(String, u64)>> {
        let mut listed = Vec::new();
        self.items(&[&["--no-modtime"], args].concat(), &mut |item| {
            let size = item.size();
            listed.push((item.path, size));
        })?;
        Ok(listed)
    }

    /// Gives `each` the items `lsjson` with `args` prints, as it prints
    /// them: none when the folder isn't there.
    fn items(&self, args: &[&str], each: &mut dyn FnMut(Item)) -> anyhow::Result<()> {
        let mut command = self.command(&[&["lsjson"], args].concat())?;
        let mut child = command
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .within("running rclone")?;
        let stdout = child.stdout.take().within("no stdout")?;
        let (read, output) = std::thread::scope(|scope| {
            // Its errors are read as its listing is, so neither waits.
            let ended = scope.spawn(move || child.wait_with_output());
            let mut from = serde_json::Deserializer::from_reader(std::io::BufReader::new(stdout));
            let read = serde::de::DeserializeSeed::deserialize(Items(each), &mut from)
                .and_then(|()| from.end());
            // Let go of, so one that can't be read ends rclone too.
            drop(from);
            (read, ended.join())
        });
        let output = output
            .map_err(|_| anyhow!("waiting for rclone"))?
            .within("running rclone")?;
        if !output.status.success() {
            return match nothing_there(&output) {
                true => Ok(()),
                false => Err(anyhow!("{}", said(&output))),
            };
        }
        read.within("reading rclone's listing")
    }

    /// Section `section` signs in as `lnk cloud` account `account`, from
    /// now on (a cloud being connected, not in `clouds.toml` yet).
    pub fn sign_in_as(&self, section: &str, account: &str) {
        self.signing_in
            .borrow_mut()
            .insert(section.to_string(), account.to_string());
    }
}

/// What one read of an object came to.
enum Read {
    Held(Vec<u8>),
    /// There's none.
    None,
    /// Its listing says it holds something, and the read got nothing.
    NotYet,
}

/// Whether rclone failed only since what it was asked for isn't there: a
/// folder, or an object, which it looks for as one. Any other failure,
/// one of something in that folder too, says nothing of what's there, and
/// taken for none would lose from view what is.
fn nothing_there(output: &Output) -> bool {
    let stderr = String::from_utf8_lossy(&output.stderr);
    let stderr = stderr.trim_end();
    let mut errors = stderr.lines().filter_map(|l| l.split_once("ERROR : "));
    output.status.code() == Some(3)
        && stderr.ends_with("directory not found")
        && errors.all(|(_, why)| why == "error listing: directory not found")
}

/// An object that's there and can never be read: it doesn't decrypt.
#[derive(Debug)]
pub struct Undecryptable(String);

impl std::fmt::Display for Undecryptable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Undecryptable {}

/// Why a run that read one object failed.
fn unread(output: &Output) -> anyhow::Error {
    let stderr = String::from_utf8_lossy(&output.stderr);
    let words = crate::constants::UNDECRYPTABLE;
    match words.iter().any(|words| stderr.contains(words)) {
        true => Undecryptable(said(output)).into(),
        false => anyhow::anyhow!("{}", said(output)),
    }
}

/// The last few lines rclone wrote to stderr, for an error message.
fn said(output: &Output) -> String {
    let stderr = String::from_utf8_lossy(&output.stderr);
    let lines: Vec<&str> = stderr.lines().filter(|l| !l.trim().is_empty()).collect();
    let tail = lines[lines.len().saturating_sub(3)..].join("\n");
    if tail.is_empty() {
        format!("rclone failed ({})", output.status)
    } else {
        link_format::clean(&tail.replace('\n', " / "))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// When an object was written is one moment whatever zone it's said in,
    /// to the nanosecond, and none for what isn't a time.
    #[test]
    fn a_listings_time_is_read_in_any_zone() {
        let at = |text| moment(text).map(|at| at.duration_since(std::time::UNIX_EPOCH).unwrap());
        let utc = at("2026-12-23T01:10:11.123456789Z").unwrap();
        assert_eq!(utc.subsec_nanos(), 123_456_789);
        assert_eq!(at("2026-12-23T06:40:11.123456789+05:30"), Some(utc));
        assert_eq!(at("2026-12-22T22:10:11.123456789-03:00"), Some(utc));
        for wrong in [
            "",
            "Z",
            "yesterday",
            "2026-12-23T01:10:11",
            "2026-12-23T01:10:11+0530",
        ] {
            assert_eq!(at(wrong), None, "{wrong}");
        }
    }

    /// Only rclone saying that what it was asked for isn't there is none:
    /// a sign-in refused, a name nothing knows and a part of the folder
    /// that failed are errors, never an answer with less in it. The words
    /// are rclone 1.75.1's.
    #[test]
    fn only_what_is_not_there_is_none() {
        let listing = "ERROR : error listing: ";
        let none = "directory not found";
        let bucket = Cloud {
            name: "b".into(),
            kind: Kind::S3,
            folder: crate::files::PERSONAL.into(),
            bucket: "x".into(),
            region: None,
            path: None,
            drive: None,
            backend: None,
            encrypted: false,
        };
        for (code, said, is_none) in [
            (
                3,
                format!(
                    "{listing}{none}\nNOTICE: Failed to cat with 2 errors: last error was: {none}"
                ),
                true,
            ),
            (
                3,
                format!("NOTICE: Failed to lsjson: error in ListJSON: {none}"),
                true,
            ),
            (
                3,
                format!("ERROR : sub: error listing: {none}\nNOTICE: Failed: {none}"),
                false,
            ),
            (
                3,
                format!("ERROR : a: permission denied\n{listing}{none}"),
                false,
            ),
            (3, String::new(), false),
            (4, "NOTICE: Failed to cat: object not found".into(), false),
            (
                1,
                "CRITICAL: Failed to create file system: didn't find section in config file".into(),
                false,
            ),
            (
                1,
                format!("{listing}dial tcp: lookup s3.example: host not found"),
                false,
            ),
            (1, format!("{listing}{none}"), false),
        ] {
            let dir = link_test_kit::TempDir::new("rclone-none");
            let program = dir.join("rclone");
            std::fs::write(dir.join("said"), &said).unwrap();
            link_test_kit::write_program(
                &program,
                format!(
                    "#!/bin/sh\ncat '{}' >&2\nexit {code}\n",
                    dir.join("said").display()
                ),
            )
            .unwrap();
            let rclone = Rclone::with(program, &dir).unwrap();
            let case = format!("{code} {said}");
            assert_eq!(
                rclone.object_get("b:x", 9).is_ok_and(|o| o.is_none()),
                is_none || code == 4,
                "{case}"
            );
            assert_eq!(
                rclone.object_list("b:x/").is_ok_and(|o| o.is_empty()),
                is_none,
                "{case}"
            );
            assert_eq!(
                rclone.object_folders("b:x/").is_ok_and(|o| o.is_empty()),
                is_none,
                "{case}"
            );
            // A read and a delete of it alone have an object's own words
            // for one that isn't there.
            assert_eq!(
                rclone
                    .object_delete(&bucket.there().unwrap(), "b:x")
                    .is_ok(),
                is_none || code == 4,
                "{case}"
            );
            let two = ["a".to_string(), "b".to_string()];
            assert!(rclone.object_get_many("b:x/", &two, 9).is_err(), "{case}");
        }
    }

    /// A bucket may answer with nothing for an object just written, which
    /// its listing has: it's read again, and never taken for empty.
    #[test]
    fn an_object_that_reads_as_empty_and_is_not_is_read_again() {
        for (empties, is) in [(1, Some("held")), (99, None)] {
            let dir = link_test_kit::TempDir::new("rclone-empty");
            let program = dir.join("rclone");
            link_test_kit::write_program(
                &program,
                format!(
                    "#!/bin/sh\ncase \"$*\" in\n  *lsjson*) echo '[{{\"Path\": \"x\", \"Size\": 4}}]'; exit 0 ;;\nesac\n\
                     echo >> '{0}'\n[ \"$(wc -l < '{0}')\" -gt {empties} ] && printf held\nexit 0\n",
                    dir.join("reads").display()
                ),
            )
            .unwrap();
            let rclone = Rclone::with(program, &dir).unwrap();
            let read = rclone.object_get("b:x", 9);
            match is {
                Some(held) => assert_eq!(read.unwrap().unwrap(), held.as_bytes()),
                None => assert!(read.is_err(), "{read:?}"),
            }
        }
    }

    #[test]
    fn every_platform_has_a_checksum() {
        for platform in [
            "linux-x86_64",
            "linux-aarch64",
            "macos-x86_64",
            "macos-aarch64",
        ] {
            let sum = PIN["platforms"][platform]["sha256"].as_str().unwrap();
            assert_eq!(sum.len(), 64);
        }
    }
}
