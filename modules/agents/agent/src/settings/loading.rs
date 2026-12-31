//! Settings found and kept: by name or this machine's, their secrets in
//! the keychain, saved readable only by the user, and peeked at without keys.

use super::*;
use anyhow::anyhow;
use link_agent_identity::own::OwnSecret;
use link_format::WithinExt;

impl Settings {
    /// The agent a command acts on: `name` (`-a`), which must be here,
    /// else [`Settings::here`].
    pub fn resolve(name: Option<&str>) -> anyhow::Result<Self> {
        Self::resolve_with(name, Loading::Keys)
    }

    /// [`Settings::resolve`] without the keys a Mac keeps in the Keychain,
    /// for a command that uses none ([`Settings::load_without_keys`]).
    pub fn resolve_without_keys(name: Option<&str>) -> anyhow::Result<Self> {
        Self::resolve_with(name, Loading::NoKeys)
    }

    /// [`Settings::resolve`], for `lnk agent stop`: without keys, and read
    /// even where its identity is gone.
    pub fn resolve_to_stop(name: Option<&str>) -> anyhow::Result<Self> {
        Self::resolve_with(name, Loading::Removal)
    }

    /// Agent `name`, as `lnk agent delete` removes it: without keys, and
    /// read even where its identity is gone, so a half-removed agent can
    /// always be removed whole.
    pub fn resolve_for_removal(name: &str) -> anyhow::Result<Self> {
        Self::resolve_with(Some(name), Loading::Removal)
    }

    fn resolve_with(name: Option<&str>, loading: Loading) -> anyhow::Result<Self> {
        let Some(name) = name else {
            return Self::here_with(loading);
        };
        // An ID is written with its kind, `agent:<id>`, which no name has.
        let named;
        let name = match name.starts_with(&format!("{}:", super::ids::KIND)) {
            true => {
                named = Self::name_of(name)?;
                named.as_str()
            }
            false => name,
        };
        link_machine::machine::check_name(name)?;
        let here = Self::try_path_of(name)?.exists();
        // A delete cut short once its settings went is done again.
        let half_gone = loading == Loading::Removal && super::records::has_identity(name);
        if !here && !folder_here(name)? && !half_gone {
            if let Some(note) = crate::moved::of_name(name)? {
                if note.to.cloud {
                    return Err(link_format::refused(anyhow!(
                        "{name} runs on {}: lnk agent move here --agent {name} brings it back",
                        note.place()
                    )));
                }
                return Err(link_format::refused(anyhow!(
                    "{name} runs on {}: lnk agent move here --agent {name} brings it back, \
                     lnk box run {} -- agent -a {name} ... acts on it there",
                    note.place(),
                    note.to.name
                )));
            }
            return Err(link_format::refused(anyhow!(
                "no agent named {name} here: lnk agent list lists them, \
                 lnk agent create {name} makes it"
            )));
        }
        Self::load_as(name, loading)
    }

    /// Whether agent `name` is here by its identity alone, its delete cut
    /// short at its end: not one whose own note says where it went.
    pub fn half_deleted(name: &str) -> anyhow::Result<bool> {
        if Self::try_path_of(name)?.exists() {
            return Ok(false);
        }
        match super::id_of(name) {
            Some(id) => Ok(crate::moved::of_id(&id)?.is_none()),
            None => Ok(false),
        }
    }

    /// The name of the agent whose ID is `id`, `agent:<id>`: the agent
    /// here that has it, else the one a move took from here (its moved
    /// note), so a command naming it goes where a command naming it by
    /// its name does, to its placement or the place it moved to.
    pub fn name_of(id: &str) -> anyhow::Result<String> {
        let id = super::ids::parse(id)?;
        if let Some(name) = names()?
            .into_iter()
            .find(|name| super::id_of(name).as_deref() == Some(id.as_str()))
        {
            return Ok(name);
        }
        let note = crate::moved::of_id(&id)?.ok_or_else(|| {
            // An agent a cloud account hosts is out of reach logged
            // out: the module keeping the login says how to log in.
            link_format::refused(anyhow!(link_core::owner::with_logged_out(format!(
                "no agent here has the ID {}, and none moved from here: lnk agent list lists them",
                super::ids::written(&id)
            ))))
        })?;
        // Its name reaches it only while nothing else answers to that name:
        // no agent here has it now, and no later move of another agent
        // took it. Else the name is another agent's, never this one's.
        let namesake_here = Self::path_of(&note.name).exists() || folder_here(&note.name)?;
        let latest = crate::moved::of_name(&note.name)?.and_then(|n| n.id);
        if namesake_here || latest.as_deref() != Some(id.as_str()) {
            bail!(
                "{} moved to {}, and the name {} is another agent's now: act on it there",
                super::ids::written(&id),
                note.place(),
                note.name
            );
        }
        Ok(note.name)
    }

