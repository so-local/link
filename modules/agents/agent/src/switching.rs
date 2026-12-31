//! `lnk agent harness set <harness>`'s question: what the switch leaves behind
//! ([`link_harness_contract::harness::Contract::left_behind`]), said and
//! agreed before anything changes; then the harness it leaves exported
//! over ASP ([`leaving::read`]) and kept in the agent's own folder ([`left`]),
//! and what went on elsewhere imported into the one it goes to
//! ([`carry_in`]).

use std::collections::BTreeSet;
use std::sync::atomic::Ordering;

use link_agent::adapter::{Adapter, Boxed};
use link_agent::schedules;
use link_agent::settings::Settings;
use link_format::{
    Command, Count, Foreign, Name, Note, Notes, Out, Question, Report, Sentence, Value, cmd, prose,
    sentence,
};
use link_harness_contract::asp;
use link_harness_contract::asp::schedules::{Schedule, Schedules};
use link_harness_contract::harness::features::Feature;

use crate::permissions::{YES, declined};

pub(crate) mod leaving;

/// Says what agent `settings` leaves behind switching from harness
/// `from` to `to`: what `from` keeps that `to` won't read, and what its
/// spec turns on that `from` honors and `to` doesn't. Then asks; an
/// error, which changes nothing, unless it's agreed, in a terminal or by
/// `--yes`. Nothing left behind: nothing asked.
pub(crate) fn confirm_left_behind(
    out: &mut Out,
    settings: &Settings,
    from: (&str, &Adapter),
    to: (&str, &Adapter),
) -> Result<(), Report> {
    let agent = Name::new("agent", &settings.name);
    let ((from, leaving), (to, going)) = (from, to);
    let (from_name, to_name) = (Name::new("harness", from), Name::new("harness", to));
    let (leaving, going) = (leaving.contract()?, going.contract()?);
    let on = Feature::of_spec(&settings.spec()?.spec);
    let behind: Vec<String> = leaving
        .left_behind(&going)
        .into_iter()
        .chain(leaving.not_honored(&going, &on))
        .map(|b| b.said(from))
        .collect();
    if behind.is_empty() {
        return Ok(());
    }
    let left = Value::List(behind.iter().cloned().map(Value::from).collect());
    out.block(
        Report::warning(sentence!("{} won't carry {}.", &to_name, left.clone()))
            .why(prose!(
                "They stay with {}, and come back when you switch back.",
                &from_name
            ))
            .next(cmd!("lnk agent harness set {}", &from_name), "switch back"),
    );
    // Agreed to, what the harness lacks isn't said again as it starts.
    let lacked = || {
        let (had, has) = (leaving.honors(), going.honors());
        let lost = |f: &&Feature| had.contains_key(f) && !has.contains_key(f);
        crate::launching::unhonored::agreed(on.iter().filter(lost).copied());
    };
    if YES.load(Ordering::Relaxed) {
        out.block(Note(sentence!("Agreed by --yes.")));
        lacked();
        return Ok(());
    }
    if !may_ask() {
        return Err(declined(
            sentence!(
                "Switching {} to {} leaves {} behind.",
                &agent,
                &to_name,
                left
            ),
            sentence!(
                "Nothing changed. Tell the person what you were told it omits, and use --yes only once they agree."
            ),
        )
        .next(out.typed().and("--yes"), "switch, once they agree"));
    }
    let anyway = Question::confirm(
        sentence!("Switch {} to {} anyway?", &agent, &to_name),
        false,
    )
    .why(prose!(
        "No keeps it on {}, and nothing changes.",
        &from_name
    ));
    if out.ask(anyway)? {
        lacked();
        return Ok(());
    }
    Err(declined(
        sentence!("Not switched: {} stays on {}.", &agent, &from_name),
        sentence!("Nothing changed."),
    ))
}

/// Whether a question can be asked here: a terminal in and out.
fn may_ask() -> bool {
    use std::io::IsTerminal;
    std::io::stdin().is_terminal() && link_format::streams::stderr_is_terminal()
}

