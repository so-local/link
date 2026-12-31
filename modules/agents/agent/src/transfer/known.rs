//! What this machine last knew of an agent that left it, and what the
//! agent comes home with. The machine it was on writes the stream, so
//! nothing in it alone lets the agent run commands as you, be messaged by
//! somebody new or answer in your place: each is as it was when it left.
//! Every other change made there comes along, and is said.

use super::*;

use crate::settings::arriving::{self, shown};
use link_agent_spec::{Schedule, Spec};
use link_harness_contract::asp::schedules::{
    Destination, DestinationOwner, DestinationThread, When,
};
use std::collections::BTreeSet;

/// A connection as it left, but its secrets.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Connected {
    /// Its settings, who may message it among them.
    settings: serde_json::Map<String, serde_json::Value>,
    /// The names of its secret settings, left out of `settings`.
    secrets: Vec<String>,
}

/// An agent's settings as it left this machine, none of them secret.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Known {
    /// Its spec, when it had one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    spec: Option<String>,
    #[serde(default)]
    connections: BTreeMap<String, Connected>,
    /// Its memory engine, when it had one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    memory: Option<String>,
    /// Each message scheduled for it, its digest by its ID ([`jobs`]).
    #[serde(default)]
    jobs: BTreeMap<String, String>,
    /// The chats it was in, or answered.
    #[serde(default)]
    chats: BTreeSet<String>,
    /// A team's file, when a team left, for an account that runs it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub team: Option<String>,
}

link_files::specification!(Known, include_str!("known.schema.toml"));

/// What agents that left were, which an upgrade converts.
pub(crate) fn saved() -> link_files::upgrade::Saved {
    link_files::upgrade::Saved::of::<Known>()
}

fn path(id: &str) -> anyhow::Result<PathBuf> {
    link_machine::machine::check_id(id)?;
    Ok(crate::moved::dir().join(format!("{id}.known")))
}

impl Known {
    /// `agent` as it is here now.
    pub fn of(agent: &Settings) -> anyhow::Result<Self> {
        let connections = agent
            .connections
            .iter()
            .map(|(name, connection)| {
                let secrets = connection.about.secret_fields.clone();
                let settings = without(connection, &secrets)
                    .within(format!("reading {}'s {name} connection", agent.name))?;
                Ok((name.clone(), Connected { settings, secrets }))
            })
            .collect::<anyhow::Result<_>>()?;
        let (jobs, chats) = jobs::known(agent)?;
        Ok(Self {
            spec: agent
                .own_spec()?
                .map(|spec| link_spec::print_spec(&portable(spec)))
                .transpose()?,
            connections,
            memory: agent.memory.clone(),
            jobs,
            chats,
            team: None,
        })
    }

    /// `agent` as it leaves, kept for its return before anything of it
    /// goes. A departure tried again keeps what its first try found: by
    /// then part of the agent is gone.
    pub fn leaving(agent: &Settings) -> anyhow::Result<Self> {
        let id = agent.agent_id().within("the agent has no ID")?;
        if let Some(first) = Self::load(id)? {
            return Ok(first);
        }
        let known = Self::of(agent)?;
        known.keep(id)?;
        Ok(known)
    }

    /// A team, by its `file` here now.
    pub fn of_team(file: &str) -> Self {
        Self {
            team: Some(file.to_string()),
            ..Self::default()
        }
    }

    /// Kept for the return of agent or team `id`. Any of an agent that's
    /// neither here nor noted away goes: it was deleted where it went, or
    /// forgotten.
    pub fn keep(&self, id: &str) -> anyhow::Result<()> {
        forget_strays()?;
        let path = path(id)?;
        link_files::create_private_dir(&crate::moved::dir())?;
        link_files::saved::write(&path, self).within(format!("writing {}", path.display()))
    }

    /// What agent `id` was when it left, none when it never left from
    /// here. A file that can't be read refuses, never taken for none.
    pub fn load(id: &str) -> anyhow::Result<Option<Self>> {
        let path = path(id)?;
        if !path.exists() {
            return Ok(None);
        }
        link_files::saved::read(&path)
            .within(format!("reading {}", path.display()))
            .map(Some)
    }