    /// This machine's only agent: none here, `lnk agent start` creates the
    /// first; several, `--agent` names one.
    pub fn here() -> anyhow::Result<Self> {
        Self::here_with(Loading::Keys)
    }

    fn here_with(loading: Loading) -> anyhow::Result<Self> {
        match names()?.as_slice() {
            // None here: one that moved away is still the agent meant,
            // and its moved note, read next, says where it went.
            [] => match away()?.as_slice() {
                [] => Err(link_format::refused(anyhow!(
                    "no agent here yet: lnk agent start creates your first"
                ))),
                [one] => Ok(Self::new(one)),
                // A question the person answers by naming one: never a
                // fault of Link's, so no issue is offered.
                many => Err(Several::refused(many, true)),
            },
            [one] => Self::load_as(one, loading),
            many => Err(Several::refused(many, false)),
        }
    }

    /// Agent `name`'s settings; a new agent when it has none.
    pub fn load(name: &str) -> anyhow::Result<Self> {
        Self::load_with(name, true)
    }

    /// Agent `name`'s settings without the keys a Mac keeps in the
    /// Keychain (they're empty), for a command that names its bots but
    /// uses no key: no `security` run, unless its settings are from
    /// before the map of connections, moved once (a bot's id can be its
    /// token's first part).
    pub fn load_without_keys(name: &str) -> anyhow::Result<Self> {
        Self::load_with(name, false)
    }

    /// Agent `name`, to stop it: [`Settings::load_without_keys`], or where
    /// its settings can't be read, which is said, its name and what this
    /// machine's records of it still say.
    pub fn load_to_stop(name: &str) -> Self {
        Self::load_without_keys(name).unwrap_or_else(|err| {
            link_format::aside_failed(
                &format!("read {name}'s settings, so it stops by what this machine keeps of it"),
                &format!("{err:#}"),
            );
            let mut settings = Self::new(name);
            super::records::apply_left(&mut settings);
            settings
        })
    }

    /// Agent `name`'s settings and records alone, no secret read on any
    /// system, for an answer no key changes (what it may reach, asked at
    /// each of its tool calls): never a call to your secrets' keeper,
    /// which a box's agents keep busy. Its keys are left empty.
    pub fn load_without_secrets(name: &str) -> anyhow::Result<Self> {
        Self::load_as(name, Loading::NoSecrets)
    }

    /// [`Self::load_without_secrets`], writing nothing: an agent whose
    /// settings are gone is an error, never one made again with defaults,
    /// and one whose sandbox file is gone is granted nothing by it.
    pub fn load_to_answer(name: &str) -> anyhow::Result<Self> {
        Self::load_as(name, Loading::ToAnswer)
    }

    fn load_with(name: &str, keys: bool) -> anyhow::Result<Self> {
        Self::load_as(
            name,
            match keys {
                true => Loading::Keys,
                false => Loading::NoKeys,
            },
        )
    }

