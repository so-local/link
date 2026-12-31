//! What the harness is handed: the model's ports and key wired through
//! the proxy, sealed variables and placeholders, and its settings.

use super::*;
use anyhow::anyhow;
use link_format::WithinExt;
use link_model_contract::route::account::AccountUrl;
use std::collections::BTreeMap;

/// A secret its proxy adds, as its route names it, and its value, read for
/// its placeholder and for `lnk agent harness check` to look for: never
/// on the route.
pub struct Wired {
    pub named: link_secret_contract::route::Named,
    pub value: link_secretive::Secret,
}

/// The models a key's route may be asked for, by `spec`'s list for
/// `model`'s provider: that model's, and each `behind` the same key.
fn models<'a>(
    spec: &link_agent_spec::Resolved,
    model: &Model,
    behind: impl IntoIterator<Item = &'a Model>,
) -> link_model_contract::route::models::Models {
    let opinions = spec.model_for(&model.provider);
    let own = Settings::model_name(model, spec).unwrap_or_default();
    let behind = behind
        .into_iter()
        .filter_map(|model| Settings::model_name(model, spec));
    let allow = opinions.allow.map(|allow| {
        let mut names = vec![own.clone()];
        // By the names its route is asked for, whose provider may be named
        // another way there.
        let bare = |name: String| {
            link_model_contract::route::models::bare(&model.provider, &name).to_owned()
        };
        for name in behind.chain(allow.into_iter().map(bare)) {
            if !names.contains(&name) {
                names.push(name);
            }
        }
        names.retain(|name| !name.is_empty());
        names
    });
    link_model_contract::route::models::Models {
        own,
        allow,
        hears: opinions.transcribe,
    }
}

impl Settings {
    /// The saved model's explicit ID, else its effective spec's provider
    /// default, else Link's built-in default. Naming never pins a saved model.
    pub fn model_name(model: &Model, spec: &link_agent_spec::Resolved) -> Option<String> {
        model
            .name
            .clone()
            .or_else(|| spec.model_for(&model.provider).default)
            .or_else(|| model.named())
    }

    /// The model the agent answers with, as a person and a program read
    /// it alike: its own name, else what [`Self::model_name`] resolves
    /// from `spec` (its provider's default), else its provider's name
    /// when nothing names one; `None` before its first start. `lnk agent
    /// show` says the same model in its text and its `--json`.
    pub fn model_shown(&self, spec: Option<&link_agent_spec::Resolved>) -> Option<String> {
        let model = self.model.as_ref()?;
        Some(
            spec.and_then(|spec| Self::model_name(model, spec))
                .or_else(|| model.name.clone())
                .unwrap_or_else(|| model.provider.clone()),
        )
    }

    /// The local model's localhost port, if the model runs here.
    pub fn model_port(&self) -> Option<u16> {
        local_port(self.model.as_ref()?.base_url.as_deref()?)
    }

    /// The port its harness reaches its proxy on: behind it, in the
    /// sandbox's own network on Linux; on macOS, or with its proxy beside
    /// it (no sandbox, or on the network as it is), on this machine's
    /// loopback, one fixed per agent so the harness can be set up with it
    /// before it starts: the last of its block of ports.
    pub fn proxy_port(&self) -> u16 {
        // Where an owner's agents share one sandbox, each proxy is reached
        // at a port of its own there, as on a Mac.
        match self.port {
            Some(base) if self.proxy_is_here() => base + self.block() - 1,
            _ => link_sandbox_client::PROXY_PORT,
        }
    }

    /// Whether the proxy listens on this computer's loopback network.
    pub fn proxy_is_here(&self) -> bool {
        cfg!(target_os = "macos")
            || !self.behind_proxy(self.harness())
            || crate::machine_settings::shared_harness().unwrap_or(false)
    }

    /// The hosted model whose key the proxy adds on the model route,
    /// when it does: keys on the wire, the agent's harness behind its
    /// proxy, a provider the proxy knows at its own address. Its model,
    /// else, for a model on this machine or at an address of its own
    /// ([`address_of`]), its fallback: the route holds one key.
    pub fn wired_model(&self) -> anyhow::Result<Option<&Model>> {
        let enabled = self.keys_wired()?;
        let wired = |model: &&Model| {
            !model.api_key.is_empty()
                && address_of(model).is_none()
                && link_model_contract::route::PROVIDERS.contains(&model.provider.as_str())
        };
        Ok([self.model.as_ref(), self.fallback.as_ref()]
            .into_iter()
            .flatten()
            .find(wired)
            .filter(|_| enabled))
    }

