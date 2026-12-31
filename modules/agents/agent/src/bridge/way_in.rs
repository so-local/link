//! The way in: messages for the agent from others, taken as their proofs
//! say, handed to the harness, and each answer delivered where it's owed.

use super::outbox::Sends;
use super::*;

mod kept;
mod sending;
mod waiting;
pub use kept::Kept;
use link_format::WithinExt;
pub(in crate::bridge) use waiting::{ASK_AGAIN, Failing, RETRY_FIRST, RETRY_MOST};
use waiting::{Held, held};

link_files::specification!(Owed, include_str!("way_in/owed.schema.toml"));

/// Each owed answer's way, which an upgrade converts.
pub(crate) fn saved() -> link_files::upgrade::Saved {
    link_files::upgrade::Saved::of::<Owed>()
}

/// `~/.lnk/safe/agents/<agent>/received/<teammate>.json`: how many
/// messages a teammate's had taken today, naming its schema. The count is
/// the connections contract's type, so its format is declared here.
static RECEIVED: std::sync::LazyLock<link_files::schema::Format> = std::sync::LazyLock::new(|| {
    link_files::schema::Format::shipped(include_str!("way_in/received.schema.toml"))
});

/// Each teammate's count of messages taken, which an upgrade converts.
pub(crate) fn saved_received() -> link_files::upgrade::Saved {
    link_files::upgrade::Saved::shipped::<Received>(&RECEIVED)
}

impl WayIn {
    pub(crate) fn sent_in_schedule(
        &self,
        thread: &str,
        from: &str,
        connection: &str,
    ) -> anyhow::Result<()> {
        if !from.starts_with("schedule:") {
            return Ok(());
        }
        use link_connection_contract::AnswerTo;
        let mut owed = self.owed(thread);
        let there = match &owed.answer {
            AnswerTo::Connection(target) => connection_name(target) == connection_name(connection),
            // One of Link's own chats, which shows what's sent to the
            // terminal.
            AnswerTo::Chat if crate::chat::is_chat(thread) => {
                connection_name(connection) == connection_name(crate::chat::CONNECTION)
            }
            _ => false,
        };
        if owed.from == from && there {
            owed.sent = true;
            self.owe(thread, &owed)?;
        }
        Ok(())
    }

    /// Reaches the harness as `plan` says now: whether that's another way
    /// than before, as when it was started again, with a new key.
    pub fn follow(&mut self, plan: &Plan) -> bool {
        let same = self.endpoint.endpoint == plan.endpoint
            && self.endpoint.proof == plan.proof
            && self.endpoint.key == plan.key;
        if !same {
            self.endpoint.endpoint = plan.endpoint.clone();
            self.endpoint.key = plan.key.duplicate();
            self.endpoint.proof = plan.proof;
        }
        !same
    }

    pub fn new(agent: &Settings, plan: &Plan) -> Self {
        let mut connections = BTreeMap::new();
        for connection in &plan.connections {
            if let (Some(request), Some(program)) = (
                request(agent, plan, connection),
                link_core::find_module(connection),
            ) {
                connections.insert(connection.clone(), (program, request));
            }
        }
        // Its spec, read once: its terms, its scheduler's caps, and how
        // `lnk agent chat` shows a turn, the `link` connection's.
        // One that can't be read is said, and its owner still answered.
        let (spec, unread) = match agent.spec() {
            Ok(spec) => (Some(spec), false),
            Err(err) => {
                link_format::daemon::warn!("no other agent's message is taken: its spec: {err:#}");
                (None, true)
            }
        };
        let endpoint = link_connection_contract::Bridge {
            agent: agent.name.clone(),
            identity: agent.identity(),
            endpoint: plan.endpoint.clone(),
            key: plan.key.duplicate(),
            proof: plan.proof,
            spec: spec
                .as_ref()
                .map(|spec| spec.connection(crate::chat::CONNECTION)),
            account_url: agent.account_url(),
            keyed: agent.keyed(),
            ..Default::default()
        };
        // Without them, said, it still answers its chats.
        let presences = match link_interactions::presence::Presences::machine() {
            Ok(presences) => Some(presences),
            Err(err) => {
                link_format::daemon::warn!("its owner's questions can't be asked: {err:#}");
                None
            }
        };
        let scheduler = spec.as_ref().map(|spec| spec.spec.tool("scheduler"));
        Self {
            interaction_agent: agent.key(),
            presences,
            terms: link_connection_contract::Terms {
                name: agent.name.clone(),
                me: endpoint.identity(),
                tools: plan.tools,
                strangers: spec
                    .as_ref()
                    .map(|spec| spec.spec.strangers())
                    .unwrap_or_default(),
            },
            keys: Arc::new(link_sandbox_binding::Keyring::here()),
            owed: owing::dir(&agent.name),
            recovers: plan.recover,
            endpoint,
            connections,
            teams: settings::teams_dir(),
            held: crate::chat::Held::of(&agent.name),
            received: settings::config_of(&agent.name).join("received"),
            unheard: unheard::dir(&agent.name),
            unread,
            per_day: scheduler.as_ref().and_then(|tool| tool.per_day),
            hops: scheduler.as_ref().and_then(|tool| tool.hops),
            chains: link_interactions::chains::Chains::machine().ok(),
            counting: Arc::new(std::sync::Mutex::new(())),
            expected: Arc::default(),
        }
    }

