//! Whether a harness reaches the agent's model, said before anything is
//! asked, installed or changed, with a command that works.

use link_agent::adapter::Adapter;
use link_agent::settings::{self, Settings};
use link_format::{Exit, Name, Out, Report, Value, cmd, phrase, sentence};
use link_model_contract::policy::{self, Level};
use link_model_contract::resolve;
use link_model_contract::selection::Provider;

use super::{provider_name, selecting};

/// The provider a saved model Ollama serves is on; one another runtime
/// here serves is on [`Provider::Local`]'s.
const OLLAMA: &str = "ollama";

/// What was asked for, which says what to do in its place.
#[derive(Clone, Copy)]
pub(crate) enum Asked<'a> {
    /// `lnk agent harness set`.
    Switch,
    /// `lnk agent model set` of this model, on the harness it's on.
    ModelSet(&'a str),
    /// An agent's create or start.
    Start,
}

/// The providers `harness` reaches: any, where it names none or isn't here
/// yet.
pub(crate) fn providers(harness: &str) -> anyhow::Result<Vec<String>> {
    match Adapter::find(harness) {
        Ok(adapter) => Ok(adapter.contract()?.providers),
        Err(_not_here_yet) => Ok(Vec::new()),
    }
}

/// Whether a harness that reaches `reached` reaches `provider`'s models:
/// one a module adds, by the API it speaks, as that is what the harness is
/// handed.
fn reaches(reached: &[String], provider: &str) -> bool {
    let spoken = link_model_contract::providers::declared(provider)
        .map_or(provider, |declared| declared.speaks.as_str());
    reached.is_empty() || reached.iter().any(|one| one == spoken)
}

/// Whether a harness that reaches `reached` may turn out to reach the
/// provider a person named, `wanted`: `local` is this machine's, and which
/// runtime serves the model is known only once it's looked for, so a
/// harness that reaches Ollama's alone may. [`check`] says for sure.
pub(crate) fn may_reach(reached: &[String], wanted: &str) -> bool {
    reaches(reached, wanted) || (wanted == Provider::Local.id() && reaches(reached, OLLAMA))
}

/// [`check`], for a provider a person named ([`may_reach`]).
fn check_named(
    agent: &Settings,
    spec: &link_agent_spec::Resolved,
    harness: &str,
    named: &str,
    asked: Asked,
) -> Result<(), Report> {
    match may_reach(&providers(harness)?, named) {
        true => Ok(()),
        false => check(agent, spec, harness, named, asked),
    }
}

/// [`super::first_run`], for a create or start of `agent`: whether its
/// harness reaches its model said before a key is asked or anything is
/// installed.
pub(crate) async fn first_run(
    out: &mut Out,
    agent: &mut Settings,
    wanted: Option<String>,
    spec: &link_agent_spec::Resolved,
    fields: &link_spec::FieldFlags,
) -> Result<(), Report> {
    let harness = agent.harness().to_string();
    if let Some(model) = &wanted {
        check_wanted(agent, spec, &harness, model, Asked::Start)?;
    }
    super::first_run(out, agent, &harness, wanted, Some(spec), Some(fields)).await?;
    match &agent.model {
        Some(model) => check(agent, spec, &harness, &model.provider, Asked::Start),
        None => Ok(()),
    }
}

/// [`check`], for the model or its service that `starting` names itself:
/// before anything of it is saved.
pub(crate) fn check_typed(
    agent: &Settings,
    supplied: Option<&link_agent_spec::Spec>,
    starting: &link_agent::cli::Starting,
) -> Result<(), Report> {
    let model = starting.given(&["model", "default"]);
    let service = starting.given(&["model", "service"]);
    if model.is_none() && service.is_none() {
        return Ok(());
    }
    let spec = agent.resolve_spec(supplied)?;
    let harness = match supplied.and_then(|spec| spec.harness.as_ref()) {
        Some(harness) => harness.name.clone(),
        None => agent.harness().to_string(),
    };
    let model = model.map(|model| spec.spec.model_named(&model));
    match selecting::explicit_provider(model.as_deref(), service.as_deref())? {
        Some(provider) => check_named(agent, &spec, &harness, provider.id(), Asked::Start),
        None => Ok(()),
    }
}

/// [`check`], for the model `wanted` names: nothing where its name says no
/// provider, as a level doesn't.
pub(crate) fn check_wanted(
    agent: &Settings,
    spec: &link_agent_spec::Resolved,
    harness: &str,
    wanted: &str,
    asked: Asked,
) -> Result<(), Report> {
    let name = spec.spec.model_named(wanted);
    match selecting::explicit_provider(Some(&name), None)? {
        Some(provider) => check_named(agent, spec, harness, provider.id(), asked),
        None => Ok(()),
    }
}

