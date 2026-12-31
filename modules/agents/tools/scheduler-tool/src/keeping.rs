//! The [`Store`]: the jobs, waiting and being fired, the day's count, the
//! runners' mark and the posts' turn.

use super::*;

/// Whether a job's dependencies ([`Job::after`]) let it fire.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Dependencies {
    /// Each ended done, or it has none.
    Ready,
    /// One hasn't ended yet.
    Waiting,
    /// One failed, was cancelled, or is gone: it never fires.
    Broken(String),
}
/// The lock of whoever moves, ends or counts the jobs.
pub(crate) const JOBS_CONTROL: &str = "jobs-control.lock";
/// The folder of the messages to teammates whose calls wait for their
/// answers ([`Store::await_answer`]).
const AWAITED: &str = "awaited";

/// The store: the agent's jobs, kept by a [`JobStore`] (a folder of the
/// agent's, [`store::Stored`], unless the machine gives another), and a
/// folder of this machine's beside them for what only this machine
/// needs: the runners' mark ([`Store::runner`]), the jobs started in the
/// agent's environment ([`jobs`]), and the posts' turn
/// ([`Address::post`]).
#[derive(Clone)]
pub struct Store {
    /// The agent's approvals, which say what its owner stopped. None:
    /// nothing stops its work here.
    pub(crate) approvals: Option<link_interactions::reached::Approvals>,
    /// Whether its jobs' schedules were taken up where they came from
    /// ([`Store::taken_up_elsewhere`]).
    pub(crate) taken_up: bool,
    dir: PathBuf,
    jobs: std::sync::Arc<dyn JobStore>,
    /// How many firings ended here ([`Store::firings_ended`]).
    ended: std::sync::Arc<std::sync::atomic::AtomicU64>,
}

impl std::fmt::Debug for Store {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Store")
            .field("dir", &self.dir)
            .finish_non_exhaustive()
    }
}

impl Store {
    /// Its folder.
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// The jobs in folder `dir` ([`store::Stored`]).
    pub fn new(dir: &Path) -> anyhow::Result<Self> {
        let folder = store::Stored::file(dir)?;
        Ok(Self {
            approvals: None,
            taken_up: false,
            dir: dir.to_path_buf(),
            jobs: std::sync::Arc::new(folder),
            ended: Default::default(),
        })
    }

    /// The jobs `jobs` keeps, and folder `dir` of this machine's for the
    /// rest.
    pub fn with(dir: &Path, jobs: std::sync::Arc<dyn JobStore>) -> anyhow::Result<Self> {
        link_files::create_private_dir(dir)
            .with_context(|| format!("creating {}", dir.display()))?;
        Ok(Self {
            approvals: None,
            taken_up: false,
            dir: dir.to_path_buf(),
            jobs,
            ended: Default::default(),
        })
    }

    /// It, its agent's owner's stops asked of `approvals`.
    pub fn with_approvals(
        mut self,
        approvals: Option<link_interactions::reached::Approvals>,
    ) -> Self {
        self.approvals = approvals;
        self
    }

    /// It, on a machine given no definitions, whose jobs outlive it: each
    /// job of a schedule was made as the schedule was taken up
    /// ([`crate::portable::taken_up`]), so it's due with no record of that
    /// here.
    pub fn taken_up_elsewhere(mut self) -> Self {
        self.taken_up = true;
        self
    }

    /// Keeps `job`, whole.
    pub fn put(&self, job: &Job) -> anyhow::Result<()> {
        let _lock = link_files::lock_file(&self.dir.join(JOBS_CONTROL))?;
        self.jobs.put(job)
    }

    /// Keeps `job` as it is now, unless it was cancelled or taken since it
    /// was read: whether it was still waiting.
    pub(crate) fn put_again(&self, job: &Job) -> anyhow::Result<bool> {
        let _lock = link_files::lock_file(&self.dir.join(JOBS_CONTROL))?;
        let waiting = self.get(&job.id).is_some();
        if waiting {
            self.jobs.put(job)?;
        }
        Ok(waiting)
    }

    /// Marks message `id` to a teammate as awaited: its call waits for
    /// the answer and gives it back, so the runner sends it back as no
    /// message of its own. A mark of this machine's, beside the jobs: a file
    /// the call holds locked, so one whose process ended waits no more.
    pub(crate) fn await_answer(&self, id: &str) -> anyhow::Result<std::fs::File> {
        link_machine::machine::check_id(id)?;
        let dir = self.dir.join(AWAITED);
        link_files::create_private_dir(&dir)
            .with_context(|| format!("creating {}", dir.display()))?;
        link_files::lock_file(&dir.join(id)).with_context(|| format!("marking {id} awaited"))
    }