    fn load_as(name: &str, loading: Loading) -> anyhow::Result<Self> {
        let keys = loading.keys();
        link_machine::machine::check_name(name)?;
        let path = Self::try_path_of(name)?;
        // Before anything of it is read, so one it loses meanwhile is seen.
        let (losses, stops) = crate::losses::seen(name);
        let mut settings: Self = match read_spec_text(&path) {
            Ok(text) => link_files::saved::parse::<Self>(&text)
                .within(format!("reading {}", path.display()))?,
            // An existing agent's, its identity kept where no harness
            // reaches: never a folder its files make seen in a sandbox.
            Err(err)
                if missing(&err)
                    && loading != Loading::ToAnswer
                    && super::records::has_identity(name) =>
            {
                let recreated = configuration::recreate(name)?;
                link_format::aside(link_format::Note(link_format::sentence!(
                    "Recreated the missing agent configuration with defaults: {}.",
                    link_format::Path::new(&path)
                )));
                recreated
            }
            Err(err) if missing(&err) && loading != Loading::ToAnswer => {
                return Ok(Self::new(name));
            }
            Err(err) => return Err(err).within(format!("reading {}", path.display())),
        };
        settings.name = name.to_string();
        (settings.losses, settings.stops) = (losses, stops);
        // Every agent here has its ID, reserved when it was created, in
        // this machine's records: never one made up now, which another
        // agent may have had.
        if loading == Loading::Removal {
            super::records::apply_left(&mut settings);
        } else {
            super::records::apply(&mut settings)?;
        }
        if settings.id.is_none() {
            // Removing it needs no identity: what's left of it goes.
            if loading == Loading::Removal {
                return Ok(settings);
            }
            return Err(link_format::refused(anyhow!(
                "{} has no identity here ({} is missing): lnk agent delete {name} removes \
                 what's left of it, then lnk agent create {name} makes it again",
                path.display(),
                super::records::identity_path(name).display()
            )));
        }
        // A known agent's deleted sandbox file is recreated closed.
        if loading != Loading::ToAnswer && crate::sandbox_file::recreate(name)? {
            link_format::aside(link_format::Report::warning(link_format::sentence!(
                "Recreated the missing sandbox file with closed permissions: {}.",
                link_format::Path::new(crate::sandbox_file::path(name))
            )));
        }
        // Its keys are your secrets' (`link_secret_contract`), never this
        // file's.
        for u in settings.uses() {
            settings.set_key(&u, Secret::default());
        }
        // Removing one a failed move left with no service: it was given
        // no secrets, so none is read, and what's left of it goes.
        let unserved = loading == Loading::Removal && settings.service.is_none();
        if loading.secrets() && !unserved && (keys || !link_keychain::available()) {
            let given = link_secret_contract::for_service(
                settings.service_id()?,
                link_secret_contract::Which::Own,
            )?;
            for given in given {
                if given.r#as != Use::Variable && settings.key_of(&given.r#as).is_some() {
                    settings.set_key(&given.r#as, given.value);
                }
            }
            settings.own_kept = settings.own();
        } else {
            settings.keys_left = true;
        }
        Ok(settings)
    }

    /// The credentials this agent holds here, as `lnk secret list` shows
    /// them, but those your secrets keep for it (its models' keys, its
    /// connections' tokens), which the secret module lists: its key on its
    /// bridges.
    pub fn held(&self) -> Vec<link_core::uninstall::Held> {
        use link_core::uninstall::Held;
        let name = &self.name;
        let mut held = Vec::new();
        let keyring = link_sandbox_binding::Keyring::here();
        let bound = keyring.dir().join(format!("{}.json", self.key()));
        if bound.exists() {
            held.push(Held {
                what: link_core::uninstall::CredentialKind::AgentKey.into(),
                of: format!("{name}'s, while it runs"),
                kept: format!(
                    "{} (only yours, hidden from every sandbox)",
                    bound.display()
                ),
                may: format!("Proves {name}'s calls to its bridges, as {name} alone"),
            });
        }
        held
    }

    /// What it uses keys for, each it has a section for: its model, its
    /// fallback, each connection's secret fields, and each webhook's secret
    /// (and the one before it, while it rolls).
    fn uses(&self) -> Vec<Use> {
        let mut owns = vec![OwnSecret::Model, OwnSecret::Fallback];
        for (connection, about) in &self.connections {
            for field in &about.about.secret_fields {
                owns.push(OwnSecret::Connection {
                    connection: connection.clone(),
                    field: field.clone(),
                });
            }
        }
        for (name, webhook) in &self.webhooks {
            owns.push(OwnSecret::Webhook {
                name: name.clone(),
                previous: false,
            });
            if webhook.previous_until.is_some() {
                owns.push(OwnSecret::Webhook {
                    name: name.clone(),
                    previous: true,
                });
            }
        }
        // A name the store's purposes can't hold has no key kept.
        let mut uses: Vec<Use> = owns.iter().filter_map(|o| o.to_use().ok()).collect();
        uses.retain(|u| self.key_of(u).is_some());
        uses
    }

