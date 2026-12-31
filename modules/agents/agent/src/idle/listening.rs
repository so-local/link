//! The door's state at work: it listens on the agent's port, passes each
//! connection inside, wakes the agent, and puts it to sleep once idle.

use super::*;

impl State {
    /// Listens on the agent's port, on `bound` if it's bound already,
    /// until the door closes, taking each connection on a thread of its
    /// own. A port still held (by the proxy that stood in for the door) is
    /// tried again until it's let go.
    #[expect(
        clippy::disallowed_methods,
        reason = "retries a port another process is letting go"
    )]
    pub(super) fn listen(self: Arc<Self>, bound: Option<TcpListener>) {
        if self.sleep.handoff {
            return self.listen_while_asleep();
        }
        let listener = if let Some(bound) = bound {
            bound
        } else {
            loop {
                if self.stop.load(Ordering::Relaxed) {
                    return;
                }
                match TcpListener::bind(("127.0.0.1", self.sleep.port)) {
                    Ok(listener) => break listener,
                    Err(_) => std::thread::sleep(Duration::from_millis(250)),
                }
            }
        };
        for client in listener.incoming() {
            if self.stop.load(Ordering::Relaxed) {
                return;
            }
            let Ok(client) = client else {
                continue;
            };
            link_format::Reported::reported(client.set_nodelay(true), "set a connection's delay");
            self.touch();
            let number = self.opened.fetch_add(1, Ordering::SeqCst);
            let Ok(held) = client.try_clone() else {
                continue;
            };
            let exchange = Arc::new(Mutex::new(Exchange::default()));
            let inside = Arc::new(AtomicBool::new(false));
            self.lock_open().insert(
                number,
                Open {
                    client: held,
                    inside: inside.clone(),
                    exchange: exchange.clone(),
                },
            );
            let state = self.clone();
            std::thread::spawn(move || {
                if let Err(err) = state.pass(client, &inside, &exchange) {
                    link_format::daemon::warn!("{}: {err:#}", state.key);
                }
                state.touch();
                state.lock_open().remove(&number);
            });
        }
    }

    /// For an agent handed its port: listens on it only while it's asleep,
    /// and at the first connection lets go of it, wakes the agent, and
    /// passes the connection on to it once it listens there.
    #[expect(
        clippy::disallowed_methods,
        reason = "retries a port another process is letting go"
    )]
    fn listen_while_asleep(self: Arc<Self>) {
        while !self.stop.load(Ordering::Relaxed) {
            let asleep = *self.asleep.lock().unwrap_or_else(|e| e.into_inner());
            let listener = match asleep {
                true => TcpListener::bind(("127.0.0.1", self.sleep.port)).ok(),
                false => None,
            };
            let Some(listener) = listener else {
                std::thread::sleep(Duration::from_millis(100));
                continue;
            };
            let client = listener.incoming().next();
            // Let go of at once: its harness takes it as it starts.
            drop(listener);
            if self.stop.load(Ordering::Relaxed) {
                return;
            }
            let Some(Ok(client)) = client else {
                continue;
            };
            self.touch();
            if let Err(err) = self.wake() {
                link_format::daemon::warn!("{}: {err:#}", self.key);
                continue;
            }
            let state = self.clone();
            std::thread::spawn(
                move || match TcpStream::connect(("127.0.0.1", state.sleep.port)) {
                    Ok(inside) => pipe_tcp(client, inside),
                    Err(err) => link_format::daemon::warn!("{}: {err}", state.key),
                },
            );
        }
    }

    /// Passes `client` into the agent's sandbox, woken first if it's
    /// asleep: through `in.sock`, its port first, as its proxy would.
    fn pass(
        self: &Arc<Self>,
        client: TcpStream,
        inside: &AtomicBool,
        exchange: &Mutex<Exchange>,
    ) -> anyhow::Result<()> {
        self.wake()?;
        inside.store(true, Ordering::SeqCst);
        let mut harness = reach_inside(&self.sleep)?;
        harness.write_all(&self.sleep.port.to_be_bytes())?;
        self.pipe(client, harness, exchange);
        Ok(())
    }

    /// A byte went through, or it woke: not idle from now.
    fn touch(&self) {
        *self.last.lock().unwrap_or_else(|e| e.into_inner()) = Instant::now();
    }

    fn lock_open(&self) -> std::sync::MutexGuard<'_, std::collections::BTreeMap<usize, Open>> {
        self.open.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Whether an answer is still coming on a connection through the
    /// door, however long it pauses: an agent answering is never idle.
    fn answering(&self) -> bool {
        answering(&self.lock_open())
    }

    /// Copies both ways between `client` and `inside` until each side
    /// ends, each byte that goes counting as the agent busy, and each
    /// read into `exchange`, its asks and their answers.
    fn pipe(&self, client: TcpStream, inside: UnixStream, exchange: &Mutex<Exchange>) {
        let (Ok(client_in), Ok(inside_in)) = (client.try_clone(), inside.try_clone()) else {
            return;
        };
        let lock = || exchange.lock().unwrap_or_else(|e| e.into_inner());
        std::thread::scope(|scope| {
            scope.spawn(|| {
                self.copy(client_in, &inside, |bytes| lock().asked(bytes));
                link_format::Reported::reported(
                    inside.shutdown(std::net::Shutdown::Write),
                    "shut a stream down",
                );
            });
            self.copy(inside_in, &client, |bytes| lock().answered(bytes));
            link_format::Reported::reported(
                client.shutdown(std::net::Shutdown::Write),
                "shut a stream down",
            );
        });
    }

    /// Copies `from` to `to` until `from` ends, `read` told each piece.
    fn copy(&self, mut from: impl Read, mut to: impl Write, mut read: impl FnMut(&[u8])) {
        let mut buffer = [0u8; 16 * 1024];
        loop {
            match from.read(&mut buffer) {
                Ok(0) | Err(_) => return,
                Ok(n) => {
                    self.touch();
                    read(&buffer[..n]);
                    if to.write_all(&buffer[..n]).is_err() {
                        return;
                    }
                }
            }
        }
    }

    /// Waits until Link's folders can be told, at most `most`: a message is
    /// held while the map of them is mended, not refused at each try.
    #[expect(
        clippy::disallowed_methods,
        reason = "looks again at a map a person mends"
    )]
    fn until_told(&self, most: Duration) -> anyhow::Result<()> {
        let since = Instant::now();
        while let Some(why) = crate::settings::untold() {
            if since.elapsed() >= most || self.stop.load(Ordering::Relaxed) {
                return Err(why.context("it isn't woken while Link's folders can't be told"));
            }
            std::thread::sleep(LOOK);
        }
        Ok(())
    }

    /// Wakes the agent if it's asleep, and returns once it answers.
    #[expect(
        clippy::disallowed_methods,
        reason = "polls a woken agent until it answers"
    )]
    fn wake(self: &Arc<Self>) -> anyhow::Result<()> {
        // Waited for without the lock, which every other message takes.
        if !*self.asleep.lock().unwrap_or_else(|e| e.into_inner()) {
            return Ok(());
        }
        self.until_told(WAKING)?;
        let mut asleep = self.asleep.lock().unwrap_or_else(|e| e.into_inner());
        if !*asleep {
            return Ok(());
        }
        anyhow::ensure!(
            !crate::bridge::paused(&self.sleep.agent),
            "it's paused, so it isn't woken"
        );
        if self.start_anew(anew::For::Message) {
            return Err(self.started_anew());
        }
        let woken = Instant::now();
        let deadline = woken + WAKING;
        let held = (self.may_wake)(&self.name)?;
        start_job(&self.sleep.job)?;
        // A move's switch may have begun beside it: then it stops again.
        if held.is_none()
            && let Err(why) = (self.may_wake)(&self.name)
        {
            stop_job(&self.sleep.job)?;
            return Err(why);
        }
        drop(held);
        // Its owner's harness, if it serves it, started once its proxy
        // runs and it's no longer marked asleep, so it's served.
        if let Some(shared) = &self.sleep.shared {
            while !proxy_runs(&self.sleep.net) {
                anyhow::ensure!(Instant::now() < deadline, "its proxy didn't start");
                std::thread::sleep(Duration::from_millis(5));
            }
            set_mark(&self.key, false);
            start_shared(shared);
        }
        let mut started = Instant::now();
        let mut looked = None;
        let opening = loop {
            // One that was ending as it was asked for is started once it's
            // gone.
            if let Some(shared) = &self.sleep.shared
                && started.elapsed() >= LOOK
            {
                started = Instant::now();
                start_shared(shared);
            }
            // Looked for before it's asked, so before anyone could ask it.
            let due = looked.is_none_or(|at: Instant| at.elapsed() >= LEARN);
            let standing = due.then(|| {
                looked = Some(Instant::now());
                self.helpers_standing()
            });
            match asked(&self.sleep) {
                Asked::Answers => break false,
                Asked::Starting => {
                    self.learn(standing.flatten());
                    break true;
                }
                Asked::Nobody => self.learn(standing.flatten()),
                Asked::Silent => {}
            }
            if Instant::now() >= deadline {
                set_mark(&self.key, true);
                anyhow::bail!(
                    "it didn't answer within {} s of being woken",
                    WAKING.as_secs()
                );
            }
            std::thread::sleep(Duration::from_millis(10));
        };
        if opening {
            let learning = self.clone();
            std::thread::spawn(move || learning.learn_helpers());
        }
        *asleep = false;
        set_mark(&self.key, false);
        self.touch();
        link_format::daemon::info!(
            "{}: woken, answering in {} ms",
            self.key,
            woken.elapsed().as_millis()
        );
        drop(asleep);
        // Its background commands' ends not told yet, and what it finished
        // that nobody took: once, as it wakes, beside the message.
        let (sweeper, carrying) = (self.sweeper.clone(), self.carrying.clone());
        std::thread::spawn(move || {
            if let Some(argv) = sweeper {
                crate::answered::run_noted(
                    link_secretive::process::command(&argv[0])
                        .args(&argv[1..])
                        .stdin(std::process::Stdio::null()),
                    "sweep what was finished",
                );
            }
            if let Err(err) = carrying.recover_now() {
                link_format::daemon::warn!("asking what was finished that nobody took: {err:#}");
            }
        });
        Ok(())
    }

    /// The helpers of its harness that stand now; none, said, where they
    /// can't be told, which keeps it awake as work does.
    fn helpers_standing(&self) -> Option<commands::Helpers> {
        let standing = job_pid(&self.sleep.job).and_then(commands::Helpers::standing);
        standing
            .inspect_err(|err| {
                link_format::daemon::warn!("{}: finding its harness's helpers: {err:#}", self.key);
            })
            .ok() // Said above.
    }

    fn learn(&self, standing: Option<commands::Helpers>) {
        if let Some(standing) = standing {
            let mut helpers = self.helpers.lock().unwrap_or_else(|e| e.into_inner());
            helpers.learn(standing);
        }
    }

    /// Learns the helpers its harness starts for itself, while it starts:
    /// until it listens, and the gateway behind it, if it has one, has
    /// opened, from when what it runs may be work.
    #[expect(
        clippy::disallowed_methods,
        reason = "looks at a starting agent until it listens"
    )]
    pub(super) fn learn_helpers(self: Arc<Self>) {
        let mut deadline = Instant::now() + WAKING;
        let (mut listened, mut opening) = (false, false);
        while Instant::now() < deadline && !self.stop.load(Ordering::Relaxed) {
            if *self.asleep.lock().unwrap_or_else(|e| e.into_inner()) {
                return;
            }
            // Before it's asked, so before anyone could ask it.
            let standing = self.helpers_standing();
            match asked(&self.sleep) {
                Asked::Starting => {
                    self.learn(standing);
                    listened = true;
                    if !std::mem::replace(&mut opening, true) {
                        deadline = Instant::now() + OPENING;
                    }
                }
                Asked::Nobody if !listened => self.learn(standing),
                Asked::Answers => return,
                // It listens, and may have opened, and worked: only its
                // saying that it hasn't tells.
                Asked::Silent | Asked::Nobody => listened = true,
            }
            std::thread::sleep(LEARN);
        }
    }

    /// Looks each second whether the agent's been idle long enough, and
    /// puts it to sleep, until the door closes.
    #[expect(clippy::disallowed_methods, reason = "the idle watch's own period")]
    pub(super) fn watch(self: Arc<Self>) {
        let after = Duration::from_millis(self.sleep.after_ms);
        let mut untold = false;
        let mut was_busy = false;
        let mut turning = false;
        let mut held = None;
        let mut asked = Instant::now();
        while !self.stop.load(Ordering::Relaxed) {
            std::thread::sleep(LOOK);
            // Until Link's folders can be told, it stays as it is.
            if let Some(why) = crate::settings::untold() {
                if !std::mem::replace(&mut untold, true) {
                    link_format::daemon::warn!("{}: left as it is: {why:#}", self.key);
                }
                continue;
            }
            untold = false;
            // Started without a message (its start, or a restart of its
            // service): awake, so it's stopped once idle. One handed its
            // port is never asleep but by its door.
            if !self.sleep.handoff {
                let mut asleep = self.asleep.lock().unwrap_or_else(|e| e.into_inner());
                if *asleep && answers(&self.sleep) {
                    *asleep = false;
                    set_mark(&self.key, false);
                    self.touch();
                    self.take_finished();
                }
            }
            // Its access changed while it sleeps: started anew now, not at
            // its next message, which would wait for it.
            if *self.asleep.lock().unwrap_or_else(|e| e.into_inner())
                && !crate::bridge::paused(&self.sleep.agent)
            {
                self.start_anew(anew::For::Itself);
            }
            // A turn ended with no connection: its caller may have gone (a
            // bridge stopped as it answered), so what it finished is asked
            // for now, not left to its next message.
            // Looked for once each look, over every conversation: never
            // while it's asleep, when nothing of it runs.
            let asleep = *self.asleep.lock().unwrap_or_else(|e| e.into_inner());
            // Its port's connections are asked of the system, and its turns
            // of its harness, which cost more, so a few times in
            // `idle_after`; a turn once seen, each look, until it ends.
            let ask = asked.elapsed() >= after / PORT_LOOKS;
            if ask {
                asked = Instant::now();
            }
            if asleep {
                turning = false;
            } else if ask || turning {
                turning = turns(&self.sleep) != Some(0);
            }
            let busy = !asleep && (turning || busy(&self.sleep));
            if was_busy && !busy {
                self.take_finished();
            }
            was_busy = busy;
            // Said when it changes, so an agent that never sleeps says why.
            let holding = self.holding(asleep, busy, held, ask);
            if holding != held {
                if let Some(why) = holding.filter(|why| *why != "asleep") {
                    link_format::daemon::info!("{}: not idle: {why}", self.key);
                }
                held = holding;
            }
            if self.idle_for(holding) >= after
                && let Err(err) = self.put_to_sleep()
            {
                link_format::daemon::warn!("{}: not stopped for being idle: {err:#}", self.key);
            }
        }
    }

    /// Asks for what it finished that nobody took, and sends each where
    /// it goes, beside everything else.
    fn take_finished(&self) {
        let carrying = self.carrying.clone();
        std::thread::spawn(move || {
            if let Err(err) = carrying.recover_now() {
                link_format::daemon::warn!("asking what was finished that nobody took: {err:#}");
            }
        });
    }

    /// How long it's had nothing to do: no byte through the door, no
    /// answer coming through it, no turn running, no background command;
    /// zero while it has, or it's asleep. A connection its client keeps
    /// open, idle, isn't something to do. `holding` is what it has to do.
    fn idle_for(&self, holding: Option<&str>) -> Duration {
        if holding.is_some() {
            *self.last.lock().unwrap_or_else(|e| e.into_inner()) = Instant::now();
            return Duration::ZERO;
        }
        self.last
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .elapsed()
    }

    /// Whether someone but its harness is connected to its port.
    fn connected(&self) -> bool {
        connected(self.sleep.port, || {
            job_pid(&self.sleep.job).unwrap_or_else(|err| {
                link_format::daemon::warn!("{}: {err:#}", self.key);
                None
            })
        })
    }

    /// What keeps it from being idle now, if anything, in words, given
    /// whether it's `asleep` or `busy`. Whether its port has a connection
    /// is asked only when `ask` says so, and is taken for what `held` it at
    /// the last look until then.
    fn holding(
        &self,
        asleep: bool,
        busy: bool,
        held: Option<&'static str>,
        ask: bool,
    ) -> Option<&'static str> {
        const CONNECTED: &str = "a connection to its port is open";
        let connected = || match ask {
            true => self.connected(),
            false => held == Some(CONNECTED),
        };
        if asleep {
            Some("asleep")
        } else if self.answering() {
            Some("an answer is still coming through its door")
        } else if busy {
            Some("a turn or a background command is running")
        } else if self.sleep.handoff && connected() {
            Some(CONNECTED)
        } else {
            None
        }
    }

    /// What keeps it awake that's looked for once, as it's about to sleep,
    /// since the look costs more than [`Self::holding`]'s each second: why
    /// it stays awake, if it does. Whatever else must keep it awake and is
    /// found by a look goes here.
    fn last_look(&self) -> anyhow::Result<Option<String>> {
        // A question holds a call of its own, which would end with it.
        if self.asks()? {
            return Ok(Some("a question waits for its owner".into()));
        }
        let job = job_pid(&self.sleep.job)?;
        let helpers = self.helpers.lock().unwrap_or_else(|e| e.into_inner());
        let command = commands::left(job, &helpers)?;
        drop(helpers);
        if let Some(command) = command {
            return Ok(Some(format!("{command} is still running")));
        }
        Ok(match turns(&self.sleep) {
            Some(0) => None,
            Some(open) => Some(format!("its harness works on {open} messages")),
            None => Some("its harness doesn't say whether it's working".into()),
        })
    }

    /// Whether a question of its waits that holds a call.
    fn asks(&self) -> anyhow::Result<bool> {
        let approvals = link_files::layout::Hidden::Approvals.try_path()?;
        match link_interactions::questions::Questions::if_any(&approvals, &self.key)? {
            Some(questions) => questions.any_held(),
            None => Ok(false),
        }
    }

    /// Stops its job, unless something came to do meanwhile.
    fn put_to_sleep(&self) -> anyhow::Result<()> {
        let mut asleep = self.asleep.lock().unwrap_or_else(|e| e.into_inner());
        let after = Duration::from_millis(self.sleep.after_ms);
        let quiet = || {
            let last = self.last.lock().unwrap_or_else(|e| e.into_inner());
            last.elapsed() >= after
        };
        if *asleep || !quiet() || busy(&self.sleep) {
            return Ok(());
        }
        if self.sleep.handoff && self.connected() {
            self.touch();
            return Ok(());
        }
        // What's found is looked for again once it's been idle as long
        // again.
        if let Some(why) = self.last_look()? {
            link_format::daemon::info!("{}: not idle: {why}", self.key);
            self.touch();
            return Ok(());
        }
        // Something came while it looked.
        if !quiet() || busy(&self.sleep) {
            return Ok(());
        }
        // Its idle connections end: their clients connect anew, which
        // wakes it. One an answer is still coming on, never: it isn't idle.
        let mut open = self.lock_open();
        if answering(&open) {
            return Ok(());
        }
        // One come since waits for the sleep to end, and wakes it: kept.
        let (idle, come): (Vec<_>, Vec<_>) = std::mem::take(&mut *open)
            .into_iter()
            .partition(|(_, held)| held.inside.load(Ordering::SeqCst));
        open.extend(come);
        for (number, held) in idle {
            // Said, so a connection ended that shouldn't have been says
            // why it was.
            let exchange = held.exchange.lock().unwrap_or_else(|e| e.into_inner());
            link_format::daemon::info!(
                "{}: idle: ending connection {number}, answering {}: {}",
                self.key,
                exchange.answering(),
                exchange.framed()
            );
            drop(exchange);
            link_format::Reported::reported(
                held.client.shutdown(std::net::Shutdown::Both),
                "shut a stream down",
            );
        }
        drop(open);
        // Marked first, so its owner's harness, if it serves it, keeps it
        // as it stops.
        set_mark(&self.key, true);
        if let Err(err) = stop_job(&self.sleep.job) {
            set_mark(&self.key, false);
            return Err(err);
        }
        *asleep = true;
        link_format::daemon::info!("{}: idle, stopped until its next message", self.key);
        Ok(())
    }

    /// Asks what it finished that nobody took, once it answers: the agent
    /// starting as it's carried.
    #[expect(
        clippy::disallowed_methods,
        reason = "backs off before recovering again"
    )]
    pub(super) fn recover_soon(self: Arc<Self>) {
        let deadline = Instant::now() + WAKING;
        while Instant::now() < deadline && !self.stop.load(Ordering::Relaxed) {
            if *self.asleep.lock().unwrap_or_else(|e| e.into_inner()) {
                return;
            }
            if answers(&self.sleep) && self.carrying.recover_now().is_ok() {
                return;
            }
            std::thread::sleep(Duration::from_secs(2));
        }
    }
}

#[cfg(test)]
mod tests;