    /// Whether a call waits for message `id`'s answer still: its mark is
    /// there, and locked by it. One whose lock can't be looked at is said,
    /// and taken for gone: an answer given twice is better than none.
    pub(crate) fn is_awaited(&self, id: &str) -> bool {
        let looked = || -> std::io::Result<bool> {
            match std::fs::File::open(self.dir.join(AWAITED).join(id)) {
                Ok(mark) => Ok(!link_files::fs::try_lock(&mark)?),
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(false),
                Err(err) => Err(err),
            }
        };
        looked().unwrap_or_else(|err| {
            warn_why(
                sentence!("Whether a message's call still waits couldn't be read."),
                &err.into(),
            );
            false
        })
    }

    /// The runner's [`Self::take_awaited`]: true only where the call that
    /// left the mark waits still, which then gives the answer back.
    pub(crate) fn left_to_call(&self, id: &str) -> bool {
        let waits = self.is_awaited(id);
        self.take_awaited(id) && waits
    }

    /// Takes message `id`'s awaited mark: true for the one of the call
    /// and the runner that took it first, so exactly one says what came
    /// of it, the call by giving it back, the runner by sending it back.
    pub(crate) fn take_awaited(&self, id: &str) -> bool {
        link_machine::machine::check_id(id).is_ok()
            && std::fs::remove_file(self.dir.join(AWAITED).join(id)).is_ok()
    }

    /// Job `id`, waiting, if it's there.
    pub fn get(&self, id: &str) -> Option<Job> {
        self.jobs.get(Place::Waiting, id)
    }

    /// Job `id`, wherever it is: waiting, being fired or ended.
    pub(crate) fn find(&self, id: &str) -> Option<Job> {
        [Place::Waiting, Place::Firing, Place::Ending, Place::Ended]
            .into_iter()
            .find_map(|place| self.jobs.get(place, id))
    }

    /// Job `id` ended, with its outcome, if it's kept.
    pub fn ended(&self, id: &str) -> Option<Job> {
        self.jobs.get(Place::Ended, id)
    }

    /// Every job ended and kept, longest ended first.
    pub fn ended_jobs(&self) -> Vec<Job> {
        let mut jobs = self.jobs.list(Place::Ended);
        jobs.sort_by_key(|job| (job.outcome.as_ref().map_or(0, |o| o.at), job.id.clone()));
        jobs
    }

    /// Cancels job `id`, waiting or being fired, and with it every job it
    /// coordinates ([`Job::parent`]) and every job waiting on it
    /// ([`Job::after`]), each kept ended as cancelled. A subagent at work
    /// finishes the turn it's in, but what it answers is never kept, and
    /// nothing it started fires again. Whether it was there.
    pub fn cancel(&self, id: &str) -> anyhow::Result<bool> {
        link_machine::machine::check_id(id)?;
        let _lock = link_files::lock_file(&self.dir.join(JOBS_CONTROL))?;
        let mut cancelled = self.cancel_locked(id, "cancelled", now())?;
        // A subagent that answered and ended done: what it left waiting
        // goes with it, and it's kept cancelled, so it starts nothing more.
        if !cancelled
            && let Some(ended) = self.ended(id)
            && matches!(
                ended.outcome.as_ref().map(|o| &o.how),
                Some(How::Done { .. })
            )
        {
            self.keep_ended(
                ended,
                How::Cancelled {
                    why: "cancelled after it answered".into(),
                },
                now(),
            )?;
            self.cascade(id, now())?;
            cancelled = true;
        }
        self.prune(now());
        Ok(cancelled)
    }

    /// Deletes job `id`: cancelled as [`Store::cancel`] cancels it, with
    /// what it coordinates and what waits on them, and then gone, kept
    /// neither waiting nor ended, so no list shows it. One that already
    /// ended is taken out of what's kept. Whether it was there.
    pub fn delete(&self, id: &str) -> anyhow::Result<bool> {
        let cancelled = self.cancel(id)?;
        let _lock = link_files::lock_file(&self.dir.join(JOBS_CONTROL))?;
        let removed = self.jobs.remove(Place::Ended, id);
        Ok(cancelled || removed)
    }

