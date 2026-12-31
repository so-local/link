//! Drivers kept running by the store bridge, a few at a time, and a
//! driver's own `main` ([`drive`]).

use super::*;

/// How many idle drivers of one program and folder the store bridge
/// keeps running: each holds what it reaches its store with (a
/// connection), so an agent's bridge holds at most this many while idle.
pub const BRIDGE_KEPT: usize = 2;

/// How long the store bridge keeps an idle driver running before it stops
/// it, and whatever it held with it.
pub const BRIDGE_KEPT_IDLE: Duration = Duration::from_secs(60);

/// How often idle drivers are looked for, to stop each idle past
/// [`BRIDGE_KEPT_IDLE`], whether or not another call comes.
pub const SWEEP_EVERY: Duration = Duration::from_secs(5);

/// A driver as it's run: its program, folder and environment besides.
type Run = (PathBuf, PathBuf, Vec<(String, String)>);

/// Which build of a program its file holds: its device, inode, size and
/// when it was changed, another once it's replaced.
type Build = (u64, u64, u64, i64, i64);

/// The build at `program`.
fn build_of(program: &Path) -> anyhow::Result<Build> {
    use std::os::unix::fs::MetadataExt;
    let meta = std::fs::metadata(program)
        .with_context(|| format!("reading the driver {}", program.display()))?;
    Ok((
        meta.dev(),
        meta.ino(),
        meta.size(),
        meta.mtime(),
        meta.mtime_nsec(),
    ))
}

/// Each idle driver, by how it's run, and since when.
type Idle = std::collections::HashMap<Run, Vec<(Server, std::time::Instant)>>;

/// The drivers the store bridge keeps running, those whose contract says
/// `serve`: each idle one by its program and folder, since when, and
/// each program's contract, asked once of each build of it.
pub(super) struct Running {
    contracts: std::sync::Mutex<std::collections::HashMap<PathBuf, (Build, Contract)>>,
    idle: std::sync::Mutex<Idle>,
    /// The longest a call may take before its driver is stopped.
    timeout: Duration,
    /// How many idle ones it keeps of a program and folder, and how long.
    kept: usize,
    kept_idle: Duration,
    /// How often its sweep looks for idle ones ([`Running::sweep`]).
    sweep_every: Duration,
}

impl Default for Running {
    fn default() -> Self {
        Self {
            contracts: Default::default(),
            idle: Default::default(),
            timeout: CALL_TIMEOUT,
            kept: BRIDGE_KEPT,
            kept_idle: BRIDGE_KEPT_IDLE,
            sweep_every: SWEEP_EVERY,
        }
    }
}

impl Running {
    /// `request`, answered by `driver`: one kept running when it serves,
    /// else one run for it. A request of jobs to a driver that keeps none
    /// is refused, the driver never run for it, and one to a driver whose
    /// contract can't be read is refused with why.
    pub(super) fn call(&self, driver: &Driver, request: &Request) -> anyhow::Result<Reply> {
        let contract = self.contract(driver);
        let contract = match contract {
            Err(err) if request.of_jobs() || request.of_files() => return Err(err),
            other => other,
        };
        let says = |keeps: fn(&Contract) -> bool| contract.as_ref().is_ok_and(keeps);
        if request.of_jobs() && !says(|c| c.jobs) {
            bail!(
                "lnk-{} keeps no jobs: its contract doesn't say jobs",
                driver.name
            );
        }
        if request.of_files() && !says(|c| c.files) {
            bail!(
                "lnk-{} keeps no files: its contract doesn't say files",
                driver.name
            );
        }
        self.answer(driver, contract, request)
    }

