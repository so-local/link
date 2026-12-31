//! `lnk agent migrate --to <harness>`: an agent under Link written out as
//! the harness's own install, after switching to it under Link when it
//! runs another, then the agent under Link stopped and kept. Between two
//! installs the agent comes in only in passing, and goes once it's out.

mod limits;
mod original;
mod returning;

use super::{Kept, Record, name_of};
use crate::launching::held;
use crate::moving::lock::{MovingLock, moving_lock};
use crate::permissions::YES;
use link_agent::adapter::{Adapter, Boxed, set_aside};
use link_agent::journal::{Journal, Step};
use link_agent::migrated::Written;
use link_agent::migrating::{self, out::Refusal};
use link_agent::settings::{self, Settings};
use link_files::Relative;
use link_format::{
    Command, Done, Exit, Name, Note, Out, Path, Product, Question, Report, Sentence, Value,
    WithinExt, cmd, prose, sentence,
};

/// What a move of agent `agent` out of Link as `to` does, said before it
/// starts: the plan its stage between two installs shows with the stage
/// in, before the one question of the whole move. Nothing is done.
pub(crate) fn preview(out: &mut Out, agent: &str, to: &str, switch: bool) -> Result<(), Report> {
    if passed(agent, to)?.is_some() {
        out.block(Note(sentence!(
            "{} is out as {}'s already: what's left of it under Link goes.",
            Name::new("agent", agent),
            Product::new(name_of(to))
        )));
        return Ok(());
    }
    planned(out, agent, to, switch, true, true).map(|_| ())
}

/// Agent `agent`'s move through Link to `to`, once it's out and recorded:
/// only its copy under Link is left to delete. None once it was started
/// here since, which writes it out again.
fn passed(agent: &str, to: &str) -> anyhow::Result<Option<Journal>> {
    let Some(journal) = Journal::load(agent)?
        .filter(|j| j.leaving() && j.harness == to && j.through.is_some() && j.finished())
    else {
        return Ok(None);
    };
    let recorded = Record::of(agent)?.iter().any(|record| {
        Some(&record.from) == journal.through.as_ref()
            && record.written.as_ref().is_some_and(|w| w.harness == to)
    });
    Ok(recorded.then_some(journal))
}