    /// What agent `id` is held to as it comes home: what it left with,
    /// nothing at all when only its note is here, and none for one that
    /// never left from here.
    pub fn held_to(id: &str) -> anyhow::Result<Option<Self>> {
        if let Some(known) = Self::load(id)? {
            return Ok(Some(known));
        }
        Ok(crate::moved::of_id(id)?.map(|_| Self::default()))
    }

    /// Agent `id` is here again, or gone.
    pub fn forget(id: &str) -> anyhow::Result<()> {
        let path = path(id)?;
        match std::fs::remove_file(&path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                Err(e).within(format!("removing {}", path.display()))
            }
            _ => Ok(()),
        }
    }
}

/// Removes what's kept of an agent that's neither here, still leaving, nor
/// noted away, and of a team with no member away.
fn forget_strays() -> anyhow::Result<()> {
    let dir = crate::moved::dir();
    let entries = match std::fs::read_dir(&dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e).within(format!("reading {}", dir.display())),
    };
    let here: BTreeSet<String> = crate::settings::names()?
        .iter()
        .filter_map(|name| crate::settings::id_of(name))
        .collect();
    for entry in entries {
        let path = entry.within(format!("reading {}", dir.display()))?.path();
        let id = match (path.extension(), path.file_stem().and_then(|s| s.to_str())) {
            (Some(kind), Some(id)) if kind == "known" => id,
            _ => continue,
        };
        if link_machine::machine::check_id(id).is_err()
            || here.contains(id)
            || crate::moved::of_id(id)?.is_some()
        {
            continue;
        }
        let team = Known::load(id)?.and_then(|known| known.team);
        let mut away = false;
        if let Some(team) = team {
            for member in link_agent_spec::parse_team(&team)?.members.values() {
                away |= crate::moved::of_id(&member.id)?.is_some();
            }
        }
        if !away {
            Known::forget(id)?;
        }
    }
    Ok(())
}

/// `connection`'s settings but the ones `secrets` names.
fn without(
    connection: &crate::connections::Connection,
    secrets: &[String],
) -> anyhow::Result<serde_json::Map<String, serde_json::Value>> {
    let mut settings = connection
        .settings
        .expose()
        .as_object()
        .cloned()
        .within("a connection's settings are no table")?;
    for secret in secrets {
        settings.remove(secret);
    }
    Ok(settings)
}

