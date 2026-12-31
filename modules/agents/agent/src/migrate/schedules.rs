//! The schedules a migration left behind for want of a yes, offered again
//! by the command that says it will.

use link_agent::adapter::Adapter;
use link_agent::migrated::Record;
use link_agent::migrating::cleaning::brought_by;
use link_agent::migrating::{self, Agent};
use link_agent::settings::Settings;
use link_format::{Note, Out, Report, Value, cmd, prose, sentence};
use link_harness_contract::asp::schedules::Schedules;

/// What brings the schedules a migration from `harness` left behind.
pub(super) fn later(harness: &str) -> (link_format::Command, &'static str) {
    (
        cmd!("lnk agent migrate --from {}", harness),
        "once it's under Link, in a terminal without --yes",
    )
}

/// The schedules of native agent `from` that agent `agent`, under Link,
/// doesn't have, read from its own copy: its harness, where it is, and each.
fn waiting(
    adapter: &Adapter,
    from: &Agent,
    agent: &str,
) -> anyhow::Result<Option<(std::path::PathBuf, Schedules)>> {
    let exports = adapter
        .contract()?
        .state
        .export
        .contains(&link_harness_contract::asp::Kind::Schedules);
    let Some(place) = from.home().filter(|_| exports) else {
        return Ok(None);
    };
    let settings = Settings::load_without_keys(agent)?;
    let root = place.lands.under(&settings.box_of(&adapter.name));
    if !root.is_dir() {
        return Ok(None);
    }
    let schedules = adapter.native_schedules(&root, from.native.as_deref())?;
    let known = link_agent::schedules::known(&settings)?;
    let left = schedules.source_revision.is_some()
        && !link_agent::schedules::offered(&known, &schedules.carried)?.is_empty();
    Ok(left.then_some((root, schedules)))
}

/// Says, before the original `record` keeps goes, which schedules of its
/// agent were never brought in, and what still brings them.
pub(super) fn say_left(
    out: &mut Out,
    record: &Record,
    harness: &str,
    home: &std::path::Path,
) -> anyhow::Result<()> {
    let adapter = Adapter::find_or_add(harness)?;
    let Some(found) = migrating::find_of(&adapter, home)? else {
        return Ok(());
    };
    for from in found.agents.iter().filter(|a| brought_by(record, a)) {
        let Some((_, schedules)) = waiting(&adapter, from, &record.agent)? else {
            continue;
        };
        let known = link_agent::schedules::known(&Settings::load_without_keys(&record.agent)?)?;
        let names = link_agent::schedules::offered(&known, &schedules.carried)?;
        let names = names.into_iter().map(|s| Value::from(s.name)).collect();
        out.block(
            Report::warning(sentence!(
                "Never brought in: the schedules {}.",
                Value::List(names)
            ))
            .why(prose!(
                "Cleaning removes the original they're offered from: bring them first. After, they stay in the agent's copy under Link."
            ))
            .next(
                cmd!("lnk agent migrate --from {}", harness),
                "before cleaning, in a terminal without --yes",
            )
            .next(
                cmd!("lnk agent harness set link --agent {}", record.agent.as_str()),
                "offers them from the copy, in a terminal without --yes",
            ),
        );
    }
    Ok(())
}

/// Offers agent `agent`, under Link already, the schedules of native agent
/// `from` it was migrated without: each it doesn't have yet, on its owner's
/// yes alone. Whether any came.
pub(super) fn offer_left(
    out: &mut Out,
    adapter: &Adapter,
    from: &Agent,
    agent: &str,
    yes: bool,
) -> Result<bool, Report> {
    let harness = adapter.name.as_str();
    let Some((root, schedules)) = waiting(adapter, from, agent)? else {
        return Ok(false);
    };
    let settings = Settings::load_without_keys(agent)?;
    let known = link_agent::schedules::known(&settings)?;
    if !crate::switching::confirm_schedules(out, agent, &known, &schedules, yes, later(harness))? {
        return Ok(false);
    }
    if link_agent::service::foreground_running(agent) {
        return Err(Report::error(sentence!(
            "{} runs in a terminal.",
            link_format::Name::new("agent", agent)
        ))
        .why(link_format::prose!("Stop it there first."))
        .exit(link_format::Exit::Usage));
    }
    // Held, so no move or restore copies its settings meanwhile.
    let _held = crate::launching::holding::to_restart(&settings)?;
    // Brought in with its runner stopped, then back as it was.
    let running = link_agent::losses::serves(agent);
    link_agent::service::stop(agent)?;
    let came = link_agent::schedules::import(
        &settings,
        harness,
        &root,
        from.native.as_deref(),
        &schedules,
    );
    if running {
        crate::moving::backups::start_again(out, &settings);
    }
    came?;
    out.block(Note(sentence!(
        "Its scheduler tool is on, so Link runs its schedules."
    )));
    Ok(true)
}