    /// `request`, answered by `driver`, whose contract is `contract`: one
    /// kept running when it serves, started again if it stopped while
    /// idle, else one run for it ([`Driver::call_once`]), which every
    /// driver answers, one whose contract can't be read too.
    pub(super) fn answer(
        &self,
        driver: &Driver,
        contract: anyhow::Result<Contract>,
        request: &Request,
    ) -> anyhow::Result<Reply> {
        let serves = contract.map(|c| c.serve).unwrap_or_else(|err| {
            link_format::aside_failed(
                &format!(
                    "ask lnk-{} what it keeps, so it runs once a call",
                    driver.name
                ),
                &format!("{err:#}"),
            );
            false
        });
        if !serves {
            return driver.call_once(request);
        }
        self.stop_idle();
        let key = (
            driver.program.clone(),
            driver.dir.clone(),
            driver.env.clone(),
        );
        let idle = |key: &Run| {
            self.idle
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .get_mut(key)
                .and_then(Vec::pop)
                .map(|(server, _)| server)
        };
        let mut server = match idle(&key) {
            Some(server) => server,
            None => Server::start(driver)?,
        };
        let answered = match server.call(request, self.timeout) {
            // It stopped while idle, and never read the request: once
            // more, on a fresh one. One that stopped after it read it, or
            // was stopped for taking too long, is never kept nor asked
            // again: the call may have been done.
            Err(Sent::Not(_)) => {
                server = Server::start(driver)?;
                server.call(request, self.timeout)
            }
            other => other,
        };
        let reply = match answered {
            Ok(reply) => reply,
            Err(Sent::Not(err) | Sent::Unanswered(err)) => return Err(err),
        };
        let mut idle = self.idle.lock().unwrap_or_else(|e| e.into_inner());
        let kept = idle.entry(key).or_default();
        if kept.len() < self.kept {
            kept.push((server, std::time::Instant::now()));
        }
        drop(idle);
        match reply {
            Reply::Error { error } => bail!("lnk-{}: {}", driver.name, link_format::clean(&error)),
            reply => Ok(reply),
        }
    }

    /// A thread of its own stopping `running`'s idle drivers once they've
    /// been idle long enough, whether or not another call comes. It ends
    /// once `stop` says so, or `running` is gone.
    #[expect(
        clippy::disallowed_methods,
        reason = "the sweep's own period of looking"
    )]
    pub(super) fn sweep(
        running: &std::sync::Arc<Running>,
        stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
    ) {
        let every = running.sweep_every;
        let running = std::sync::Arc::downgrade(running);
        std::thread::spawn(move || {
            while !stop.load(std::sync::atomic::Ordering::Relaxed) {
                std::thread::sleep(every);
                match running.upgrade() {
                    Some(running) => running.stop_idle(),
                    None => return,
                }
            }
        });
    }

    /// Every driver idle longer than it keeps one, let go: it ends once it
    /// has finished what it does after its answers.
    pub(super) fn stop_idle(&self) {
        let mut stopped = Vec::new();
        {
            let mut idle = self.idle.lock().unwrap_or_else(|e| e.into_inner());
            for kept in idle.values_mut() {
                let (old, fresh): (Vec<_>, Vec<_>) = std::mem::take(kept)
                    .into_iter()
                    .partition(|(_, since)| since.elapsed() >= self.kept_idle);
                *kept = fresh;
                stopped.extend(old);
            }
            idle.retain(|_, kept| !kept.is_empty());
        }
        // Let go outside the lock.
        drop(stopped);
    }

    /// `driver`'s contract, asked once of each build of its program: an
    /// error when it can't be read, or isn't of this version, and it's
    /// asked again the next time.
    pub(super) fn contract(&self, driver: &Driver) -> anyhow::Result<Contract> {
        let build = build_of(&driver.program)?;
        if let Some((of, contract)) = self
            .contracts
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&driver.program)
            && *of == build
        {
            return Ok(contract.clone());
        }
        let contract = driver.contract_within(self.timeout)?;
        self.contracts
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(driver.program.clone(), (build, contract.clone()));
        Ok(contract)
    }
}

