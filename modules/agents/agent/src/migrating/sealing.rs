//! A service's key of an install's beside the secret Link keeps by its
//! name, which other agents may use: an equal one is shared, another is
//! replaced only on its owner's yes, and undoing takes back only what the
//! migration gave.

use link_agent_identity::{access::Principal, own::OwnSecret};
use link_secret_contract::{Called, Listed, Removal, Sealing, Use, Which};
use link_secretive::Secret;

use super::*;
use crate::journal::Before;
use crate::migrated::{Kept, Record};

/// The value of secret `name` of agent `from`'s, in its secrets files or
/// among `stored`.
pub fn value_of(
    from: &Agent,
    home: &Path,
    stored: &[(String, Secret)],
    name: &str,
) -> anyhow::Result<Secret> {
    for place in from.places.iter().filter(|p| p.kind == Kind::Secrets) {
        for (held, value) in env_file(&place.at.under(home))? {
            if held == name {
                return Ok(value);
            }
        }
    }
    stored
        .iter()
        .find(|(held, _)| held == name)
        .map(|(_, value)| value.duplicate())
        .within(format!("{name} isn't in the install's secrets"))
}

/// The secret Link keeps by a name.
pub(super) struct KeptSecret(Listed);

/// The secret kept as `name`, if there's one.
pub(super) fn kept_as(name: &str) -> anyhow::Result<Option<KeptSecret>> {
    Ok(link_secret_contract::list()?
        .into_iter()
        .find(|l| l.kept && l.name.as_deref() == Some(name))
        .map(KeptSecret))
}

impl KeptSecret {
    /// Whether its value is `value`.
    pub(super) fn holds(&self, value: &Secret) -> anyhow::Result<bool> {
        Ok(
            link_secret_contract::for_you(std::slice::from_ref(&self.0.id))?
                .iter()
                .any(|kept| kept.value == *value),
        )
    }

    /// Whether it's `value`, given as `sealed` says: the same secret, never
    /// one sent to another host or in another header.
    fn is(&self, value: &Secret, sealed: &Sealing) -> anyhow::Result<bool> {
        Ok(self.0.sealed.as_ref() == Some(sealed) && self.holds(value)?)
    }

    /// Whether agent `agent` is given it as a variable.
    pub(super) fn is_given(&self, agent: &Settings) -> anyhow::Result<bool> {
        let agent = agent.secret_agent()?;
        Ok(self.0.to.iter().any(|g| g.is_variable_of(&agent)))
    }

    /// Whether it stays in Link once each of `going` is deleted: it goes
    /// with the last it's given to.
    pub(super) fn outlives(&self, going: &[Principal]) -> bool {
        self.0.to.is_empty() || self.0.to.iter().any(|g| !going.contains(&g.principal))
    }