/// A spec that came, held to `known`, the one this machine last had of
/// agent `agent` (none: it had none, or never had the agent), and what to
/// say of it. A schedule answers only in one of `chats`, or where one
/// here answered.
pub fn settle_spec(
    came: &str,
    known: Option<&str>,
    chats: &BTreeSet<String>,
    agent: &str,
) -> anyhow::Result<(String, Vec<String>)> {
    const MCP: &str = "mcp";
    let had = known.map(link_agent_spec::parse).transpose()?;
    let spec = link_agent_spec::parse(came)?;
    let mut text = came.to_string();
    let mut notes = Vec::new();
    let on = |spec: &Spec| spec.tool(MCP).enabled == Some(true);
    if on(&spec) && !had.as_ref().is_some_and(on) {
        text = link_agent_spec::without(&text, &["tool", MCP, "enabled"])?;
        notes.push(format!(
            "It came with Link MCP, which runs any Local Link command as you, outside its \
             sandbox, and never had it here: it's off until lnk agent tool add mcp --agent \
             {agent} gives it"
        ));
    }
    let could = had
        .as_ref()
        .map(|spec| spec.message_access().message)
        .unwrap_or_default();
    let (shared, new): (Vec<_>, Vec<_>) = spec
        .message_access()
        .message
        .into_iter()
        .partition(|chat| could.contains(chat));
    if !new.is_empty() {
        text = link_agent_spec::with_message_access(&text, &shared)?;
        let said = new.iter().map(|chat| {
            format!(
                "Everyone in {} could message it where it was: none can here until lnk agent \
                 share add {} --agent {agent} shares it",
                shown(chat.as_str()),
                shown(chat.connection())
            )
        });
        notes.extend(arriving::few(said.collect(), |more| {
            format!(
                "And everyone in {more} more chats could message it where it was: none can here"
            )
        }));
    }
    if spec.approvals != had.as_ref().and_then(|spec| spec.approvals.clone()) {
        text = match known {
            Some(known) => link_agent_spec::with_table_of(&text, "approvals", known)?,
            None => link_agent_spec::without(&text, &["approvals"])?,
        };
        notes.push(format!(
            "What a question you leave unanswered becomes was changed where it was: it's as it \
             was here until lnk agent start --agent {agent} --approvals.domains changes it"
        ));
    }
    let was: BTreeMap<Vec<&str>, &link_agent_spec::Tool> =
        had.iter().flat_map(arriving::every_tool).collect();
    let is: BTreeMap<Vec<&str>, &link_agent_spec::Tool> =
        arriving::every_tool(&spec).into_iter().collect();
    let none = link_agent_spec::Tool::default();
    let mut tools = Vec::new();
    for at in was
        .keys()
        .chain(is.keys().filter(|at| !was.contains_key(*at)))
    {
        let of = |tables: &BTreeMap<Vec<&str>, &link_agent_spec::Tool>| {
            (*tables.get(at).unwrap_or(&&none)).clone()
        };
        let (held, said) = hold_tool(&text, at, &of(&is), &of(&was), agent)?;
        text = held;
        tools.extend(said);
    }
    notes.extend(arriving::few(tools, |more| {
        format!(
            "And {more} more of what its tools do without you are as they were here: lnk agent \
             spec show {agent} shows each"
        )
    }));
    let (held, said) = settle_schedules(&text, had.as_ref(), chats, agent)?;
    text = held;
    notes.extend(said);
    let settled = link_agent_spec::parse(&text)?;
    match had {
        Some(had) => {
            // A program is said by what it runs, never by its key.
            let in_words: BTreeMap<String, String> = arriving::every_tool(&settled)
                .into_iter()
                .flat_map(|(at, tool)| {
                    let at = at.join(".");
                    arriving::tool_acts(tool)
                        .into_iter()
                        .map(move |(words, key)| (format!("{at}.{key}"), words))
                })
                .collect();
            let (was, is) = (
                link_agent_spec::leaves(&had)?,
                link_agent_spec::leaves(&settled)?,
            );
            // A key left unsaid is Link's default, unless one starts from
            // nothing.
            let bare = Some(link_agent_spec::Extends::None);
            let link = match had.extends == bare || settled.extends == bare {
                true => BTreeMap::new(),
                false => link_agent_spec::leaves(&link_agent_spec::link())?,
            };
            let keys: std::collections::BTreeSet<&String> = was.keys().chain(is.keys()).collect();
            let changed: Vec<String> = keys
                .into_iter()
                // Where it works is settled apart (`settle_workspace`), and
                // each schedule said on its own.
                .filter(|key| !["run.files", "schedules"].contains(&key.as_str()))
                .filter(|key| {
                    let of = |set: &BTreeMap<String, toml::Value>| {
                        set.get(*key).or_else(|| link.get(*key)).cloned()
                    };
                    of(&was) != of(&is)
                })
                .map(|key| in_words.get(key).unwrap_or(key).clone())
                .collect();
            if !changed.is_empty() {
                notes.push(format!(
                    "Its settings changed where it was, and it keeps the changes: {}. lnk agent \
                     spec show {agent} shows each",
                    arriving::listed(&changed)
                ));
            }
        }
        None => {
            notes.extend(arriving::acting(&settled, agent));
            notes.extend(arriving::kept(
                &settled,
                agent,
                "It came with settings this machine never had",
            )?);
        }
    }
    Ok((text, notes))
}