/// A child stopped once it has run too long, unless [`Watched::end`]
/// comes first.
pub(super) struct Watched {
    done: std::sync::mpsc::Sender<()>,
    watchdog: std::thread::JoinHandle<bool>,
}

impl Watched {
    /// Stops `child` (its process ID, or its group's negated), which its
    /// caller hasn't waited for, `timeout` from now.
    pub(super) fn start(child: libc::pid_t, timeout: Duration) -> Self {
        let (done, waiting) = std::sync::mpsc::channel::<()>();
        let watchdog = std::thread::spawn(move || {
            let late = matches!(
                waiting.recv_timeout(timeout),
                Err(std::sync::mpsc::RecvTimeoutError::Timeout)
            );
            if late {
                // SAFETY: a signal to the caller's own child, or its group,
                // the child not yet waited for.
                unsafe { libc::kill(child, libc::SIGKILL) };
            }
            late
        });
        Self { done, watchdog }
    }

    /// It answered, or ended: whether it had to be stopped.
    pub(super) fn end(self) -> bool {
        // What it waits on, gone: it stops waiting.
        drop(self.done);
        self.watchdog.join().unwrap_or_else(|_| {
            link_format::aside_failed("watch a driver's answer", &"its watchdog panicked");
            false
        })
    }
}

/// Why a driver was stopped after `timeout`.
pub(super) fn took_too_long(timeout: Duration) -> String {
    let seconds = timeout.as_secs();
    let plural = if seconds == 1 { "" } else { "s" };
    format!("it didn't answer within {seconds} second{plural}, so it was stopped")
}

/// A driver kept running: `lnk-<name> serve`, a call a line. Dropped, one
/// that answered every call is left to end by itself, and any other is
/// stopped.
struct Server {
    name: String,
    /// Its process ID, and its group's.
    id: libc::pid_t,
    /// Each here until it's dropped.
    child: Option<std::process::Child>,
    stdin: Option<std::process::ChildStdin>,
    /// Whether it has answered every call made to it.
    answered: bool,
    stdout: std::io::BufReader<std::process::ChildStdout>,
    /// The last of what it said on stderr, read as it comes so it never
    /// blocks on a full pipe.
    errors: std::sync::Arc<std::sync::Mutex<Vec<u8>>>,
}

/// Why a call to a driver kept running failed: before it was sent, or
/// after, its answer never read.
enum Sent {
    Not(anyhow::Error),
    Unanswered(anyhow::Error),
}