    /// [`Store::cancel`], under the jobs' lock, `why` kept as its reason.
    fn cancel_locked(&self, id: &str, why: &str, at: u64) -> anyhow::Result<bool> {
        let place = [Place::Waiting, Place::Firing]
            .into_iter()
            .find(|place| self.jobs.get(*place, id).is_some());
        let Some(place) = place else {
            return Ok(false);
        };
        let Some(job) = self.jobs.get(place, id) else {
            return Ok(false);
        };
        // Taken first, so a runner settling it meanwhile finds it gone. One
        // cut off before it's kept cancelled is found there as it was.
        if !self.jobs.shift(id, place, Place::Ending) {
            return Ok(false);
        }
        let how = How::Cancelled {
            why: why.to_string(),
        };
        if let Err(err) = self.keep_ended(job, how, at) {
            self.jobs.shift(id, Place::Ending, place);
            return Err(err);
        }
        self.cascade(id, at)?;
        self.jobs.remove(Place::Ending, id);
        Ok(true)
    }

    /// Cancels what ended job `id` leaves unable to go on: the jobs it
    /// coordinated, and those waiting on it.
    fn cascade(&self, id: &str, at: u64) -> anyhow::Result<()> {
        let related: Vec<(String, String)> = self
            .jobs()
            .into_iter()
            .chain(self.firing())
            // Word of how it ended isn't its work.
            .filter(|job| job.kind != Kind::Reply)
            .filter_map(|job| {
                if job.parent.as_deref() == Some(id) {
                    Some((job.id, format!("its coordinator {id} ended without it")))
                } else if job.after.iter().any(|a| a == id) {
                    Some((job.id, format!("job {id} it waits on didn't end done")))
                } else {
                    None
                }
            })
            .collect();
        for (child, why) in related {
            self.cancel_locked(&child, &why, at)?;
        }
        Ok(())
    }

    /// Keeps `job` ended as `how` at `at`, and wakes the runner when a
    /// job waits on it.
    fn keep_ended(&self, mut job: Job, how: How, at: u64) -> anyhow::Result<()> {
        job.outcome = Some(Outcome { at, how });
        self.jobs.put_ended(&job)?;
        // A waiting job put again moves the mark: the runner looks now.
        for waiting in self.jobs() {
            if waiting.after.contains(&job.id) {
                self.jobs.put(&waiting)?;
            }
        }
        Ok(())
    }

    /// Whether `job`'s dependencies let it fire now.
    pub fn dependencies(&self, job: &Job) -> Dependencies {
        for id in &job.after {
            if let Some(ended) = self.ended(id) {
                match ended.outcome.map(|o| o.how) {
                    Some(How::Done { .. }) => continue,
                    Some(How::Failed { .. }) => {
                        return Dependencies::Broken(format!("job {id} it waits on failed"));
                    }
                    Some(How::Stopped { .. }) => {
                        return Dependencies::Broken(format!("job {id} it waits on was stopped"));
                    }
                    _ => {
                        return Dependencies::Broken(format!("job {id} it waits on was cancelled"));
                    }
                }
            }
            let pending = [Place::Waiting, Place::Firing, Place::Ending]
                .into_iter()
                .any(|place| self.jobs.get(place, id).is_some());
            match pending {
                true => return Dependencies::Waiting,
                false => {
                    return Dependencies::Broken(format!("job {id} it waits on is gone"));
                }
            }
        }
        Dependencies::Ready
    }

    /// Whether job `id` may still start work of its own: waiting, being
    /// fired, or ended done (a coordinator whose answers come in after
    /// its turn). Not once it was cancelled, failed or is gone, so nothing
    /// it starts outlives its cancelling.
    pub(crate) fn at_work(&self, id: &str) -> bool {
        if let Some(ended) = self.ended(id) {
            return matches!(ended.outcome.map(|o| o.how), Some(How::Done { .. }));
        }
        [Place::Waiting, Place::Firing, Place::Ending]
            .into_iter()
            .any(|place| self.jobs.get(place, id).is_some())
    }

    /// Ends job `id`, waiting, as `why` says, its dependencies broken:
    /// kept cancelled, with what it coordinates and what waits on it.
    pub(super) fn break_off(&self, id: &str, why: &str) -> anyhow::Result<bool> {
        link_machine::machine::check_id(id)?;
        let _lock = link_files::lock_file(&self.dir.join(JOBS_CONTROL))?;
        self.cancel_locked(id, why, now())
    }

