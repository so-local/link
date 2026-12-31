//! Where a conversation is kept off this machine, and the driver keeping it.

use super::*;
use anyhow::anyhow;
use link_secretive::Duplicate;

impl Files {
    /// `agent`'s settings, as last read, shared: the store looks at them
    /// several times a call, and the file is read only once it changes.
    pub(super) fn settings(&self, agent: &Agent) -> anyhow::Result<Arc<Config>> {
        use std::os::unix::fs::MetadataExt;
        let path = self.agents.paths(agent)?.config;
        if let Some(held) = self
            .held
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(agent)
        {
            return Ok(held.clone());
        }
        let reading = || format!("reading {} (lnk agent start writes it)", path.display());
        if let Some(handed) = &self.handed
            && !path.exists()
        {
            // Never started: what the command was handed is all there is.
            return Ok(Arc::new(handed_to(Config::default(), handed)));
        }
        let (home, name) = parted(&path)?;
        let file = Held::root(home, false)
            .and_then(|home| {
                home.ok_or(std::io::ErrorKind::NotFound)?
                    .open(name, libc::O_RDONLY, 0)
            })
            .within(When(&reading))?;
        let meta = file.metadata().within(When(&reading))?;
        let stamp = (meta.dev(), meta.ino(), meta.len(), meta.modified().ok());
        let mut configs = self.configs.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((seen, config)) = configs.get(agent)
            && *seen == stamp
        {
            return Ok(config.clone());
        }
        let bytes = read_open(file, CONFIG_MAX).within(When(&reading))?;
        let mut config: Config = link_files::saved::parse_json(&bytes).within(When(&reading))?;
        if let Some(handed) = &self.handed {
            config = handed_to(config, handed);
        }
        let config = Arc::new(config);
        configs.insert(agent.clone(), (stamp, config.clone()));
        Ok(config)
    }

    /// The place `agent`'s `collection` is kept at, when its machine keeps
    /// it off this machine (reached through the storage bridge its
    /// settings hand it, as `lnk agent start` does on every machine); none
    /// when it's in its files folder, or it has no settings yet. Its
    /// settings unreadable, an error: never guessed as here.
    pub(super) fn place_off(
        &self,
        agent: &Agent,
        collection: link_store_contract::storage::Collection,
    ) -> anyhow::Result<Option<String>> {
        Ok(self
            .storage_at(agent)?
            .filter(|storage| storage.places.elsewhere(collection))
            .map(|storage| storage.places.of(collection).to_string()))
    }

    /// The other places `agent`'s machine kept its conversations at, each
    /// reached through its storage bridge.
    pub(super) fn kept_before(&self, agent: &Agent) -> anyhow::Result<Vec<String>> {
        Ok(self
            .storage_at(agent)?
            .map(|storage| storage.chats)
            .unwrap_or_default())
    }

    /// Where `agent`'s settings say its collections are kept: none where
    /// they don't, or it has none.
    fn storage_at(
        &self,
        agent: &Agent,
    ) -> anyhow::Result<Option<link_store_contract::storage::StorageAt>> {
        match self.settings(agent) {
            Ok(config) => Ok(config.storage.clone()),
            // No settings at all: nothing says it's off this machine.
            Err(err)
                if err
                    .root_cause()
                    .downcast_ref::<std::io::Error>()
                    .is_some_and(|e| e.kind() == std::io::ErrorKind::NotFound) =>
            {
                Ok(None)
            }
            Err(err) => Err(err),
        }
    }

    /// The storage bridge where `agent`'s `collection` is kept off this
    /// machine, and `agent` as it names it; none where it's in its files
    /// folder.
    pub(super) fn placed(
        &self,
        agent: &Agent,
        collection: link_store_contract::storage::Collection,
    ) -> anyhow::Result<
        Option<(
            link_store_contract::store::Bridged,
            link_store_contract::store::Agent,
        )>,
    > {
        if self.place_off(agent, collection)?.is_none() {
            return Ok(None);
        }
        self.bridge(agent).map(Some)
    }