    /// Everything it's given to as a variable.
    fn grantees(&self) -> anyhow::Result<Vec<link_secret_contract::Grantee>> {
        self.0
            .to
            .iter()
            .filter(|g| g.r#as == Use::Variable)
            .map(|g| {
                link_secret_contract::Grantee::of(g.workload.clone(), &g.name, g.principal.clone())
            })
            .collect()
    }
}

/// The agents under Link that `records` keep only until they're cleaned,
/// having moved out: what's given to them alone goes with them.
pub(super) fn going(records: &[Record]) -> anyhow::Result<Vec<Principal>> {
    let mut going = Vec::new();
    for record in records.iter().filter(|r| r.kept == Kept::Agent) {
        if !Settings::path_of(&record.agent).exists() {
            continue;
        }
        if let Some(service) = Settings::load_without_keys(&record.agent)?.service {
            going.push(link_secret_contract::service_principal(&service)?);
        }
    }
    Ok(going)
}

/// The secrets deleting `agent`, moved out, deletes with it, that are in
/// none of `originals`: each by its name. Its model's key is in the install
/// it moved to, and a webhook's secret is of no use without its webhook.
pub fn last_with(agent: &Settings, originals: &[(String, Secret)]) -> anyhow::Result<Vec<String>> {
    let Some(service) = agent.service.as_deref() else {
        return Ok(Vec::new());
    };
    let going = [link_secret_contract::service_principal(service)?];
    let mut held = link_secret_contract::for_service(service, Which::Own)?;
    held.extend(link_secret_contract::for_service(
        service,
        Which::Variables,
    )?);
    let mut last = Vec::new();
    for given in held {
        let name = match (&given.name, OwnSecret::of(&given.r#as)) {
            (Some(name), _) => {
                if kept_as(name)?.is_some_and(|kept| kept.outlives(&going)) {
                    continue;
                }
                name.clone()
            }
            (None, Some(OwnSecret::Model | OwnSecret::Webhook { .. })) => continue,
            (None, Some(own)) => own.to_string(),
            (None, None) => given.r#as.to_string(),
        };
        if !originals.iter().any(|(_, value)| *value == given.value) {
            last.push(name);
        }
    }
    last.sort();
    Ok(last)
}

/// What Link keeps by the name of an install's key.
#[derive(Debug, PartialEq, Eq)]
pub enum Beside {
    /// Nothing, or the same key from another agent being brought in.
    Nothing,
    /// The same key.
    Same,
    /// Another value, or the same sent elsewhere, given to these.
    Other(Vec<String>),
}

/// How Link seals the secret `name`.
pub(super) fn sealed(name: &str) -> anyhow::Result<&'static Sealing> {
    match variables::known().get(name) {
        Some(variables::Variable::Secret { sealed, .. }) => Ok(sealed),
        _ => bail!("{name} isn't a secret Link seals anymore"),
    }
}

/// What's kept as `name`, or will be from `coming`, the keys the agents
/// before it in this migration bring and whose they are, beside `value`.
pub fn beside(
    name: &str,
    value: &Secret,
    coming: &[(String, String, Secret)],
) -> anyhow::Result<Beside> {
    if let Some((agent, _, other)) = coming.iter().find(|(_, n, _)| n == name) {
        return Ok(match other == value {
            true => Beside::Nothing,
            false => Beside::Other(vec![agent.clone()]),
        });
    }
    Ok(match kept_as(name)? {
        None => Beside::Nothing,
        Some(kept) if kept.is(value, sealed(name)?)? => Beside::Same,
        Some(kept) => Beside::Other(kept.0.given_to()),
    })
}

/// Gives `agent` the install's key `name`, `value`, sealed as Link does: the
/// one kept already where it's the same, else a new one, which replaces
/// another value only where the plan says so (`before`).
pub(super) fn give(
    agent: &Settings,
    name: &str,
    value: &Secret,
    before: Option<Before>,
) -> anyhow::Result<()> {
    let sealed = sealed(name)?;
    let to = agent.secret_agent()?;
    let mut all = Vec::new();
    if let Some(kept) = kept_as(name)? {
        if kept.is(value, sealed)? {
            link_secret_contract::grant(&Called::Id(kept.0.id), vec![to], Vec::new())?;
            return Ok(());
        }
        ensure!(
            before == Some(Before::Replaced),
            "{name} is kept with another value or for another host since this was planned: \
             carrying on asks about it"
        );
        // Adding replaces a secret whole, its grants with it.
        all = kept.grantees()?;
    }
    all.push(to);
    link_secret_contract::add(name, value, Some(sealed.clone()), all)?;
    Ok(())
}

/// Takes the key `name` back from agent `agent`, and removes it where the
/// migration was what kept it (nothing `before`) and nothing else is given it.
pub(super) fn take_back(agent: &str, name: &str, before: Option<Before>) -> anyhow::Result<()> {
    if !Settings::path_of(agent).exists() {
        return Ok(());
    }
    let agent = Settings::load_without_keys(agent)?.secret_agent()?;
    let Some(kept) = kept_as(name)? else {
        return Ok(());
    };
    let called = Called::Id(kept.0.id);
    let was = link_secret_contract::grant(&called, Vec::new(), vec![agent])?;
    if was && before.is_none() && kept_as(name)?.is_some_and(|k| k.0.to.is_empty()) {
        link_secret_contract::remove(&Removal::Secret(called), None)?;
    }
    Ok(())
}

/// Takes back each secret `journal` was cut off giving, not marked done.
pub(super) fn take_back_cut_off(journal: &super::Journal) -> anyhow::Result<()> {
    for entry in journal.entries.iter().filter(|e| !e.done) {
        if let super::Step::Sealed { name, before } = &entry.step {
            take_back(&journal.agent, name, *before)?;
        }
    }
    Ok(())
}