impl Server {
    fn start(driver: &Driver) -> anyhow::Result<Self> {
        // A process group of its own: stopping it stops whatever it started,
        // which could otherwise hold its answer's pipe open.
        let mut child = std::os::unix::process::CommandExt::process_group(
            &mut link_secretive::process::ours(&driver.program),
            0,
        )
        .arg("serve")
        .env(DIR_ENV, &driver.dir)
        .envs(driver.env.iter().map(|(k, v)| (k, v)))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .with_context(|| format!("running lnk-{} serve", driver.name))?;
        let errors = match child.stderr.take() {
            Some(stderr) => link_format::keep_stderr(stderr),
            None => std::sync::Arc::default(),
        };
        let (Some(stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
            link_format::Reported::reported(child.kill(), "stop a child program");
            link_format::Reported::reported(child.wait(), "wait for a child program");
            bail!("running lnk-{} serve: no pipes", driver.name);
        };
        Ok(Self {
            name: driver.name.clone(),
            id: child.id() as libc::pid_t,
            child: Some(child),
            stdin: Some(stdin),
            answered: true,
            stdout: std::io::BufReader::new(stdout),
            errors,
        })
    }

    /// `request` as a line, its reply read as one, stopped past
    /// `timeout` from its first byte written.
    fn call(&mut self, request: &Request, timeout: Duration) -> Result<Reply, Sent> {
        use std::io::{BufRead, Read, Write};
        let mut line = serde_json::to_vec(request).map_err(|err| Sent::Not(err.into()))?;
        line.push(b'\n');
        self.answered = false;
        let watched = Watched::start(-self.id, timeout);
        let written = match &mut self.stdin {
            Some(stdin) => stdin.write_all(&line).and_then(|()| stdin.flush()),
            None => Err(std::io::ErrorKind::BrokenPipe.into()),
        };
        let mut answer = String::new();
        let read = match &written {
            Ok(()) => (&mut self.stdout).take(ANSWER_MAX).read_line(&mut answer),
            Err(_) => Ok(0),
        };
        let stopped = watched.end();
        if let Err(err) = written
            && !stopped
        {
            return Err(Sent::Not(
                anyhow::Error::new(err).context(format!("calling lnk-{} serve", self.name)),
            ));
        }
        let unanswered = |why: String| {
            let said = self.errors.lock().unwrap_or_else(|e| e.into_inner());
            Sent::Unanswered(anyhow::anyhow!(
                "lnk-{} serve: {why}: {}",
                self.name,
                String::from_utf8_lossy(&said).trim()
            ))
        };
        match read {
            Ok(0) if stopped => Err(unanswered(took_too_long(timeout))),
            Err(err) => Err(unanswered(err.to_string())),
            Ok(0) => Err(unanswered("it stopped without answering".into())),
            Ok(_) => {
                let reply = serde_json::from_str(&answer)
                    .map_err(|_| unanswered("its answer isn't a reply".into()))?;
                self.answered = true;
                Ok(reply)
            }
        }
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        // Its requests ended.
        drop(self.stdin.take());
        let Some(mut child) = self.child.take() else {
            return;
        };
        if !self.answered {
            // SAFETY: a signal to the child's own group, the child not yet
            // waited for.
            unsafe { libc::kill(-self.id, libc::SIGKILL) };
            link_format::Reported::reported(child.kill(), "stop a child program");
            link_format::Reported::reported(child.wait(), "wait for a child program");
            return;
        }
        // What it does after its answers it finishes, this process ended or
        // not, and it's stopped should it never end.
        let watched = Watched::start(-self.id, ENDS_WITHIN + CALL_TIMEOUT);
        std::thread::spawn(move || {
            link_format::Reported::reported(child.wait(), "wait for a child program");
            watched.end();
        });
    }
}

/// Which of the store protocol's commands a driver was run with
/// (`actions.toml`): what each store's generated parser reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Operation {
    Contract,
    Call,
    Serve,
}

impl Operation {
    /// The command a store's generated parser read, by its words
    /// (`contract`, `call`, `serve`): none for another, as core's
    /// `uninstall`, which isn't the protocol's.
    pub fn of(words: &[String]) -> Option<Self> {
        match words {
            [word] if word == "contract" => Some(Self::Contract),
            [word] if word == "call" => Some(Self::Call),
            [word] if word == "serve" => Some(Self::Serve),
            _ => None,
        }
    }
}