    /// Refuses another agent's message while this one's spec, which caps
    /// them, can't be read. Why is in this one's log alone: it quotes the
    /// spec, which isn't the other agent's to see.
    fn read(&self) -> anyhow::Result<()> {
        if self.unread {
            return Err(refused(anyhow::anyhow!(
                "another agent's message isn't taken: its spec can't be read, and its log says why"
            )));
        }
        Ok(())
    }

    /// Counts a message from teammate `sender` (its ID) toward today's,
    /// refused past the agent's own `per_day`: a teammate's messages,
    /// its answers to this one's included, are taken at most that many
    /// times a day, however many its own cap lets it send.
    pub(super) fn receive(&self, sender: &str) -> anyhow::Result<()> {
        self.read()?;
        self.count(sender, |received| {
            received
                .receive(received.day, self.per_day, true)
                .map_err(refused)
        })
    }

    /// Counts another agent's `firing` toward its conversation's chain,
    /// refused past the scheduler's `hops`: its own hops, or, on a chat,
    /// the agents' messages since a person last spoke there. A
    /// conversation only agents write in (`agent-<id>`, `team-<id>`) has
    /// no person to end its chain, so its own hops, checked as each
    /// message is sent, bound it alone.
    pub(super) fn chain(&self, firing: &link_connection_contract::Firing) -> anyhow::Result<()> {
        self.read()?;
        let hops = self
            .hops
            .within("its spec sets no [tool.scheduler] hops: another agent's message isn't taken")
            .map_err(refused)?;
        if firing.hops > hops {
            return Err(refused(anyhow::anyhow!(
                "{} messages in a chain, past the cap of {hops} ([tool.scheduler] hops): not taken",
                firing.hops
            )));
        }
        if !is_chat(&firing.thread) {
            return Ok(());
        }
        let chains = self
            .chains
            .as_ref()
            .within("the machine's interactions' folder: another agent's message isn't taken")?;
        match chains.agent_said(&self.terms.me.agent, &firing.thread, hops) {
            Err(err) if err.is::<link_interactions::chains::Capped>() => Err(refused(err)),
            said => said.map(|_| ()),
        }
    }

    /// Gives back a chain's count for a message the harness never took.
    fn unchain(&self, thread: &str) {
        if is_chat(thread)
            && let Some(chains) = &self.chains
            && let Err(err) = chains.unsay(&self.terms.me.agent, thread)
        {
            link_format::daemon::warn!("giving back a conversation's count: {err:#}");
        }
    }

    /// Gives back a receipt for a message the harness never took.
    fn unreceive(&self, sender: &str) -> anyhow::Result<()> {
        self.count(sender, |received| {
            received.receive(received.day, self.per_day, false)
        })
    }

    /// Changes teammate `sender`'s count for today under the lock, read
    /// from its file (none is a count of none; one unreadable is
    /// refused, never taken as none) and written back.
    fn count(
        &self,
        sender: &str,
        change: impl FnOnce(&mut Received) -> anyhow::Result<()>,
    ) -> anyhow::Result<()> {
        link_machine::machine::check_id(sender)?;
        let _one = self.counting.lock().unwrap_or_else(|e| e.into_inner());
        link_files::create_private_dir(&self.received)?;
        let path = self.received.join(format!("{sender}.json"));
        let today = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs() / 86_400);
        let mut received: Received = match std::fs::read(&path) {
            Ok(bytes) => {
                RECEIVED
                    .read_json(&bytes)
                    .within(format!("reading {}", path.display()))?
                    .spec
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Received::default(),
            Err(e) => return Err(e).within(format!("reading {}", path.display())),
        };
        if received.day != today {
            received = Received {
                day: today,
                taken: 0,
            };
        }
        change(&mut received)?;
        link_files::write_private(&path, &RECEIVED.print_json(&received)?)
            .within(format!("writing {}", path.display()))
    }

