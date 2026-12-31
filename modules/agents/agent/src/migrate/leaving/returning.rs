//! An agent that moved out, back under Link: its own install outside, and
//! what runs it there, turned off first.

use super::super::take_step;
use super::*;

/// Agent `agent`, moved out and held: its own install's service off, and
/// its record turned around. Nothing when it didn't move out.
pub(super) fn turn_around(out: &mut Out, agent: &str) -> Result<(), Report> {
    let Some((record, written)) = Record::of(agent)?
        .into_iter()
        .filter(Record::is_out)
        .find_map(|r| r.written.clone().map(|written| (r, written)))
    else {
        return Ok(());
    };
    let home = link_files::try_home_dir()?;
    let mut services = Vec::new();
    // One a start cut off after this turned off already is kept, off.
    let mut there = false;
    let mut running = Vec::new();
    let (own, shared) = services_now(&written, &home)?;
    for service in own.iter().chain(&shared) {
        if service.under(&home).exists() || migrating::stopped_service(service)?.exists() {
            running.push(service);
            there = true;
        }
    }
    if let Some(service) = shared.iter().find(|s| s.under(&home).exists()) {
        out.block(Note(sentence!(
            "{}'s own service runs {} too, so it's turned off, and the agents left in it stop until {} is deleted here: {}.",
            Product::new(name_of(&written.harness)),
            Name::new("agent", agent),
            Name::new("agent", agent),
            Path::new(service.under(&home))
        )));
    }
    if !there {
        by_hand(out, agent, &written, &home)?;
    }
    for service in running {
        let journal = Journal::plan(agent, &written.harness, Vec::new());
        // Its settings keep it, so deleting the agent turns it back on.
        take_step(
            out,
            &Step::Service {
                at: service.clone(),
            },
            &journal,
            &home,
        )?;
        services.push(service.clone());
    }
    let (shown, product) = (
        Name::new("agent", agent),
        Product::new(name_of(&written.harness)),
    );
    let at = Path::new(written.home.under(&home));
    out.block(Note(match there {
        true => sentence!(
            "{} comes back under Link: {} at {} is kept, with its service off.",
            shown,
            product,
            at
        ),
        false => sentence!(
            "{} comes back under Link: {} at {} is kept. Leave it stopped while {} is here.",
            &shown,
            product,
            at,
            &shown
        ),
    }));
    Record {
        agent: agent.to_string(),
        from: written.harness.clone(),
        to: "link".into(),
        kept: Kept::Install {
            harness: written.harness,
            places: written.wrote,
            services,
        },
        written: None,
        copied: record.copied,
        deleted: false,
    }
    .beside_others()?
    .save()
    .within("recording what coming back kept")?;
    // Last: until its other install is off, that install is why it can't start,
    // and a start stopped midway does it again.
    record.forget()?;
    Ok(())
}

/// Asks that agent `agent`'s own install outside Link, `written`, is stopped,
/// where no service of it is there to turn off: one started by hand is only
/// its person's to stop, and would answer beside the agent here.
fn by_hand(
    out: &mut Out,
    agent: &str,
    written: &Written,
    home: &std::path::Path,
) -> Result<(), Report> {
    let shown = Name::new("agent", agent);
    let product = || Product::new(name_of(&written.harness));
    let why = || {
        prose!(
            "{} at {} has no service that Link can turn off. If you started it by hand, stop it first: {} would answer in two places.",
            product(),
            Path::new(written.home.under(home)),
            &shown
        )
    };
    let stopped = Question::confirm(sentence!("Is {} stopped?", product()), false)
        .why(why())
        .yes(YES.load(std::sync::atomic::Ordering::Relaxed));
    match out.ask(stopped)? {
        true => Ok(()),
        false => Err(Report::refusal(
            link_format::Refuser::Person,
            sentence!(
                "{} isn't started under Link while {} runs.",
                &shown,
                product()
            ),
        )
        .why(why())
        .next(
            cmd!("lnk agent start --agent {}", &shown),
            "start it once that one is stopped",
        )),
    }
}

/// The services install `written` runs from, in home folder `home`: its own,
/// as its harness says now, since its record keeps what it said then, else
/// as recorded; and, of a profile, its install's that run it too.
fn services_now(
    written: &Written,
    home: &std::path::Path,
) -> anyhow::Result<(Vec<Relative>, Vec<Relative>)> {
    let adapter = Adapter::find_or_add(&written.harness)?;
    let at = written.home.under(home);
    let uid = link_service::user_id().unwrap_or_default();
    // The profile its home is, where the harness keeps each in a home.
    let profile = at.file_name().and_then(|n| n.to_str()).filter(|name| {
        let mut traces = adapter.traces().into_iter();
        traces.any(|t| {
            t.kind == link_harness_contract::harness::traces::Kind::Profile
                && t.of(home, &uid, Some(name)) == at
        })
    });
    let now = adapter.native_check(&at, profile)?.service;
    let now = now.and_then(|s| Relative::within(home, std::path::Path::new(&s)));
    let own: Vec<Relative> = (now.or_else(|| written.service.clone()))
        .into_iter()
        .collect();
    let mut shared = Vec::new();
    if profile.is_some()
        && let Some(found) = migrating::find_of(&adapter, home)?
        && let Some(it) = (found.agents.iter())
            .find(|agent| agent.home().is_some_and(|place| place.at == written.home))
    {
        shared = it.services.clone();
        shared.retain(|service| found.own().services.contains(service));
    }
    Ok((own, shared))
}