/// A driver's `operation`: `contract` (saying `serve`, and what more
/// `contract` keeps: `jobs`, `files`), `call` with `answer` once, and
/// `serve` with `answer` for each request, one a line on stdin, until
/// stdin ends, each reply a line on stdout. An error `answer` returns is
/// a [`Reply::Error`]. Whatever `answer` holds between calls (a
/// connection) it keeps for the next. Replies are the protocol, so only
/// `out.data` writes them.
pub fn run(
    out: &mut Out,
    operation: Operation,
    contract: Contract,
    mut answer: impl FnMut(Request) -> anyhow::Result<Reply>,
) -> Result<Done, Report> {
    use std::io::{BufRead, Read};
    let contract = Contract {
        serve: true,
        ..contract
    };
    // Each reply, and the contract, as the declarations write them.
    let reply = |out: &mut Out, reply: &Reply| -> Result<(), Report> {
        out.data(&link_actions::answer::json_line::<crate::declared::Reply>(
            reply,
        )?);
        Ok(())
    };
    let dir = std::env::var_os(DIR_ENV).map(PathBuf::from);
    let mut answered = |request: Result<Request, anyhow::Error>| {
        // Its folder held for the call, which outlives what asked for it.
        let working = match &dir {
            Some(dir) => super::working::working(dir),
            None => Ok(None),
        };
        working
            .and_then(|_working| request.and_then(&mut answer))
            .unwrap_or_else(|err| Reply::Error {
                error: format!("{err:#}"),
            })
    };
    match operation {
        Operation::Contract => {
            out.data(&link_actions::answer::json_line::<crate::declared::Contract>(&contract)?);
        }
        Operation::Call => {
            let mut input = Vec::new();
            let request = std::io::stdin()
                .take(EVENT_MAX * 2)
                .read_to_end(&mut input)
                .context("reading the request on stdin")
                .and_then(|_| serde_json::from_slice(&input).context("reading the request"));
            reply(out, &answered(request))?;
        }
        Operation::Serve => {
            let mut input = std::io::stdin().lock();
            loop {
                let mut line = Vec::new();
                let read = (&mut input)
                    .take(EVENT_MAX * 2)
                    .read_until(b'\n', &mut line)
                    .within("reading a request on stdin")?;
                if read == 0 {
                    break;
                }
                if !(line.ends_with(b"\n") || (read as u64) < EVENT_MAX * 2) {
                    return Err(Report::error(sentence!(
                        "A request is larger than {} bytes.",
                        EVENT_MAX * 2
                    ))
                    .exit(Exit::Usage));
                }
                let request = serde_json::from_slice(&line).context("reading the request");
                reply(out, &answered(request))?;
            }
        }
    }
    Ok(Done::shown())
}

#[cfg(test)]
mod tests {
    use super::super::tests::lines;
    use super::*;

    /// A call out of time stops what the driver started too: an engine
    /// that went on would write after the bucket's lock is let go.
    #[test]
    fn a_call_out_of_time_stops_what_it_started() {
        let dir = link_test_kit::TempDir::new("store-call-late");
        let program = dir.join("lnk-late");
        // What it starts holds its answer open until it's done.
        let script = "#!/bin/sh\n(sleep 2; touch \"$(dirname \"$0\")/went-on\") &\nwait\n";
        link_test_kit::write_program(&program, script).unwrap();
        let driver = Driver::at("late", program, &dir);
        let agent = Agent {
            id: "aaaaaaaaaaaa".into(),
            owner: "me@box".into(),
        };
        let late = driver.call_within(&Request::Threads { agent }, Duration::from_millis(100));
        assert!(late.unwrap_err().to_string().contains("so it was stopped"));
        assert!(!dir.join("went-on").exists());
    }

    /// A driver let go once it has answered finishes what it does after its
    /// answers.
    #[test]
    fn a_driver_let_go_finishes_after_its_answers() {
        let dir = link_test_kit::TempDir::new("store-serve-finishes");
        let program = dir.join("lnk-finishing");
        // Its requests ended, it waits to be let on, then says it finished.
        let script = "#!/bin/sh\nat=$(dirname \"$0\")\nread -r call\n\
             echo '{\"reply\":\"done\"}'\nread -r call\nn=0\n\
             until [ -e \"$at/go\" ] || [ $n -gt 400 ]; do n=$((n+1)); sleep 0.05; done\n\
             : > \"$at/finished\"\n";
        link_test_kit::write_program(&program, script).unwrap();
        let driver = Driver::at("finishing", program, &dir);
        let within = Duration::from_secs(20);
        let mut server = Server::start(&driver).unwrap();
        assert!(server.call(&last_of("t"), within).is_ok());
        drop(server);
        std::fs::write(dir.join("go"), "").unwrap();
        link_test_kit::wait::appears("its end", &dir.join("finished"), within);
    }