    /// What reaches the harness's endpoint.
    pub fn endpoint(&self) -> &link_connection_contract::Bridge {
        &self.endpoint
    }

    /// The teams' files, as they say now ([`link_connection_contract::Terms`]
    /// reads them for a message from another agent).
    fn teams(&self) -> Vec<link_agent_spec::Team> {
        settings::teams_in(&self.teams).unwrap_or_default()
    }

    /// Takes messages at the way in, at `path`, on the server every bridge
    /// runs on ([`link_sandbox_binding::serve`], within [`WAY_IN`]), each
    /// on a thread of its own, until `stop` says (it's then woken by a
    /// connection).
    pub fn listen(self, path: &std::path::Path, stop: &AtomicBool) -> anyhow::Result<()> {
        self.listen_within(path, stop, &WAY_IN)
    }

    /// [`WayIn::listen`], within `limits`: a test's, briefer.
    pub(crate) fn listen_within(
        self,
        path: &std::path::Path,
        stop: &AtomicBool,
        limits: &link_sandbox_binding::Limits,
    ) -> anyhow::Result<()> {
        if let Some(dir) = path.parent() {
            link_files::create_private_dir(dir)?;
        }
        let listener = link_sandbox_bridge::socket::listen_private(path)?;
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()?;
        let keys = self.keys.clone();
        let way_in = self;
        link_sandbox_binding::serve(
            listener,
            keys,
            limits,
            stop,
            move |caller, handed: link_connection_contract::WayInAction| {
                let firing = match handed {
                    link_connection_contract::WayInAction::Firing(firing) => *firing,
                    link_connection_contract::WayInAction::GivenUp(given) => {
                        if caller != &way_in.terms.me {
                            return Err(refused(anyhow::anyhow!(
                                "only the agent's own runner gives up on its schedules"
                            )));
                        }
                        way_in.given_up(&given)?;
                        return Ok(link_connection_contract::Fired::default());
                    }
                };
                way_in
                    .terms
                    .caller(caller, &firing, &way_in.teams())
                    .map_err(refused)?;
                let owners = caller.owner == way_in.terms.me.owner;
                let another = caller.agent != way_in.terms.me.agent;
                let firing = match another {
                    false => firing,
                    true => firing.of_another(owners),
                };
                let fired = runtime.block_on(way_in.fire(firing));
                fired.map_err(|err| match another {
                    true => way_in.told_teammate(err, owners),
                    false => err,
                })
            },
        )
    }

    /// Asks the harness `firing`, as from its sender, and sends the
    /// answer where it goes: a subagent's back to its parent's
    /// conversation, as a message from it, one hop further. One the harness
    /// took before is done where its answer waits to be sent. Else it may
    /// have acted: refused for good, a schedule's said to the owner, and a
    /// subagent's to its parent. A schedule nobody would hear is held.
    pub(crate) fn fire(
        &self,
        firing: link_connection_contract::Firing,
    ) -> std::pin::Pin<
        Box<
            dyn std::future::Future<Output = anyhow::Result<link_connection_contract::Fired>>
                + Send
                + '_,
        >,
    > {
        Box::pin(async move {
            self.hold_unheard(&firing)?;
            let (thread, from, answer, text, delivery) = (
                firing.thread.clone(),
                firing.from.clone(),
                firing.answer.clone(),
                firing.text.clone(),
                firing.delivery.clone(),
            );
            match self.take(firing).await {
                Ok(taken) => {
                    let fired = self.finish(taken).await?;
                    if fired.not_started.is_none() && from.starts_with("schedule:") {
                        self.worked(&from);
                    }
                    Ok(fired)
                }
                Err(err) if err.is::<link_connection_contract::acp::Repeated>() => {
                    if let Some(answer) = self.answer_waits(&thread, &from, delivery.as_ref())? {
                        return Ok(link_connection_contract::Fired {
                            answer,
                            ..Default::default()
                        });
                    }
                    // Not said, it's tried again, and said then.
                    if from.starts_with("schedule:") {
                        let said = crate::constants::may_have_run("A schedule", &text);
                        self.send_out(&thread, &answer, &said, &Sends::once())
                            .within("telling the owner a schedule may have run")?;
                        self.told_failed(&from)?;
                    } else if from.starts_with("task:") {
                        let said = crate::constants::may_have_run("This subagent", &text);
                        let owed = self.owed(&thread);
                        self.answer_kept(&thread, &owed, &said, &[], None, None)
                            .await
                            .within("telling its parent a subagent may have run")?;
                    }
                    self.paid(&thread, &from, &answer);
                    Err(refused(err))
                }
                Err(err) => Err(err),
            }
        })
    }

