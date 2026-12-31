//! `lnk agent create`: where the agent is made, by what was asked.

use link_agent::cli::{self, Starting};
use link_format::{Done, Exit, Name, Out, Report, cmd, prose, sentence};

use super::{new, new_on};

pub(crate) async fn create(
    out: &mut Out,
    args: &cli::AgentCreateArgs,
    fields: &link_spec::FieldFlags,
) -> Result<Done, Report> {
    // The harness is the spec's field, `--harness <name>` its
    // shorthand for `--harness.name`.
    let harness = fields
        .get(&["harness", "name"])
        .and_then(toml::Value::as_str)
        .map(str::to_string);
    if let Some(harness) = &harness {
        link_agent::checks::harness(harness).map_err(|why| {
            Report::error(link_format::Sentence::adopt(&why.to_string())).exit(Exit::Usage)
        })?;
    }
    let starting = Starting::create(args, fields);
    // Made on this box by another computer, its model key handed.
    if args.key_on_stdin {
        crate::model::answered::hand_created(
            starting.given(&["model", "default"]).as_deref(),
            starting.given(&["model", "service"]).as_deref(),
        )?;
    }
    let name = &args.name;
    let harness = harness.as_deref();
    let slots = cli::slots(&args.on, &args.cloud, &args.zone, args.here, &args.place);
    let target = crate::slots::target(&slots)?;
    if let Some(link_workplace::Target::Cloud { cloud, zone }) = &target {
        if zone.is_some() {
            return Err(Report::error(sentence!(
                "A cloud that hosts agents has no zones to choose."
            ))
            .exit(Exit::Usage));
        }
        if let Some(archive) = &args.archive {
            return super::new_hosted_from_archive(
                out, cloud, name, archive, harness, &starting, args.yes,
            )
            .await;
        }
        let from = args.from.as_deref();
        // A cloud that doesn't host agents gets a box of its own,
        // which the agent made here moves to.
        if let Some(from) = from.filter(|_| !super::hosts_agents(cloud)) {
            let to = link_workplace::Target::Cloud {
                cloud: cloud.clone(),
                zone: None,
            };
            return super::new_from_then_moved(out, name, from, harness, &starting, &to, args.yes)
                .await;
        }
        return super::new_hosted(out, cloud, name, from, harness, &starting, args.yes);
    }
    // An archive is, here, imported.
    if let Some(archive) = &args.archive {
        return Err(Report::error(sentence!(
            "Only a cloud that hosts agents makes an agent from an archive."
        ))
        .why(prose!("Here, import the archive, then start it."))
        .exit(Exit::Usage)
        .next(
            cmd!("lnk archive import {}", link_format::Path::new(archive)),
            "bring an agent in from its archive",
        ));
    }
    let on = match &target {
        Some(link_workplace::Target::On(machine)) => Some(machine.as_str()),
        _ => None,
    };
    // An agent to start from is its archive from Local Link's
    // release, imported here, then moved where `--on` says.
    if let Some(from) = &args.from {
        if let Some(on) = on {
            let to = link_workplace::Target::On(on.to_string());
            return super::new_from_then_moved(out, name, from, harness, &starting, &to, args.yes)
                .await;
        }
        return super::new_from(out, name, from, harness.map(str::to_string), &starting).await;
    }
    if let Some(guest) = crate::machine::create(name, on, &starting)? {
        return super::new_in_guest(out, &guest, name, harness, &starting, args.yes);
    }
    match on {
        Some(on) => new_on(out, on, name, harness, &starting, args.yes),
        None => new(out, name, harness.map(str::to_string), &starting).await,
    }
}

/// What makes agent `named` with a model: `typed` where that's its
/// create, whole but for how it chose one, which the model's own ID
/// names, and what only the computer making it on a box gives.
pub(crate) fn with_a_model(typed: &link_format::Command, named: &str) -> link_format::Command {
    let create = match typed.text().starts_with("lnk agent create ") {
        true => typed.without(&[
            ("--model.default", true),
            ("--model.service", true),
            ("--model.maker", true),
            ("--key-on-stdin", false),
            ("--machine", true),
        ]),
        false => cmd!("lnk agent create {}", Name::new("agent", named)),
    };
    create.and("--model.default <model>")
}