/// The plan of a move of agent `agent` out of Link as `to`, switched to
/// it first when `switch`: its journal, the one there already (which it
/// resumes, or clears first where that's out as another harness), and each
/// step's words. Refused where `to` can't take it; said when `say`. The
/// agent needn't be under Link yet: a move between two installs plans
/// this stage `ahead`, before the agent comes in, whose move in, begun
/// or not, ends before this stage starts.
fn planned(
    out: &mut Out,
    agent: &str,
    to: &str,
    switch: bool,
    say: bool,
    ahead: bool,
) -> Result<(Journal, Option<Journal>, Vec<String>), Report> {
    let home = link_files::try_home_dir()?;
    let uid = link_service::user_id().unwrap_or_default();
    let shown = Name::new("agent", agent);
    let product = || Product::new(name_of(to));
    is_here(agent)?;
    let adapter = Adapter::find_or_add(to)?;
    let Some(native) = adapter.contract()?.native else {
        return Err(Report::error(sentence!(
            "{} doesn't write an install of its own outside Link.",
            product()
        ))
        .exit(Exit::Usage));
    };
    let mut notes = Vec::new();
    // None: not under Link yet, passing between two installs.
    let under = match Settings::path_of(agent).exists() {
        true => Some(Settings::load_without_keys(agent)?),
        false => None,
    };
    let elsewhere = under.as_ref().is_some_and(|s| s.harness() != to);
    // Found before it's stopped: its install would have none to think with.
    if under.as_ref().is_some_and(|s| s.model.is_none()) && adapter.contract()?.identity {
        return Err(Report::error(sentence!("{} has no model yet.", &shown))
            .why(prose!(
                "The model's key goes with it, into {}'s settings.",
                product()
            ))
            .next(cmd!("lnk agent start --agent {}", &shown), "give it one"));
    }
    let stays = match &under {
        Some(settings) => set_aside::leaving::stays(settings, to, &native.leave)?,
        None => Default::default(),
    };
    let settings = under.unwrap_or_else(|| Settings::new(agent));
    let there = Journal::load(agent)?.filter(|j| j.leaving() || !ahead);
    if let Some(going) = there.as_ref().filter(|j| j.going) {
        return Err(only_ends(going));
    }
    // One out as another harness is cleared before this one begins.
    let other = |j: &Journal| j.leaving() && j.harness != to;
    if let Some(other) = there.as_ref().filter(|j| other(j)) {
        notes.push(sentence!(
            "Its move to {} stopped partway, and is cleared first.",
            Product::new(name_of(&other.harness))
        ));
    }
    let (journal, resumed) = match there.clone().filter(|j| !other(j)) {
        Some(mut journal) if journal.leaving() => {
            match elsewhere {
                true => journal.switch_again(),
                false => journal.write_again(),
            }
            (journal, true)
        }
        Some(journal) => return Err(not_in(&journal)),
        None => {
            let reserved = native.reserved;
            let beside = match say && !ahead {
                true => original::in_the_way(agent, to)?,
                false => None,
            };
            let dest = match &beside {
                // Written where the original is, once that's renamed.
                Some((own, _)) => migrating::out::Destination {
                    home: own.clone(),
                    profile: None,
                    copies: vec![(own.clone(), own.clone())],
                },
                None => {
                    migrating::out::destination(&adapter.traces(), &reserved, &home, &uid, agent)
                        .map_err(|refused| refusal(refused, &home, agent, to))?
                }
            };
            if let Some(profile) = dest.profile.as_deref().filter(|name| *name != agent) {
                notes.push(sentence!(
                    "{} keeps the name {} for itself, so the agent is {} there.",
                    product(),
                    &shown,
                    Name::new("agent", profile)
                ));
            }
            let check = adapter.native_check(&dest.home.under(&home), dest.profile.as_deref())?;
            if let Some(why) = check.refused {
                return Err(
                    Report::error(sentence!("{} can't take {}.", product(), &shown))
                        .why(Sentence::adopt(&why)),
                );
            }
            let mut steps = Vec::new();
            if switch {
                steps.push(Step::Switch { to: to.to_string() });
            }
            steps.push(Step::Stop);
            if let Some((from, to)) = beside {
                steps.push(Step::Beside { from, to });
            }
            for (from, to) in &dest.copies {
                steps.push(Step::Write {
                    from: from.clone(),
                    to: to.clone(),
                });
            }
            steps.push(Step::Native {
                home: dest.home.clone(),
                profile: dest.profile.clone(),
            });
            notes.push(match check.reused {
                true => sentence!(
                    "{}'s program at {} is used as it is.",
                    product(),
                    Path::new(&check.program)
                ),
                false => sentence!(
                    "{}'s own program is installed at {}.",
                    product(),
                    Path::new(&check.program)
                ),
            });
            // No service runs it here: how a person starts it.
            if let Some(start) = &check.start {
                notes.push(sentence!(
                    "No service runs {} here: start it with {}.",
                    product(),
                    Command::typed(start.split_whitespace().map(str::to_string))
                ));
            }
            (Journal::plan(agent, to, steps), false)
        }
    };
    let harness_home = settings.box_of(to);
    if resumed {
        let done = journal.entries.iter().filter(|e| e.done).count();
        notes.push(sentence!(
            "Its move to {} stopped partway: carrying on with {} of {} steps done, and copying \
             it again.",
            product(),
            done,
            journal.entries.len()
        ));
    }
    let words: Vec<String> = journal
        .entries
        .iter()
        .map(|e| step_words(&e.step, agent, to, &harness_home, &home))
        .collect();
    if say {
        for note in notes {
            out.block(Note(note));
        }
        for line in &words {
            out.block(Note(Sentence::adopt(line)));
        }
        // What it can't take, said before anything is done.
        for limit in limits::of(agent, to, &settings, &stays, journal.through.is_some())? {
            out.block(Note(Sentence::adopt(&limit)));
        }
    }
    Ok((journal, there, words))
}