    /// Its keys as they are now, each it has, by what it uses them for:
    /// what your secrets keep for it.
    fn own(&self) -> BTreeMap<Use, Secret> {
        self.uses()
            .into_iter()
            .filter_map(|u| self.key_of(&u).filter(|k| !k.is_empty()).map(|k| (u, k)))
            .collect()
    }

    /// The key it uses as `use`, where its section is.
    fn key_of(&self, r#use: &Use) -> Option<Secret> {
        match OwnSecret::of(r#use)? {
            OwnSecret::Model => self.model.as_ref().map(|m| m.api_key.duplicate()),
            OwnSecret::Fallback => self.fallback.as_ref().map(|m| m.api_key.duplicate()),
            OwnSecret::Connection { connection, field } => {
                self.connections.get(&connection).map(|c| {
                    c.settings.expose()[&field]
                        .as_str()
                        .unwrap_or_default()
                        .to_string()
                        .into()
                })
            }
            OwnSecret::Webhook { name, previous } => {
                self.webhooks.get(&name).map(|w| match previous {
                    false => w.secret.duplicate(),
                    true => w.previous.duplicate(),
                })
            }
        }
    }

    /// Puts `key` where it's used as `use`, where its section is.
    fn set_key(&mut self, r#use: &Use, key: Secret) {
        let Some(own) = OwnSecret::of(r#use) else {
            return;
        };
        match own {
            OwnSecret::Model => {
                if let Some(model) = &mut self.model {
                    model.api_key = key;
                }
            }
            OwnSecret::Fallback => {
                if let Some(model) = &mut self.fallback {
                    model.api_key = key;
                }
            }
            OwnSecret::Connection { connection, field } => {
                if let Some(section) = self
                    .connections
                    .get_mut(&connection)
                    .and_then(|c| c.settings.expose_mut().as_object_mut())
                {
                    // Where the connection's module reads it.
                    section.insert(field, key.expose_owned().into());
                }
            }
            OwnSecret::Webhook { name, previous } => {
                if let Some(webhook) = self.webhooks.get_mut(&name) {
                    match previous {
                        false => webhook.secret = key,
                        true => webhook.previous = key,
                    }
                }
            }
        }
    }

    /// Takes back what your secrets keep for this agent, when it leaves
    /// this machine or is removed (`link_secret_contract::forget`): an
    /// error when they stay, for the caller to report or refuse on. An
    /// agent acting as no service yet has none.
    pub fn forget_keys(&self) -> anyhow::Result<()> {
        let Some(service) = self.service.as_deref() else {
            return Ok(());
        };
        link_secret_contract::forget(service)
    }

    /// Takes back its own secrets as it leaves this machine for another
    /// (`link_secret_contract::leave`): what `lnk secret add --to` gave it
    /// stays here, granted, and is returned, for the move to say so. An
    /// error when its own stay.
    pub fn leave_keys(&self) -> anyhow::Result<Vec<link_secret_contract::Listed>> {
        let Some(service) = self.service.as_deref() else {
            return Ok(Vec::new());
        };
        link_secret_contract::leave(service)
    }

    /// [`Settings::forget_keys`], what stays said as a warning: for a
    /// removal that goes on whatever its keys do.
    pub fn forget_keys_or_warn(&self) {
        if let Err(err) = self.forget_keys() {
            link_format::aside(
                link_format::Report::warning(link_format::sentence!(
                    "{}'s keys stay in your secrets.",
                    link_format::Name::new("agent", &self.name)
                ))
                .why(link_format::Sentence::adopt(&format!("{err:#}"))),
            );
        }
    }

    /// Saves the settings. A new agent here gets its ID then (unless it
    /// came with one), a block of ports of its own, and this machine's
    /// default route unless it has one ([`Defaults`]). One already here is
    /// held meanwhile, so nothing is taken from it between the look for a
    /// loss and the write: a change that holds it already saves with
    /// [`Settings::save_held`].
    pub fn save(&mut self) -> anyhow::Result<()> {
        let _held = self.hold_here()?;
        self.save_held()
    }