    /// Ends `job`, made in a chat the agent isn't shared with any more: a
    /// schedule deleted, anything else kept cancelled. A subagent at work
    /// is stopped first, as its owner stops one. Whether it was there.
    pub(crate) fn end_unshared(&self, job: &Job) -> anyhow::Result<bool> {
        if job.kind == Kind::Task && self.jobs.get(Place::Firing, &job.id).is_some() {
            holding::stop(self, &job.thread)?;
        }
        let _lock = link_files::lock_file(&self.dir.join(JOBS_CONTROL))?;
        let ended = self.cancel_locked(&job.id, "its chat isn't shared any more", now())?;
        if ended && job.kind == Kind::Schedule {
            self.jobs.remove(Place::Ended, &job.id);
        }
        Ok(ended)
    }

    /// Forgets the ended jobs kept past [`Limits::ended_keep_secs`] at `at`, and the
    /// longest ended past [`Limits::ended_max`], but for the subagents that
    /// started one still waiting.
    pub fn prune(&self, at: u64) {
        let ended = self.ended_jobs();
        let over = ended.len().saturating_sub(limits().ended_max);
        // A subagent still to start is looked at through each above it.
        let above = self.above_all();
        for (n, job) in ended.into_iter().enumerate() {
            if above.contains(&job.thread) {
                continue;
            }
            let when = job.outcome.as_ref().map_or(0, |o| o.at);
            if n < over || at.saturating_sub(when) > limits().ended_keep_secs {
                self.jobs.remove(Place::Ended, &job.id);
            }
        }
    }

    fn read(&self, place: Place) -> Vec<Job> {
        let mut jobs = self.jobs.list(place);
        jobs.sort_by_key(|job: &Job| (job.due, job.id.clone()));
        jobs
    }

    /// Every job waiting, soonest first.
    pub fn jobs(&self) -> Vec<Job> {
        self.read(Place::Waiting)
    }

    /// When the soonest job waiting is due: none if none is; an error
    /// when its store can't say ([`JobStore::next`]).
    pub fn next(&self) -> anyhow::Result<Option<u64>> {
        self.jobs.next()
    }

    /// How many jobs are waiting, none read.
    pub fn waiting(&self) -> usize {
        self.jobs.count(Place::Waiting)
    }

    /// Every job being fired.
    pub fn firing(&self) -> Vec<Job> {
        self.read(Place::Firing)
    }

    /// Takes job `id` to fire it, moving it aside: whether it was still
    /// there (not cancelled, nor taken by another runner).
    pub(super) fn claim(&self, id: &str) -> bool {
        self.jobs.shift(id, Place::Waiting, Place::Firing)
    }

    /// Ends the firing of job `id`: it waits again as `then`, or is gone.
    /// Nothing if it was cancelled meanwhile; kept aside if `then` can't
    /// be written, so it can't fire again before the runner restarts.
    pub(super) fn settle(&self, id: &str, then: Option<&Job>) -> anyhow::Result<()> {
        link_machine::machine::check_id(id)?;
        let _lock = link_files::lock_file(&self.dir.join(JOBS_CONTROL))?;
        // Taken from being fired first, so a cancel is either before (and
        // wins) or after (and finds it waiting again).
        if !self.jobs.shift(id, Place::Firing, Place::Ending) {
            self.firing_ended();
            return Ok(());
        }
        if let Some(job) = then
            && let Err(err) = self.jobs.put(job)
        {
            self.jobs.shift(id, Place::Ending, Place::Firing);
            return Err(err);
        }
        self.jobs.remove(Place::Ending, id);
        self.firing_ended();
        Ok(())
    }

    /// How many firings this process ended on this store: a mark that
    /// differs once one more did, read from no file.
    pub fn firings_ended(&self) -> u64 {
        self.ended.load(std::sync::atomic::Ordering::Relaxed)
    }

    fn firing_ended(&self) {
        self.ended
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }

    /// Ends the firing of job `id` for good, kept ended as `how`: what
    /// it coordinated still waiting is cancelled once it didn't end done,
    /// and what waits on it is woken. Nothing if it was cancelled
    /// meanwhile, which wins.
    pub(super) fn finish(&self, id: &str, how: How) -> anyhow::Result<()> {
        link_machine::machine::check_id(id)?;
        let _lock = link_files::lock_file(&self.dir.join(JOBS_CONTROL))?;
        if !self.jobs.shift(id, Place::Firing, Place::Ending) {
            self.firing_ended();
            return Ok(());
        }
        let Some(job) = self.jobs.get(Place::Ending, id) else {
            self.firing_ended();
            return Ok(());
        };
        let done = matches!(how, How::Done { .. });
        if let Err(err) = self.keep_ended(job, how, now()) {
            self.jobs.shift(id, Place::Ending, Place::Firing);
            return Err(err);
        }
        // Gone last, so one cut off here still ends what it left waiting.
        if !done {
            self.cascade(id, now())?;
        }
        self.jobs.remove(Place::Ending, id);
        self.firing_ended();
        self.prune(now());
        Ok(())
    }

