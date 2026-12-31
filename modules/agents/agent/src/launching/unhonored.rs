//! A start warned about the features an agent's spec turns on that its
//! harness doesn't honor: every one named at once, each with the command
//! that turns it off, never a file to edit. Each is something the agent
//! would do and can't there, so it starts without them.

use std::collections::BTreeSet;
use std::sync::{Mutex, PoisonError};

use link_format::{Command, Name, Report, Value, cmd, prose, sentence};
use link_harness_contract::harness::features::Feature;

/// What this command was already agreed to start without.
static AGREED: Mutex<BTreeSet<Feature>> = Mutex::new(BTreeSet::new());

/// `features` were said, and agreed to, as a switch's cost.
pub(crate) fn agreed(features: impl IntoIterator<Item = Feature>) {
    let mut said = AGREED.lock().unwrap_or_else(PoisonError::into_inner);
    said.extend(features);
}

/// The warning at agent `agent`'s start on harness `harness`, whose spec
/// `resolved` turns on `features`, none of which `harness` honors: a
/// tool's switch (`[tool.code] enabled`) is turned off by `lnk agent tool
/// remove`, every other key by one start with its field flags.
pub(super) fn warning(
    agent: &Name,
    harness: &Name,
    resolved: &link_agent_spec::Resolved,
    features: &BTreeSet<Feature>,
) -> Option<Report> {
    let said = AGREED.lock().unwrap_or_else(PoisonError::into_inner);
    let features: BTreeSet<Feature> = features.difference(&said).copied().collect();
    if features.is_empty() {
        return None;
    }
    let (tools, flags) = turning_off(resolved, &features);
    let mut report = Report::warning(sentence!(
        "Its spec turns on {}, which {} doesn't honor.",
        Value::List(
            features
                .iter()
                .map(|feature| Value::from(feature.id().to_string()))
                .collect()
        ),
        harness
    ))
    .why(prose!(
        "It starts without them. Turn them off with the commands below, or run a harness \
         that honors them."
    ));
    for tool in tools {
        report = report.next(
            cmd!("lnk agent tool remove {} --agent {}", tool, agent),
            "take the tool away",
        );
    }
    if !flags.is_empty() {
        report = report.next(start_with(agent, &flags), "turn the rest off");
    }
    Some(report.next(cmd!("lnk agent spec show {}", agent), "see the spec"))
}

/// What turns `features` off in `resolved`: the tools to remove, by name,
/// and every other key's flag with the word it takes, each once.
fn turning_off(
    resolved: &link_agent_spec::Resolved,
    features: &BTreeSet<Feature>,
) -> (BTreeSet<String>, Vec<(String, &'static str)>) {
    let mut tools = BTreeSet::new();
    let mut flags: Vec<(String, &'static str)> = Vec::new();
    for (key, word) in features.iter().flat_map(|f| f.kept_on(resolved)) {
        match key
            .strip_prefix("tool.")
            .and_then(|rest| rest.strip_suffix(".enabled"))
        {
            Some(tool) => {
                tools.insert(tool.to_string());
            }
            None if !flags.iter().any(|(at, _)| *at == key) => flags.push((key, word)),
            None => {}
        }
    }
    (tools, flags)
}

/// `lnk agent start --agent <agent>` with each of `flags`: one start that
/// keeps them in the agent's spec, as its field flags are kept.
fn start_with(agent: &Name, flags: &[(String, &'static str)]) -> Command {
    let mut template = String::from("lnk agent start --agent {}");
    let mut values = vec![Value::from(agent)];
    for (key, word) in flags {
        template.push_str(&format!(" --{key} {{}}"));
        values.push(Value::from(word.to_string()));
    }
    Command::fill(&template, values)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn resolved(own: &str) -> link_agent_spec::Resolved {
        let known = link_agent_spec::Known {
            name: "vibe-coder".into(),
        };
        link_agent_spec::resolve(
            Some(&link_agent_spec::parse(&format!("schema = 1\n{own}")).unwrap()),
            &[],
            &known,
        )
        .unwrap()
    }

    /// Vibe Coder's spec on OpenClaw, which honors neither the
    /// repository's instructions nor code search: both named, each by the
    /// flag that turns it alone off, its file tool kept.
    #[test]
    fn every_unhonored_feature_is_named_with_what_turns_it_off() {
        let spec = resolved(
            "[instructions]\nrepository = \"link\"\n[tool.file]\nenabled = true\n[tool.code]\nenabled = true\n",
        );
        let features =
            BTreeSet::from([Feature::RepoInstructions, Feature::CodeSearch, Feature::Lsp]);
        let (tools, flags) = turning_off(&spec, &features);
        assert_eq!(tools, BTreeSet::from(["code".to_string()]));
        assert_eq!(
            flags,
            [
                ("instructions.repository".to_string(), "none"),
                ("tool.file.find".to_string(), "false"),
            ]
        );
        let agent = Name::new("agent", "vibe-coder");
        assert_eq!(
            start_with(&agent, &flags).text(),
            "lnk agent start --agent vibe-coder --instructions.repository none --tool.file.find false"
        );
    }
}