    /// The agent, held while these are saved; none before its first save.
    pub(crate) fn hold_here(&self) -> anyhow::Result<Option<crate::losses::Changing>> {
        (self.path().exists() && self.id.is_some())
            .then(|| crate::losses::Changing::of(&self.name))
            .transpose()
    }

    /// [`Settings::save`], in a change that holds the agent
    /// ([`Settings::losing`]).
    pub fn save_held(&mut self) -> anyhow::Result<()> {
        link_settings::folders::need()?;
        let path = self.path();
        let known = path.exists() && self.id.is_some();
        // Never over what another command took away meanwhile.
        if known && self.lost_since() {
            return Err(link_format::refused(anyhow!(
                "something was taken from {} while this ran, so nothing was saved over it: run \
                 it again",
                self.name
            )));
        }
        // With no settings here yet, a sandbox file is none of its own.
        if !path.exists() {
            crate::sandbox_file::begin(&self.name, self.first_grants.take())?;
        } else if !known {
            crate::sandbox_file::initialize(&self.name)?;
        }
        if !known {
            // What stopped another of its name before is none of its own.
            self.stops = crate::losses::stops(&self.name);
            // Its ID was reserved when it was created (`lnk agent create`),
            // imported or migrated.
            if self.id.is_none() {
                return Err(link_format::refused(anyhow!(
                    "agent {} has no ID: lnk agent create {} makes it",
                    self.name,
                    self.name
                )));
            }
            // Every first save holds its ID in the ledger, however it came
            // (created, defined in a team, migrated, moved, restored):
            // refused when it's retired here or another agent's.
            if let Some(id) = self.agent_id() {
                super::ids::arrive(&self.name, id)?;
            }
            // Its service is minted with it, or comes with it.
            match &self.service {
                Some(service) => super::ids::SERVICES.arrive(&self.name, service)?,
                None => self.service = Some(super::ids::SERVICES.reserve()?),
            }
            if self.owner.is_none() {
                self.owner = Some(link_core::owner::current_owner()?);
            }
            self.take_ports_here()?;
            if self.upstream.is_none() {
                self.upstream = Defaults::load()?.upstream;
            }
        }
        let mut text = toml::Value::try_from(&*self)?;
        // Its keys are your secrets', never this file's.
        for r#use in self.uses() {
            let (table, field) = match OwnSecret::of(&r#use) {
                Some(OwnSecret::Model) => (text.get_mut("model"), "api_key".to_string()),
                Some(OwnSecret::Fallback) => (text.get_mut("fallback"), "api_key".to_string()),
                Some(OwnSecret::Connection { connection, field }) => (
                    text.get_mut("connections")
                        .and_then(|t| t.get_mut(&connection))
                        .and_then(|t| t.get_mut("settings")),
                    field,
                ),
                // Never in this file: its secrets are your secrets' alone.
                Some(OwnSecret::Webhook { .. }) | None => continue,
            };
            if let Some(table) = table.and_then(|t| t.as_table_mut()) {
                table.remove(&field);
            }
        }
        // Loaded without them, its keys stay as your secrets hold them,
        // but for what it no longer has (a connection disconnected).
        let agent = self.secret_agent()?;
        if self.keys_left {
            let kept = self.uses().into_iter().map(|u| (u, None)).collect();
            link_secret_contract::keep_own(&agent, kept)?;
        } else {
            let own = self.own();
            if own != self.own_kept {
                let kept = own
                    .iter()
                    .map(|(u, k)| (u.clone(), Some(k.duplicate())))
                    .collect();
                link_secret_contract::keep_own(&agent, kept)?;
                self.own_kept = own;
            }
        }
        let old = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => String::new(),
            Err(err) => return Err(err.into()),
        };
        // Its records first, so a save cut short leaves an agent with its
        // identity, whose missing settings are recreated.
        super::records::keep(self)?;
        let written = configuration::with_setup(&old, &text)?;
        link_files::write_private(&path, written.as_bytes())
            .within(format!("writing {}", path.display()))?;
        // Made here now: laid out as two folders from the start.
        if !known {
            crate::layout::lay_out(self)?;
        }
        Ok(())
    }
}