/// What harness `from` holds of agent `agent` now, in ASP's portable
/// forms: exported by it over ASP while it runs, else, for a harness
/// whose contract says `identity`, what `lnk-<name> state export` reads
/// of its files, its conversations since it last left then staying with
/// it until a switch away from it while it runs. None: nothing read.
pub(crate) async fn exported(
    out: &mut Out,
    agent: &Settings,
    from: (&str, &Adapter),
) -> anyhow::Result<Option<asp::State>> {
    reported(out, agent, from, &mut BTreeSet::new()).await
}

/// [`exported`], each omission it reports said once: those in `said` were.
async fn reported(
    out: &mut Out,
    agent: &Settings,
    from: (&str, &Adapter),
    said: &mut BTreeSet<String>,
) -> anyhow::Result<Option<asp::State>> {
    let (name, leaving) = from;
    let harness = Name::new("harness", name);
    if let Some(bridge) = running(agent, name)? {
        match link_connection_contract::acp::exported(&bridge, asp::Kind::ALL.to_vec(), |_| true)
            .await
        {
            Ok((_, state)) => {
                omissions(out, &harness, &state, said);
                return Ok(Some(state));
            }
            Err(err) => {
                let contract = leaving.contract()?;
                return Err(link_format::refused(anyhow::anyhow!(
                    "{name} did not complete its state capture; the running source is retained: {err:#}. \
                 If it doesn't come back, lnk agent stop --agent {}, then run this again: {}",
                    agent.name,
                    without_it(name, contract.offline_state, contract.identity)
                )));
            }
        }
    }
    let contract = leaving.contract()?;
    if !contract.offline_state && !contract.state.export.is_empty() {
        out.block(Note(sentence!(
            "{} isn't answering: its {} since it last left stay with it, and come along at a \
             switch away from it while it runs.",
            &harness,
            Value::from(exports(&contract.state.export))
        )));
    }
    if !(contract.identity || contract.offline_state) {
        return Ok(None);
    }
    let mut boxed = Boxed::new(agent, name)?;
    crate::conversations::keeping_folders(&mut boxed, leaving, agent)?;
    // Its programs read its files: one never started here (a migrated
    // agent) has none installed yet, so they're installed first, as a
    // start would.
    crate::lossy(leaving.install(&boxed, &leaving.needs(agent)?, YES.load(Ordering::Relaxed)))?;
    let drivers = crate::conversations::store_drivers(agent, &boxed)?;
    let state = leaving.exported(&boxed, &drivers)?;
    omissions(out, &harness, &state, said);
    Ok(Some(state))
}

/// Says each omission `state` of `harness` reports that isn't in `said`.
fn omissions(out: &mut Out, harness: &Name, state: &asp::State, said: &mut BTreeSet<String>) {
    for omission in &state.omissions {
        if said.insert(omission.reason.clone()) {
            out.block(
                Report::warning(sentence!(
                    "{} retains state outside portable context.",
                    harness
                ))
                .why(Sentence::adopt(&omission.reason)),
            );
        }
    }
}

/// The `kinds` of state a harness hands over while it runs, in words.
fn exports(kinds: &[asp::Kind]) -> String {
    let words: Vec<_> = kinds
        .iter()
        .map(|kind| match kind {
            asp::Kind::Sessions => "conversations",
            asp::Kind::Instructions => "instructions",
            asp::Kind::Skills => "skills",
            asp::Kind::Tools => "tools",
            asp::Kind::Memory => "memories",
            asp::Kind::Settings => "settings",
            asp::Kind::Schedules => "schedules",
        })
        .collect();
    match words.split_last() {
        Some((last, [])) => (*last).into(),
        Some((last, rest)) => format!("{} and {last}", rest.join(", ")),
        None => String::new(),
    }
}

/// What a switch away from harness `name` brings while it doesn't run, by
/// its contract: all it keeps in its files (`offline`), who the agent is
/// (`identity`), or nothing of it.
fn without_it(name: &str, offline: bool, identity: bool) -> String {
    match (offline, identity) {
        (true, _) => format!("it goes on from what {name} keeps in its files"),
        (false, true) => format!(
            "it goes on with who the agent is, from {name}'s files, and the conversations since \
             it last left {name} stay with it"
        ),
        (false, false) => format!(
            "it goes on without what {name} holds since it last left it, which stays with {name}"
        ),
    }
}