    /// Whether the proxy adds its model's key, at its provider's address
    /// or one of its own: then its harness holds a placeholder, and its
    /// route adds that one key alone.
    pub fn adds_model_key(&self) -> anyhow::Result<bool> {
        let Some(model) = self.model.as_ref().filter(|m| !m.api_key.is_empty()) else {
            return Ok(false);
        };
        if unkeyed(model) {
            return Ok(false);
        }
        let routed = address_of(model).is_some()
            || link_model_contract::route::PROVIDERS.contains(&model.provider.as_str());
        Ok(routed && self.keys_wired()?)
    }

    /// [`Self::wired_model`]'s key as the proxy adds it, with the
    /// placeholder its harness holds, of this start's
    /// [`Self::placeholders`].
    pub fn wire_key(&self) -> anyhow::Result<Option<link_model_contract::route::Hosted>> {
        use link_model_contract::route::HostedKey;
        let Some(model) = self.wired_model()? else {
            return Ok(None);
        };
        // Named, never the key: its bridge reads it from your secrets.
        let of = match self.model.as_ref().is_some_and(|m| std::ptr::eq(m, model)) {
            true => HostedKey::Model,
            false => HostedKey::Fallback,
        };
        // Its fallback may be behind the same key.
        let behind = [self.model.as_ref(), self.fallback.as_ref()];
        let behind = behind.into_iter().flatten().filter(|other| {
            other.provider == model.provider
                && other.api_key == model.api_key
                && address_of(other).is_none()
        });
        let hosted = link_model_contract::route::Hosted::new(
            &self.placeholders()?,
            &model.provider,
            of,
            &model.api_key,
            false,
        );
        Ok(Some(hosted.of(models(&self.spec()?, model, behind))))
    }

    /// Which of `small`, the models its harness asks for by itself
    /// (`<provider>/<model>`), its spec's list refuses on its model's route.
    pub fn small_refused(&self, spec: &link_agent_spec::Resolved, small: &[String]) -> Vec<String> {
        let Some(model) = self.model.as_ref().filter(|model| !model.is_local()) else {
            return Vec::new();
        };
        let held = models(spec, model, self.fallback.as_ref());
        let refused = |name: &&str| !held.allows(&model.provider, name);
        small
            .iter()
            .filter_map(|small| {
                let (provider, name) = small.split_once('/')?;
                (provider == model.provider).then_some(name)
            })
            .filter(refused)
            .map(str::to_owned)
            .collect()
    }

    /// The only models each local runtime's port may be asked for, the
    /// agent's own first, for those whose provider its spec lists them of.
    pub fn local_models(&self) -> anyhow::Result<BTreeMap<u16, Vec<String>>> {
        let mut only: BTreeMap<u16, Option<Vec<String>>> = BTreeMap::new();
        let spec = self.spec()?;
        for model in [self.model.as_ref(), self.fallback.as_ref()] {
            let Some(model) = model.filter(|model| model.is_local()) else {
                continue;
            };
            let Some(port) = model.base_url.as_deref().and_then(local_port) else {
                continue;
            };
            let allow = models(&spec, model, [model]).allow;
            // One with no list leaves the port they share open to any.
            let names = only.entry(port).or_insert_with(|| Some(Vec::new()));
            match (names.as_mut(), allow) {
                (Some(names), Some(allow)) => names.extend(allow),
                _ => *names = None,
            }
        }
        Ok(only
            .into_iter()
            .filter_map(|(port, names)| Some((port, names?)))
            .collect())
    }

    /// Where its model's account buys more, for its owner to be told. With
    /// a fallback, none unless both name one page: which of the two was
    /// refused is only the harness's word.
    pub fn account_url(&self) -> Option<AccountUrl> {
        let page = page_of(self.model.as_ref()?)?;
        let same = |second: &Model| page_of(second).as_ref() == Some(&page);
        self.fallback.as_ref().is_none_or(same).then_some(page)
    }

    /// The model its own key is for, for its owner to be told when it's
    /// refused. None for a model on this machine or at an address of its
    /// own, nor, as for [`Self::account_url`], beside another provider's.
    pub fn keyed(&self) -> Option<link_model_contract::chat::refusal::Keyed> {
        let own = |model: &Model| !model.is_local() && address_of(model).is_none();
        let model = self.model.as_ref().filter(|model| own(model))?;
        let same = |second: &Model| own(second) && second.provider == model.provider;
        self.fallback
            .as_ref()
            .is_none_or(same)
            .then(|| link_model_contract::chat::refusal::Keyed {
                provider: model.provider.clone(),
                model: model.name.clone().unwrap_or_default(),
                agent: self.name.clone(),
            })
    }