    /// `agent`'s storage bridge, and `agent` as it names it.
    fn bridge(
        &self,
        agent: &Agent,
    ) -> anyhow::Result<(
        link_store_contract::store::Bridged,
        link_store_contract::store::Agent,
    )> {
        let config = self.settings(agent)?;
        let socket = config
            .storage
            .as_ref()
            .and_then(|s| s.socket.clone())
            .within("its storage is off this machine, and it was given no bridge to it")?;
        let key = config
            .endpoint_key
            .as_ref()
            .map(Duplicate::duplicate)
            .within("no key to prove its storage calls with")?;
        let whose = link_store_contract::store::Agent {
            id: agent.id().to_string(),
            owner: agent.owner().to_string(),
        };
        let binding = link_sandbox_binding::Binding {
            identity: link_sandbox_binding::Identity {
                agent: whose.id.clone(),
                service: agent.service().to_string(),
                owner: whose.owner.clone(),
                teams: Vec::new(),
            },
            key,
        };
        Ok((
            link_store_contract::store::Bridged { socket, binding },
            whose,
        ))
    }

    /// Store driver `name` (`lnk-<name>`), keeping what it keeps of
    /// `agent`'s in its `chats/`, and `agent` as the driver names
    /// it: through the agent's store bridge when Link runs one for that
    /// driver, each call proved with the agent's key, else run here.
    pub fn driver(
        &self,
        agent: &Agent,
        name: &str,
    ) -> anyhow::Result<(
        Box<dyn link_store_contract::store::Store>,
        link_store_contract::store::Agent,
    )> {
        let whose = link_store_contract::store::Agent {
            id: agent.id().to_string(),
            owner: agent.owner().to_string(),
        };
        // Its settings unread, it can't know whether a bridge keeps this
        // driver outside its sandbox: never guessed as none.
        let config = match self.bridged {
            true => Some(self.settings(agent).within(
                "reading the agent's settings, which say whether its store bridge runs its driver",
            )?),
            false => None,
        };
        // Its conversations kept elsewhere, through the storage bridge it
        // was handed, which runs the place's driver, and that of each place
        // they were kept at. Any other keeps what it has in
        // its `chats/`, and is run here.
        if let Some(config) = &config
            && config.storage.as_ref().is_some_and(|s| s.socket.is_some())
            && let Some(place) = self.place_off(
                agent,
                link_store_contract::storage::Collection::Conversations,
            )?
            && place == name
            && let Some((bridged, whose)) = self.placed(
                agent,
                link_store_contract::storage::Collection::Conversations,
            )?
        {
            return Ok((Box::new(bridged), whose));
        }
        if let Some(storage) = config.as_ref().and_then(|config| config.storage.as_ref())
            && storage.socket.is_some()
            && storage.chats.iter().any(|place| place == name)
        {
            let (bridge, whose) = self.bridge(agent)?;
            let place = name.to_string();
            let there = link_store_contract::store::BridgedAt { bridge, place };
            return Ok((Box::new(there), whose));
        }
        if let Some(config) = config
            && let Some(at) = config.store.as_ref().filter(|at| at.driver == name)
        {
            let key = config
                .endpoint_key
                .as_ref()
                .map(Duplicate::duplicate)
                .ok_or_else(|| {
                    link_format::refused(anyhow!(
                        "no key to prove its store calls with: lnk agent start gives one"
                    ))
                })?;
            let binding = link_sandbox_binding::Binding {
                identity: link_sandbox_binding::Identity {
                    agent: whose.id.clone(),
                    service: agent.service().to_string(),
                    owner: whose.owner.clone(),
                    teams: Vec::new(),
                },
                key,
            };
            let bridged = link_store_contract::store::Bridged {
                socket: at.socket.clone(),
                binding,
            };
            return Ok((Box::new(bridged), whose));
        }
        let paths = self.agents.paths(agent)?;
        let driver = link_store_contract::store::Driver::find(name, &paths.events)?;
        Ok((Box::new(driver), whose))
    }
}

/// `config`, its storage bridge the one a command was `handed`.
fn handed_to(config: Config, handed: &link_harness_contract::harness::HandedStorage) -> Config {
    Config {
        storage: Some(handed.storage.clone()),
        endpoint_key: Some(handed.key.duplicate()),
        store: None,
        ..config
    }
}