/// The endpoint of agent `agent`'s harness while it runs, as its bridge
/// reaches it.
///
/// None too where another harness runs under its name, as a switch cut short
/// may leave: that one's conversations aren't `harness`'s.
fn running(
    agent: &Settings,
    harness: &str,
) -> anyhow::Result<Option<link_connection_contract::Bridge>> {
    // No plan: it never started here.
    let Ok(plan) = link_agent::bridge::Plan::load(&agent.name) else {
        return Ok(None);
    };
    let other = link_agent::settings::started_on(&agent.name)?.is_some_and(|on| on != harness);
    if other || plan.endpoint.is_empty() || !link_agent::service::running_anywhere(&agent.name) {
        return Ok(None);
    }
    Ok(Some(link_connection_contract::Bridge {
        agent: agent.name.clone(),
        identity: agent.identity(),
        endpoint: plan.endpoint,
        key: plan.key,
        proof: plan.proof,
        ..Default::default()
    }))
}

/// The schedules a harness holds (`held`), shown with their whole messages
/// beside those the agent has (`known`), and asked about before any becomes
/// its owner's: each fires in their name. Whether they may come. With no
/// one to ask, or `yes` given in place of answers, none does, and
/// `asked_by`, a command and what it does, says how to be asked. None new:
/// nothing asked.
pub(crate) fn confirm_schedules(
    out: &mut Out,
    agent: &str,
    known: &[Schedule],
    held: &Schedules,
    yes: bool,
    asked_by: (Command, &'static str),
) -> Result<bool, Report> {
    for job in &held.not_carried {
        // A file that can't be read is named by its path, as both.
        let named = match job.name == job.job {
            true => format!("{:?}", job.name),
            false => format!("{:?} ({})", job.name, job.job),
        };
        out.block(Report::warning(Sentence::adopt(&format!(
            "Schedule {named} is not carried: {}.",
            job.reason
        ))));
    }
    let new = schedules::offered(known, &held.carried)?;
    if new.is_empty() {
        return Ok(true);
    }
    out.block(Note(sentence!(
        "It holds {} your agent doesn't have, and each would send your agent its message in your name.",
        Count::new(new.len() as u64, "schedule", "schedules")
    )));
    for schedule in &new {
        out.block(Note(Sentence::adopt(&schedules::said(schedule))));
    }
    let ask = !yes && out.can_ask();
    let come = ask
        && out.ask(
            Question::confirm(
                sentence!(
                    "Bring {} in?",
                    match new.len() {
                        1 => "this schedule",
                        _ => "these schedules",
                    }
                ),
                false,
            )
            .why(prose!(
                "Yes turns on its scheduler tool, so it can also start subagents and set one-time messages without asking you; lnk agent tool remove scheduler --agent {} turns it off, and these with it. No leaves them in the harness's own copy.",
                Name::new("agent", agent)
            )),
        )?;
    if come {
        return Ok(true);
    }
    let none = Report::warning(sentence!("No schedule was brought in."));
    out.block(match ask {
        true => none.why(prose!("They stay in the harness's own copy.")),
        false => none
            .why(prose!(
                "Only you can agree to a schedule, in a terminal and without --yes. They stay in the harness's own copy."
            ))
            .next(asked_by.0, asked_by.1),
    });
    Ok(false)
}

/// A switch away from harness `from`, which holds `state` of agent
/// `agent`: kept in the agent's own folder, so a switch back finds it,
/// and who the agent became there brought into it
/// ([`link_agent::carried::left`]), said; its schedules brought in where
/// they `come`, agreed to. It's stopped by now, and its scheduler too.
pub(crate) fn left(
    out: &mut Out,
    agent: &Settings,
    from: &str,
    state: &asp::State,
    come: bool,
) -> Result<(), Report> {
    if let Some(held) = state.schedules.as_ref().filter(|_| come) {
        let uid = link_service::user_id().unwrap_or_default();
        let native = Adapter::find(from)?
            .traces()
            .into_iter()
            .find(|t| t.kind == link_harness_contract::harness::traces::Kind::Home)
            .ok_or_else(|| anyhow::anyhow!("adapter exports schedules but names no native home"))?
            .at(&agent.box_of(from), &uid);
        schedules::import(agent, from, &native, None, held)?;
        if !held.carried.is_empty() {
            out.block(Note(sentence!(
                "Its scheduler tool is on, so Link runs its schedules."
            )));
        }
    }
    let spec = agent.spec()?;
    let own = agent.folder().agent;
    let link_agent::carried::Left { taken, no_room } =
        link_agent::carried::left(&spec.spec, &own, from, state)?;
    let link_agent::carried::Brought {
        came,
        stayed,
        newer,
    } = link_agent::carried::workspace_files(agent, from)?;
    if !came.is_empty() {
        out.block(Note(sentence!(
            "From {}'s workspace: {}, into {}, where the next harness works.",
            Name::new("harness", from),
            Value::List(came.into_iter().map(Value::from).collect()),
            Value::from(link_settings::folders::tilde(&agent.files()))
        )));
    }
    for (path, why) in stayed {
        out.block(
            Report::warning(sentence!(
                "{} stays in {}'s workspace: {}.",
                link_format::Path::new(&path),
                Name::new("harness", from),
                Foreign::new(&format!("{why:#}"))
            ))
            .why(prose!(
                "Look it over there, then copy what you need of it into {}, where the next \
                 harness works.",
                link_format::Path::new(agent.files())
            )),
        );
    }
    if !newer.is_empty() {
        let more = newer.len().saturating_sub(NEWER_NAMED);
        let mut named: Vec<Value> = newer
            .iter()
            .take(NEWER_NAMED)
            .map(|path| Value::from(link_format::Path::new(path)))
            .collect();
        if more > 0 {
            named.push(Value::from(format!("{more} more")));
        }
        out.block(
            Report::warning(sentence!(
                "{}'s workspace holds newer work that stays there: {}.",
                Name::new("harness", from),
                Value::List(named)
            ))
            .why(prose!(
                "A switch replaces nothing in {}, where the next harness works: copy what you \
                 need of it there.",
                link_format::Path::new(agent.files())
            )),
        );
    }
    if let Some(folder) = no_room {
        out.block(
            Report::warning(sentence!(
                "What {} remembered on another harness isn't in its notes: they leave no room.",
                Name::new("agent", &agent.name)
            ))
            .why(prose!(
                "All of it is in {}. Shorten the agent's notes in {}, and the next switch adds it.",
                link_format::Path::new(&folder),
                link_format::Path::new(own.join(link_harness_contract::harness::layout::NOTES))
            )),
        );
    }
    if !taken.is_empty() {
        out.block(Note(sentence!(
            "From {}: {}, into the own folder of {}.",
            Name::new("harness", from),
            Value::List(taken.into_iter().map(Value::from).collect()),
            Name::new("agent", &agent.name)
        )));
    }
    Ok(())
}

/// How many files of a workspace that stay there ([`left`]) are named.
const NEWER_NAMED: usize = 10;

/// The key of agent `agent`'s harness's endpoint now, if it has one: a
/// start after makes another.
pub(crate) fn key_now(agent: &Settings) -> Option<link_secretive::Secret> {
    let plan = link_agent::bridge::Plan::load(&agent.name).ok()?;
    Some(plan.key)
}

/// Conversations from elsewhere on their way into a harness a switch
/// starts: marked ahead of its start until every import is acknowledged,
/// so each message waits for them
/// ([`link_connection_contract::arriving`]).
pub(crate) struct Arriving {
    mark: std::path::PathBuf,
    state: asp::State,
    count: usize,
    complete: bool,
    /// Whether the agent is on the harness they go to: until its settings
    /// say so, a switch that ends any way takes the mark away.
    on_it: bool,
}

impl Arriving {
    /// The agent is on the harness they go to: the mark stays until
    /// they're in.
    pub(crate) fn settled(&mut self) {
        self.on_it = true;
    }
}

impl Drop for Arriving {
    fn drop(&mut self) {
        if self.complete || !self.on_it {
            link_format::aside_unless_missing(&self.mark, std::fs::remove_file(&self.mark));
        }
    }
}

/// The conversations that went on elsewhere since harness `to` last held
/// them ([`link_agent::carried::elsewhere`]), marked as arriving:
/// none for a harness that takes none in, or when there are none, and
/// then no mark of an earlier switch stays either.
pub(crate) fn arriving(agent: &Settings, to: (&str, &Adapter)) -> anyhow::Result<Option<Arriving>> {
    let (name, going) = to;
    let mark = link_connection_contract::arriving(&agent.name);
    let takes = going.contract()?.state.import;
    let state = match takes.contains(&asp::Kind::Sessions) {
        true => link_agent::carried::elsewhere(&agent.folder().agent, name)?,
        false => asp::State::default(),
    };
    let count = state.sessions.as_ref().map_or(0, Vec::len);
    if count == 0 {
        match std::fs::remove_file(&mark) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
        return Ok(None);
    }
    link_files::write_private(&mark, b"")?;
    Ok(Some(Arriving {
        mark,
        state,
        count,
        complete: false,
        on_it: false,
    }))
}

/// Into harness `to`, once it runs with a key other than `before`'s:
/// the conversations [`arriving`] found, imported over ASP, its hub
/// keeping each as its thread so each chat follows it; what it took and
/// couldn't, said. Their mark goes only once every import is acknowledged.
/// Whether it was: one that wasn't blocks messages until the switch is
/// tried again.
pub(crate) fn carry_in(
    notes: Notes,
    agent: &Settings,
    name: &str,
    mut arriving: Arriving,
    before: Option<link_secretive::Secret>,
) -> bool {
    let count = arriving.count;
    let state = &mut arriving.state;
    // What came of the tries so far: one goes on where the last was cut off.
    let (mut imported, mut named) = (asp::methods::Imported::default(), None);
    let mut recorded = false;
    let runtime = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(err) => {
            notes.note(Sentence::adopt(&format!(
                "Conversations from elsewhere can't be taken in: {err:#}."
            )));
            return false;
        }
    };
    let window = Window::default();
    let mark = arriving.mark.clone();
    let attempt = || {
        let bridge = match running(agent, name) {
            Ok(bridge) => bridge.filter(|_| key_now(agent) != before),
            Err(err) => return (false, Err(err)),
        };
        let answering = bridge.is_some();
        let tried = match bridge {
            // What it holds first: a version from elsewhere that parted
            // from its own goes beside it.
            Some(bridge) => runtime.block_on(async {
                if named.is_none() {
                    let kinds = vec![asp::Kind::Sessions];
                    let theirs = link_agent::carried::names(state);
                    let wanted = |id: &asp::acp::schema::v1::SessionId| theirs.contains(&*id.0);
                    let (_, held) =
                        link_connection_contract::acp::exported(&bridge, kinds, wanted).await?;
                    window.goes_on(&mark)?;
                    named = Some(link_agent::carried::beside(&held, state));
                }
                if let Some(named) = named.as_ref().filter(|_| !recorded) {
                    link_agent::carried::named_beside(&agent.folder().agent, named)?;
                    recorded = true;
                }
                let mut at = (imported.sessions.len(), 0);
                let each = |taken| {
                    at = match taken == at.0 {
                        true => (taken, at.1 + 1),
                        false => (taken, 0),
                    };
                    window.took(&mark, at)
                };
                link_connection_contract::acp::imported(&bridge, state, &mut imported, each)
                    .await?;
                anyhow::ensure!(
                    (state.sessions.iter().flatten())
                        .all(|session| imported.sessions.contains_key(&session.session_id)),
                    "the destination did not acknowledge every retained conversation; messages remain blocked"
                );
                anyhow::Ok(())
            }),
            None => Err(anyhow::anyhow!("{name} isn't answering yet")),
        };
        (answering, tried)
    };
    let open = |answering| {
        window.open(
            &mark,
            answering,
            link_connection_contract::constants::ARRIVING,
        )
    };
    let tried = retried(&notes, name, attempt, open, RETRY);
    match tried {
        Ok(()) => {
            arriving.complete = true;
            for (thread, copy, from) in named.into_iter().flatten() {
                notes.note(sentence!(
                    "{} holds its own version of {}, which the conversation from {} doesn't go on \
                     from: that one is beside it, as {}.",
                    Name::new("harness", name),
                    thread.as_str(),
                    Name::new("harness", &from),
                    copy.as_str()
                ));
            }
            let took = imported.sessions.len();
            notes.note(sentence!(
                "{} took in {} of {} conversations from elsewhere.",
                Name::new("harness", name),
                took as u64,
                count as u64
            ));
            for not in imported.not_taken {
                notes.note(Sentence::adopt(&format!(
                    "{name} couldn't take its {:?}: {}.",
                    not.kind, not.reason
                )));
            }
            true
        }
        Err(err) => {
            notes.note(Sentence::adopt(&format!(
                "{count} conversations from elsewhere didn't reach {name} ({err:#}): they stay in \
                 the folder of {}.",
                agent.name
            )));
            false
        }
    }
}

