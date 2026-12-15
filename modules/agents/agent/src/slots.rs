//! Where a command's slots send work (`link_workplace`), a wrong one
//! refused with the slot it belongs in.

use link_format::{Exit, Foreign, Name, Report, cmd, sentence};
use link_workplace::{Known, Refusal, Slots, Target};

use crate::moving::machines::{boxes, clouds};

/// A refusal as a usage report.
pub(crate) fn refused(refusal: Refusal) -> Report {
    Report::error(sentence!("{}.", Foreign::new(&refusal.to_string()))).exit(Exit::Usage)
}

/// `--zone`, refused: an agent goes to a machine or a cloud account, never
/// a zone of one.
pub(crate) fn no_zone(slots: &Slots) -> Result<(), Report> {
    if slots.zone.is_some() {
        return Err(Report::error(sentence!(
            "Agents don't choose a zone: give --cloud <cloud> alone."
        ))
        .exit(Exit::Usage));
    }
    Ok(())
}

/// The target `slots` name, if they name one. The place positional is a
/// box of yours where it names one and no cloud account, and a name both
/// are is refused. A name that is a cloud account and no box of yours
/// isn't one for `--on`, and a box and no account isn't one for
/// `--cloud`.
pub(crate) fn target(slots: &Slots) -> Result<Option<Target>, Report> {
    no_zone(slots)?;
    let target = slots.target().map_err(refused)?;
    if !matches!(target, Some(Target::On(_) | Target::Cloud { .. })) {
        return Ok(target);
    }
    let machines: Vec<String> = boxes(true)
        .unwrap_or_default()
        .into_iter()
        .map(|b| b.name)
        .collect();
    let clouds = clouds().unwrap_or_default();
    slots
        .resolve(&Known {
            machines: &machines,
            clouds: &clouds,
            ..Known::default()
        })
        .map_err(refused)
}

/// `lnk agent move <name> --on <box>` with no `--agent`: the place
/// positional is where to, so a name there beside another place is the
/// agent meant, refused saying `--agent <name>` and the whole command.
pub(crate) fn place_beside_another(slots: &Slots, named: Option<&str>) -> Result<(), Report> {
    let (None, Some(place)) = (named, &slots.place) else {
        return Ok(());
    };
    let elsewhere = Slots {
        place: None,
        ..slots.clone()
    };
    let Ok(Some(to)) = elsewhere.target() else {
        return Ok(());
    };
    let agent = Name::new("agent", place);
    let whole = match &to {
        Target::On(machine) => cmd!(
            "lnk agent move --agent {} --on {}",
            &agent,
            Name::new("box", machine)
        ),
        Target::Cloud { cloud, .. } => cmd!(
            "lnk agent move --agent {} --cloud {}",
            &agent,
            Name::new("cloud", cloud)
        ),
        Target::Here => cmd!("lnk agent move --agent {} --here", &agent),
    };
    Err(Report::error(sentence!(
        "{} and {} both say where: the agent to move is {}.",
        &agent,
        Foreign::new(&to.to_string()),
        cmd!("--agent {}", &agent)
    ))
    .next(whole, "move it")
    .exit(Exit::Usage))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The place positional beside `--on`, with no agent named, says the
    /// agent is `--agent <name>`, giving the command whole.
    #[test]
    fn a_name_beside_on_is_the_agent_said_with_its_flag() {
        let slots = Slots {
            place: Some("fitness-coach".into()),
            on: Some("fc-box".into()),
            ..Slots::default()
        };
        let refused = place_beside_another(&slots, None).unwrap_err();
        let said = refused.headline.to_string();
        assert!(said.contains("--agent fitness-coach"), "{said}");
        assert!(said.contains("--on fc-box"), "{said}");
        // An agent named already: the generic refusal is the slots'.
        assert!(place_beside_another(&slots, Some("main")).is_ok());
        // A place alone is where to.
        let alone = Slots {
            place: Some("aws".into()),
            ..Slots::default()
        };
        assert!(place_beside_another(&alone, None).is_ok());
    }
}