    /// The keys of its model and fallback at addresses of their own
    /// ([`address_of`]), as its proxy adds them, when it adds keys: each
    /// a hosted route of its own, to that one host and its API's
    /// inference alone, its key read from your secrets as the agent's own
    /// at each call. Never the provider's route, which would send it to
    /// its provider's address. An error for an address the proxy can't
    /// hold a key to. One that takes no key has its route all the same.
    pub fn address_keys(&self) -> anyhow::Result<Vec<link_model_contract::route::Hosted>> {
        use link_model_contract::route::{At, Hosted, HostedKey};
        let wired = self.keys_wired()?;
        let placeholders = self.placeholders()?;
        let mut keys = Vec::new();
        for (model, of) in [
            (self.model.as_ref(), HostedKey::Model),
            (self.fallback.as_ref(), HostedKey::Fallback),
        ] {
            let Some(model) = model.filter(|m| address_of(m).is_some()) else {
                continue;
            };
            let secret = named_secret(model);
            // One that takes no key is reached this way too, held to the
            // same requests and the same list of models.
            let keyless = secret.is_none() && unkeyed(model);
            // A key kept in the harness isn't its proxy's to add. A named
            // secret always is, since no harness is handed a sealed one.
            if secret.is_none() && (!wired || model.api_key.is_empty() && !keyless) {
                continue;
            }
            // The API it speaks there: a declared provider's, else its own.
            let declared = link_model_contract::providers::declared(&model.provider);
            let speaks =
                declared.map_or(model.provider.as_str(), |declared| declared.speaks.as_str());
            let address = address_of(model).expect("filtered on it");
            let at = At::new(speaks, address);
            // Its proxy can't reach some, such as one over plain HTTP, or one
            // on your network, as a port of its own often is: with no key to
            // hold, its harness reaches it by itself.
            if keyless && !at.as_ref().is_ok_and(|at| !at.host.contains(':')) {
                continue;
            }
            let mut at = at.within(format!("the base_url of its {} model", model.provider))?;
            at.keyless = keyless;
            // Its settings' own page for buying more, else its provider's.
            at.account_url = page_of(model);
            let (named, none);
            let key = match secret {
                Some(secret) => {
                    named = self.address_secret(speaks, &at, secret)?;
                    at.secret = Some(secret.into());
                    &named
                }
                None if keyless => {
                    none = link_secretive::Secret::default();
                    &none
                }
                None => &model.api_key,
            };
            let key = Hosted::new(&placeholders, speaks, of, key, false).at(at);
            keys.push(key.of(models(&self.spec()?, model, [model])));
        }
        Ok(keys)
    }

    /// The value of the agent's secret `name`, granted to it and sealed for
    /// `at`, for a model there that speaks as `provider`. A refusal says
    /// what grants or seals it.
    pub fn address_secret(
        &self,
        provider: &str,
        at: &link_model_contract::route::At,
        name: &str,
    ) -> anyhow::Result<link_secretive::Secret> {
        if !takes_proxy(self.harness())? {
            return Err(link_format::refused(anyhow!(
                "{} can't reach its model through Link's proxy, which adds {name}: lnk agent \
                 harness set link --agent {} runs one that does",
                self.harness(),
                self.name
            )));
        }
        let refused = |why: String| link_format::refused(anyhow!(why));
        let seal = at.seals(provider, name);
        let grant = format!("lnk secret add {name} --to agent:{}", self.name);
        let which = link_secret_contract::Which::Variable(name.into());
        let Some(given) = link_secret_contract::for_service(self.service_id()?, which)?.pop()
        else {
            let kept = link_secret_contract::list()?;
            return Err(refused(
                match kept.iter().any(|kept| kept.name.as_deref() == Some(name)) {
                    true => format!("{name} isn't granted to {}: {grant}", self.name),
                    false => format!("you have no secret {name}: {seal} makes it, then {grant}"),
                },
            ));
        };
        let rule = given
            .sealed
            .as_ref()
            .map(link_secret_contract::Sealing::rule);
        let header = rule.as_ref().and_then(|rule| rule.header.as_ref());
        let (Some(rule), Some(header)) = (&rule, header) else {
            return Err(refused(format!(
                "{name} isn't sealed: {seal}, then {grant}"
            )));
        };
        let sealed = link_model_contract::route::Sealed {
            name,
            provider,
            host: &rule.host,
            header: &header.name,
            value: &header.value,
        };
        at.takes(&sealed, &given.value)
            .map_err(|why| refused(format!("{why}: {seal}, then {grant}")))?;
        Ok(given.value)
    }

