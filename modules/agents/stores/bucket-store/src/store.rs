//! The `bucket` place's driver (`lnk-bucket-store contract`, `call`,
//! `serve`):
//! an agent's collections as objects in its bucket, the one `lnk storage`
//! connected for it, encrypted, under `.link/agent/` (which a push, a
//! pull and a clean of its Home never touch). The store contract over
//! them is [`link_store_contract::store::objects`]; this is the bucket it's kept
//! in ([`Bucket`]), read and written through the engine.
//!
//! An object's version is the SHA-256 of what it holds. A write that
//! names a version reads the object first, and writes only if it's still
//! that, under a lock on this machine held for the agent's bucket: of two
//! writers here, one writes. An agent runs on one machine at a time, so
//! its bucket is written from one machine at a time.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Condvar, Mutex, PoisonError};
use std::time::Duration;

use anyhow::{Context, anyhow};
use link_store_contract::files::{Conflict, Damaged, Expect, Fetched, Object, Store, Version};
use link_store_contract::store::{self, Agent, Reply, Request};

use link_storage::clouds::{Account, Cloud, Clouds, Kind, There};
use link_storage::rclone::{Rclone, Undecryptable};

/// Where in an agent's bucket its collections are.
pub const ROOT: &str = link_storage::clouds::COLLECTIONS;

/// The most of an object read: an event's most, and room for the rest.
const OBJECT_MAX: u64 = store::EVENT_MAX + (1 << 20);

/// The most of any object read: an event, or a file in its record.
fn object_max() -> anyhow::Result<u64> {
    Ok(OBJECT_MAX.max(store::objects::file_record_max(store::MEMORY_FILE_MAX)?))
}

/// How long the write of a copy keeps the bucket's other writers out: an
/// event of the person's may be waiting, for a part of a call's time.
const COPY_WITHIN: std::time::Duration = std::time::Duration::from_secs(5);

/// The digits of a count of removals: a `u64`'s, so each is written over
/// the one before it whole.
const COUNT: usize = 20;

/// An agent's collections in its bucket, through the engine.
pub struct Bucket {
    /// One call at a time: the engine keeps what it learned between them.
    rclone: std::sync::Mutex<Rclone>,
    /// The bucket, asked for each call whether its drive is there.
    cloud: Cloud,
    /// `<remote>.link/agent/`.
    root: String,
    /// Held for each change of an object, by this machine's writers.
    lock: PathBuf,
}

/// The bucket with this machine's other writers kept out.
struct Holding<'a> {
    bucket: &'a Bucket,
    locked: std::fs::File,
}

impl Bucket {
    /// Agent `agent`'s bucket: the first encrypted one `lnk storage`
    /// connected for it. An error when there's none.
    pub fn of(agent: &Agent) -> anyhow::Result<Self> {
        link_machine::machine::check_id(&agent.id)
            .with_context(|| format!("{:?} isn't an agent's ID", link_format::clean(&agent.id)))?;
        let clouds = Clouds::load()?;
        // By its owner's ID, as `lnk storage create` keeps an agent's.
        let owner = format!("agent:{}", agent.id);
        let encrypted = |account: &&Account| {
            account
                .recorded(&owner)
                .is_some_and(|cloud| cloud.encrypted)
        };
        let cloud = clouds
            .clouds
            .iter()
            .find(encrypted)
            .and_then(|account| account.cloud(&owner).transpose())
            .ok_or_else(|| {
                link_format::refused(anyhow!(
                    "agent {} has no encrypted bucket here: lnk storage create connects one",
                    agent.id
                ))
            })??;
        Self::at(Rclone::installed()?, &cloud)
    }