    /// Hands the harness `firing`, as from its sender, once it passes
    /// the way in's checks: done when the harness has taken it, its turn
    /// still running ([`Self::finish`] reads its answer and sends it).
    pub(crate) async fn take(
        &self,
        firing: link_connection_contract::Firing,
    ) -> anyhow::Result<Taken> {
        // On the way in's terms: a stranger's on its own conversation
        // with the strangers' tools, a teammate's from a teammate.
        let firing = self.terms.firing(firing, &self.teams()).map_err(refused)?;
        let firing = firing.numbered(&self.endpoint);
        // Another agent's message counts toward the day's as it's taken,
        // and not if the harness never took it.
        // And toward its conversation's chain since a person last spoke,
        // and never past the hops a chain may have.
        let teammate = match firing.from.split_once(':') {
            Some(("agent", sender)) => {
                self.chain(&firing)?;
                if let Err(e) = self.receive(sender) {
                    self.unchain(&firing.thread);
                    return Err(e);
                }
                Some(sender.to_owned())
            }
            _ => None,
        };
        let thread = firing.thread.clone();
        match (self.hand(firing).await, teammate) {
            (Err(e), Some(sender)) => Err(match self.uncount(&thread, &sender) {
                Ok(()) => e,
                Err(back) => e.context(format!("and its count wasn't given back: {back:#}")),
            }),
            (taken, counted) => taken.map(|taken| Taken { counted, ..taken }),
        }
    }

    /// Gives back what a message from teammate `sender` counted in
    /// `thread`, which started nothing.
    fn uncount(&self, thread: &str, sender: &str) -> anyhow::Result<()> {
        self.unchain(thread);
        self.unreceive(sender)
    }

    /// Whether anyone but the owner writes in `thread`, as the connection
    /// that carries it knows ([`link_connection_contract::Bridge::shares`]).
    fn shares(&self, thread: &str) -> bool {
        self.carrying(thread).shares(thread)
    }

    /// The connection's bridge that carries `thread`, else the harness's.
    pub(super) fn carrying(&self, thread: &str) -> &link_connection_contract::Bridge {
        link_connection_contract::connection_of(thread)
            .and_then(|connection| self.connections.get(connection))
            .map_or(&self.endpoint, |(_, bridge)| bridge)
    }

    /// Hands the harness `firing`, checked, and owes its answer where it
    /// goes.
    async fn hand(&self, firing: link_connection_contract::Firing) -> anyhow::Result<Taken> {
        // Where its answer goes, kept until it went: a turn its
        // harness finishes after a crash answers there too. A
        // subagent's conversation answers where it was first asked
        // from, as itself, whoever writes to it since.
        let owed = match self.owed_path(&firing.thread).exists() && is_subagents(&firing.thread) {
            true => {
                let owed = self.owed(&firing.thread);
                Owed {
                    number: owed.number.max(Some(firing.number)),
                    ..owed
                }
            }
            false => Owed {
                from: firing.from.clone(),
                hops: firing.hops,
                answer: firing.answer.clone(),
                standing: firing.standing,
                sent: false,
                number: Some(firing.number),
            },
        };
        self.owe(&firing.thread, &owed)?;
        // A teammate's message goes with its name on the team they share,
        // shown for it and the address a reply takes, never its ID alone.
        let name = match firing.from.split_once(':') {
            Some(("agent", sender)) => self.terms.teammate_name(sender, &self.teams()),
            _ => None,
        };
        let shared = firing.shared(|thread| self.shares(thread));
        let reply = self.expected.reply(&firing.thread);
        let accepted = link_connection_contract::ask_occurrence(
            &self.endpoint,
            &firing,
            name.as_deref(),
            shared,
        )
        .await?;
        Ok(Taken {
            thread: firing.thread,
            owed,
            counted: None,
            accepted,
            delivery: firing.delivery,
            _reply: reply,
        })
    }

    /// `taken`, unless its harness said at once that it starts nothing now
    /// and doesn't keep the message: its sender hands it over again.
    pub(crate) fn unless_refused(&self, taken: Taken) -> anyhow::Result<Taken> {
        let Some(why) = taken.accepted.not_started().filter(|why| why.again()) else {
            return Ok(taken);
        };
        if let Some(sender) = &taken.counted {
            self.uncount(&taken.thread, sender)?;
        }
        self.paid(&taken.thread, &taken.owed.from, &taken.owed.answer);
        anyhow::bail!("its conversation takes nothing now ({why:?}): hand it over again later")
    }