impl Settings {
    /// An agent whose files arrived here in its folders (an archive's
    /// import) adopted as a new agent: a new ID and service, this
    /// machine's owner, a block of ports and route, and its records kept,
    /// from files alone. Its Home becomes its own folder's, since a Home
    /// elsewhere isn't carried. `maker` made it. What to tell you of it.
    pub fn adopt(
        name: &str,
        was: &str,
        maker: arriving::Maker,
    ) -> anyhow::Result<(Self, Vec<String>)> {
        link_machine::machine::check_name(name)?;
        check_new_name("agents", name)?;
        ensure!(
            !super::records::has_identity(name),
            "an agent named {name} is here already"
        );
        crate::adapter::set_aside::arrives(name)?;
        let path = Self::path_of(name);
        let text = read_spec_text(&path)?;
        let mut settings: Self = link_files::saved::parse::<Self>(&text)
            .within(format!("reading {}", path.display()))?;
        // Every setting by its name, so one added to an agent's file doesn't
        // build until it's decided here.
        let Self {
            // Settled below, each left behind or said.
            behavior: _,
            files: _,
            sandbox: _,
            upstream: _,
            wire_keys: _,
            model: _,
            fallback: _,
            connections: _,
            webhooks: _,
            memory: _,
            // Each start's to say, from its `[run] let_sleep`.
            awake: _,
            // Link Harness, or it was refused before it came.
            harness: _,
            // What it was asked already: it opens nothing.
            tools_offered: _,
            meaning_offered: _,
            // Never in the file: this machine's records.
            id: _,
            service: _,
            owner: _,
            name: _,
            stopped_services: _,
            programs: _,
            port: _,
            block: _,
            webhook_port: _,
            own_kept: _,
            keys_left: _,
            first_grants: _,
            losses: _,
            stops: _,
        } = &settings;
        settings.name = name.to_string();
        // Where its model's key and its messages go is never the files' to
        // say.
        let mut notes = settings.arrive_models();
        let own = home(name);
        // Its Home, or a folder in it, came with it: the same one here.
        let was_home = Path::new("Agents").join(was).join("home");
        let came = |files: &Path| {
            let home = files
                .ancestors()
                .find(|folder| folder.ends_with(&was_home))?;
            let inside = files.strip_prefix(home).ok()?;
            let here = own
                .components()
                .chain(inside.components())
                .collect::<PathBuf>();
            crate::layout::in_home(&own, &here).then_some(here)
        };
        let mut theirs = settings.files.take();
        let mut specified = false;
        // Its spec's folder and chats, the machine's it came from.
        let mut text = text;
        let mut said = Vec::new();
        if let Some(behavior) = configuration::behavior_text(&text)? {
            let kept = arriving::behavior(&behavior, name, maker)?;
            if kept.text != behavior {
                text = configuration::with_behavior(&text, &kept.text)?;
                settings.behavior = configuration::behavior_spec(&text)?;
            }
            // Its spec's folder is the one a start works in.
            if let Some(files) = kept.files {
                theirs = Some(crate::transfer::workspace_here(&files));
                specified = true;
            }
            said = kept.notes;
        }
        settings.files = theirs.as_deref().and_then(came);
        // Its specification names the folder a start works in: this one.
        let specified = settings.files.clone().filter(|_| specified);
        if let Some(files) = theirs.filter(|_| settings.files.is_none()) {
            notes.push(arriving::home_note(
                &files.display().to_string(),
                &own.display().to_string(),
                name,
            ));
        }
        said.append(&mut notes);
        let mut notes = said;
        settings.files.get_or_insert(own.clone());
        // Its sandbox is on here, whatever it was where it came from.
        if !settings.sandbox {
            settings.sandbox = true;
            notes.push(format!(
                "It ran without its sandbox where it came from: it runs in it here unless lnk \
                 agent start --agent {name} --no-sandbox turns it off"
            ));
        }
        // Where its traffic went is the machine's it came from: here, it's
        // this machine's default.
        settings.upstream = Defaults::load()?.upstream;
        // Its archive chose its tools: none are offered on top.
        settings.tools_offered = true;
        // A connection is made here, by you: one of theirs would answer as
        // their bot, to whoever they allowed.
        for connection in std::mem::take(&mut settings.connections).into_keys() {
            let connection = arriving::shown(&connection);
            notes.push(format!(
                "Its {connection} connection wasn't carried, since its secrets never are: lnk \
                 agent connect {connection} --agent {name} makes it here"
            ));
        }
        // A webhook's secret never comes with it, so its webhooks are made
        // anew here.
        for webhook in std::mem::take(&mut settings.webhooks).into_keys() {
            notes.push(format!(
                "Its webhook {webhook} wasn't carried, since its secret never is: lnk agent \
                 webhook create {webhook} --agent {name} makes it here"
            ));
        }
        if let Some(engine) = &settings.memory {
            notes.push(arriving::memory(engine, name));
        }
        let mut written = configuration::with_setup(&text, &toml::Value::try_from(&settings)?)?;
        if let Some(files) = specified {
            written = configuration::with_workspace(&written, &files)?;
        }
        link_files::write_private(&path, written.as_bytes())
            .within(format!("writing {}", path.display()))?;
        crate::layout::lay_out(&settings)?;
        // Its records last: until then it isn't an agent here, so one that
        // failed is no ghost in the list.
        let id = super::ids::reserve()?;
        super::ids::arrive(name, &id)?;
        settings.id = Some(super::ids::workload(&id)?);
        settings.service = Some(super::ids::SERVICES.reserve()?);
        settings.owner = Some(link_core::owner::current_owner()?);
        settings.take_ports_here()?;
        super::records::keep(&settings)?;
        Ok((settings, notes))
    }
}