/// Refuses where `harness` can't reach `agent`'s model from `provider`. A
/// harness that isn't here yet says so itself.
pub(crate) fn check(
    agent: &Settings,
    spec: &link_agent_spec::Resolved,
    harness: &str,
    provider: &str,
    asked: Asked,
) -> Result<(), Report> {
    let reached = providers(harness)?;
    if reaches(&reached, provider) {
        return Ok(());
    }
    let hosted: Vec<&str> = reached
        .iter()
        .map(String::as_str)
        .filter(|one| Provider::of_saved(one).is_some_and(|p| p != Provider::Local))
        .collect();
    let titles: Vec<Value> = hosted
        .iter()
        .map(|one| Value::from(provider_name(one).to_string()))
        .collect();
    let has = |one: &str| reached.iter().any(|reached| reached == one);
    let from = match provider {
        "local" => "a runtime here other than Ollama",
        OLLAMA => "Ollama",
        hosted => provider_name(hosted),
    };
    let here = match (has(Provider::Local.id()), has(OLLAMA)) {
        (true, _) => " and those on this machine",
        (false, true) => " and Ollama's",
        (false, false) => "",
    };
    let report = Report::error(sentence!(
        "{} can't reach a model from {}, only {} ones{}. Nothing changed.",
        Name::new("harness", harness),
        from.to_string(),
        Value::List(titles),
        here.to_string()
    ))
    .exit(Exit::Usage);
    let agent_name = Name::new("agent", &agent.name);
    if let Asked::ModelSet(model) = asked {
        // Link's own harness reaches every provider.
        return Err(report.next(
            cmd!(
                "lnk agent harness set link --agent {} --model {}",
                agent_name,
                model.to_string()
            ),
            phrase!("switch to a harness that reaches it, with that model"),
        ));
    }
    // Those a key is kept for first: at most two, or one to give a key to.
    let (keyed, keyless): (Vec<&str>, Vec<&str>) = hosted.iter().copied().partition(|provider| {
        settings::key_for_provider(provider, None).is_some()
            || settings::kept_key_for_provider(provider).is_some()
    });
    let offered = match keyed.is_empty() {
        true => keyless.into_iter().take(1).map(|p| (p, false)).collect(),
        false => keyed
            .into_iter()
            .take(2)
            .map(|p| (p, true))
            .collect::<Vec<_>>(),
    };
    let mut report = report;
    // The one step that keeps a model of a runtime here, and needs no key.
    if provider == Provider::Local.id() && agent.harness() != settings::REACHES_ANY_RUNTIME {
        report = on_any_runtime(report, agent, asked);
    }
    for (provider, has_key) in offered {
        let title = provider_name(provider).to_string();
        let harness = Name::new("harness", harness);
        let model = suggested(agent, spec, provider)?;
        let (command, does) = match asked {
            Asked::Start if agent.path().exists() => (
                cmd!(
                    "lnk agent start --agent {} --model.default {}",
                    agent_name.clone(),
                    model
                ),
                "start it",
            ),
            Asked::Start => (
                cmd!(
                    "lnk agent create {} --harness {} --model.default {}",
                    agent_name.clone(),
                    harness,
                    model
                ),
                "make it",
            ),
            _ => (
                cmd!(
                    "lnk agent harness set {} --agent {} --model {}",
                    harness,
                    agent_name.clone(),
                    model
                ),
                "switch",
            ),
        };
        report = match has_key {
            true => report.next(command, phrase!("{}, on your {} key", does, title)),
            false => report.next(
                command,
                phrase!("{}, giving your {} key when it asks", does, title),
            ),
        };
    }
    Err(report)
}

/// `report` with the harness that reaches `agent`'s model on any runtime
/// here: switched to, or made on where there's no agent yet.
fn on_any_runtime(report: Report, agent: &Settings, asked: Asked) -> Report {
    let harness = Name::new("harness", settings::REACHES_ANY_RUNTIME);
    let named = Name::new("agent", &agent.name);
    let name = agent.model.as_ref().and_then(|model| model.name.as_deref());
    let making = matches!(asked, Asked::Start) && !agent.path().exists();
    let command = match (making, name) {
        (false, _) => cmd!("lnk agent harness set {} --agent {}", harness, named),
        (true, Some(name)) => cmd!(
            "lnk agent create {} --harness {} --model.default {}",
            named,
            harness,
            format!("{}/{name}", Provider::Local.id())
        ),
        (true, None) => cmd!(
            "lnk agent create {} --harness {} --model.service {}",
            named,
            harness,
            Provider::Local.id().to_string()
        ),
    };
    report.next(command, "use one that reaches it")
}

/// The model of `provider`'s Link would choose for `agent`, at its level:
/// through OpenRouter, one of the maker whose it has.
fn suggested(
    agent: &Settings,
    spec: &link_agent_spec::Resolved,
    provider: &str,
) -> Result<String, Report> {
    let level = spec.spec.model.as_ref().and_then(|model| model.level);
    let maker = match provider {
        "openrouter" => agent.model.as_ref().map(|model| model.provider.as_str()),
        other => Some(other),
    };
    let candidate = resolve::recommend(
        &resolve::facts_file()?,
        policy::rules(),
        &policy::load()?,
        &resolve::Request {
            service: provider,
            level: level.unwrap_or(Level::Low),
            maker,
            rows: 1,
            today: link_model_contract::today_day(),
        },
    );
    Ok(match candidate {
        Some(candidate) => selecting::within_service(provider, &candidate.id)?.to_string(),
        None => format!("{provider}/<model>"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A provider a module adds is reached by the API it speaks (OpenAI's
    /// here), by OpenClaw and Codex as they name theirs, and never by a
    /// harness that speaks only another.
    #[test]
    fn a_modules_provider_is_reached_by_what_it_speaks() {
        super::super::example_models();
        let named = |names: &[&str]| names.iter().map(|n| n.to_string()).collect::<Vec<_>>();
        for (reached, does) in [
            (
                named(&["ollama", "anthropic", "openai", "openrouter"]),
                true,
            ),
            (named(&["openai", "openrouter", "ollama", "local"]), true),
            (named(&["anthropic", "ollama", "local"]), false),
            (named(&[]), true),
        ] {
            assert_eq!(reaches(&reached, "link"), does, "{reached:?}");
            assert_eq!(may_reach(&reached, "link"), does, "{reached:?}");
        }
    }
}