    /// `model` as its harness is handed it at an address of its own, when
    /// its proxy adds its key ([`Self::address_keys`]): its route's
    /// address on the proxy in place of its own, and the placeholder.
    fn at_address_for_harness(
        &self,
        model: &mut Model,
        of: link_model_contract::route::HostedKey,
    ) -> anyhow::Result<()> {
        model.secret = None;
        let Some(key) = self.address_keys()?.into_iter().find(|key| key.key == of) else {
            return Ok(());
        };
        model.base_url = key.url(self.proxy_port());
        model.api_key = key.placeholder;
        Ok(())
    }

    /// Typed model actions share the proved backend and the spec's model allow list.
    pub fn model_api(
        &self,
        model: &Model,
        fallback: bool,
    ) -> anyhow::Result<Option<link_model_contract::route::actions::Api>> {
        self.model_api_in(model, fallback, None)
    }

    fn model_api_in(
        &self,
        model: &Model,
        fallback: bool,
        spec: Option<&link_agent_spec::Resolved>,
    ) -> anyhow::Result<Option<link_model_contract::route::actions::Api>> {
        use link_model_contract::route::actions::{Api, Backend};
        let backend = if model.is_local() {
            let Some(port) = model.base_url.as_deref().and_then(local_port) else {
                return Ok(None);
            };
            Backend::Local { port }
        } else {
            if address_of(model).is_some()
                || !self.wired_model()?.is_some_and(|wired| {
                    wired.provider == model.provider && wired.api_key == model.api_key
                })
            {
                return Ok(None);
            }
            let Some(hosted) = self.wire_key()? else {
                return Ok(None);
            };
            Backend::Hosted { hosted }
        };
        let own;
        let spec = match spec {
            Some(spec) => spec,
            None => {
                own = self.spec()?;
                &own
            }
        };
        let opinions = spec.model_for(&model.provider);
        let Some(name) = Self::model_name(model, spec) else {
            return Ok(None);
        };
        let facts = link_model_contract::known(&name)?
            .map(|known| known.facts)
            .unwrap_or_default();
        Ok(Some(Api {
            transcribe: opinions.transcribe,
            window: spec
                .spec
                .window
                .as_ref()
                .and_then(|window| window.max)
                .or(facts.window),
            answer: opinions.answer.or(facts.answer),
            backend,
            name,
            allow: models(spec, model, [model]).allow,
            fallback,
        }))
    }

    /// What its placeholders are made with for this start
    /// (`link_sandbox_route::Placeholders`): kept in its settings (600)
    /// so its harness's configuration and its proxy agree, and made anew
    /// at each start ([`Self::new_placeholders`]), so no placeholder
    /// outlives the run it was made for.
    pub fn placeholders(&self) -> anyhow::Result<link_sandbox_route::Placeholders> {
        let file = self.wires().join("placeholders.secret");
        match std::fs::File::open(&file) {
            Ok(mut opened) => {
                let kept =
                    link_secretive::Secret::read_line(&mut std::io::BufReader::new(&mut opened))
                        .within(format!("reading {}", file.display()))?
                        .filter(|kept| kept.expose().len() == 64)
                        .within(format!("{} isn't one Link made", file.display()))?;
                Ok(link_sandbox_route::Placeholders::from_kept(
                    link_secretive::OpaqueSecret::from_text(kept),
                ))
            }
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => self.new_placeholders(),
            Err(err) => Err(err).within(format!("reading {}", file.display())),
        }
    }

    /// New placeholders for a start, kept for [`Self::placeholders`].
    pub fn new_placeholders(&self) -> anyhow::Result<link_sandbox_route::Placeholders> {
        let made = link_sandbox_route::Placeholders::new()?;
        let file = self.wires().join("placeholders.secret");
        let kept = made.kept().keep().within("placeholders kept as text")?;
        link_files::create_private_dir(&self.wires())?;
        link_files::write_private(&file, kept.expose().as_bytes())
            .within(format!("writing {}", file.display()))?;
        Ok(made)
    }

    /// Why its fallback can't be handed to its harness, if it can't: with
    /// keys on the wire the proxy holds one key, so a fallback's must be
    /// that one (its model on this machine, or a hosted model of the
    /// same provider and key).
    pub fn fallback_unwired(&self) -> anyhow::Result<Option<String>> {
        let Some(fallback) = self.fallback.as_ref().filter(|f| address_of(f).is_none()) else {
            return Ok(None);
        };
        let Some(held) = self.wired_model()? else {
            return Ok(None);
        };
        Ok(
            (held.provider != fallback.provider || held.api_key != fallback.api_key).then(|| {
                format!(
                    "its fallback's key can't be kept on the wire beside its model's: its proxy \
                 holds one key. Fall back to a model of {}'s with the same key, or keep keys \
                 in the harness (lnk agent secret agent)",
                    held.provider
                )
            }),
        )
    }