fn missing(err: &anyhow::Error) -> bool {
    err.chain().any(|cause| {
        cause
            .downcast_ref::<std::io::Error>()
            .is_some_and(|err| err.kind() == std::io::ErrorKind::NotFound)
    })
}

/// What of an agent's settings needs no key, read without the Keychain.
#[derive(Default)]
pub struct Peek {
    /// [`Settings::block`].
    pub block: Option<u16>,
    /// [`Settings::port`].
    pub port: Option<u16>,
    /// [`Settings::webhook_port`].
    pub webhook_port: Option<u16>,
}

/// Agent `name`'s [`Peek`]; nothing when it has no records here.
pub fn peek(name: &str) -> anyhow::Result<Peek> {
    link_machine::machine::check_name(name)?;
    let here = super::records::here(name)?;
    Ok(Peek {
        block: here.block,
        port: here.port,
        webhook_port: here.webhook_port,
    })
}

/// The agents that moved away from this machine, by name, none of them
/// here again: each one's latest moved note says where it went.
pub fn away() -> anyhow::Result<Vec<String>> {
    let here = names()?;
    let mut away: Vec<String> = crate::moved::notes()?
        .into_iter()
        .map(|note| note.name)
        .filter(|name| !here.contains(name))
        .collect();
    away.sort();
    away.dedup();
    Ok(away)
}

/// The names of this machine's agents (each folder in the Link folder's
/// `Agents` holding settings), sorted.
pub fn names() -> anyhow::Result<Vec<String>> {
    names_beside(&crate::moved::notes()?)
}

/// [`names`] for what goes on past a moved agent's note it can't read, as
/// removing every agent does, with why each couldn't be read, naming its
/// file. An agent only such a note says is elsewhere is among them.
pub fn names_and_unreadable() -> anyhow::Result<(Vec<String>, Vec<anyhow::Error>)> {
    let read = crate::moved::listed()?;
    Ok((names_beside(&read.notes)?, read.unreadable))
}