    /// A driver whose contract says `serve` is kept running by the store
    /// bridge: started once for many calls, its errors still errors, and
    /// started again once it stops.
    #[test]
    #[expect(clippy::disallowed_methods, reason = "moves onto the testing kit")]
    fn the_store_bridge_keeps_a_serving_driver_running() {
        let dir = link_test_kit::TempDir::new("store-bridge-serve");
        let program = dir.join("lnk-kept");
        let started = dir.join("started");
        link_test_kit::write_program(
            &program,
            format!(
                "#!/bin/sh\n\
                 case \"$1\" in\n\
                 contract) echo '{{\"version\":1,\"serve\":true}}' ;;\n\
                 serve) echo \"$$\" >> '{}'\n\
                   n=0\n\
                   while read -r line; do\n\
                     n=$((n+1))\n\
                     case \"$line\" in\n\
                     *'\"thread\":\"bad\"'*) echo '{{\"reply\":\"error\",\"error\":\"no such\"}}' ;;\n\
                     *) echo \"{{\\\"reply\\\":\\\"last\\\",\\\"last\\\":$n}}\" ;;\n\
                     esac\n\
                   done ;;\n\
                 *) exit 2 ;;\n\
                 esac\n",
                started.display()
            ),
        )
        .unwrap();
        let bridged =
            crate::testing::store_bridge(&dir, "aaaaaaaaaaaa", Driver::at("kept", program, &dir));
        let agent = Agent {
            id: "aaaaaaaaaaaa".into(),
            owner: "me@box".into(),
        };
        let starts = || {
            std::fs::read_to_string(&started)
                .unwrap_or_default()
                .lines()
                .map(str::to_string)
                .collect::<Vec<_>>()
        };
        // One process, its count going up: the same one each call.
        for n in 1..=5 {
            assert_eq!(bridged.last(&agent, "t").unwrap(), n);
        }
        assert_eq!(starts().len(), 1, "{:?}", starts());
        let err = bridged.last(&agent, "bad").unwrap_err();
        assert!(format!("{err:#}").contains("no such"), "{err:#}");
        assert_eq!(bridged.last(&agent, "t").unwrap(), 7);
        // Stopped while idle: the next call starts another.
        let pid: i32 = starts()[0].parse().unwrap();
        // SAFETY: a signal to the driver this test started.
        unsafe { libc::kill(pid, libc::SIGKILL) };
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(bridged.last(&agent, "t").unwrap(), 1);
        assert_eq!(starts().len(), 2, "{:?}", starts());
    }

    /// A fake serving driver in `dir`: each request it reads is a line of
    /// `dir/asked`, and it answers `last` with how many it has answered;
    /// one for thread `slow` it never answers, and at one for thread
    /// `die` it stops. Each start is a line of `dir/started`.
    fn serving(dir: &Path) -> Driver {
        let program = dir.join("lnk-kept");
        link_test_kit::write_program(
            &program,
            format!(
                "#!/bin/sh\n\
                 case \"$1\" in\n\
                 contract) echo '{{\"version\":1,\"serve\":true}}' ;;\n\
                 serve) echo \"$$\" >> '{dir}/started'\n\
                   n=0\n\
                   while read -r line; do\n\
                     echo \"$line\" >> '{dir}/asked'\n\
                     case \"$line\" in\n\
                     *'\"thread\":\"slow\"'*) sleep 30 ;;\n\
                     *'\"thread\":\"die\"'*) exit 1 ;;\n\
                     esac\n\
                     n=$((n+1))\n\
                     echo \"{{\\\"reply\\\":\\\"last\\\",\\\"last\\\":$n}}\"\n\
                   done ;;\n\
                 esac\n",
                dir = dir.display()
            ),
        )
        .unwrap();
        Driver::at("kept", program, dir)
    }

    fn last_of(thread: &str) -> Request {
        Request::Last {
            agent: Agent::default(),
            thread: thread.into(),
        }
    }