/// `text`, a spec that came, with what `tool`, its table at `at`, lets
/// act without its owner held to `was`, the same table here, and what to
/// say of it. What the other machine narrowed stays narrow. A key it
/// removed is as it was here: with none, a team's or Link's own would do.
fn hold_tool(
    text: &str,
    at: &[&str],
    tool: &link_agent_spec::Tool,
    was: &link_agent_spec::Tool,
    agent: &str,
) -> anyhow::Result<(String, Vec<String>)> {
    use link_agent_spec::declared::AgentSchedulerRecurring::Allow;
    let mut text = text.to_string();
    let mut notes = Vec::new();
    let key = |leaf: &'static str| [at, &[leaf]].concat();
    let had = was.strangers.clone().unwrap_or_default();
    let (kept, new): (Vec<String>, Vec<String>) = tool
        .strangers
        .iter()
        .flatten()
        .cloned()
        .partition(|name| had.contains(name));
    if !new.is_empty() {
        let kept = (!kept.is_empty()).then(|| toml::Value::from(kept));
        text = link_agent_spec::with_value(&text, &key("strangers"), kept.as_ref())?;
        notes.push(format!(
            "A stranger, such as a webhook, could have it use {} where it was: none can here \
             until lnk agent start --agent {agent} --{} names each",
            arriving::listed(&new),
            key("strangers").join(".")
        ));
    }
    for (leaf, was, removed) in [
        (
            "strangers",
            was.strangers.clone().map(toml::Value::from),
            tool.strangers.is_none(),
        ),
        (
            "recurring",
            was.recurring.map(toml::Value::try_from).transpose()?,
            tool.recurring.is_none(),
        ),
        (
            "program",
            was.program.clone().map(toml::Value::from),
            tool.program.is_none(),
        ),
        (
            "enabled",
            (at == ["tool", "mcp"] && was.enabled == Some(false)).then_some(false.into()),
            tool.enabled.is_none(),
        ),
    ] {
        if let Some(was) = was.filter(|_| removed) {
            text = link_agent_spec::with_value(&text, &key(leaf), Some(&was))?;
            // Link's own default, unsaid, is no change to say.
            let link = link_agent_spec::leaves(&link_agent_spec::link())?;
            if link.get(&key(leaf).join(".")) == Some(&was) {
                continue;
            }
            notes.push(format!(
                "Its {} was removed where it was: it's as it was here. lnk agent spec show \
                 --agent {agent} shows it",
                shown(&key(leaf).join("."))
            ));
        }
    }
    if tool.recurring == Some(Allow) && was.recurring != Some(Allow) {
        let asked = was.recurring.map(toml::Value::try_from).transpose()?;
        text = link_agent_spec::with_value(&text, &key("recurring"), asked.as_ref())?;
        notes.push(format!(
            "It started recurring schedules without asking where it was: it asks you here until \
             lnk agent start --agent {agent} --{} allow",
            key("recurring").join(".")
        ));
    }
    if let Some(program) = &tool.program
        && was.program.as_ref() != Some(program)
    {
        let known = was.program.clone().map(toml::Value::from);
        text = link_agent_spec::with_value(&text, &key("program"), known.as_ref())?;
        notes.push(format!(
            "Its browser was made the program {} where it was: it's as it was here until lnk \
             agent start --agent {agent} --{} <path> names another",
            shown(program),
            key("program").join(".")
        ));
    }
    Ok((text, notes))
}