/// The agents here, by the `notes` of those that moved away.
fn names_beside(notes: &[crate::moved::Note]) -> anyhow::Result<Vec<String>> {
    // An agent whose latest move took it to a cloud account that runs
    // agents: its Home's folder here is where its files are pulled to and
    // pushed from (`lnk storage`), never an agent here.
    let hosted = |name: &str| {
        notes
            .iter()
            .rev()
            .find(|note| note.name == name)
            .is_some_and(|note| note.to.cloud)
    };
    let mut names = Vec::new();
    use link_files::layout::Home;
    for dir in [Home::Agents.try_path()?, Home::AgentSettings.try_path()?] {
        let entries = match std::fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => continue,
            Err(err) => return Err(err).within(format!("reading {}", dir.display())),
        };
        for entry in entries {
            let entry = entry?;
            let path = entry.path();
            if entry.file_type()?.is_dir()
            && (configuration_of(&entry.file_name().to_string_lossy()).join(SETTINGS_FILE).is_file()
                || (path.join("home").is_dir()
                    && !hosted(&entry.file_name().to_string_lossy())
                    && crate::moved::lent::left(&entry.file_name().to_string_lossy())?.is_empty())
                || path.file_name().and_then(|name| name.to_str()).is_some_and(super::records::has_identity))
            && let Some(name) = path.file_name().and_then(|s| s.to_str())
            // One named before Link's words were refused (`home`) too: its
            // ports and ID are its own still.
            && link_machine::machine::check_shape(name).is_ok()
            {
                names.push(name.to_string());
            }
        }
    }
    names.sort();
    names.dedup();
    Ok(names)
}

/// Whether agent `name`'s own folder is here, and still an agent's.
fn folder_here(name: &str) -> anyhow::Result<bool> {
    Ok(agent_dir(name).is_dir() && crate::moved::lent::left(name)?.is_empty())
}

/// How a command reads an agent's settings.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Loading {
    /// With the keys a Mac keeps in the Keychain.
    Keys,
    /// Without them, for a command that uses none.
    NoKeys,
    /// As `lnk agent stop` and `delete` need it: no keys, and its identity
    /// may be gone.
    Removal,
    /// No secret read anywhere, for an answer no key changes.
    NoSecrets,
    /// As [`Loading::NoSecrets`], writing nothing either.
    ToAnswer,
}

impl Loading {
    fn keys(self) -> bool {
        self == Loading::Keys
    }

    fn secrets(self) -> bool {
        !matches!(self, Loading::NoSecrets | Loading::ToAnswer)
    }
}

/// Several agents and none named: a question the person answers by naming
/// one, never a fault of Link's.
#[derive(Debug)]
pub struct Several {
    names: Vec<String>,
    /// Whether they all moved away from this machine.
    away: bool,
}

impl Several {
    fn refused(names: &[String], away: bool) -> anyhow::Error {
        link_format::refused(anyhow::Error::new(Several {
            names: names.to_vec(),
            away,
        }))
    }

    /// What `found` holds, its failure as a report `out` can say
    /// ([`Several::report`]).
    pub fn chosen<T>(
        out: &link_format::Out,
        found: anyhow::Result<T>,
    ) -> Result<T, link_format::Report> {
        found.map_err(|err| Several::report(err, out.typed()))
    }

    /// `err` as a report. Several agents to choose from has the command
    /// `typed` again as its Next, with the flag that names one.
    pub fn report(err: anyhow::Error, typed: link_format::Command) -> link_format::Report {
        use link_format::{Exit, Name, Report, Value, sentence};
        let several = err
            .downcast_ref::<link_format::Refused>()
            .and_then(|refused| refused.0.downcast_ref::<Several>());
        let Some(several) = several else {
            return Report::from(err);
        };
        let names = Value::List(
            several
                .names
                .iter()
                .map(|name| Value::from(Name::new("agent", name)))
                .collect(),
        );
        Report::error(match several.away {
            true => sentence!("Say which agent, of those that moved away: {}.", names),
            false => sentence!("Say which agent, of those on this machine: {}.", names),
        })
        .exit(Exit::Usage)
        .next(typed.and("--agent <name>"), "name the one you mean")
    }
}

impl std::fmt::Display for Several {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (count, names) = (self.names.len(), self.names.join(", "));
        match self.away {
            true => write!(
                f,
                "this machine's {count} agents moved away ({names}): name one with --agent <name>"
            ),
            false => write!(
                f,
                "this machine has {count} agents ({names}): name one with --agent <name>"
            ),
        }
    }
}

impl std::error::Error for Several {}