/// Agent `agent` written out as an install of `to`, switched to it first
/// when `switch`. Passing from an install of `through`, the agent under
/// Link goes once it's out, and its record names that install as kept;
/// its plan was said, and the whole move answered, with the stage in. A
/// move carried on is through what it began through.
pub(crate) fn leave(
    out: &mut Out,
    agent: &str,
    to: &str,
    switch: bool,
    through: Option<&str>,
    yes: bool,
) -> Result<Done, Report> {
    let home = link_files::try_home_dir()?;
    let shown = Name::new("agent", agent);
    let product = || Product::new(name_of(to));
    if let Some(journal) = passed(agent, to)? {
        let _moving = hold(agent)?;
        // Started since it was looked at, it's written out again.
        if passed(agent, to)?.as_ref() != Some(&journal) {
            return Err(started_since(&journal));
        }
        return over(out, &journal, &home);
    }
    let (mut journal, there, words) = planned(out, agent, to, switch, through.is_none(), false)?;
    let adapter = Adapter::find_or_add(to)?;
    let resumed = there.as_ref().is_some_and(|there| there.harness == to);
    if !resumed {
        journal.through = through.map(str::to_string);
    }
    let through = journal.through.clone();
    let through = through.as_deref();
    let records = Record::of(agent)?;
    if !resumed
        && through.is_none()
        && !out.ask(Question::confirm(sentence!("Go ahead?"), false).yes(yes))?
    {
        out.block(Note(sentence!("Nothing changed.")));
        return Ok(Done::shown());
    }
    // A question nobody is here to answer, before anything is done.
    if let Ok(settings) = Settings::load_without_keys(agent)
        && let Some(asks) = Boxed::new(&settings, to)?.unanswered()?
    {
        return Err(asks.refusal());
    }
    // Held to its end: no start of the agent goes on beside it, and none
    // that looked before gets to run it.
    let _moving = hold(agent)?;
    // Nor one that left meanwhile: each step would reach it where it runs.
    is_here(agent)?;
    // A move to or from a machine that stopped may have the agent elsewhere.
    if Settings::path_of(agent).exists() {
        crate::launching::holding::refuse_held(&Settings::load_without_keys(agent)?)?;
    }
    // Planned before the lock: another may have begun, or gone, since.
    let now = Journal::load(agent)?;
    if now != there {
        return Err(match now {
            Some(now) if resumed && now.harness == to => started_since(&now),
            Some(now) => Report::error(sentence!(
                "Another migration of {} began meanwhile, to {}.",
                &shown,
                Product::new(name_of(&now.harness))
            ))
            .next(carry_on(&now), "carry it on"),
            None => migrated_meanwhile(&shown),
        });
    }
    if !resumed && Record::of(agent)? != records {
        return Err(migrated_meanwhile(&shown));
    }
    if there.is_some() && !resumed {
        migrating::clear_partial(agent).within("clearing the move that stopped partway")?;
    }
    let plan = journal.clone();
    // Carried on: stopped and set aside again before more is written, since
    // it may have run in its sandbox meanwhile.
    let writes = |step: &Step| matches!(step, Step::Write { .. } | Step::Native { .. });
    let (done, left): (Vec<_>, Vec<_>) = plan.entries.iter().partition(|e| e.done);
    if resumed
        && left.iter().any(|e| writes(&e.step))
        && done.iter().any(|e| matches!(e.step, Step::Stop))
    {
        super::take_step(out, &Step::Stop, &plan, &home)?;
    }
    let from = done.len();
    let mut said = from;
    let stop = super::test_stop();
    let mut out_there = None;
    let ran = journal.run(|step| {
        if stop == Some(said - from) {
            anyhow::bail!(
                "stopped before {}, as LNK_TEST_MIGRATE_STOP says",
                words[said]
            );
        }
        // Before what's written out is read from its harness's home.
        if matches!(step, Step::Write { .. }) {
            let settings = Settings::load_without_keys(agent)?;
            let notes = link_agent::carried::notes_into_workspace(&settings, to)?;
            for (at, err) in notes.stayed {
                out.block(Note(sentence!(
                    "The note {} stays where it is: {}.",
                    Path::new(&at),
                    format!("{err:#}")
                )));
            }
            for (at, name) in notes.beside {
                out.block(Note(sentence!(
                    "The note {} goes in as {}: {}'s memory has its own by that name.",
                    Path::new(&at),
                    Path::new(&name),
                    Product::new(name_of(to))
                )));
            }
        }
        super::take_step(out, step, &plan, &home)?;
        // Asked while its journal is here still, which carries it on should
        // the harness not say.
        if matches!(step, Step::Native { .. }) {
            out_there = Some(written(&adapter, &plan, to, &home)?);
        }
        // The plan above holds the whole of it.
        out.block(Note(sentence!(
            "Done: {}.",
            Value::from(migrating::step_phrase(&words[said]).to_string())
        )));
        said += 1;
        Ok(())
    });
    if let Err(err) = ran {
        // Not known, all of it is kept aside, never taken for Link's.
        if let Err(err) = migrating::out::note_left(&mut journal, &home) {
            link_format::aside_failed("note what the move wrote so far", &format!("{err:#}"));
        }
        // One that renamed the original is undone, so that's back at once.
        if plan
            .entries
            .iter()
            .any(|e| matches!(e.step, Step::Beside { .. }))
        {
            match migrating::clear_partial(agent) {
                Ok(_) => {
                    return Err(Report::error(sentence!(
                        "The move of {} to {} stopped, and was undone.",
                        &shown,
                        product()
                    ))
                    .why(link_format::Prose::from(Sentence::adopt(&format!(
                        "{err:#} What it wrote is cleared, the original is back, and {agent} is \
                         under Link as before."
                    ))))
                    .cause(err)
                    .next(carry_on(&journal), "move it again"));
                }
                Err(undone) => {
                    link_format::aside_failed("undo the move", &format!("{undone:#}"));
                }
            }
        }
        return Err(Report::error(sentence!(
            "The move of {} to {} stopped.",
            &shown,
            product()
        ))
        .why(link_format::Prose::from(Sentence::adopt(&format!(
            "{err:#}"
        ))))
        .cause(err)
        .next(carry_on(&journal), "carry on")
        .next(cmd!("lnk agent delete {}", &shown), "clear what it wrote"));
    }
    // None where every step was done before, and only its record is left.
    let written = match out_there {
        Some(written) => written,
        None => written(&adapter, &plan, to, &home)?,
    };
    // Once its copy is whole: the agent under Link has the rest again. One
    // only passing goes from here, and what it leaves is kept aside.
    match through {
        None => set_aside::leaving::over(agent, to).within("putting back what it left")?,
        Some(_) => keep_left(out, &journal, &home)?,
    }
    let mut copied = link_agent::migrated::now();
    let kept = match through {
        // In passing: the install it came from is what's kept.
        Some(from) => match Record::of(agent)?.into_iter().find(|r| r.from == from) {
            Some(was) => {
                copied = was.copied.unwrap_or(copied);
                was.kept
            }
            None => Kept::Install {
                harness: from.to_string(),
                places: Vec::new(),
                services: Vec::new(),
            },
        },
        None => Kept::Agent,
    };
    // Noted before the agent may go, or come back.
    if Settings::path_of(agent).exists() {
        let settings = Settings::load_without_keys(agent)?;
        link_agent::moved::lent::note(&settings, &written).within("noting where it works")?;
    }
    let wrote_home = written.home.clone();
    Record {
        agent: agent.to_string(),
        from: through.unwrap_or("link").to_string(),
        to: to.to_string(),
        kept,
        written: Some(written),
        copied: Some(copied),
        deleted: false,
    }
    .save()
    .within("recording what the migration kept")?;
    // A home this move out wrote is the live install now, whoever's original
    // was there: no later `--clean` takes it for one.
    if through.is_none() {
        let uid = link_service::user_id().unwrap_or_default();
        let programs = migrating::cleaning::programs(&adapter.traces(), &home, &uid);
        Record::release_overwritten(&home, &wrote_home, &programs)?;
    }
    over(out, &journal, &home)
}