    /// Its fallback as its harness is handed it: named as `model` is, and
    /// with keys on the wire, the proxy's address and a placeholder key.
    fn fallback_for_harness(
        &self,
        spec: &link_agent_spec::Resolved,
    ) -> anyhow::Result<Option<Model>> {
        let Some(mut fallback) = self.fallback.duplicate() else {
            return Ok(None);
        };
        fallback.actions_url = None;
        if let Some(why) = self.fallback_unwired()? {
            bail!("{why}");
        }
        let opinions = spec.model_for(&fallback.provider);
        fallback.name = Self::model_name(&fallback, spec);
        if let (Some(allow), Some(name)) = (&opinions.allow, &fallback.name)
            && !link_model_contract::route::models::lists(allow, &fallback.provider, name)
        {
            return Err(link_format::refused(anyhow!(
                "its spec allows only {}: not its fallback {name} (lnk agent spec show)",
                allow.join(", ")
            )));
        }
        if unkeyed(&fallback) {
            fallback.api_key = no_key();
        }
        speaking(&mut fallback);
        if address_of(&fallback).is_some() {
            self.at_address_for_harness(
                &mut fallback,
                link_model_contract::route::HostedKey::Fallback,
            )?;
        } else if let Some(key) = self.wire_key()? {
            fallback.base_url =
                link_model_contract::route::url(&fallback.provider, self.proxy_port());
            fallback.api_key = key.placeholder;
        }
        if self
            .model_api_in(
                self.fallback.as_ref().expect("fallback exists"),
                true,
                Some(spec),
            )?
            .is_some()
        {
            fallback.actions_url = Some(link_model_contract::route::actions::url(
                self.proxy_port(),
                &self.url_secret()?,
                true,
            ));
        }
        Ok(Some(fallback))
    }

    /// Whether the proxy adds the active harness's secrets: keys on the
    /// wire, its proxy behind it or beside it.
    pub fn keys_wired(&self) -> anyhow::Result<bool> {
        let wired = match self.wire_keys {
            Some(wired) => wired,
            None => takes_proxy(self.harness())?,
        };
        Ok(wired)
    }

    /// The connections' secrets the proxy adds, when it does (keys on the
    /// wire, the harness behind its proxy), each by its connection's `rule`
    /// (`lnk-<connection> rule --json`, in `rules`; a connection without one,
    /// the harness holds its secret). An error for a connection whose rule
    /// wasn't asked: its secret never goes to the harness unasked. None
    /// for the connections in `carried`, which Link carries for the harness
    /// (`bridge::carried`): it's never handed them, so its proxy never
    /// holds their secrets.
    /// What `lnk secret add --to` gave it, as its proxy adds
    /// each (sealed, for its host alone): by its name, the proxy's secret
    /// with this start's placeholder. One kept plain is refused: an agent
    /// is given a secret sealed only, since what it runs is the model's to
    /// choose.
    /// One its model's address takes goes there alone, so it isn't here.
    pub fn sealed_variables(&self) -> anyhow::Result<Vec<(String, Wired)>> {
        let models = [self.model.as_ref(), self.fallback.as_ref()];
        let models: Vec<_> = models
            .into_iter()
            .flatten()
            .filter_map(named_secret)
            .collect();
        let given = link_secret_contract::for_service(
            self.service_id()?,
            link_secret_contract::Which::Variables,
        )?;
        let placeholders = self.placeholders()?;
        let mut sealed = Vec::new();
        for given in given.into_iter().filter(|g| g.r#as == Use::Variable) {
            // A variable is one `lnk secret create` named.
            let Some(name) = given.name.clone() else {
                continue;
            };
            if models.contains(&name.as_str()) {
                continue;
            }
            let Some(sealing) = &given.sealed else {
                return Err(link_format::refused(anyhow!(
                    "{} is granted to {} plain, and an agent is given a secret sealed only: \
                     lnk secret create {} --internet-host <its host> seals it, then lnk secret add {} --to agent:{}. {}",
                    name,
                    self.name,
                    name,
                    name,
                    self.name,
                    link_secret_contract::for_a_tools_server(&name)
                )));
            };
            let proxy = link_secret_contract::proxy_name(&name);
            link_secret_contract::route::check_secret_name(&proxy)?;
            if self.connections.contains_key(&proxy) {
                return Err(link_format::refused(anyhow!(
                    "{} is called {proxy} on {}'s proxy, which its {proxy} connection is: name it \
                     another way (lnk secret create)",
                    name,
                    self.name
                )));
            }
            let named = link_secret_contract::route::Named::new(
                &placeholders,
                &proxy,
                link_secret_contract::route::Kept::Variable(name.clone()),
                &given.value,
                sealing.rule(),
            );
            sealed.push((
                name.clone(),
                Wired {
                    named,
                    value: given.value,
                },
            ));
        }
        Ok(sealed)
    }