    /// Reads the answer of a message the harness took and sends it where
    /// it goes; joined to a turn already running, its answer goes where
    /// that turn's goes. Done once the answer is kept: where its chat can't
    /// be reached, it waits there and is sent later.
    pub(crate) fn finish(
        &self,
        taken: Taken,
    ) -> std::pin::Pin<
        Box<
            dyn std::future::Future<Output = anyhow::Result<link_connection_contract::Fired>>
                + Send
                + '_,
        >,
    > {
        Box::pin(async move {
            use link_connection_contract::acp::NotStarted;
            use link_connection_contract::{AnswerTo, Asked, Fired};
            let (progress, _) =
                tokio::sync::watch::channel(link_connection_contract::Progress::default());
            let Taken {
                thread,
                owed,
                counted,
                accepted,
                delivery,
                _reply,
            } = taken;
            let received = accepted.answer_received(&progress).await?;
            if let Some(why) = received.not_started {
                if let Some(sender) = &counted {
                    self.uncount(&thread, sender)?;
                }
                self.tell_late(&thread, &owed);
                // Its harness answers one it keeps where it's owed.
                if !matches!(why, NotStarted::Kept(_) | NotStarted::Unsettled) {
                    self.paid(&thread, &owed.from, &owed.answer);
                }
                return Ok(Fired {
                    not_started: Some(why),
                    ..Fired::default()
                });
            }
            let answer = match &received.asked {
                Asked::Answer(answer) => answer.clone(),
                // Its chat is shown it already, as another message's.
                Asked::Along(answer) if owed.answer != AnswerTo::Chat => answer.clone(),
                Asked::Along(_) | Asked::Steered => {
                    self.paid(&thread, &owed.from, &owed.answer);
                    return Ok(Fired {
                        repeated: received.repeated,
                        ..Fired::default()
                    });
                }
            };
            // One place is told an answer once: its chat, none that it's
            // shown as another message's.
            let to_chat = received.own.as_deref().unwrap_or(&answer);
            let text = match owed.answer {
                AnswerTo::Chat => to_chat,
                _ => &answer,
            };
            let beside = received.for_chat.then_some(to_chat);
            let (receipts, delivery) = (&received.receipts, delivery.as_ref());
            self.answer_kept(&thread, &owed, text, receipts, beside, delivery)
                .await?;
            Ok(Fired {
                answer,
                stopped: received.stopped,
                ..Fired::default()
            })
        })
    }

    /// Sends `answer`, of conversation `thread`, where `owed` says: the
    /// chat it is, another conversation (a subagent's parent, as a
    /// message from it, one hop further, its answer going where that one's
    /// goes), or nowhere, on from how far `sends` got; then it's no longer
    /// owed.
    pub(super) async fn send_answer(
        &self,
        thread: &str,
        owed: &Owed,
        answer: &str,
        delivery: &link_connection_contract::TransportEventId,
        sends: &Sends<'_>,
    ) -> anyhow::Result<Option<Taken>> {
        use link_connection_contract::{AnswerTo, Firing};
        let mut continuation = None;
        let already_sent = owed.from.starts_with("schedule:") && {
            let current = self.owed(thread);
            current.from == owed.from && current.answer == owed.answer && current.sent
        };
        if !answer.trim().is_empty() && !already_sent {
            match &owed.answer {
                AnswerTo::Thread(parent) => {
                    let taken = self
                        .take(Firing {
                            parent: None,
                            delivery: Some(delivery.clone()),
                            occurrence: None,
                            thread: parent.clone(),
                            from: owed.from.clone(),
                            text: answer.to_string(),
                            answer: self.answer_of(parent),
                            hops: owed.hops.saturating_add(1),
                            // The parent keeps its own.
                            tools: None,
                            model: None,
                            // A subagent's answer stands as it did, and
                            // is as old as what it was asked.
                            standing: owed.standing,
                            number: owed.number.unwrap_or_default(),
                            made: None,
                        })
                        .await;
                    continuation = match taken {
                        Ok(taken) => Some(self.unless_refused(taken)?),
                        // Its parent has it already.
                        Err(err) if err.is::<link_connection_contract::acp::Repeated>() => None,
                        Err(err) => return Err(err),
                    };
                }
                to => self.send_out(thread, to, answer, sends)?,
            }
        }
        self.paid(thread, &owed.from, &owed.answer);
        Ok(continuation)
    }