/// Keeps what was set aside of the agent of move out `journal`, which only
/// passes through Link and goes from here with its folders, and says where:
/// it ran here meanwhile.
fn keep_left(out: &mut Out, journal: &Journal, home: &std::path::Path) -> anyhow::Result<()> {
    if set_aside::leaving::all_aside(&journal.agent)?.is_none() {
        return Ok(());
    }
    let kept = link_agent::moved::aside_for(&journal.harness)?;
    // Recorded before it's there, so `--clean` names it however this ends.
    Record::aside(journal, &kept, home)?
        .save()
        .within("recording what's put aside")?;
    set_aside::leaving::hand_over(&journal.agent, &journal.harness, &kept)?;
    out.block(Note(sentence!(
        "What {} would run or trust by itself of what the agent left is kept in {} {}.",
        Product::new(name_of(&journal.harness)),
        Path::new(&kept),
        link_format::Value::from(link_agent::moved::kept_for())
    )));
    Ok(())
}

/// Ends move out `journal`, every step of it done and recorded: the agent
/// that only passed through Link goes from here, and then the journal,
/// which until then has a start turn the other install's service off.
fn over(out: &mut Out, journal: &Journal, home: &std::path::Path) -> Result<Done, Report> {
    let (agent, to) = (&journal.agent, &journal.harness);
    let shown = Name::new("agent", agent);
    let through = journal.through.as_deref();
    if through.is_some() && (Settings::path_of(agent).exists() || Settings::half_deleted(agent)?) {
        delete_kept(out, agent)
            .map_err(|report| report.next(carry_on(journal), "delete it, already out as it is"))?;
    }
    // Before the journal goes, so carrying on does it too: the renamed
    // original is its owner's, and no record of it is left to clean.
    if let Some(kept) = original::forgotten(journal)? {
        out.block(Note(sentence!(
            "The original is kept at {}. It's yours: delete it when you like.",
            Path::new(kept.under(home))
        )));
    }
    journal.forget()?;
    for harness in std::iter::once(to.as_str()).chain(through) {
        one_install(out, harness)?;
    }
    let at = native_of(journal)?.0.under(home);
    let product = Product::new(name_of(to));
    let mut done = Done::success(sentence!("{} runs on its own as {}'s.", &shown, product))
        .changed("Its home", Path::new(&at))
        .next(
            cmd!("lnk agent migrate --clean"),
            "remove what it left, naming every file first",
        );
    if through.is_none() {
        done = done.next(
            cmd!("lnk agent start --agent {}", &shown),
            "bring it back under Link, its own install's service turned off",
        );
    }
    Ok(done)
}