    pub fn wire_secrets(&self, rules: &Rules, carried: &[String]) -> anyhow::Result<Vec<Wired>> {
        if !self.keys_wired()? {
            return Ok(Vec::new());
        }
        let mut secrets = Vec::new();
        let placeholders = self.placeholders()?;
        for (connection, entry) in &self.connections {
            if carried.contains(connection) {
                continue;
            }
            let section = &entry.settings;
            let Some(rule) = rules
                .get(connection)
                .within(format!("lnk-{connection} wasn't asked for its rule"))?
            else {
                continue;
            };
            let Some(value) = section.expose()[&rule.field]
                .as_str()
                .filter(|v| !v.is_empty())
            else {
                continue;
            };
            let value: link_secretive::Secret = value.to_string().into();
            let kept = link_secret_contract::route::Kept::Own(
                link_agent_identity::own::OwnSecret::Connection {
                    connection: connection.clone(),
                    field: rule.field.clone(),
                }
                .to_use()?,
            );
            secrets.push(Wired {
                named: link_secret_contract::route::Named::new(
                    &placeholders,
                    connection,
                    kept,
                    &value,
                    rule.wire.clone(),
                ),
                value,
            });
        }
        Ok(secrets)
    }

    /// What the active harness is given: with keys on the wire, a
    /// placeholder key and the proxy's address for its provider, and for
    /// each connection whose secret the proxy adds ([`Self::wire_secrets`]),
    /// a placeholder and the proxy's address for the connection.
    pub fn for_harness(
        &self,
        rules: &Rules,
    ) -> anyhow::Result<link_harness_contract::harness::Settings> {
        let Some(mut model) = self.model.duplicate() else {
            return Err(link_format::refused(anyhow!(
                "no model key yet: run lnk agent start"
            )));
        };
        // Named for every harness: its spec's default, never the
        // harness's own, and one its spec allows.
        model.actions_url = None;
        let mut spec = self.spec()?;
        let maker = match model.provider.as_str() {
            "openrouter" => model
                .name
                .as_deref()
                .and_then(|name| name.split_once('/').map(|(maker, _)| maker)),
            "ollama" | "local" => None,
            provider => Some(provider),
        };
        if let Some(maker) = maker {
            let mut aliases = link_model_contract::resolve::names(
                &link_model_contract::resolve::facts_file()?,
                link_model_contract::policy::rules(),
                &link_model_contract::policy::load()?,
                &model.provider,
                Some(maker),
                link_model_contract::today_day(),
            );
            let opinions = spec.spec.model.get_or_insert_with(Default::default);
            aliases.extend(std::mem::take(&mut opinions.aliases));
            opinions.aliases = aliases;
        }
        let opinions = spec.model_for(&model.provider);
        model.name = Self::model_name(&model, &spec);
        if let (Some(allow), Some(name)) = (&opinions.allow, &model.name)
            && !link_model_contract::route::models::lists(allow, &model.provider, name)
        {
            return Err(link_format::refused(anyhow!(
                "its spec allows only {}: not {name} (lnk agent spec show)",
                allow.join(", ")
            )));
        }
        if unkeyed(&model) {
            model.api_key = no_key();
        }
        speaking(&mut model);
        // The key the proxy holds may be its fallback's, for a model here.
        let wired = address_of(&model).is_none()
            && self
                .wired_model()?
                .is_some_and(|w| w.provider == model.provider && w.api_key == model.api_key);
        if let Some(key) = self.wire_key()?.filter(|_| wired) {
            model.base_url = link_model_contract::route::url(&model.provider, self.proxy_port());
            model.api_key = key.placeholder;
        }
        // One at an address of its own reaches it on its own route.
        if address_of(&model).is_some() {
            self.at_address_for_harness(&mut model, link_model_contract::route::HostedKey::Model)?;
        }
        // A local model behind the proxy on macOS: on the proxy, for
        // inference only (Seatbelt can't filter the runtime's port; Linux
        // relays it in, filtered, at the same address). On Linux too where
        // an owner's agents share one sandbox, whose network is none of
        // theirs: each reaches it through its own proxy.
        if let (Some(port), true, true) = (
            self.model_port(),
            !self.sandbox || self.behind_proxy(self.harness()),
            cfg!(target_os = "macos") || crate::machine_settings::shared_harness().unwrap_or(false),
        ) {
            model.base_url = Some(link_model_contract::route::local_url(
                self.proxy_port(),
                port,
                &self.url_secret()?,
            ));
        }
        if self
            .model
            .as_ref()
            .map(|raw| self.model_api_in(raw, false, Some(&spec)))
            .transpose()?
            .flatten()
            .is_some()
        {
            model.actions_url = Some(link_model_contract::route::actions::url(
                self.proxy_port(),
                &self.url_secret()?,
                false,
            ));
        }
        let mut sections = Self::sections_of(&self.connections);
        for Wired { named: secret, .. } in self.wire_secrets(rules, &[])? {
            let Some(Some(rule)) = rules.get(&secret.name) else {
                continue;
            };
            let connection = secret.name.as_str();
            let section = &mut sections.expose_mut()[connection];
            section[&rule.field] = secret.placeholder.into_exposed().into();
            section[&rule.root] =
                link_secret_contract::route::url(self.proxy_port(), connection).into();
        }
        sections.expose_mut()["files"] = serde_json::to_value(self.files())?;
        sections.expose_mut()["model"] = serde_json::to_value(&model)?;
        let mut handed: link_harness_contract::harness::Settings =
            sections.expose().read().within("a connection's settings")?;
        handed.memory = self.memory_url();
        let folder = self.folder();
        handed.agent = Some(folder.agent);
        handed.data = Some(folder.data);
        // What Link and you know of the model, for any harness to read.
        if let Some(name) = &handed.model.name {
            handed.model_facts = link_model_contract::known(name)?;
        }
        handed.fallback = self.fallback_for_harness(&spec)?;
        if let Some(name) = handed.fallback.as_ref().and_then(|f| f.name.as_ref()) {
            handed.fallback_facts = link_model_contract::known(name)?;
        }
        handed.defaults = spec.links();
        // Who it is, for a harness keeping it in files of its own.
        handed.identity = Some(crate::identity::of(&spec.spec, &self.folder().agent)?);
        // What it remembers, for a harness writing it into its own files.
        handed.remembered = Some(crate::identity::remembered(&self.folder().agent)?);
        handed.spec = Some(spec.spec);
        // What it runs with here: its connections, and what its sandbox
        // file lets it do in its folder.
        handed.environment = Some(link_harness_contract::harness::Environment {
            folders: crate::sandbox_file::of(&self.name).folders(),
            teams: self.team_places()?,
        });
        Ok(handed)
    }

