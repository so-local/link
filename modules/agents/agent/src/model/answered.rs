//! What this process was answered about a model, carried to every later
//! agent it starts, as a team's members are (`lnk agent team start`):
//! each question asked once, never once per member.

use link_agent::settings;
use link_format::{Out, Report};
use link_harness_contract::harness::Model;
use link_model_contract::selection::Provider;
use link_secretive::{Duplicate, Secret};

struct Answered {
    /// The model chosen for an agent naming none.
    chosen: Option<Model>,
    /// Each hosted provider's key, by provider.
    keys: Vec<(String, Secret)>,
}

static ANSWERED: std::sync::Mutex<Answered> = std::sync::Mutex::new(Answered {
    chosen: None,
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

/// The model an agent naming none thinks with: the one this process was
/// answered already, else what `ask` answers, kept for the next.
pub(super) fn chosen(ask: impl FnOnce() -> Result<Model, Report>) -> Result<Model, Report> {
    if let Some(chosen) = &answered().chosen {
        return Ok(chosen.duplicate());
    }
    let chosen = ask()?;
    answered().chosen = Some(chosen.duplicate());
    Ok(chosen)
}

/// The key `lnk agent create --on <box>` hands the box on its input
/// (`--key-on-stdin`), never on a command line there: for the model
/// `wanted` names, its provider's key here; with none, the key in a
/// provider's variable here, asked which of several. None where this
/// computer has none, or for a model that runs on the box: the box asks
/// for its own.
pub(crate) fn to_hand(
    out: &mut Out,
    name: &str,
    wanted: Option<&str>,
) -> Result<Option<Secret>, Report> {
    match wanted {
        Some(wanted) => Ok(match super::routed(wanted)?.provider {
            Provider::Local => None,
            provider => settings::key_for_provider(provider.id(), None),
        }),
        None => Ok(match settings::keys_from_env().as_slice() {
            [] => None,
            [set] => Some(set.key.duplicate()),
            several => Some(super::pick_key(out, name, several)?),
        }),
    }
}

/// The key handed to `lnk agent create` on its input (`--key-on-stdin`)
/// by the computer making the agent on this box: the answer to its model's
/// questions, so nothing asks. `wanted`, the model its `--model.default`
/// names, takes it as its provider's key; with none, the agent thinks
/// with the key's provider, as with that provider's variable set.
pub(crate) fn hand_created(wanted: Option<&str>) -> Result<(), Report> {
    take_created(wanted, super::handed_key()?)
}

fn take_created(wanted: Option<&str>, key: Secret) -> Result<(), Report> {
    match wanted {
        Some(wanted) => hand(super::placed(super::routed(wanted)?).provider.id(), key),
        None => {
            let model = super::hosted(&key, None)?;
            hand(&model.provider, key);
            answered().chosen = Some(model);
        }
    }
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

    /// A key handed to a create on a box answers its model's question:
    /// the agent thinks with the key's provider, and its key is asked
    /// for no more.
    #[test]
    fn a_key_handed_to_a_create_answers_its_model_unasked() {
        take_created(None, Secret::from("sk-ant-handed".to_string())).unwrap();
        let chosen = chosen(|| panic!("asked for a model")).unwrap();
        assert_eq!(chosen.provider, "anthropic");
        assert_eq!(chosen.api_key.expose(), "sk-ant-handed");
        let kept = key("anthropic", || panic!("asked for its key")).unwrap();
        assert_eq!(kept.expose(), "sk-ant-handed");
    }
}