    /// `cloud`'s bucket through `rclone`.
    pub fn at(rclone: Rclone, cloud: &Cloud) -> anyhow::Result<Self> {
        anyhow::ensure!(
            cloud.encrypted,
            "{}'s bucket isn't encrypted: an agent's collections are kept only encrypted",
            cloud.name
        );
        let locks = link_storage::files::config_dir()?.join("locks");
        link_files::create_private_dir(&locks)?;
        let whose = format!(
            "{}-{}",
            cloud.name,
            link_storage::files::safe(&cloud.folder)
        );
        Ok(Self {
            rclone: std::sync::Mutex::new(rclone),
            root: format!("{}{ROOT}", cloud.there()?.remote()),
            cloud: cloud.clone(),
            lock: locks.join(whose),
        })
    }

    /// Whether older events are copied into blocks here. A drive's listing
    /// sends no requests to spare, and another cloud may keep two objects
    /// of one name.
    fn folds(&self) -> bool {
        matches!(self.cloud.kind, Kind::Aws | Kind::Gcp | Kind::S3)
    }

    /// What `work` does with the bucket's engine, while its drive is there.
    fn with<T>(
        &self,
        work: impl FnOnce(&Rclone, &There) -> anyhow::Result<T>,
    ) -> anyhow::Result<T> {
        let engine = self.rclone.lock().unwrap_or_else(|e| e.into_inner());
        self.cloud.while_there(|there| work(&engine, there))
    }

    fn path(&self, name: &str) -> anyhow::Result<String> {
        link_store_contract::files::check_name(name)?;
        Ok(format!("{}{name}", self.root))
    }

    /// This machine's lock on the bucket, held while its guard lives. The
    /// file holds how many removals there have been.
    fn locked(&self) -> anyhow::Result<std::fs::File> {
        use std::os::fd::AsRawFd;
        use std::os::unix::fs::OpenOptionsExt;
        let file = std::fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW)
            .open(&self.lock)
            .with_context(|| format!("opening {}", self.lock.display()))?;
        // SAFETY: flock on a descriptor this function owns.
        let locked = unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX) };
        anyhow::ensure!(locked == 0, "locking {}", self.lock.display());
        Ok(file)
    }

    fn holding(&self) -> anyhow::Result<Holding<'_>> {
        Ok(Holding {
            bucket: self,
            locked: self.locked()?,
        })
    }

    /// An error unless object `name` is as `expect` says.
    fn expected(&self, name: &str, expect: &Expect) -> anyhow::Result<()> {
        let fine = match expect {
            Expect::Any => true,
            Expect::Absent => self.get_unlocked(name)?.is_none(),
            Expect::Version(v) => self.get_unlocked(name)?.is_some_and(|(_, now)| now == *v),
        };
        match fine {
            true => Ok(()),
            false => Err(Conflict { name: name.into() }.into()),
        }
    }

    fn get_unlocked(&self, name: &str) -> anyhow::Result<Option<(Vec<u8>, Version)>> {
        Ok(self
            .with(|engine, _| engine.object_get(&self.path(name)?, object_max()?))
            .map_err(|err| match err.downcast_ref::<Undecryptable>() {
                Some(why) => Damaged {
                    why: why.to_string(),
                }
                .into(),
                None => err,
            })?
            .map(|bytes| {
                let version = link_digest::sha256(&bytes);
                (bytes, version)
            }))
    }
}

/// The removals that `lock`, the bucket's lock file, held here, counts:
/// none in a new one. One that holds no count is given one that nothing
/// here has seen, so a copy begun before it isn't written.
fn counted(lock: &std::fs::File) -> anyhow::Result<u64> {
    use std::os::unix::fs::FileExt;
    let mut held = [0; COUNT + 1];
    let read = lock.read_at(&mut held, 0).context("reading its lock")?;
    let count = std::str::from_utf8(&held[..read]).map(str::trim_end);
    if count == Ok("") {
        return Ok(0);
    }
    if let Some(Ok(count)) = count.ok().map(str::parse) {
        return Ok(count);
    }
    link_format::aside_failed(
        "read how many removals its bucket's lock counts, so it's counted anew",
        &"it holds no number",
    );
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?;
    let anew = u64::try_from(now.as_nanos())?;
    count_in(lock, anew)?;
    Ok(anew)
}