/// How long [`carry_in`] waits between tries.
const RETRY: std::time::Duration = std::time::Duration::from_secs(1);

/// Tries `attempt`, which says whether harness `name` answered and how
/// the try went, until it succeeds or `open` closes its window. A try at
/// a harness that answered and failed says its error on `notes` as it
/// happens, each error once, so a handoff that never finishes says why
/// while it goes on, not only when its window closes.
#[expect(
    clippy::disallowed_methods,
    reason = "a harness that just started is asked again each second until it answers"
)]
fn retried<T>(
    notes: &Notes,
    name: &str,
    mut attempt: impl FnMut() -> (bool, anyhow::Result<T>),
    mut open: impl FnMut(bool) -> anyhow::Result<bool>,
    pause: std::time::Duration,
) -> anyhow::Result<T> {
    let mut said = String::new();
    loop {
        let (answering, tried) = attempt();
        let err = match tried {
            Ok(done) => return Ok(done),
            Err(err) => err,
        };
        match open(answering) {
            // Its harness still installing or starting, or taking
            // them in: asked again after `pause`. One that answered and
            // failed says why now, once for each error.
            Ok(true) => {
                let why = format!("{err:#}");
                if answering && why != said {
                    notes.note(Sentence::adopt(&format!(
                        "{name} didn't take the conversations from elsewhere in yet ({why}): \
                         trying again."
                    )));
                    said = why;
                }
                std::thread::sleep(pause)
            }
            Ok(false) => return Err(err),
            // The mark gone: the switch failed, and nothing waits.
            Err(gone) => return Err(gone.context(err)),
        }
    }
}