/// Why move out `journal`, looked at before a start of its agent, isn't
/// carried on as it was then.
fn started_since(journal: &Journal) -> Report {
    Report::error(sentence!(
        "{} was started as its move to {} was carried on.",
        Name::new("agent", &journal.agent),
        Product::new(name_of(&journal.harness))
    ))
    .next(carry_on(journal), "carry on")
}

/// Why nothing else is done with the agent of move out `journal`, whose
/// copy under Link began to go.
fn only_ends(journal: &Journal) -> Report {
    Report::error(sentence!(
        "{} runs on its own as {}'s, and what's left of it under Link is being deleted.",
        Name::new("agent", &journal.agent),
        Product::new(name_of(&journal.harness))
    ))
    .next(carry_on(journal), "finish it")
}

/// Why a move out planned before another ended isn't begun.
fn migrated_meanwhile(shown: &Name) -> Report {
    Report::error(sentence!("{} was migrated meanwhile.", shown)).next(
        cmd!("lnk agent start --agent {}", shown),
        "bring it back under Link",
    )
}

/// The command that carries on `journal`, to where it was going.
pub(super) fn carry_on(journal: &Journal) -> Command {
    let agent = Name::new("agent", &journal.agent);
    let harness = journal.harness.clone();
    let (from, to) = match (journal.leaving(), &journal.onward) {
        (true, _) => {
            let from = journal.through.as_deref().unwrap_or("link");
            (from.to_string(), harness)
        }
        (false, Some(onward)) => (harness, onward.clone()),
        (false, None) => {
            return cmd!("lnk agent migrate --from {} --agent {}", harness, agent);
        }
    };
    cmd!(
        "lnk agent migrate --from {} --to {} --agent {}",
        from,
        to,
        agent
    )
}

/// The home move out `journal` writes, and the agent's name in it.
fn native_of(journal: &Journal) -> anyhow::Result<(Relative, Option<String>)> {
    journal
        .entries
        .iter()
        .find_map(|e| match &e.step {
            Step::Native { home, profile } => Some((home.clone(), profile.clone())),
            _ => None,
        })
        .within("finding the install it wrote")
}

/// The install a finished move out wrote, its service as the adapter
/// names it.
fn written(
    adapter: &Adapter,
    plan: &Journal,
    to: &str,
    home: &std::path::Path,
) -> anyhow::Result<Written> {
    let (at, profile) = native_of(plan)?;
    let check = adapter.native_check(&at.under(home), profile.as_deref())?;
    let service = check
        .service
        .and_then(|s| Relative::within(home, std::path::Path::new(&s)));
    Ok(Written {
        harness: to.to_string(),
        home: at,
        service,
        wrote: plan
            .entries
            .iter()
            .filter_map(|e| match &e.step {
                Step::Write { to, .. } => Some(to.clone()),
                _ => None,
            })
            .collect(),
    })
}