/// Writes `count` in `lock`, over whatever it holds.
fn count_in(lock: &std::fs::File, count: u64) -> anyhow::Result<()> {
    use std::os::unix::fs::FileExt;
    lock.write_all_at(format!("{count:0COUNT$}").as_bytes(), 0)
        .and_then(|()| lock.set_len(COUNT as u64))
        .context("counting a removal in its lock")
}

impl Holding<'_> {
    fn removing(&self) -> anyhow::Result<()> {
        count_in(&self.locked, counted(&self.locked)?.wrapping_add(1))
    }

    /// Writes object `name`, given up once `within` passes, where given.
    fn put(
        &self,
        name: &str,
        data: &[u8],
        expect: &Expect,
        within: Option<std::time::Duration>,
    ) -> anyhow::Result<Version> {
        let bucket = self.bucket;
        let path = bucket.path(name)?;
        bucket.expected(name, expect)?;
        bucket.with(|engine, there| match there.drive() {
            Some(_) => engine.object_put_on_drive(there, &format!("{ROOT}{name}"), data),
            // The engine's own run holds the lock too: one that outlives this
            // process can't write after another writer here has begun.
            None => engine.object_put_holding(there, &path, data, &self.locked, within),
        })?;
        Ok(link_digest::sha256(data))
    }

    fn delete(&self, name: &str, expect: &Expect) -> anyhow::Result<()> {
        let path = self.bucket.path(name)?;
        self.bucket.expected(name, expect)?;
        self.bucket
            .with(|engine, there| engine.object_delete(there, &path))
    }

    fn delete_many(&self, folder: &str, names: &[String]) -> anyhow::Result<()> {
        let within = within(folder, names)?;
        let from = format!("{}{folder}", self.bucket.root);
        self.bucket
            .with(|engine, there| engine.object_delete_many(there, &from, &within))
    }
}

/// `names`, each whole, from `folder` (ending `/`), which they're all in.
fn within(folder: &str, names: &[String]) -> anyhow::Result<Vec<String>> {
    link_store_contract::files::check_name(folder.trim_end_matches('/'))?;
    let mut within = Vec::new();
    for name in names {
        link_store_contract::files::check_name(name)?;
        within.push(
            name.strip_prefix(folder)
                .with_context(|| format!("{} isn't in {folder}", link_format::clean(name)))?
                .to_string(),
        );
    }
    Ok(within)
}

/// `found`, by name in `folder`, by whole name, each with its version.
fn versioned(
    folder: &str,
    found: BTreeMap<String, Vec<u8>>,
) -> BTreeMap<String, (Vec<u8>, Version)> {
    let versioned = |(name, bytes): (String, Vec<u8>)| {
        let version = link_digest::sha256(&bytes);
        (format!("{folder}{name}"), (bytes, version))
    };
    found.into_iter().map(versioned).collect()
}