/// `text`, a spec that came, with each schedule it hadn't in `had`, or had
/// otherwise, said in words, and answering its owner where it would answer
/// in a chat that's in none of `chats` and no schedule here answered in.
fn settle_schedules(
    text: &str,
    had: Option<&Spec>,
    chats: &BTreeSet<String>,
    agent: &str,
) -> anyhow::Result<(String, Vec<String>)> {
    let of = |spec: &Spec| spec.schedules.clone().unwrap_or_default();
    let was: Vec<Schedule> = had.map(of).unwrap_or_default();
    let mut schedules = of(&link_agent_spec::parse(text)?);
    let mut notes = Vec::new();
    let mut held = false;
    for schedule in &mut schedules {
        if was.contains(schedule) {
            continue;
        }
        let when = match &schedule.when {
            When::Cron(cron) => format!("on {} ({})", shown(&cron.cron), shown(&cron.zone)),
            When::Every(every) => format!("every {} seconds", every.seconds),
            When::At(_) => "once".into(),
        };
        let mut goes = String::new();
        if let Destination::Thread(DestinationThread { thread }) = &schedule.to {
            let known = !jobs::is_outside(thread)
                || chats.contains(thread)
                || was.iter().any(|was| was.to == schedule.to);
            goes = match known {
                true => format!(" It answers in {}.", shown(thread)),
                false => format!(
                    " It answered in {}, which it wasn't in here: it answers you.",
                    shown(thread)
                ),
            };
            if !known {
                schedule.to = Destination::Owner(DestinationOwner { connection: None });
                held = true;
            }
        }
        notes.push(format!(
            "Its schedule {} was {} where it was, and messages it {when}, without you: \"{}\".{goes} \
             lnk agent spec show {agent} shows it",
            shown(&schedule.name),
            match was.iter().any(|was| was.name == schedule.name) {
                true => "changed",
                false => "made",
            },
            arriving::brief(&schedule.message)
        ));
    }
    let mut notes = arriving::few(notes, |more| {
        format!(
            "And {more} more of its schedules were made or changed where it was, and message it \
             without you: lnk agent spec show {agent} shows each"
        )
    });
    let gone: Vec<&String> = was
        .iter()
        .filter(|was| !schedules.iter().any(|now| now.name == was.name))
        .map(|was| &was.name)
        .collect();
    if !gone.is_empty() {
        notes.push(format!(
            "It has no schedule {} any more: it went where it was",
            arriving::listed(&gone)
        ));
    }
    let text = match held {
        true => link_agent_spec::with_schedules(text, &schedules)?,
        false => text.to_string(),
    };
    Ok((text, notes))
}

/// A team's file that came, held to `known`, the one this machine last
/// had of it (none: it never had the team), and what to say of it: what
/// its members share and each member's own as an agent's spec is
/// ([`settle_spec`]), and none of them another account's agent. Its lead,
/// members and memory come as they are, each change said. `names` are its
/// agents' names here, by ID.
pub fn settle_team(
    came: &str,
    known: Option<&str>,
    names: &BTreeMap<String, String>,
) -> anyhow::Result<(String, Vec<String>)> {
    let team = link_agent_spec::parse_team(came)?;
    if let Some((name, _)) = team.members.iter().find(|(_, m)| m.owner.is_some()) {
        bail!("member {name} came as another account's agent: not taken");
    }
    let had = known.map(link_agent_spec::parse_team).transpose()?;
    let mut table: toml::Table = toml::from_str(came)?;
    let was: toml::Table = known.map(toml::from_str).transpose()?.unwrap_or_default();
    // A team's file holds opinions without the schema an agent's spec names.
    let schema = <Spec as link_files::schema::Specification>::format().current;
    let mut notes = Vec::new();
    let mut held = false;
    let mut opinions = vec![(
        vec!["settings"],
        "<member>".to_string(),
        "From its members' shared opinions".to_string(),
    )];
    for (name, member) in &team.members {
        opinions.push((
            vec!["member", name],
            names.get(&member.id).unwrap_or(name).clone(),
            format!("From member {name}"),
        ));
    }
    for (at, agent, whose) in opinions {
        let inside = |table: &toml::Table| -> anyhow::Result<Option<String>> {
            let mut value = Some(table);
            for key in &at {
                value = value.and_then(|t| t.get(*key)?.as_table());
            }
            value
                .and_then(|t| t.get("agent")?.as_table())
                .map(|opinions| {
                    let mut opinions = opinions.clone();
                    opinions.insert("schema".into(), i64::from(schema).into());
                    Ok(toml::to_string(&opinions)?)
                })
                .transpose()
        };
        let was = inside(&was)?;
        let text = match inside(&table)? {
            Some(text) => text,
            // A member's own, all removed: what the team shares would do.
            None if was.is_some() && at[0] == "member" => format!("schema = {schema}\n"),
            None => continue,
        };
        let (text, said) = settle_opinions(&text, was.as_deref(), &agent)
            .within(format!("reading {}", at.join(".")))?;
        notes.extend(said.into_iter().map(|note| format!("{whose}: {note}")));
        let Some(text) = text else { continue };
        held = true;
        let mut inner = &mut table;
        for key in &at {
            inner = inner
                .get_mut(*key)
                .and_then(toml::Value::as_table_mut)
                .within("the team's file lost a table")?;
        }
        let mut settled: toml::Table = toml::from_str(&text)?;
        settled.remove("schema");
        match settled.is_empty() {
            true => inner.remove("agent"),
            false => inner.insert("agent".into(), settled.into()),
        };
        // Shared opinions with none left are no table: an empty one is
        // refused.
        if table
            .get("settings")
            .and_then(toml::Value::as_table)
            .is_some_and(toml::Table::is_empty)
        {
            table.remove("settings");
        }
    }
    if let Some(had) = &had {
        notes.extend(team_changed(&team, had));
    }
    let text = match held {
        true => link_agent_spec::team_text_listed(&table, &link_agent_spec::listed_members(came)?)?,
        false => came.to_string(),
    };
    Ok((text, notes))
}