/// The words of step `step` of a move of `agent` out of Link as `to`.
fn step_words(
    step: &Step,
    agent: &str,
    to: &str,
    harness_home: &std::path::Path,
    home: &std::path::Path,
) -> String {
    let tilde = link_settings::folders::tilde;
    let name = name_of(to);
    match step {
        Step::Switch { .. } => {
            format!("Switching {agent} to {name} under Link first, as lnk agent harness set does.")
        }
        Step::Stop => format!("Stopping {agent} under Link, kept as it is."),
        Step::Beside { from, to } => format!(
            "Renaming the original {} to {}, where it's yours to keep: {name} writes no second \
             install beside it.",
            tilde(&from.under(home)),
            tilde(&to.under(home))
        ),
        Step::Write { from, to } => format!(
            "Writing {} to {} as {name}'s own, each file checked where it lands, its paths naming \
             where it is now.",
            tilde(&from.under(harness_home)),
            tilde(&to.under(home))
        ),
        Step::Native { home: at, .. } => format!(
            "Setting {name} up to run {} on its own, and turning its service on where one runs \
             it.",
            tilde(&at.under(home))
        ),
        other => format!("{other:?}"),
    }
}

/// Whether an install `records` keep the originals of has `at` among its
/// places.
fn came_from(records: &[Record], at: &Relative) -> bool {
    records.iter().any(|record| match &record.kept {
        Kept::Install { places, .. } => places.contains(at),
        _ => false,
    })
}

/// The report for a destination that can't be written.
fn refusal(refused: Refusal, home: &std::path::Path, agent: &str, to: &str) -> Report {
    let product = || Product::new(name_of(to));
    // The original this agent came from, kept there: cleaned, it makes way.
    let its_own = |at: &Relative| Record::of(agent).is_ok_and(|records| came_from(&records, at));
    let clean = || cmd!("lnk agent migrate --clean --agent {}", agent.to_string());
    let clean_why = "set the original it came from aside first";
    match refused {
        Refusal::NoHome => Report::error(sentence!(
            "{} declares no home of its own to write.",
            product()
        )),
        Refusal::Taken(at) if its_own(&at) => Report::error(sentence!(
            "{} is there already: an install is never written over.",
            Path::new(at.under(home))
        ))
        .next(clean(), clean_why),
        Refusal::Taken(at) => Report::error(sentence!(
            "{} is there already: an install is never written over.",
            Path::new(at.under(home))
        ))
        .next(
            cmd!(
                "lnk agent migrate --from link --to {} --agent <name>",
                to.to_string()
            ),
            "name another agent",
        ),
        Refusal::OneAgent(at) => {
            let report = Report::error(sentence!(
                "{} keeps one agent, and it's installed at {}.",
                product(),
                Path::new(at.under(home))
            ));
            match its_own(&at) {
                true => report.next(clean(), clean_why),
                false => report.next(
                    cmd!("lnk agent migrate --from {}", to.to_string()),
                    "bring that one into Link, then clean it",
                ),
            }
        }
    }
}

/// Agent `agent` deleted under Link, its files kept, without turning
/// back on a service its own migration in turned off: that install is
/// another migration's to keep or clean, and so its record stays.
pub(crate) fn delete_kept(out: &mut Out, agent: &str) -> Result<(), Report> {
    // Its settings go last: one half deleted has none, or no service left.
    if Settings::path_of(agent).exists() {
        let mut settings = Settings::load(agent)?;
        if !settings.stopped_services.is_empty() {
            settings.stopped_services.clear();
            settings.save()?;
        }
    }
    out.hand_over();
    let status = link_core::lnk()
        .args(["agent", "delete", agent, "--yes", "--during-migration"])
        .status()
        .within("running lnk agent delete")?;
    if !status.success() {
        return Err(Report::error(sentence!(
            "Couldn't delete {} under Link.",
            Name::new("agent", agent)
        )));
    }
    Ok(())
}

/// Says what of agent `agent`, moved out as harness `harness`'s own, didn't go
/// with it and goes with the agent under Link, before that is asked. Looking
/// that fails keeps nothing from being deleted.
pub(crate) fn stayed(out: &mut Out, agent: &str, harness: &str) {
    let found = || -> anyhow::Result<Vec<String>> {
        let settings = Settings::load_without_keys(agent)?;
        let native = Adapter::find(harness)?.contract()?.native;
        let leave = native.map(|native| native.leave).unwrap_or_default();
        let mut stayed = set_aside::leaving::stays(&settings, harness, &leave)?.home;
        if let Some(aside) = set_aside::leaving::all_aside(agent)? {
            stayed.push(link_settings::folders::tilde(&aside));
        }
        Ok(stayed)
    };
    match found() {
        Ok(stayed) if stayed.is_empty() => {}
        Ok(stayed) => out.block(Note(Sentence::adopt(&format!(
            "What {} would run or trust by itself didn't go with {agent}, and goes for good now: \
             {}.",
            name_of(harness),
            set_aside::leaving::some(&stayed)
        )))),
        Err(err) => link_format::aside_failed("list what stayed as it moved out", &err),
    }
}