    /// A kept driver that takes past the timeout is stopped, never kept or
    /// asked again; one that stops in the middle of a request isn't asked
    /// it again either: either may have done it.
    #[test]
    fn a_driver_stopped_or_dying_in_a_call_is_never_used_again() {
        let dir = link_test_kit::TempDir::new("store-kept-dies");
        let driver = serving(&dir);
        let running = Running {
            timeout: Duration::from_secs(1),
            ..Running::default()
        };
        assert_eq!(
            running.call(&driver, &last_of("t")).unwrap(),
            Reply::Last { last: 1 }
        );
        let started = std::time::Instant::now();
        assert!(running.call(&driver, &last_of("slow")).is_err());
        assert!(started.elapsed() < Duration::from_secs(10));
        // A fresh one: its count starts again.
        assert_eq!(
            running.call(&driver, &last_of("t")).unwrap(),
            Reply::Last { last: 1 }
        );
        assert_eq!(lines(&dir.join("started")).len(), 2);
        let err = running.call(&driver, &last_of("die")).unwrap_err();
        assert!(
            format!("{err:#}").contains("stopped without answering"),
            "{err:#}"
        );
        let asked = lines(&dir.join("asked"));
        assert_eq!(
            asked.iter().filter(|l| l.contains("\"die\"")).count(),
            1,
            "{asked:?}"
        );
        assert_eq!(
            asked.iter().filter(|l| l.contains("\"slow\"")).count(),
            1,
            "{asked:?}"
        );
        assert_eq!(
            running.call(&driver, &last_of("t")).unwrap(),
            Reply::Last { last: 1 }
        );
        assert_eq!(lines(&dir.join("started")).len(), 3);
    }

    /// A driver that stops reading is stopped past the timeout too, while
    /// a request larger than the pipe is still being written, and one
    /// that never says its contract is as well.
    #[test]
    fn a_driver_stuck_before_it_answers_is_stopped() {
        let dir = link_test_kit::TempDir::new("store-stuck");
        let program = |name: &str, contract: &str| {
            let program = dir.join(name);
            link_test_kit::write_program(
                &program,
                format!(
                    "#!/bin/sh\n\
                     echo \"$1\" >> '{}/{name}.ran'\n\
                     case \"$1\" in\n\
                     contract) {contract} ;;\n\
                     *) sleep 40 ;;\n\
                     esac\n",
                    dir.display()
                ),
            )
            .unwrap();
            Driver::at("kept", program, &dir)
        };
        let running = Running {
            timeout: Duration::from_secs(1),
            ..Running::default()
        };
        let append = Request::Append {
            agent: Agent::default(),
            thread: "t".into(),
            event: serde_json::json!({"seq": 1, "text": "x".repeat(1 << 20)}),
        };
        let unread = program("unread", "echo '{\"version\":1,\"serve\":true}'");
        let unsaid = program("unsaid", "sleep 40");
        let count = Request::JobCount {
            agent: Agent::default(),
            place: Place::Waiting,
        };
        for (driver, request) in [(&unread, &append), (&unsaid, &count)] {
            let started = std::time::Instant::now();
            let err = running.call(driver, request).unwrap_err();
            assert!(started.elapsed() < Duration::from_secs(20), "{err:#}");
            assert!(format!("{err:#}").contains("1 second"), "{err:#}");
        }
        // Asked once: a second would wait as long again.
        assert_eq!(lines(&dir.join("unread.ran")), ["contract", "serve"]);
    }