    /// The jobs a stopped runner was firing, waiting again: a restart
    /// loses none, and a harness that may have acted on one refuses it. Each
    /// counts as a try, so one that stops the runner each time is given
    /// up on at the next look, never fired again.
    pub fn recover(&self) {
        // What a runner before these kept: its subagents' marks.
        link_format::aside_unless_missing(
            AsRef::<std::path::Path>::as_ref(&self.dir.join("running")),
            std::fs::remove_dir_all(self.dir.join("running")),
        );
        // A firing stopped as it ended. Kept already as it ended, it's
        // never fired again; else it's being fired, again.
        for job in self.jobs.list(Place::Ending) {
            let ended = self.ended(&job.id);
            if ended.is_none() && self.get(&job.id).is_none() {
                self.jobs.shift(&job.id, Place::Ending, Place::Firing);
                continue;
            }
            self.jobs.remove(Place::Ending, &job.id);
            let done = |job: &Job| {
                let how = job.outcome.as_ref().map(|o| &o.how);
                matches!(how, Some(How::Done { .. }))
            };
            if ended.is_some_and(|job| !done(&job)) {
                link_format::Reported::reported(
                    self.cascade(&job.id, now()),
                    "cancel what an ended job left waiting",
                );
            }
        }
        for job in self.firing() {
            let job = Job {
                tries: job.tries + 1,
                ..job
            };
            if let Err(err) = self.settle(&job.id, Some(&job)) {
                warn_why(
                    sentence!(
                        "The job from {} couldn't be updated.",
                        Foreign::new(&job.from())
                    ),
                    &err,
                );
            }
        }
    }

    /// How many messages went on the day holding `at`, in the agent's
    /// time zone.
    pub fn sent_on(&self, at: u64) -> u32 {
        let (day, sent) = self.jobs.day();
        match day == local_day(at) {
            true => sent,
            false => 0,
        }
    }

    /// Gives back the count of one that never started, on the day holding
    /// `at`.
    pub(super) fn uncount(&self, at: u64) -> anyhow::Result<()> {
        let _lock = link_files::lock_file(&self.dir.join(JOBS_CONTROL))?;
        match self.sent_on(at) {
            0 => Ok(()),
            sent => self.jobs.set_day(local_day(at), sent - 1),
        }
    }

    /// Counts one message sent on the day holding `at`.
    pub(super) fn count(&self, at: u64) -> anyhow::Result<()> {
        let _lock = link_files::lock_file(&self.dir.join(JOBS_CONTROL))?;
        self.jobs.set_day(local_day(at), self.sent_on(at) + 1)
    }

    /// How many subagents are at work: their tasks waiting, or fired and
    /// not ended.
    /// Each job's kind only is read ([`JobStore::kinds`]), its text never.
    pub fn subagents(&self) -> u32 {
        // One ending is still at work until its outcome is kept.
        [Place::Waiting, Place::Firing, Place::Ending]
            .into_iter()
            .flat_map(|place| self.jobs.kinds(place))
            .filter(|kind| *kind == Kind::Task)
            .count() as u32
    }

    /// A mark that differs once a job is put, taken or cancelled
    /// ([`JobStore::changed`]).
    pub fn changed(&self) -> Option<u64> {
        self.jobs.changed()
    }

    /// Waits until `until` (a minute at most), or until a job is put,
    /// taken or cancelled since the mark was `changed`
    /// ([`Store::changed`], taken before the jobs were read, so a job put
    /// meanwhile isn't missed): the mark, looked at once a second, reads
    /// no job.
    pub fn wait(&self, until: Option<u64>, changed: Option<u64>) {
        self.wait_while(until, changed, &|| true)
    }

    /// [`Store::wait`], or until `keep` says no.
    #[expect(clippy::disallowed_methods, reason = "the scheduler's own period")]
    pub fn wait_while(&self, until: Option<u64>, changed: Option<u64>, keep: &dyn Fn() -> bool) {
        let until = until
            .unwrap_or(u64::MAX)
            .min(now() + limits().look_at_most_secs);
        loop {
            std::thread::sleep(limits().look_every());
            if now() >= until || self.changed() != changed || !keep() {
                return;
            }
        }
    }

