//! `lnk agent migrate --to <harness>`: an agent under Link written out as
//! the harness's own install, after switching to it under Link when it
//! runs another, then the agent under Link stopped and kept. Between two
//! installs the agent comes in only in passing, and goes once it's out.

use super::{Kept, Record, name_of};
use link_agent::adapter::Adapter;
use link_agent::journal::{Journal, Step};
use link_agent::migrated::Written;
use link_agent::migrating::{self, out::Refusal};
use link_agent::settings::{self, Settings};
use link_files::Relative;
use link_format::{
    Done, Exit, Name, Note, Out, Path, Product, Question, Report, Sentence, WithinExt, cmd,
    sentence,
};

/// What a move of agent `agent` out of Link as `to` does, said before it
/// starts: the plan its stage between two installs shows with the stage
/// in, before the one question of the whole move. Nothing is done.
pub(crate) fn preview(out: &mut Out, agent: &str, to: &str, switch: bool) -> Result<(), Report> {
    planned(out, agent, to, switch, true, true).map(|_| ())
}

/// The plan of a move of agent `agent` out of Link as `to`, switched to
/// it first when `switch`: its journal, whether it resumes one, and each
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
) -> Result<(Journal, bool, Vec<String>), Report> {
    let home = link_files::try_home_dir()?;
    let uid = link_service::user_id().unwrap_or_default();
    let shown = Name::new("agent", agent);
    let product = || Product::new(name_of(to));
    let adapter = Adapter::find_or_add(to)?;
    if adapter.contract()?.native.is_none() {
        return Err(Report::error(sentence!(
            "{} doesn't write an install of its own outside Link.",
            product()
        ))
        .exit(Exit::Usage));
    }
    let mut notes = Vec::new();
    let begun = Journal::load(agent)?.filter(|j| j.leaving() || !ahead);
    let (journal, resumed) = match begun {
        Some(journal) if journal.leaving() => (journal, true),
        Some(_) => {
            return Err(Report::error(sentence!(
                "The migration of {} into Link isn't finished.",
                &shown
            ))
            .next(cmd!("lnk agent migrate"), "carry it on first"));
        }
        None => {
            let dest = migrating::out::destination(&adapter.traces(), &home, &uid, agent)
                .map_err(|refused| refusal(refused, &home, to))?;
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
                    link_format::Command::typed(start.split_whitespace().map(str::to_string))
                ));
            }
            (Journal::plan(agent, to, steps), false)
        }
    };
    // Not under Link yet, passing between two installs: as it will be.
    let settings = Settings::load_without_keys(agent).unwrap_or_else(|_| Settings::new(agent));
    let harness_home = settings.box_of(to);
    if resumed {
        let done = journal.entries.iter().filter(|e| e.done).count();
        notes.push(sentence!(
            "Its move to {} stopped partway ({} of {} steps done): carrying on.",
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
        for limit in limits(agent, to, &settings) {
            out.block(Note(Sentence::adopt(&limit)));
        }
    }
    Ok((journal, resumed, words))
}

/// Agent `agent` written out as an install of `to`, switched to it first
/// when `switch`. Passing from an install of `through`, the agent under
/// Link goes once it's out, and its record names that install as kept;
/// its plan was said, and the whole move answered, with the stage in.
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
    let adapter = Adapter::find_or_add(to)?;
    let (mut journal, resumed, words) = planned(out, agent, to, switch, through.is_none(), false)?;
    if !resumed
        && through.is_none()
        && !out.ask(Question::confirm(sentence!("Go ahead?"), false).yes(yes))?
    {
        out.block(Note(sentence!("Nothing changed.")));
        return Ok(Done::shown());
    }
    let plan = journal.clone();
    let mut said = journal.entries.iter().filter(|e| e.done).count();
    let ran = journal.run(|step| {
        migrating::run(step, &plan, &home)?;
        out.block(Note(Sentence::adopt(&format!("Done: {}", words[said]))));
        said += 1;
        Ok(())
    });
    if let Err(err) = ran {
        return Err(Report::error(sentence!(
            "The move of {} to {} stopped.",
            &shown,
            product()
        ))
        .why(link_format::Prose::from(Sentence::adopt(&format!(
            "{err:#}"
        ))))
        .cause(err)
        .next(
            cmd!(
                "lnk agent migrate --to {} --agent {}",
                to.to_string(),
                &shown
            ),
            "carry on",
        )
        .next(cmd!("lnk agent delete {}", &shown), "clear what it wrote"));
    }
    let written = written(&adapter, &plan, to, &home)?;
    let at = written.home.under(&home);
    let kept = match through {
        // In passing: the agent under Link goes, and the install it came
        // from is what's kept.
        Some(from) => {
            let was = Record::of(agent)?.into_iter().find(|r| r.from == from);
            delete_kept(out, agent)?;
            match was {
                Some(Record { kept, .. }) => kept,
                None => Kept::Install {
                    harness: from.to_string(),
                    places: Vec::new(),
                    services: Vec::new(),
                },
            }
        }
        None => Kept::Agent,
    };
    Record {
        agent: agent.to_string(),
        from: through.unwrap_or("link").to_string(),
        to: to.to_string(),
        kept,
        written: Some(written),
    }
    .save()
    .within("recording what the migration kept")?;
    for harness in std::iter::once(to).chain(through) {
        one_install(out, harness)?;
    }
    let mut done = Done::success(sentence!("{} runs on its own as {}'s.", &shown, product()))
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

/// The install a finished move out wrote, its service as the adapter
/// names it.
fn written(
    adapter: &Adapter,
    plan: &Journal,
    to: &str,
    home: &std::path::Path,
) -> anyhow::Result<Written> {
    let (at, profile) = plan
        .entries
        .iter()
        .find_map(|e| match &e.step {
            Step::Native { home, profile } => Some((home.clone(), profile.clone())),
            _ => None,
        })
        .within("finding the install it wrote")?;
    let check = adapter.native_check(&at.under(home), profile.as_deref())?;
    let service = check
        .service
        .and_then(|s| Relative::within(home, std::path::Path::new(&s)));
    Ok(Written {
        harness: to.to_string(),
        home: at,
        service,
    })
}

/// What a move of `agent` out of Link as `to` can't take, a line each.
fn limits(agent: &str, to: &str, settings: &Settings) -> Vec<String> {
    let name = name_of(to);
    let files = link_settings::folders::tilde(&settings.files());
    let mut lines = vec![
        format!(
            "{name}'s own install runs outside Link's sandbox and reaches your whole computer. \
             The agent's model key is written in its settings, as {name} reads it."
        ),
        format!(
            "Left with {agent} under Link: its bots, its schedules, and secrets other than its \
             model key. {name}'s own settings connect its bots again."
        ),
        format!("{agent}'s files stay in {files}, where {name} keeps working in them."),
    ];
    if to == "openclaw" || to == "deepseek" {
        lines.push(format!(
            "{name} takes no conversations from elsewhere: those it didn't hold itself stay \
             with {agent} under Link."
        ));
    }
    if to == "openclaw" {
        lines.push("OpenClaw doesn't take tool server definitions from another harness.".into());
    }
    if to == "deepseek" {
        lines.push(
            "DeepSeek has no memory of its own: the agent's memory stays in its files.".into(),
        );
        lines.push(format!(
            "DeepSeek takes tool servers only from Link, with each session: {agent}'s stay with \
             it under Link."
        ));
    }
    lines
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

/// The report for a destination that can't be written.
fn refusal(refused: Refusal, home: &std::path::Path, to: &str) -> Report {
    let product = || Product::new(name_of(to));
    match refused {
        Refusal::NoHome => Report::error(sentence!(
            "{} declares no home of its own to write.",
            product()
        )),
        Refusal::Taken(at) => Report::error(sentence!(
            "{} is there already: an install is never written over.",
            Path::new(at.under(home))
        ))
        .next(
            cmd!("lnk agent migrate --to <harness> --agent <name>"),
            "name another agent",
        ),
        Refusal::OneAgent(at) => Report::error(sentence!(
            "{} keeps one agent, and it's installed at {}.",
            product(),
            Path::new(at.under(home))
        )),
    }
}

/// Agent `agent` deleted under Link, its files kept, without turning
/// back on a service its own migration in turned off: that install is
/// another migration's to keep or clean.
pub(crate) fn delete_kept(out: &mut Out, agent: &str) -> Result<(), Report> {
    let mut settings = Settings::load(agent)?;
    if !settings.stopped_services.is_empty() {
        settings.stopped_services.clear();
        settings.save()?;
    }
    out.hand_over();
    let status = link_core::lnk()
        .args(["agent", "delete", agent, "--yes"])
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

/// `lnk agent start` of an agent that moved out: its own install's
/// service turned off and kept first, so the two never run at once, and
/// its record turned around, that install now what's kept.
pub(crate) fn come_back(out: &mut Out, agent: &str) -> Result<(), Report> {
    let Some((record, written)) = Record::of(agent)?.into_iter().find_map(|r| match &r {
        Record {
            kept: Kept::Agent,
            written: Some(written),
            ..
        } => Some((r.clone(), written.clone())),
        _ => None,
    }) else {
        return Ok(());
    };
    record.forget()?;
    let home = link_files::try_home_dir()?;
    let mut services = Vec::new();
    if let Some(service) = &written.service {
        let journal = Journal::plan(agent, &written.harness, Vec::new());
        // Its settings keep it, so deleting the agent turns it back on.
        migrating::run(
            &Step::Service {
                at: service.clone(),
            },
            &journal,
            &home,
        )?;
        services.push(service.clone());
    }
    out.block(Note(sentence!(
        "{} comes back under Link: {} at {} is kept, with its service off.",
        Name::new("agent", agent),
        Product::new(name_of(&written.harness)),
        Path::new(written.home.under(&home))
    )));
    Record {
        agent: agent.to_string(),
        from: written.harness.clone(),
        to: "link".into(),
        kept: Kept::Install {
            harness: written.harness,
            places: vec![written.home],
            services,
        },
        written: None,
    }
    .save()
    .within("recording what coming back kept")?;
    Ok(())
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