    /// A contract that couldn't be read is asked for again, and why is
    /// said: never taken for a driver that keeps nothing. A driver
    /// replaced is asked for its own.
    #[test]
    fn a_contract_that_failed_is_asked_for_again() {
        let dir = link_test_kit::TempDir::new("store-contract-again");
        let program = dir.join("lnk-kept");
        let says = |contract: &str| {
            link_test_kit::write_program(
                &program,
                format!(
                    "#!/bin/sh\n\
                     case \"$1\" in\n\
                     contract) {contract} ;;\n\
                     *) echo '{{\"reply\":\"count\",\"count\":0}}' ;;\n\
                     esac\n"
                ),
            )
            .unwrap();
        };
        says(&format!(
            "if mkdir '{}/asked'; then echo 'no memory left' >&2; exit 1; fi; \
             echo '{{\"version\":1,\"jobs\":true}}'",
            dir.display()
        ));
        let driver = Driver::at("kept", program.clone(), &dir);
        let running = Running::default();
        let count = Request::JobCount {
            agent: Agent::default(),
            place: Place::Waiting,
        };
        let err = running.call(&driver, &count).unwrap_err();
        assert!(format!("{err:#}").contains("no memory left"), "{err:#}");
        assert_eq!(
            running.call(&driver, &count).unwrap(),
            Reply::Count { count: 0 }
        );
        says("echo '{\"version\":1}'");
        let err = running.call(&driver, &count).unwrap_err();
        assert!(format!("{err:#}").contains("keeps no jobs"), "{err:#}");
    }

    /// An idle driver is stopped once it's idle long enough, no call to
    /// come: by its pool's sweep.
    #[test]
    fn an_idle_driver_is_stopped_with_no_call_to_come() {
        let dir = link_test_kit::TempDir::new("store-kept-swept");
        let driver = serving(&dir);
        let running = std::sync::Arc::new(Running {
            kept_idle: Duration::from_millis(100),
            sweep_every: Duration::from_millis(20),
            ..Running::default()
        });
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        Running::sweep(&running, stop.clone());
        running.call(&driver, &last_of("t")).unwrap();
        let pid: i32 = lines(&dir.join("started"))[0].parse().unwrap();
        link_test_kit::wait::eventually("the idle driver stopped", Duration::from_secs(10), || {
            let idle = running
                .idle
                .lock()
                .unwrap()
                .values()
                .map(Vec::len)
                .sum::<usize>();
            // SAFETY: a signal 0 only asks whether it's there.
            idle == 0 && unsafe { libc::kill(pid, 0) } != 0
        });
        stop.store(true, std::sync::atomic::Ordering::Relaxed);
    }

    /// At most so many idle of a driver, and each stopped once idle long
    /// enough.
    #[test]
    #[expect(clippy::disallowed_methods, reason = "moves onto the testing kit")]
    fn idle_drivers_are_few_and_stopped() {
        let dir = link_test_kit::TempDir::new("store-kept-idle");
        let driver = serving(&dir);
        let running = Running {
            kept_idle: Duration::from_millis(300),
            ..Running::default()
        };
        // Four at once: four started, two kept.
        std::thread::scope(|s| {
            for _ in 0..4 {
                s.spawn(|| {
                    // Each holds its driver a moment, so all four start.
                    let barrier = Request::Last {
                        agent: Agent::default(),
                        thread: "t".into(),
                    };
                    running.call(&driver, &barrier).unwrap();
                });
            }
        });
        let started = lines(&dir.join("started"));
        let kept = |running: &Running| {
            running
                .idle
                .lock()
                .unwrap()
                .values()
                .map(Vec::len)
                .sum::<usize>()
        };
        assert!(kept(&running) <= BRIDGE_KEPT, "{started:?}");
        assert!(kept(&running) >= 1);
        // Idle past it: stopped, and their processes gone.
        std::thread::sleep(Duration::from_millis(400));
        running.stop_idle();
        assert_eq!(kept(&running), 0);
        for pid in &started {
            let pid: i32 = pid.parse().unwrap();
            // SAFETY: a signal 0 only asks whether it's there.
            let gone = || unsafe { libc::kill(pid, 0) } != 0;
            link_test_kit::wait::eventually("it to end", Duration::from_secs(10), gone);
        }
        // The next call starts one afresh.
        assert_eq!(
            running.call(&driver, &last_of("t")).unwrap(),
            Reply::Last { last: 1 }
        );
    }
}