/// How long [`carry_in`] goes on trying. A harness a switch starts may
/// install first, which takes Hermes minutes: that counts against no
/// deadline, its mark kept fresh meanwhile so a message waits for it
/// rather than finding it stale. From when it first answers, and from each
/// part that gets further than any before, it has `limit` to get further
/// still: tries that all fail at the same place end.
#[derive(Default)]
struct Window {
    answered: std::cell::Cell<Option<std::time::Instant>>,
    /// The furthest it got ([`Window::took`]).
    furthest: std::cell::Cell<(usize, usize)>,
}

impl Window {
    /// Whether to try again, after a try at a harness that `answering`
    /// or not. Refused once `mark` is gone: a switch that failed takes it
    /// away, and with it whatever waited.
    fn open(
        &self,
        mark: &std::path::Path,
        answering: bool,
        limit: std::time::Duration,
    ) -> anyhow::Result<bool> {
        if let Some(answered) = self.answered.get() {
            return Ok(answered.elapsed() <= limit);
        }
        if answering {
            return self.goes_on(mark).map(|()| true);
        }
        fresh(mark)?;
        Ok(true)
    }

    /// The harness answered a part, having taken `at.0` conversations and
    /// `at.1` parts of the next: `mark` is kept fresh, and its time begins
    /// anew where no try got so far. An error once `mark` is gone.
    fn took(&self, mark: &std::path::Path, at: (usize, usize)) -> anyhow::Result<()> {
        if at <= self.furthest.get() {
            return fresh(mark);
        }
        self.furthest.set(at);
        self.goes_on(mark)
    }