/// Reads are the bucket's own, and its changes take no lock again.
impl Store for Holding<'_> {
    fn get(&self, name: &str) -> anyhow::Result<Option<(Vec<u8>, Version)>> {
        self.bucket.get(name)
    }
    fn get_many(
        &self,
        folder: &str,
        names: &[String],
    ) -> anyhow::Result<BTreeMap<String, (Vec<u8>, Version)>> {
        self.bucket.get_many(folder, names)
    }
    fn get_some(&self, folder: &str, names: &[String]) -> anyhow::Result<Fetched> {
        self.bucket.get_some(folder, names)
    }
    fn folders(&self, folder: &str) -> anyhow::Result<Vec<String>> {
        self.bucket.folders(folder)
    }
    fn put(&self, name: &str, data: &[u8], expect: &Expect) -> anyhow::Result<Version> {
        Holding::put(self, name, data, expect, None)
    }
    fn put_copy(&self, name: &str, data: &[u8]) -> anyhow::Result<()> {
        Holding::put(self, name, data, &Expect::Any, Some(COPY_WITHIN)).map(|_| ())
    }
    fn delete(&self, name: &str, expect: &Expect) -> anyhow::Result<()> {
        Holding::delete(self, name, expect)
    }
    fn delete_many(&self, folder: &str, names: &[String]) -> anyhow::Result<()> {
        Holding::delete_many(self, folder, names)
    }
    fn removing(&self) -> anyhow::Result<()> {
        Holding::removing(self)
    }
    fn removals(&self) -> anyhow::Result<u64> {
        counted(&self.locked)
    }
    fn list(&self, prefix: &str) -> anyhow::Result<Vec<Object>> {
        self.bucket.list(prefix)
    }
    fn list_each(&self, prefix: &str, each: &mut dyn FnMut(Object)) -> anyhow::Result<()> {
        self.bucket.list_each(prefix, each)
    }
}

impl Store for Bucket {
    fn get(&self, name: &str) -> anyhow::Result<Option<(Vec<u8>, Version)>> {
        self.get_unlocked(name)
    }

    fn get_many(
        &self,
        folder: &str,
        names: &[String],
    ) -> anyhow::Result<BTreeMap<String, (Vec<u8>, Version)>> {
        let within = within(folder, names)?;
        let from = format!("{}{folder}", self.root);
        let found = self.with(|engine, _| engine.object_get_many(&from, &within, object_max()?))?;
        Ok(versioned(folder, found))
    }

    fn get_some(&self, folder: &str, names: &[String]) -> anyhow::Result<Fetched> {
        let within = within(folder, names)?;
        let from = format!("{}{folder}", self.root);
        let read = self.with(|engine, _| engine.object_get_some(&from, &within, object_max()?))?;
        if let Some(why) = read.why {
            link_format::aside_failed(
                "read every object of this conversation at once, so some are read alone",
                &format!("{why:#}"),
            );
        }
        let whole = |name| format!("{folder}{name}");
        Ok(Fetched {
            found: versioned(folder, read.found),
            unread: read.unread.into_iter().map(whole).collect(),
        })
    }

    fn folders(&self, folder: &str) -> anyhow::Result<Vec<String>> {
        link_store_contract::files::check_name(folder.trim_end_matches('/'))?;
        self.with(|engine, _| engine.object_folders(&format!("{}{folder}", self.root)))
    }

    fn put(&self, name: &str, data: &[u8], expect: &Expect) -> anyhow::Result<Version> {
        self.holding()?.put(name, data, expect, None)
    }

    fn put_copy(&self, name: &str, data: &[u8]) -> anyhow::Result<()> {
        self.holding()?.put_copy(name, data)
    }

    fn delete(&self, name: &str, expect: &Expect) -> anyhow::Result<()> {
        self.holding()?.delete(name, expect)
    }

    fn delete_many(&self, folder: &str, names: &[String]) -> anyhow::Result<()> {
        self.holding()?.delete_many(folder, names)
    }