/// The record of agent `agent`'s move out of Link, kept here.
pub(crate) fn moved_out(agent: &str) -> anyhow::Result<Option<Record>> {
    Ok(Record::of(agent)?.into_iter().find(Record::is_out))
}

/// Right before agent `agent` runs, its lock held: a move out of it that
/// stopped may have left the harness's own service on, which is turned off,
/// so the agent runs in one place, and the move carried on sets it up again.
pub(crate) fn before_run(out: &mut Out, agent: &str) -> anyhow::Result<()> {
    let Some(mut journal) = Journal::load(agent)?.filter(Journal::leaving) else {
        return Ok(());
    };
    if migrating::out::turn_off(&journal, &link_files::try_home_dir()?)? {
        out.block(Note(sentence!(
            "Turned off {}'s own service: a move of {} there stopped partway.",
            Product::new(name_of(&journal.harness)),
            Name::new("agent", agent)
        )));
    }
    if set_aside::leaving::take_back(agent)? {
        out.block(Note(sentence!(
            "{} has all of its home again, as before its move.",
            Name::new("agent", agent)
        )));
    }
    let was = journal.clone();
    journal.started_since();
    match journal == was {
        true => Ok(()),
        false => journal.save(),
    }
}

/// A start, any way, of an agent that moved out: its own install's
/// service turned off and kept first, so the two never run at once, and
/// its record turned around, that install now what's kept.
pub(crate) fn come_back(out: &mut Out, agent: &str) -> Result<(), Report> {
    let journal = Journal::load(agent)?;
    if journal.is_none() && moved_out(agent)?.is_none() {
        return Ok(());
    }
    unfinished(journal.as_ref())?;
    // Its migration's own switch, which starts it.
    if held::is_part(agent) && journal.is_some() {
        return Ok(before_run(out, agent)?);
    }
    // One that a move to or from a machine starts, that move holds.
    let _moving = match held::is_part(agent) {
        true => None,
        false => hold(agent)?,
    };
    // As it is now that no move of it runs: its delete may have begun.
    unfinished(Journal::load(agent)?.as_ref())?;
    before_run(out, agent)?;
    returning::turn_around(out, agent)
}

/// Refuses to migrate agent `agent` while it's on another machine: the
/// install a migration writes is this one's.
fn is_here(agent: &str) -> Result<(), Report> {
    if Settings::path_of(agent).exists() {
        return Ok(());
    }
    let Some(note) = crate::moved::of_name(agent)? else {
        return Ok(());
    };
    let shown = Name::new("agent", agent);
    Err(Report::error(sentence!(
        "{} runs on {}, and a migration writes its install on this computer.",
        &shown,
        note.place()
    ))
    .exit(Exit::Usage)
    .next(
        cmd!("lnk agent move here --agent {}", &shown),
        "bring it back first",
    ))
}

/// Refuses an agent while its migration, `journal`, may only be carried on:
/// into Link, or out of it once its agent here began to go.
fn unfinished(journal: Option<&Journal>) -> Result<(), Report> {
    match journal {
        Some(journal) if !journal.leaving() => Err(not_in(journal)),
        Some(journal) if journal.going => Err(only_ends(journal)),
        _ => Ok(()),
    }
}

/// Before a move of agent `agent`, here, to another machine does anything:
/// refused where [`leaves`] would refuse it, and what that turns off said.
pub(crate) fn before_move(out: &mut Out, agent: &str) -> Result<(), Report> {
    unfinished(Journal::load(agent)?.as_ref())?;
    if let Some(written) = moved_out(agent)?.and_then(|record| record.written) {
        out.block(Note(sentence!(
            "{} comes back under Link to move: {}'s own install of it here is kept, its service \
             turned off at the switch.",
            Name::new("agent", agent),
            Product::new(name_of(&written.harness))
        )));
    }
    Ok(())
}

/// Agent `agent`, held by the move that pauses it here, is about to leave
/// this machine: its own install outside Link goes off first and is kept, as
/// a start does ([`come_back`]), so it never runs here beside the agent
/// there. A move out of Link that stopped partway is cleared, since nothing
/// here could carry it on.
pub(crate) fn leaves(out: &mut Out, agent: &str) -> Result<(), Report> {
    let journal = Journal::load(agent)?;
    unfinished(journal.as_ref())?;
    if journal.is_some() {
        clear_held(agent)?;
    }
    returning::turn_around(out, agent)
}