    /// Asks the harness for the answers of turns it finished after a
    /// crash, or whose caller went, and sends each where its turn's answer
    /// was to go: when the bridge starts, again each time the harness
    /// answers after it couldn't be reached (it stopped, so it may have
    /// crashed), and every half minute meanwhile, for a turn a bridge
    /// stopping cut off. Between, it holds a connection to the harness,
    /// which ends when it stops.
    pub(super) fn deliver_recovered(self, stop: &AtomicBool) {
        let Ok(port) = link_harness_contract::harness::endpoint_port(&self.endpoint.endpoint)
        else {
            return;
        };
        let mut wait = RETRY_FIRST;
        let mut failing = Failing::default();
        while !stop.load(Ordering::Relaxed) {
            if let Err(err) = link_runtime::block_on(self.recover()) {
                // Not answering yet (it's starting): asked again, and said
                // only once it's been a while.
                if let Some(for_) = failing.failed(Instant::now()) {
                    link_format::daemon::warn!(
                        "asking what was finished after a crash: no answer for {} s: {err:#}",
                        for_.as_secs()
                    );
                }
                if sleep_unless(wait, stop) {
                    return;
                }
                wait = (wait * 2).min(RETRY_MOST);
                continue;
            }
            failing = Failing::default();
            wait = RETRY_FIRST;
            // Held until it's gone or a while has passed: then asked again,
            // for the answer of a turn whose caller went (a bridge stopped
            // as it answered), which it finished since.
            while let Held::Ended = held(port, ASK_AGAIN) {
                // It ended a connection it had answered on, and may run
                // on: looked at again in a moment.
                if sleep_unless(RETRY_FIRST, stop) {
                    return;
                }
            }
        }
    }

    /// One ask for what the harness finished after a crash: each answer
    /// sent where it goes, and the harness told which went, so it keeps
    /// the rest. A harness that doesn't keep them hands each over once.
    pub(super) async fn recover(&self) -> anyhow::Result<()> {
        self.recover_for(None, &[]).await.map(drop)
    }

    /// [`Self::recover`], or, for a chat on `link` thread `mine`, that
    /// thread's answers owed to its chat alone, in order, for the chat to
    /// show, but for those kept as `except` says (ids it knew of before).
    /// Its harness keeps each until the chat says it has it
    /// ([`Self::handed_over`]).
    /// The bridge leaves a `link` thread's chat answer its harness keeps
    /// with it, for the next chat on that thread; one it doesn't keep is
    /// held ([`crate::chat::Held`]).
    pub async fn recover_for(
        &self,
        mine: Option<&str>,
        except: &[String],
    ) -> anyhow::Result<Vec<Kept>> {
        self.recover_beside(mine, except)
            .await
            .map(|(kept, _)| kept)
    }

    /// [`Self::recover_for`], with the conversations its harness runs a turn
    /// in.
    pub(crate) async fn recover_beside(
        &self,
        mine: Option<&str>,
        except: &[String],
    ) -> anyhow::Result<(Vec<Kept>, Vec<String>)> {
        use link_connection_contract::AnswerTo;
        self.retry_answers().await?;
        let look = self.expected.look();
        let link_connection_contract::acp::RecoveredAnswers { answers, running } =
            link_connection_contract::recovered_beside(&self.endpoint).await?;
        // One waiting to go is a retry's to send, as it was kept.
        let waiting = match answers.is_empty() {
            true => Default::default(),
            false => self.waiting_receipts()?,
        };
        // Where each goes, read before any goes: the first of a schedule's
        // to go forgets where that is.
        let answers: Vec<_> = answers
            .into_iter()
            // So is one whose reply is waited for here that reply's.
            .filter(|kept| {
                kept.id
                    .as_ref()
                    .is_none_or(|id| !waiting.contains(id) && !look.saw(&kept.thread))
            })
            .map(|recovered| (self.owed_recovered(&recovered), recovered))
            .collect();
        let (mut done, mut handed) = (Vec::new(), Vec::new());
        let (mut kept, mut shown) = (Vec::new(), Vec::new());
        for (owed, recovered) in answers {
            let held = match self.goes(&recovered.thread, &owed) {
                Ok(goes) => goes == work::Goes::Later,
                Err(err) => {
                    didnt_go(&recovered.thread, true, &err);
                    true
                }
            };
            // Its harness keeps it meanwhile.
            if held && recovered.id.is_some() {
                continue;
            }
            // Its chat is shown it, and that's where its own schedule
            // answers. Where that isn't known any more, it's sent.
            if recovered.along
                && owed.answer == AnswerTo::Chat
                && recovered.from.as_ref() == Some(&owed.from)
            {
                done.extend(recovered.id);
                shown.push((recovered.thread, owed));
                continue;
            }
            let excepted = recovered.id.as_ref().is_some_and(|id| except.contains(id));
            // One handed over once is kept here while it's held.
            let shows = mine == Some(recovered.thread.as_str()) && owed.answer == AnswerTo::Chat;
            if shows && !excepted && !held {
                handed.push(Kept {
                    text: recovered.text,
                    id: recovered.id,
                    unread: recovered.unread,
                    owed,
                });
                continue;
            }
            let left = match mine {
                // A chat takes its own thread's chat answers alone: the
                // rest stay kept for the bridge, which sends each once, and
                // for other chats. One handed over once (from a harness
                // that keeps nothing) goes where it goes, or it's lost.
                Some(_) => recovered.id.is_some(),
                // A `link` thread's chat answer, or a webhook's, kept for
                // the next chat on it.
                None => {
                    (crate::chat::is_chat(&recovered.thread)
                        || crate::chat::is_webhooks(&recovered.thread))
                        && recovered.id.is_some()
                        && owed.answer == AnswerTo::Chat
                }
            };
            if left {
                continue;
            }
            let id: Vec<String> = recovered.id.into_iter().collect();
            let beside = recovered.for_chat.then_some(recovered.text.as_str());
            match self.keep_received(&recovered.thread, &owed, &recovered.text, &id, beside, None) {
                Ok(answer) => kept.push((id, answer)),
                Err(err) => didnt_go(&recovered.thread, !id.is_empty(), &err),
            }
        }
        // Each is written down with where it goes before the first goes.
        for (id, answer) in kept {
            match self.send_pending(&answer).await {
                Ok(()) => done.extend(id),
                Err(err) => didnt_go(&answer.thread, true, &err),
            }
        }
        link_connection_contract::recovered_done(&self.endpoint, done).await?;
        for (thread, owed) in shown {
            self.paid(&thread, &owed.from, &owed.answer);
        }
        Ok((handed, running))
    }