    /// Marks a runner at work on the store until the mark is dropped (a
    /// lock on `runner.lock`, let go when its process ends, however it
    /// ends). The first, alone, moves back what a stopped one was firing
    /// ([`Store::recover`]); another beside it leaves alone what that one
    /// fires: a runner the calendar wakes each minute may still be
    /// waiting on a firing when the next starts.
    pub fn runner(&self) -> anyhow::Result<std::fs::File> {
        use std::os::fd::AsRawFd;
        let file = self.lock_file("runner.lock")?;
        // SAFETY: flock takes only the file's descriptor, open while
        // `file` lives.
        let alone = unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } == 0;
        if alone {
            self.recover();
        }
        // Shared from here: another runner may start beside it.
        if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_SH) } != 0 {
            return Err(std::io::Error::last_os_error())
                .with_context(|| format!("locking {}", self.dir.join("runner.lock").display()));
        }
        Ok(file)
    }

    /// The posts' turn ([`Address::post`]), held until it's dropped (a
    /// lock on `post.lock`): one post at a time, each reading the jobs
    /// once it has its turn, so the last one made says what's kept last.
    pub(super) fn posting(&self) -> anyhow::Result<std::fs::File> {
        use std::os::fd::AsRawFd;
        let file = self.lock_file("post.lock")?;
        // SAFETY: as in [`Store::runner`].
        if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX) } != 0 {
            return Err(std::io::Error::last_os_error())
                .with_context(|| format!("locking {}", self.dir.join("post.lock").display()));
        }
        Ok(file)
    }

    /// Lock file `name` in its folder, opened in place, never through a
    /// link (`O_NOFOLLOW`): one put at its name, by whoever else writes
    /// the folder, leads nowhere.
    fn lock_file(&self, name: &str) -> anyhow::Result<std::fs::File> {
        use std::os::unix::fs::OpenOptionsExt;
        let path = self.dir.join(name);
        std::fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .custom_flags(libc::O_NOFOLLOW)
            .open(&path)
            .with_context(|| format!("opening {}", path.display()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::*;

    /// A link put at a lock's name is never followed: the runner and the
    /// posts refuse it, and make nothing where it points.
    #[test]
    fn a_lock_is_never_reached_through_a_link() {
        let (dir, store) = store("lock-link");
        let target = dir.join("elsewhere");
        for name in ["runner.lock", "post.lock"] {
            std::os::unix::fs::symlink(&target, store.dir.join(name)).unwrap();
        }
        assert!(store.runner().is_err());
        assert!(store.posting().is_err());
        assert!(!target.exists(), "a lock made through its link");
        for name in ["runner.lock", "post.lock"] {
            std::fs::remove_file(store.dir.join(name)).unwrap();
        }
        assert!(store.runner().is_ok());
        assert!(store.posting().is_ok());
    }

    /// Jobs are counted by their files, and subagents by each file's
    /// kind, read from its start; a file written otherwise is read whole.
    #[test]
    fn jobs_are_counted_without_reading_them() {
        let (dir, store) = store("counted");
        assert_eq!((store.waiting(), store.subagents()), (0, 0));
        let id = |n: u32| format!("job{n:09}");
        for n in 0..5 {
            let mut job = job(&id(n), 100);
            if n % 2 == 0 {
                job.kind = Kind::Task;
                job.text = "x".repeat(64 << 10);
            }
            store.put(&job).unwrap();
        }
        assert_eq!((store.waiting(), store.subagents()), (5, 3));
        // Written by hand, its fields in another order: read whole.
        let mut by_hand = serde_json::to_value(job(&id(7), 100)).unwrap();
        by_hand["kind"] = serde_json::json!("task");
        let kept = serde_json::json!({"due": 100, "spec": by_hand, "id": id(7)});
        let pretty = serde_json::to_vec_pretty(&kept).unwrap();
        std::fs::create_dir_all(dir.join("schedule/firing")).unwrap();
        std::fs::write(
            dir.join("schedule/firing").join(format!("{}.json", id(7))),
            pretty,
        )
        .unwrap();
        assert_eq!(store.subagents(), 4);
        // Being fired isn't waiting; a file aside isn't a job.
        assert_eq!(store.waiting(), 5);
        std::fs::write(dir.join("schedule/jobs/x.123.tmp"), "{}").unwrap();
        assert_eq!(store.waiting(), 5);
        assert_eq!(store.jobs().len(), store.waiting());
    }
}