    fn hold(&self) -> anyhow::Result<Option<Box<dyn Store + '_>>> {
        Ok(Some(Box::new(self.holding()?)))
    }

    fn removing(&self) -> anyhow::Result<()> {
        self.holding()?.removing()
    }

    fn removals(&self) -> anyhow::Result<u64> {
        counted(&self.locked()?)
    }

    /// Each object under `prefix`, its size, and when it was written where
    /// that takes no request more ([`Bucket::folds`]). A listing reads no
    /// object, so its version is left empty; [`Self::get`] gives an object's.
    fn list_each(&self, prefix: &str, each: &mut dyn FnMut(Object)) -> anyhow::Result<()> {
        // Listed from the folder `prefix` is in, then held to it.
        let folder = match prefix.rfind('/') {
            Some(at) => &prefix[..=at],
            None => "",
        };
        if !folder.is_empty() {
            link_store_contract::files::check_name(folder.trim_end_matches('/'))?;
        }
        let from = format!("{}{folder}", self.root);
        let mut each = |path: String, size, modified| {
            let object = Object {
                path: format!("{folder}{path}"),
                size,
                version: String::new(),
                modified,
            };
            if object.path.starts_with(prefix) {
                each(object);
            }
        };
        self.with(|engine, _| match self.folds() {
            true => engine.object_list_timed(&from, &mut each),
            false => {
                let listed = engine.object_list(&from)?.into_iter();
                listed.for_each(|(path, size)| each(path, size, 0));
                Ok(())
            }
        })
    }

    fn list(&self, prefix: &str) -> anyhow::Result<Vec<Object>> {
        let mut listed = Vec::new();
        self.list_each(prefix, &mut |object| listed.push(object))?;
        Ok(listed)
    }
}

/// The driver's answer to `request`: the agent's collections in its
/// bucket. An event that begins a group has the ones before it copied into
/// blocks, after the answer, and a read that finds bad blocks has them made
/// again as it goes on, since it may be stopped before its end.
pub fn answer(request: Request) -> anyhow::Result<Reply> {
    let agent = request.agent().clone();
    let bucket = Bucket::of(&agent)?;
    let folds = bucket.folds();
    let objects = store::objects::Objects::new(bucket, agent.clone());
    let fold = move |thread: &str| {
        let (agent, thread) = (agent.clone(), thread.to_string());
        fold_aside(move || store::objects::Objects::new(Bucket::of(&agent)?, agent).fold(&thread));
    };
    let objects = match folds {
        true => objects.telling(fold.clone()),
        false => objects,
    };
    let reply = objects.answer(&request)?;
    if let Some(thread) = store::objects::to_fold(&request, &reply).filter(|_| folds) {
        fold(thread);
    }
    Ok(reply)
}

/// Whether a fold runs in this driver: one at a time.
static FOLDING: Mutex<bool> = Mutex::new(false);

/// Told each time a fold ends.
static FOLDED: Condvar = Condvar::new();

fn folding() -> std::sync::MutexGuard<'static, bool> {
    FOLDING.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Waits for the fold that runs in this driver, if one does, for as long as
/// [`store::ENDS_WITHIN`]: a program that reads one conversation and ends still
/// has its blocks made, with no one waiting for them. What's left is the
/// next read's.
pub fn folded() {
    folded_within(store::ENDS_WITHIN);
}

/// [`folded`], for as long as `within`: whether none runs now.
fn folded_within(within: Duration) -> bool {
    let waited = FOLDED.wait_timeout_while(folding(), within, |runs| *runs);
    let (runs, _) = waited.unwrap_or_else(PoisonError::into_inner);
    !*runs
}

/// `fold`, on a thread of its own, unless one runs already: what that one
/// doesn't do is the next one's. No answer waits for it, and one stopped
/// with the driver, wherever it is, is gone on with by the next.
fn fold_aside(fold: impl FnOnce() -> anyhow::Result<usize> + Send + 'static) {
    if std::mem::replace(&mut *folding(), true) {
        return;
    }
    /// Says that none runs once it's dropped, by a panic too.
    struct Ends;
    impl Drop for Ends {
        fn drop(&mut self) {
            *folding() = false;
            FOLDED.notify_all();
        }
    }
    let ends = Ends;
    std::thread::spawn(move || {
        let _ends = ends;
        if let Err(err) = fold() {
            link_format::aside_failed(
                "copy a conversation's older events into blocks, which the next try goes on with",
                &format!("{err:#}"),
            );
        }
    });
}

/// What `lnk-bucket-store contract` says: it serves, and keeps jobs and files.
pub fn contract() -> store::Contract {
    store::Contract {
        jobs: true,
        files: true,
        ..store::Contract::serving()
    }
}

#[cfg(test)]
mod tests;