    /// The harness got further: its time begins anew, and `mark` is kept
    /// fresh. An error once `mark` is gone.
    fn goes_on(&self, mark: &std::path::Path) -> anyhow::Result<()> {
        fresh(mark)?;
        self.answered.set(Some(std::time::Instant::now()));
        Ok(())
    }
}

/// Says at `mark` that conversations are still arriving.
fn fresh(mark: &std::path::Path) -> anyhow::Result<()> {
    let opened = std::fs::File::options().write(true).open(mark);
    // Gone: the switch that brought them took it away.
    if let Err(err) = &opened
        && err.kind() == std::io::ErrorKind::NotFound
    {
        anyhow::bail!("the switch was given up");
    }
    let mark = opened?;
    Ok(mark.set_modified(std::time::SystemTime::now())?)
}

/// Names each MCP server harness `from` was given by its owner, not by
/// Link (`state`'s tools): a switch carries none, so each stays with it.
pub(crate) fn tools_left(out: &mut Out, from: &str, to: &str, state: &asp::State) {
    let names: Vec<Value> = state
        .tools
        .iter()
        .flatten()
        .filter_map(|server| serde_json::to_value(server).ok())
        .filter_map(|wire| {
            wire["name"]
                .as_str()
                .map(|name| Value::from(name.to_string()))
        })
        .collect();
    if names.is_empty() {
        return;
    }
    out.block(
        Report::warning(sentence!(
            "{} won't use the MCP servers {} added: {}.",
            Name::new("harness", to),
            Name::new("harness", from),
            Value::List(names)
        ))
        .why(prose!(
            "They stay with {}, and work again when you switch back.",
            Name::new("harness", from)
        )),
    );
}