    /// The sealed secrets granted to it ([`Settings::sealed_variables`]),
    /// as `run` names them: name, host and header, never a value.
    /// An agent not yet saved acts as no service, so it has none.
    pub fn sealed_described(
        &self,
    ) -> anyhow::Result<Vec<link_harness_contract::harness::SealedSecret>> {
        if self.service.is_none() {
            return Ok(Vec::new());
        }
        Ok(self
            .sealed_variables()?
            .into_iter()
            .filter_map(|(name, wired)| {
                let rule = wired.named.rule;
                let header = rule.header?;
                let variable = format!("${name}");
                let secret = match &header.basic {
                    None => variable,
                    Some(user) => format!("<base64 of {user}:{variable}>"),
                };
                Some(link_harness_contract::harness::SealedSecret {
                    name,
                    host: rule.host,
                    header: header.name,
                    value: header.value.replace("{secret}", &secret),
                })
            })
            .collect())
    }

    /// What a harness's `needs` reads (`link_harness_contract::harness::Needs`): its
    /// settings as `configure` gets them, but without the model's key or
    /// any connection's secret, since `needs` runs outside the sandbox.
    pub fn for_needs(&self) -> anyhow::Result<link_harness_contract::harness::Settings> {
        let mut model = self.model.duplicate().unwrap_or_default();
        let spec = self
            .model
            .as_ref()
            .filter(|model| model.name.is_none())
            .map(|_| self.spec())
            .transpose()?;
        if let Some(spec) = &spec {
            model.name = Self::model_name(&model, spec);
        }
        model.api_key = Secret::default();
        speaking(&mut model);
        if self
            .model
            .as_ref()
            .map(|raw| self.model_api_in(raw, false, spec.as_ref()))
            .transpose()?
            .flatten()
            .is_some()
        {
            model.actions_url = Some(link_model_contract::route::actions::url(
                self.proxy_port(),
                &self.url_secret()?,
                false,
            ));
        }
        let mut sections = Self::sections_of(&self.connections);
        for (connection, entry) in &self.connections {
            let section = &mut sections.expose_mut()[connection.as_str()];
            for field in &entry.about.secret_fields {
                if let Some(value) = section.get_mut(field) {
                    *value = serde_json::Value::String(String::new());
                }
            }
        }
        sections.expose_mut()["files"] = serde_json::to_value(self.files())?;
        sections.expose_mut()["model"] = serde_json::to_value(&model)?;
        sections.expose().read().within("a connection's settings")
    }