    /// Lets go of the answers of `thread` its chat was `handed`: its
    /// harness keeps none of them, and none is owed.
    pub(crate) async fn handed_over(&self, thread: &str, handed: &[Kept]) -> anyhow::Result<()> {
        let ids: Vec<String> = handed.iter().filter_map(|one| one.id.clone()).collect();
        if !ids.is_empty() {
            link_connection_contract::recovered_done(&self.endpoint, ids).await?;
        }
        for one in handed {
            self.paid(thread, &one.owed.from, &one.owed.answer);
        }
        Ok(())
    }

    /// The ids of the answers in `thread` its harness keeps now, none
    /// taken.
    pub async fn kept(&self, thread: &str) -> anyhow::Result<Vec<String>> {
        let answers = link_connection_contract::recovered(&self.endpoint).await?;
        Ok(answers
            .into_iter()
            .filter(|answer| answer.thread == thread)
            .filter_map(|answer| answer.id)
            .collect())
    }

    /// Where the answer of conversation `thread` goes: as its last
    /// firing said while it's owed, else to its chat; a subagent's that
    /// isn't known, nowhere.
    pub(super) fn owed(&self, thread: &str) -> Owed {
        let kept = std::fs::read(self.owed_path(thread))
            .ok()
            .and_then(|bytes| link_files::saved::parse_json(&bytes).ok());
        // Not known: as no one, a stranger, the least.
        kept.unwrap_or_else(|| Self::owed_to_chat(thread))
    }

    /// Where an answer in conversation `thread` goes when no firing asked
    /// it: its chat; a subagent's, nowhere.
    pub(super) fn owed_to_chat(thread: &str) -> Owed {
        Owed {
            from: String::new(),
            hops: 0,
            answer: match is_chat(thread) {
                true => link_connection_contract::AnswerTo::Chat,
                false => link_connection_contract::AnswerTo::Nowhere,
            },
            standing: link_connection_contract::access::Standing::Stranger,
            sent: false,
            number: None,
        }
    }

    /// Where a kept answer goes: as the firing it answers said, never as
    /// one that came since. One that only a person's message asked goes to
    /// their chat, whatever firing the conversation has now.
    fn owed_recovered(&self, recovered: &link_connection_contract::Recovered) -> Owed {
        let owed = self.owed(&recovered.thread);
        let others = match &recovered.from {
            Some(from) => *from != owed.from,
            None => recovered.for_chat,
        };
        match others && !is_subagents(&recovered.thread) {
            true => Self::owed_to_chat(&recovered.thread),
            false => owed,
        }
    }