/// What `destination` can't use of a state's conversations.
struct Omitted {
    /// Each kind of content, in words.
    kinds: Vec<String>,
    /// The limits on tools it doesn't keep, said.
    limits: Option<asp::methods::NotTaken>,
    /// Each of them, a limit by its conversation, to tell what's new.
    all: BTreeSet<String>,
}

fn omitted(destination: &link_harness_contract::harness::Contract, state: &asp::State) -> Omitted {
    let mut omitted = Omitted {
        kinds: Vec::new(),
        limits: None,
        all: BTreeSet::new(),
    };
    if !destination.state.import.contains(&asp::Kind::Sessions) {
        // The conversation refusal is already named by left_behind.
        return omitted;
    }
    let kinds = destination.session_omissions(state).into_iter();
    omitted.kinds = kinds.map(|kind| kind.words().to_string()).collect();
    omitted.all.extend(omitted.kinds.iter().cloned());
    if !destination.tools {
        let sessions = state.sessions.as_deref().unwrap_or_default();
        omitted.limits = asp::methods::NotTaken::tool_limits(sessions);
        let limited = sessions.iter().filter(|session| session.tools.is_some());
        let limited = limited.map(|session| format!("limits on tools of {}", session.session_id));
        omitted.all.extend(limited);
    }
    omitted
}

/// Names content the destination cannot use, and conversations whose limit
/// on tools it can't keep, before a switch changes the running harness.
/// Exact updates remain in the source snapshot.
pub(crate) fn confirm_content(
    out: &mut Out,
    agent: &Settings,
    to: &str,
    destination: &link_harness_contract::harness::Contract,
    state: &asp::State,
) -> Result<(), Report> {
    let Omitted {
        kinds: mut omissions,
        limits,
        ..
    } = omitted(destination, state);
    if omissions.is_empty() && limits.is_none() {
        return Ok(());
    }
    let who = Name::new("agent", &agent.name);
    let harness = Name::new("harness", to);
    let listed = |all: &[String]| Value::List(all.iter().cloned().map(Value::from).collect());
    if !omissions.is_empty() {
        out.block(
            Report::warning(sentence!(
                "{} cannot use {} in the continued conversation.",
                &harness,
                listed(&omissions)
            ))
            .why(prose!(
                "The original session updates stay in the harness snapshots of {}.",
                &who
            )),
        );
    }
    if let Some(limits) = limits {
        out.block(
            Report::warning(sentence!(
                "{} cannot limit a conversation to some of the agent's tools.",
                &harness
            ))
            .why(Sentence::adopt(&limits.reason)),
        );
        omissions.push("limits on tools".to_string());
    }
    let content = listed(&omissions);
    if YES.load(Ordering::Relaxed) {
        return Ok(());
    }
    if !may_ask() {
        return Err(declined(
            sentence!("Switching to {} omits {}.", &harness, content),
            sentence!(
                "Nothing changed. Tell the person what you were told it omits, and use --yes only once they agree."
            ),
        )
        .next(out.typed().and("--yes"), "switch, once they agree"));
    }
    let with = Question::confirm(
        sentence!("Switch {} to {} with these omissions?", &who, &harness),
        false,
    );
    if out.ask(with)? {
        return Ok(());
    }
    Err(declined(
        sentence!("Not switched: {} stays on its current harness.", &who),
        sentence!("Nothing changed."),
    ))
}

#[cfg(test)]
mod tests;