/// Agent `agent`'s lock, as a move of it holds it: none where it isn't
/// under Link.
pub(super) fn hold(agent: &str) -> anyhow::Result<Option<MovingLock>> {
    if !Settings::path_of(agent).exists() {
        return Ok(None);
    }
    let settings = Settings::load_without_keys(agent)?;
    settings
        .agent_id()
        .map(|id| moving_lock(id, agent)?.keep_asleep())
        .transpose()
}

/// Agent `agent`'s move out of Link that stopped partway, cleared before it's
/// deleted, the agent under Link as it was: none when there's no such move.
/// What it wrote goes, but a home someone worked in since, which is put
/// aside. One whose agent under Link began to go is ended instead.
pub(crate) fn clear(out: &mut Out, agent: &str) -> Result<Option<Done>, Report> {
    if !Journal::load(agent)?.is_some_and(|journal| journal.leaving()) {
        return Ok(None);
    }
    let _moving = hold(agent)?;
    if let Some(journal) = Journal::load(agent)?.filter(|journal| journal.going) {
        return over(out, &journal, &link_files::try_home_dir()?).map(Some);
    }
    if !clear_held(agent)? {
        return Ok(None);
    }
    Ok(Some(Done::success(sentence!(
        "Cleared the move of {} out of Link, stopped partway: it's under Link as before.",
        Name::new("agent", agent)
    ))))
}

/// What [`clear`] clears, the agent held: whether there was any.
fn clear_held(agent: &str) -> anyhow::Result<bool> {
    if !migrating::clear_partial(agent)? {
        return Ok(false);
    }
    // One that passed through Link is one brought in now.
    for mut record in Record::of(agent)? {
        if record.kept != Kept::Agent && record.written.take().is_some() {
            record.to = "link".into();
            record.save().within("recording that it stays under Link")?;
        }
    }
    Ok(true)
}

/// Refuses agent `agent` while its migration into Link isn't finished: a
/// copy not checked yet isn't run.
pub(crate) fn check_in(agent: &str) -> Result<(), Report> {
    match Journal::load(agent)? {
        Some(journal) if !journal.leaving() => Err(not_in(&journal)),
        _ => Ok(()),
    }
}

/// The report for the agent of `journal`, whose migration into Link isn't
/// finished.
pub(super) fn not_in(journal: &Journal) -> Report {
    let shown = Name::new("agent", &journal.agent);
    Report::error(sentence!(
        "The migration of {} into Link isn't finished.",
        &shown
    ))
    .next(carry_on(journal), "carry it on")
    .next(cmd!("lnk agent delete {}", &shown), "clear what it did")
}

/// Link's own copy of harness `harness`, removed once no agent here runs
/// it but those kept after moving out, so a harness is installed once.
fn one_install(out: &mut Out, harness: &str) -> Result<(), Report> {
    let mut kept = Vec::new();
    for record in Record::all()? {
        if record.kept == Kept::Agent {
            kept.push(record.agent);
        }
    }
    for name in settings::names()? {
        if kept.contains(&name) {
            continue;
        }
        if Settings::load_without_keys(&name).is_ok_and(|s| s.harness() == harness) {
            return Ok(());
        }
    }
    let id = format!("{harness}{PROGRAMS}");
    let Some(programs) = link_files::layout::Hidden::ALL
        .iter()
        .find(|l| l.id() == id)
    else {
        return Ok(());
    };
    let path = programs.try_path()?;
    if path.symlink_metadata().is_err() {
        return Ok(());
    }
    remove_published(&path).within(format!("removing {}", path.display()))?;
    out.block(Note(sentence!(
        "Removed Link's own copy of {} at {}: no agent here runs it.",
        Product::new(name_of(harness)),
        Path::new(&path)
    )));
    Ok(())
}

/// A published payload removed whole: its folders, read-only to every
/// run, made writable to its owner first.
fn remove_published(path: &std::path::Path) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let mut left = vec![path.to_path_buf()];
    while let Some(at) = left.pop() {
        let meta = at.symlink_metadata()?;
        if meta.is_dir() {
            let mut mode = meta.permissions();
            mode.set_mode(mode.mode() | 0o700);
            std::fs::set_permissions(&at, mode)?;
            for entry in std::fs::read_dir(&at)? {
                left.push(entry?.path());
            }
        }
    }
    std::fs::remove_dir_all(path)
}

/// The ending of a harness's programs' location in Link's layout
/// (`hermes-programs`, `exec/harnesses/hermes`).
const PROGRAMS: &str = "-programs";