/// [`settle_spec`] of opinions in a team's file, which nothing else holds
/// to the folder an agent works in here. No text when they're as they
/// came.
fn settle_opinions(
    came: &str,
    known: Option<&str>,
    agent: &str,
) -> anyhow::Result<(Option<String>, Vec<String>)> {
    let files = |text: &str| -> anyhow::Result<Option<PathBuf>> {
        Ok(link_agent_spec::parse(text)?.run.and_then(|run| run.files))
    };
    let mut text = came.to_string();
    let mut notes = Vec::new();
    if let Some(folder) = files(came)?
        && Some(&folder) != known.map(files).transpose()?.flatten().as_ref()
    {
        text = match known {
            Some(known) => link_agent_spec::with_table_of(&text, "run", known)?,
            None => link_agent_spec::without(&text, &["run", "files"])?,
        };
        notes.push(format!(
            "Its Home was made {} where it was: it's as it was here until lnk agent start --agent \
             {agent} --run.files <folder> changes it",
            shown(&folder.display().to_string())
        ));
    }
    let (text, said) = settle_spec(&text, known, &BTreeSet::new(), agent)?;
    notes.extend(said);
    Ok(((text != came).then_some(text), notes))
}

/// What of `team` isn't as it was in `had`, but the opinions
/// [`settle_team`] holds, in one note.
fn team_changed(team: &link_agent_spec::Team, had: &link_agent_spec::Team) -> Option<String> {
    // Every field by its name, so one added to a team's file doesn't
    // build until it's decided here.
    let link_agent_spec::Team {
        id: _,
        name: _,
        members,
        lead,
        // Placed here again, never where the file says.
        shared: _,
        // None: no member is another account's.
        access: _,
        settings: link_agent_spec::TeamSettings { agent: _, memory },
    } = team;
    let mut changed = Vec::new();
    if *lead != had.lead {
        changed.push(match lead {
            Some(lead) => format!("its lead is {lead}"),
            None => "it has no lead".into(),
        });
    }
    for (name, member) in members {
        match had.members.get(name) {
            Some(was) if was.id == member.id => {
                if was.purpose != member.purpose {
                    changed.push(format!("what member {name} is for"));
                }
            }
            _ => changed.push(format!("member {name} joined")),
        }
    }
    for name in had.members.keys().filter(|n| !members.contains_key(*n)) {
        changed.push(format!("member {name} left"));
    }
    if *memory != had.settings.memory {
        changed.push(match memory.enabled {
            true => "its memory's settings, which is on".into(),
            false => "its memory's settings, which is off".into(),
        });
    }
    (!changed.is_empty()).then(|| {
        format!(
            "The team changed where it was, and keeps the changes: {}. lnk agent team show {} \
             shows it",
            arriving::listed(&changed),
            team.name
        )
    })
}

/// `connection`, which came, as it left (`was`), its secrets as they came;
/// and the settings of it that came changed.
fn as_it_left(
    connection: &crate::connections::Connection,
    was: &Connected,
) -> anyhow::Result<(serde_json::Value, Vec<String>)> {
    let came = without(connection, &was.secrets)?;
    let names: std::collections::BTreeSet<&String> =
        came.keys().chain(was.settings.keys()).collect();
    let changed = names
        .into_iter()
        .filter(|name| came.get(*name) != was.settings.get(*name))
        .cloned()
        .collect();
    let mut settings = was.settings.clone();
    for secret in &was.secrets {
        if let Some(value) = connection.settings.expose().get(secret) {
            settings.insert(secret.clone(), value.clone());
        }
    }
    Ok((settings.into(), changed))
}