    /// What a harness is handed of `connections`, by name: each connection's
    /// settings, its token among them, held whole.
    fn sections_of(
        connections: &BTreeMap<String, Connection>,
    ) -> link_secretive::Secret<link_secretive::Json> {
        let mut sections: link_secretive::Secret<link_secretive::Json> =
            serde_json::Value::Object(Default::default()).into();
        for (connection, entry) in connections {
            sections.expose_mut()[connection.as_str()] =
                entry.settings.duplicate().into_exposed().0;
        }
        sections
    }

    /// [`Self::for_harness`] with keys off the wire and a model (tests).
    #[cfg(test)]
    pub fn for_harness_unwired(&mut self) -> link_harness_contract::harness::Settings {
        self.wire_keys = Some(false);
        self.model.get_or_insert_with(Model::default);
        self.for_harness(&Rules::new()).unwrap()
    }

    /// Where its harness reaches its memory: the memory's tool on its
    /// proxy, behind it or beside it, when it has a memory.
    pub fn memory_url(&self) -> Option<String> {
        let tool = self.memory_tool()?;
        let secret = self.url_secret().ok()?;
        Some(link_sandbox_client::routes::tool_url(
            self.proxy_port(),
            &tool,
            &secret,
        ))
    }

    /// The secret its proxy's tool and local model URLs carry
    /// (`link_sandbox_client::Proxy::secret`): the agent's own, kept in
    /// its settings (600), made new at each start ([`Self::new_url_secret`])
    /// so the harness's configuration and its proxy agree for that start,
    /// and a URL a program read before is refused after.
    pub fn url_secret(&self) -> anyhow::Result<String> {
        let file = self.wires().join("url.secret");
        if let Ok(secret) = std::fs::read_to_string(&file)
            && link_sandbox_route::is_url_secret(secret.trim())
        {
            return Ok(secret.trim().to_string());
        }
        self.new_url_secret()
    }

    /// A new [`Self::url_secret`], in place of the one before: at each
    /// start, before its proxy and its harness's configuration are made.
    pub fn new_url_secret(&self) -> anyhow::Result<String> {
        let file = self.wires().join("url.secret");
        let secret = link_sandbox_route::url_secret()?;
        link_files::write_private(&file, secret.as_bytes())
            .within(format!("writing {}", file.display()))?;
        Ok(secret)
    }
}

/// The address of its own a hosted model is at, when it is at one: its
/// provider's declared address (`link`'s,
/// [`link_model_contract::providers`]), else its `base_url`, neither
/// empty nor on this machine.
pub fn address_of(model: &Model) -> Option<&str> {
    if let Some(declared) = link_model_contract::providers::declared(&model.provider) {
        return Some(&declared.base_url);
    }
    model
        .base_url
        .as_deref()
        .filter(|url| !url.is_empty() && !model.is_local() && local_port(url).is_none())
}

/// Where the account `model` is billed to buys more: its settings' own
/// page, else its provider's.
fn page_of(model: &Model) -> Option<AccountUrl> {
    let declared = || {
        link_model_contract::providers::declared(&model.provider)?
            .account_url
            .clone()
    };
    model.account_url.clone().or_else(declared)
}

/// Whether `model` is at an address set by hand, its settings' `base_url`,
/// which is never sent the key kept with it: that's its provider's, for its
/// provider's own address. It's sent [`named_secret`]'s, or none.
pub fn unkeyed(model: &Model) -> bool {
    link_model_contract::providers::declared(&model.provider).is_none()
        && address_of(model).is_some()
}

/// What a harness is handed for an address that takes no key: some won't
/// ask a hosted model with none, and an address that needs none reads none.
fn no_key() -> link_secretive::Secret {
    "none".to_string().into()
}

/// The secret named for the address `model`'s settings give it.
pub fn named_secret(model: &Model) -> Option<&str> {
    model.secret.as_deref().filter(|_| unkeyed(model))
}

/// `model` as a harness speaks to it: one of a provider at an address of
/// its own (`link`) as the API it speaks there, at that address, so any
/// harness that speaks OpenAI's speaks to it.
fn speaking(model: &mut Model) {
    if let Some(declared) = link_model_contract::providers::declared(&model.provider) {
        model.provider = declared.speaks.clone();
        model.base_url = Some(declared.base_url.clone());
    }
}
