//! What this process was answered about a model, carried to every later
//! agent it starts, as a team's members are (`lnk agent team start`):
//! each question asked once, never once per member.

use link_agent::settings;
use link_format::Report;
use link_harness_contract::harness::Model;
use link_model_contract::selection::Provider;
use link_secretive::{Duplicate, Secret};

struct Answered {
    /// Model choices by effective request, so a team's levels stay distinct.
    chosen: std::collections::BTreeMap<String, Model>,
    service: Option<String>,
    /// Each hosted provider's key, by provider.
    keys: Vec<(String, Secret)>,
}

static ANSWERED: std::sync::Mutex<Answered> = std::sync::Mutex::new(Answered {
    chosen: std::collections::BTreeMap::new(),
    service: None,
    keys: Vec::new(),
});

fn answered() -> std::sync::MutexGuard<'static, Answered> {
    ANSWERED
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// `provider`'s key: the one this process was answered already, else
/// what `ask` answers, kept for the next.
pub(super) fn key(
    provider: &str,
    ask: impl FnOnce() -> Result<Secret, Report>,
) -> Result<Secret, Report> {
    if let Some((_, key)) = answered().keys.iter().find(|(p, _)| p == provider) {
        return Ok(key.duplicate());
    }
    let key = ask()?;
    answered()
        .keys
        .push((provider.to_string(), key.duplicate()));
    Ok(key)
}

/// `provider`'s key handed to this process (`--key-on-stdin`): the answer
/// to its question, so nothing asks for it and no key kept before wins.
pub(super) fn hand(provider: &str, key: Secret) {
    let mut answered = answered();
    answered.keys.retain(|(p, _)| p != provider);
    answered.keys.push((provider.to_string(), key));
}

/// The model for this effective request, kept independently of other levels.
pub(super) fn chosen(
    request: &str,
    ask: impl FnOnce() -> Result<Model, Report>,
) -> Result<Model, Report> {
    if let Some(chosen) = answered().chosen.get(request) {
        return Ok(chosen.duplicate());
    }
    let chosen = ask()?;
    answered()
        .chosen
        .insert(request.to_string(), chosen.duplicate());
    Ok(chosen)
}

pub(super) fn service(ask: impl FnOnce() -> Result<String, Report>) -> Result<String, Report> {
    if let Some(service) = &answered().service {
        return Ok(service.clone());
    }
    let service = ask()?;
    remember_service(&service);
    Ok(service)
}

pub(super) fn remember_service(service: &str) {
    answered().service = Some(service.to_string());
}

/// The key `lnk agent create --on <box>` hands the box on its input
/// (`--key-on-stdin`), never on a command line there. Only an explicit
/// route or service binds the credential; aliases resolve on the target.
pub(crate) fn to_hand(
    wanted: Option<&str>,
    service: Option<&str>,
) -> Result<Option<Secret>, Report> {
    let provider = super::selecting::explicit_provider(wanted, service)?;
    Ok(provider
        .filter(|provider| *provider != Provider::Local)
        .and_then(|provider| settings::key_for_provider(provider.id(), None)))
}

/// The key handed to `lnk agent create` on its input (`--key-on-stdin`)
/// by the computer making the agent on this box: an answer only for the
/// explicitly selected service. Its prefix never selects a service.
pub(crate) fn hand_created(wanted: Option<&str>, service: Option<&str>) -> Result<(), Report> {
    take_created(wanted, service, super::keyed::handed_key()?)
}

fn take_created(wanted: Option<&str>, service: Option<&str>, key: Secret) -> Result<(), Report> {
    let provider = super::selecting::explicit_provider(wanted, service)?.ok_or_else(|| {
        Report::error(link_format::sentence!(
            "A handed model credential needs an explicit model service."
        ))
        .exit(link_format::Exit::Usage)
    })?;
    if provider == Provider::Local {
        return Err(Report::error(link_format::sentence!(
            "A local model does not take a hosted credential."
        ))
        .exit(link_format::Exit::Usage));
    }
    hand(provider.id(), key);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A key answered for one agent's start is carried to the next this
    /// process starts, as a team's members are: never asked per member.
    #[test]
    fn a_key_answered_once_is_carried_to_the_next_member() {
        let first = key("example-provider", || Ok(Secret::from("k-1".to_string()))).unwrap();
        assert_eq!(first.expose(), "k-1");
        let again = key("example-provider", || panic!("asked a second time")).unwrap();
        assert_eq!(again.expose(), "k-1");
        let other = key("another-provider", || Ok(Secret::from("k-2".to_string()))).unwrap();
        assert_eq!(other.expose(), "k-2");
    }

    /// A handed key needs a service selected independently of its prefix.
    #[test]
    fn a_handed_credential_does_not_select_its_service() {
        assert!(take_created(None, None, Secret::from("sk-ant-handed".to_string())).is_err());
        take_created(
            None,
            Some("openai"),
            Secret::from("sk-proj-handed".to_string()),
        )
        .unwrap();
        let kept = key("openai", || panic!("asked for its key")).unwrap();
        assert_eq!(kept.expose(), "sk-proj-handed");
    }

    #[test]
    fn a_teams_levels_keep_distinct_model_choices() {
        let model = |name: &str| Model {
            name: Some(name.into()),
            ..Default::default()
        };
        let low = chosen("test-team-low", || Ok(model("luna"))).unwrap();
        let medium = chosen("test-team-medium", || Ok(model("terra"))).unwrap();
        assert_eq!(low.name.as_deref(), Some("luna"));
        assert_eq!(medium.name.as_deref(), Some("terra"));
        assert_eq!(
            chosen("test-team-low", || panic!("asked twice"))
                .unwrap()
                .name,
            low.name
        );
    }
}