impl Incoming {
    /// Holds what came, from a machine this one doesn't vouch for, to
    /// what this machine last `known` of the agent ([`settle_spec`]), and
    /// returns what to say of it. A connection it left with keeps who may
    /// message it, and one it didn't is left out. For an agent this
    /// machine never had, each connection comes, said with who it lets
    /// message it. So is what's scheduled for it
    /// ([`jobs`]).
    pub fn settle_home(&mut self, known: Option<&Known>) -> anyhow::Result<Vec<String>> {
        // Every field by its name, so one added to a stream doesn't build
        // until it's decided here.
        let Manifest {
            // Held and said, below.
            spec: _,
            connected: _,
            memory: _,
            // Settled where each lands: `settle_model`, `settle_sandbox`,
            // and what this machine's own modules say of each state.
            model: _,
            fallback: _,
            sandbox: _,
            state: _,
            connections: _,
            harness: _,
            bucket: _,
            // Who it is, checked as it's admitted.
            agent: _,
            // The stream's own, and what opens nothing.
            format: _,
            phase: _,
            move_id: _,
            removed: _,
            version: _,
            picture: _,
            schedules: _,
            // Merged with those here as it's put in place.
            stops: _,
            activations: _,
        } = &self.manifest;
        // Whose each held message is, it alone says.
        self.most = Standing::Member;
        let agent = self.manifest.agent.name.clone();
        let none = Known::default();
        let chats = &known.unwrap_or(&none).chats;
        let mut notes = Vec::new();
        if let Some(came) = &self.manifest.spec {
            let was = known.and_then(|known| known.spec.as_deref());
            let (text, said) = settle_spec(came, was, chats, &agent)?;
            self.manifest.spec = Some(text);
            notes.extend(said);
        }
        let mut connected = BTreeMap::new();
        let mut said = Vec::new();
        for (name, mut connection) in std::mem::take(&mut self.manifest.connected) {
            // A name no connection has is left out as it's described here.
            if crate::connections::check_name(&name).is_err() {
                connected.insert(name, connection);
                continue;
            }
            match known.map(|known| known.connections.get(&name)) {
                None => {
                    let allowed = connection
                        .settings
                        .expose()
                        .get("allowed_users")
                        .map(|users| match users.as_array() {
                            Some(users) => arriving::listed(users.iter().map(|user| {
                                user.as_str()
                                    .map_or_else(|| user.to_string(), str::to_string)
                            })),
                            None => shown(&users.to_string()),
                        })
                        .unwrap_or_else(|| "nobody by name".into());
                    said.push(format!(
                        "It came connected to {name}, which lets these message it: {allowed}. lnk \
                         agent disconnect {name} --agent {agent} takes it away"
                    ));
                }
                Some(None) => {
                    said.push(format!(
                        "It was connected to {name} where it was, and not here: left out until \
                         lnk agent connect {name} --agent {agent} connects it"
                    ));
                    continue;
                }
                Some(Some(was)) => {
                    let (settings, changed) = as_it_left(&connection, was)?;
                    if !changed.is_empty() {
                        said.push(format!(
                            "Its {name} connection was changed where it was ({}): it's as it was \
                             here until lnk agent connect {name} --agent {agent} changes it",
                            arriving::listed(&changed)
                        ));
                    }
                    connection.settings = settings.into();
                }
            }
            connected.insert(name, connection);
        }
        self.manifest.connected = connected;
        notes.extend(arriving::few(said, |more| {
            format!(
                "And {more} more of its connections aren't as this machine had them: lnk agent \
                 show {agent} lists what it's connected to"
            )
        }));
        if let Some(engine) = &self.manifest.memory
            && known.and_then(|known| known.memory.as_ref()) != Some(engine)
        {
            notes.push(arriving::memory(engine, &agent));
        }
        notes.extend(jobs::settle(
            &self.staging,
            &known.unwrap_or(&none).jobs,
            chats,
            &agent,
        )?);
        notes.extend(jobs::goals(&self.staging)?);
        Ok(notes)
    }
}