    /// Where an answer in conversation `thread`, a message to it, goes: a
    /// subagent's conversation answers where it was asked from, up the
    /// chain; any other, to its chat.
    fn answer_of(&self, thread: &str) -> link_connection_contract::AnswerTo {
        match is_subagents(thread) {
            true => self.owed(thread).answer,
            false => link_connection_contract::AnswerTo::Chat,
        }
    }

    /// Keeps where conversation `thread`'s answer goes.
    pub(super) fn owe(&self, thread: &str, owed: &Owed) -> anyhow::Result<()> {
        link_files::create_private_dir(&self.owed)?;
        let path = self.owed_path(thread);
        link_files::write_private(&path, &link_files::saved::print_json(owed)?)
            .within(format!("writing {}", path.display()))
    }

    /// Conversation `thread`'s answer to `from`, owed to `answer`, went:
    /// forgotten, unless a firing since put its own there. A subagent's
    /// conversation keeps where it answers, for its own subagents' answers.
    pub(super) fn paid(
        &self,
        thread: &str,
        from: &str,
        answer: &link_connection_contract::AnswerTo,
    ) {
        let now = self.owed(thread);
        let its = now.from == from && now.answer == *answer;
        if its && !is_subagents(thread) {
            link_format::aside_unless_missing(
                AsRef::<std::path::Path>::as_ref(&self.owed_path(thread)),
                std::fs::remove_file(self.owed_path(thread)),
            );
        }
    }

    /// Its file: the conversation's name in hex, so any is one name.
    pub(super) fn owed_path(&self, thread: &str) -> PathBuf {
        let hex: String = thread.bytes().map(|b| format!("{b:02x}")).collect();
        self.owed.join(format!("{hex}.json"))
    }
}

/// Says that an answer kept in `thread` didn't go, and whether it's `kept`.
fn didnt_go(thread: &str, kept: bool, err: &anyhow::Error) {
    link_format::daemon::warn!(
        "an answer {} finished after a crash didn't go{}: {err:#}",
        link_format::clean(thread),
        match kept {
            true => ", kept for the next time",
            false => "",
        }
    );
}

/// Whether `thread` is a subagent's conversation (`task-<id>`).
fn is_subagents(thread: &str) -> bool {
    thread.starts_with("task-")
}

/// Whether `thread` is a chat a connection carries (`telegram:42`), where
/// a person may speak; every other conversation of an agent's is named
/// without a connection (`task-<id>`, `agent-<id>`, `team-<id>`).
fn is_chat(thread: &str) -> bool {
    thread.contains(':')
}

impl WayIn {
    /// `err`, which failed a teammate's message, as that teammate is told:
    /// why, in Link's words, where one owner has both (`owners`), and else
    /// only that this agent can't answer. What its harness said is for its
    /// log: it may quote a provider.
    pub(super) fn told_teammate(&self, err: anyhow::Error, owners: bool) -> anyhow::Error {
        use link_connection_contract::acp::Answered;
        use link_sandbox_binding::{Failure, Why};
        let Some(answered) = err.downcast_ref::<Answered>() else {
            return err;
        };
        link_format::daemon::warn!("a teammate's message wasn't answered: {}", answered.why);
        let now = std::time::SystemTime::now();
        let why = match (&answered.failed, owners) {
            (Some(failed), true) => failed.refusal.owner("its provider's", now),
            (Some(failed), false) => failed.refusal.others(now),
            (None, true) => format!(
                "its harness stopped or failed first, and lnk agent log show --agent {} shows why",
                self.terms.name
            ),
            (None, false) => {
                "its harness stopped or failed first, and only its owner can see why".into()
            }
        };
        // Its commands act on this agent, never the asker's.
        let why = match owners && why.contains("lnk agent") && !why.contains("--agent") {
            true => format!("{why} (each with --agent {})", self.terms.name),
            false => why,
        };
        // One that waits for its owner to act is told now, never tried again.
        use link_model_contract::chat::Failure::{DataRule, ModelGone, NoCredit, Unauthorized};
        let kind = answered.failed.as_ref().map(|failed| failed.refusal.kind);
        let how = match kind {
            Some(Unauthorized | NoCredit | ModelGone | DataRule) => Why::Refused,
            _ => Why::Failed,
        };
        Failure::new(how, why).into()
    }
}

/// `err` as a refusal ([`link_sandbox_binding::Why::Refused`]): the way in
/// read the message and won't take it, by its terms or a cap, so trying it
/// again changes nothing, and its sender says so rather than retrying.
pub(super) fn refused(err: anyhow::Error) -> anyhow::Error {
    link_sandbox_binding::Failure::new(link_sandbox_binding::Why::Refused, format!("{err:#}"))
        .into()
}
