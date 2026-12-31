//! Your data rule for the requests an agent's harness sends itself, which
//! Link's proxy never sees.

use super::*;
use anyhow::anyhow;

impl Settings {
    /// An error when the agent would send prompts to OpenRouter itself,
    /// holding its key, while your data rule asks for hosts that never train
    /// on them: the rule is put in each request by Link's proxy, which a
    /// harness holding the key goes round. So does a request to a direct
    /// provider whose terms break the rule, which the proxy would refuse,
    /// and one to an address its harness reaches by itself, having no
    /// route there ([`Self::address_keys`]).
    pub fn data_rule_kept(&self) -> anyhow::Result<()> {
        use link_model_contract::{policy, route::HostedKey};
        let wired = self.keys_wired()?;
        let own = [
            (self.model.as_ref(), HostedKey::Model),
            (self.fallback.as_ref(), HostedKey::Fallback),
        ];
        // The proxy judges each request it carries: every one, but to an
        // address it has no route to.
        if wired && !(own.iter()).any(|(model, _)| model.is_some_and(|m| address_of(m).is_some())) {
            return Ok(());
        }
        let owner = policy::load()?;
        if policy::data(&owner) == policy::Data::TrainingAllowed {
            return Ok(());
        }
        let routes = match wired {
            true => self.address_keys()?,
            false => Vec::new(),
        };
        let itself: Vec<&Model> = own
            .into_iter()
            .filter_map(|(model, of)| Some((model?, of)))
            .filter(|(model, of)| {
                !wired || address_of(model).is_some() && !routes.iter().any(|key| key.key == *of)
            })
            .map(|(model, _)| model)
            .collect();
        let direct = itself.iter().any(|model| {
            model.provider == "openrouter" && !model.is_local() && address_of(model).is_none()
        });
        if direct {
            return Err(link_format::refused(anyhow!(
                "{} would send prompts to OpenRouter with its own key, where your data rule \
                 (hosts that never train on prompts) can't be put in each request: \
                 lnk agent secret wire lets the proxy hold the key and keep the rule, \
                 or set data = \"training_allowed\" in your model policy to lift it",
                self.name
            )));
        }
        let refused = itself
            .into_iter()
            .filter_map(|model| policy::service(&model.provider, model.base_url.as_deref()))
            .find_map(|service| policy::refused(&owner, &service));
        if let Some(why) = refused {
            return Err(link_format::refused(anyhow!(
                "{} would send prompts past Link's proxy: {why}",
                self.name
            )));
        }
        Ok(())
    }
}
