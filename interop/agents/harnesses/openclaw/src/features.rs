//! The features OpenClaw honors ([`link_harness_contract::harness::features`]): its persona,
//! skills, schedules and messages it sends first from the agent's spec
//! ([`crate::identity`]), the rest its own way. Its own scheduler is off,
//! since its results would reach no chat: Link's scheduler fires into it.

use link_harness_contract::harness::features::{Feature, Honor, Honors};

/// What its contract says it honors.
pub fn honors() -> Honors {
    use Feature::*;
    [
        Persona,
        Skills,
        Commands,
        ModelFallback,
        Images,
        Attachments,
        Groups,
        Streaming,
        Subagents,
        Schedules,
        Proactive,
        Shell,
        FileRead,
        FileEdit,
    ]
    .into_iter()
    .map(|feature| match feature {
        // Its schedules are Link's scheduler's, fired into it as a
        // prompt from them.
        Persona | Skills | Schedules | Proactive => (feature, Honor::Spec),
        _ => (feature, Honor::Native),
    })
    .collect()
}

#[cfg(test)]
mod tests {
    use link_harness_contract::agent_spec::{Known, parse, resolve};
    use link_harness_contract::harness::Contract;

    /// Start Me, the agent a first `lnk agent start` makes, switches to
    /// OpenClaw as the README says (`lnk agent harness set openclaw`):
    /// its spec turns on nothing OpenClaw doesn't honor.
    #[test]
    fn start_me_turns_on_nothing_openclaw_does_not_honor() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../../agents/readymade/start-me/Safe/Agents/start-me/agent.toml");
        let mut file: toml::Table =
            toml::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        let mut behavior = match file.remove("behavior") {
            Some(toml::Value::Table(behavior)) => behavior,
            _ => toml::Table::new(),
        };
        behavior.insert("schema".into(), 1.into());
        let spec = parse(&toml::to_string(&behavior).unwrap()).unwrap();
        let known = Known {
            name: "start-me".into(),
        };
        let resolved = resolve(Some(&spec), &[], &known).unwrap();
        let mut openclaw = Contract::new(true);
        openclaw.features = Some(super::honors());
        let refused = openclaw.refused(&resolved);
        assert!(
            refused.is_empty(),
            "OpenClaw refuses Start Me's {refused:?}"
        );
    }
}
