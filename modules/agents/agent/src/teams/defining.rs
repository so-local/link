//! Apply desired members and policy, saving identity before provisioning.
use super::*;
use anyhow::{Context, ensure};
use std::collections::BTreeMap;
use std::path::PathBuf;

#[derive(serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Identity {
    id: String,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    members: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pending: BTreeSet<String>,
}

link_files::specification!(Identity, include_str!("identity.schema.toml"));

/// Each team's identity, which an upgrade converts.
pub(crate) fn saved() -> link_files::upgrade::Saved {
    link_files::upgrade::Saved::of::<Identity>()
}

pub(super) struct Applied {
    pub text: String,
    /// The agents that lost the team's folder, stopped for it: those it
    /// took off the team, and each member granted a shared folder it no
    /// longer names.
    pub lost: Lost,
    /// The members it changed.
    pub affected: Vec<String>,
    /// Why a member couldn't be set up, once the team's file is written:
    /// those that `lost` something restart all the same.
    pub failed: Option<anyhow::Error>,
}

struct Member {
    agent: Settings,
    definition: Option<link_agent_spec::Spec>,
    new: bool,
}

/// An apply may leave configured members when a later member fails. The
/// canonical IDs remain, so retry resumes them without creating copies.
pub(super) fn apply(
    out: &mut Out,
    source: &link_spec::Read<link_agent_spec::TeamFile>,
) -> anyhow::Result<Applied> {
    let desired = link_agent_spec::parse_team_definition(&source.text)?;
    let path = settings::team_path(&desired.name);
    let identity_path = settings::team_dir(&desired.name).join(constants::DEFINITION_IDENTITY);
    // One that can't be read says nothing of the team, and the source
    // makes it again. Reading any agent reads every team, so it's out of
    // the way first, and back if this makes no other.
    let (before, previous, unreadable) = match read_team(&path) {
        Ok(Some((text, team))) => (Some(text), Some(team), None),
        Ok(None) => (None, None, None),
        Err(why) => (None, None, Some((Aside::set(&path)?, why))),
    };
    let identity: Option<Identity> = link_files::saved::read_optional(&identity_path)?;
    // Its IDs are read from the team's data folder, so each is checked
    // before it's used: an ID, and the team's never one retired here.
    if let Some(identity) = &identity {
        link_machine::machine::check_id(&identity.id)
            .within(format!("the team's ID in {}", identity_path.display()))?;
        for id in identity.members.values().chain(&identity.pending) {
            link_machine::machine::check_id(id)
                .within(format!("a member's ID in {}", identity_path.display()))?;
        }
        ensure!(
            !settings::ids::TEAMS.is_retired(&identity.id)?,
            "{} names a team deleted here: remove it and apply again",
            identity_path.display()
        );
    }
    // A team's ID is reserved in its ledger as an agent's is: one the
    // definition gives a new team is claimed there once its identity is
    // saved, refused while the ledger holds it or once it's retired. One
    // read from the team's own definition, the team here, is checked as
    // its identity's is: never one retired here.
    let kept = identity.as_ref().map(|i| i.id.clone());
    let (id, given) = match (
        kept,
        previous.as_ref().and_then(|d| d.id.clone()),
        &desired.id,
    ) {
        (Some(id), ..) => (id, false),
        (None, Some(read), _) => {
            link_machine::machine::check_id(&read)
                .within(format!("the team's ID in {}", path.display()))?;
            ensure!(
                !settings::ids::TEAMS.is_retired(&read)?,
                "{} names a team deleted here: remove it and apply again",
                path.display()
            );
            (read, false)
        }
        (None, None, Some(given)) => (given.clone(), true),
        (None, None, None) => (settings::ids::TEAMS.reserve()?, false),
    };
    // The members whose IDs a definition gave, each checked as it arrives
    // once it's known which agent here it names.
    let mut read = BTreeSet::new();
    let mut assigned = BTreeMap::new();
    for (name, member) in &desired.members {
        // An ID the definition names stands, checked as it arrives below;
        // one the team's files remember is the member's only
        // while it isn't retired: a member deleted since is another agent
        // when it comes again, with an ID reserved for it.
        let saved = identity.as_ref().and_then(|i| i.members.get(name).cloned());
        let remembered = saved.clone().or_else(|| {
            previous
                .as_ref()
                .and_then(|d| d.members.get(name)?.id.clone())
        });
        let remembered = match remembered {
            Some(id) if settings::ids::is_retired(&id)? => None,
            other => other,
        };
        if member.id.is_some() || (saved.is_none() && remembered.is_some()) {
            read.insert(name.clone());
        }
        let known = member.id.clone().or(remembered);
        assigned.insert(
            name.clone(),
            match known {
                Some(id) => id,
                None => settings::ids::reserve()?,
            },
        );
    }
    let (text, team) = link_agent_spec::assign_team_ids(&source.text, &id, &assigned)?;
    if let Some(shared) = &team.shared {
        ensure!(
            !settings::over_a_teams_own(&team.name, shared),
            "the shared folder is, holds or lies in a team's own folder, where Link keeps what it \
             knows of the team: name {} or a folder outside {}",
            settings::team_dir(&team.name).join("shared").display(),
            link_agent_contract::teams_dir().display()
        );
        ensure!(
            settings::unsafe_files(shared).is_none(),
            "the shared folder is private agent or system state"
        );
        let agents = settings::agents();
        ensure!(
            !shared.starts_with(&agents) && !agents.starts_with(shared),
            "the shared folder overlaps agents' private folders"
        );
    }
    let ids = by_id()?;
    let others = settings::teams_except(&team.name)?;
    let owner = link_core::owner::current_owner()?;
    let mut members = Vec::new();
    for (name, member) in &team.members {
        ensure!(
            member.owner.is_none(),
            "an outside member needs its account's accepted hosted membership"
        );
        let local_name = ids.get(&member.id).map(String::as_str).unwrap_or(name);
        let new =
            !Settings::path_of(local_name).exists() && !settings::records::has_identity(local_name);
        if new {
            settings::check_new_name("agents", local_name)?;
        }
        if read.contains(name) {
            link_machine::machine::check_id(&member.id)
                .within(format!("member {name}'s ID in its definition"))?;
            settings::ids::arrive(local_name, &member.id)?;
        }
        if new {
            ensure!(
                member.agent.is_some(),
                "member {name} isn't here; provide its agent definition or move it here first"
            );
            ensure!(
                link_agent::moved::of_id(&member.id)?.is_none()
                    && link_agent::moved::of_name(local_name)?.is_none(),
                "member {name} moved away: move it here before applying local settings"
            );
        }
        let mut agent = Settings::load(local_name)?;
        ensure!(
            agent.agent_id().is_none_or(|id| id == member.id),
            "member {name} conflicts with an existing agent: use its permanent ID"
        );
        if desired.members[name].id.is_none()
            && identity.is_none()
            && previous
                .as_ref()
                .is_none_or(|p| !p.members.contains_key(name))
        {
            ensure!(
                new && !settings::records::has_identity(local_name),
                "member {name} exists already: name its permanent ID explicitly"
            );
        }
        agent.settle_owner()?;
        ensure!(
            agent.owner.as_deref() == Some(&owner),
            "member {name} belongs to another account"
        );
        agent.id = Some(crate::settings::ids::workload(&member.id)?);
        if let Some(spec) = &member.agent {
            ensure!(
                spec.isolation.as_ref().is_none_or(|i| i.is_empty()) && spec.env.is_none(),
                "member {name} requests another machine: create or move it there before adding its ID"
            );
            ensure!(
                spec.name.as_deref().is_none_or(|name| name == agent.name),
                "the member definition cannot rename an existing agent"
            );
        }
        let own = agent.own_spec()?;
        let mut on = others
            .iter()
            .filter(|t| t.has(&member.id))
            .cloned()
            .collect::<Vec<_>>();
        on.push(team.clone());
        link_agent_spec::resolve_member(
            own.as_ref(),
            &on,
            &link_agent_spec::Known {
                name: agent.name.clone(),
            },
            &member.id,
        )
        .with_context(|| format!("member {name}'s effective spec"))?;
        members.push(Member {
            agent,
            definition: member.agent.clone(),
            new: new
                || identity
                    .as_ref()
                    .is_some_and(|identity| identity.pending.contains(&member.id)),
        });
    }
    ensure!(
        link_spec::read::<toml::Table>(&source.path)?.text == source.text,
        "the source changed: apply it again"
    );
    let current = read_team(&path)?.map(|(text, _)| text);
    ensure!(current == before, "the team changed: apply it again");
    let agents_here = settings::names()?;
    // A folder with no team's file and no apply to finish is an earlier
    // team's: never this one's to share. One with a file that can't be
    // read is this team's.
    if before.is_none()
        && unreadable.is_none()
        && identity.is_none()
        && let Some(kept) = put_aside(&team.name)?
    {
        out.block(left_there(&team.name, &kept));
    }
    let mut identity = Identity {
        id,
        members: assigned,
        pending: members
            .iter()
            .filter(|member| member.new)
            .map(|member| member.agent.key())
            .collect(),
    };
    link_files::saved::write(&identity_path, &identity)?;
    // Claimed once its identity is saved, so a save that fails holds
    // nothing a retry would meet; refused, the identity goes with it.
    if given && let Err(refused) = settings::ids::TEAMS.claim(&identity.id) {
        link_format::aside_unless_missing(&identity_path, std::fs::remove_file(&identity_path));
        return Err(refused);
    }
    // Who loses by the new file is noted before it's written, and what it
    // takes away goes before anything that can fail.
    let before = previous.map(|was| was.into_team()).transpose()?;
    let losers = losers(out, &team, before.as_ref(), &agents_here);
    let held = members.iter_mut().map(|member| &mut member.agent);
    losses::losing_held(&losers, held, || -> anyhow::Result<()> {
        // A grant left under the team's name is of an earlier team: a
        // member it takes in starts with none, before the file makes it
        // one.
        let mut dropped = Vec::new();
        for agent in &losers {
            let on = |team: &Team| settings::id_of(agent).is_some_and(|id| team.has(&id));
            if !(before.as_ref().is_some_and(on) && on(&team)) {
                dropped.extend(drop_grant(out, agent, &team.name).map(|had| (agent, had)));
            }
        }
        link_files::write_private(&path, text.as_bytes()).inspect_err(|_| {
            // Nothing of the team changed, so none of them loses it.
            for (agent, had) in dropped {
                undoing::grant_back(agent, &team.name, had);
            }
        })?;
        Ok(())
    })?;
    let lost = lose(&losers);
    if let Some(before) = &before
        && before.settings.memory.enabled
        && !team.settings.memory.enabled
    {
        crate::memory::forget_team(before);
    }
    if let Some((aside, why)) = &unreadable {
        out.block(Note(sentence!(
            "Team {} had a file that couldn't be read, now {}: {}.",
            Name::new("team", &team.name),
            link_format::Path::new(&aside.at),
            Foreign::new(&format!("{why:#}"))
        )));
    }
    let failed = set_up(&team, &mut members, &mut identity, &identity_path).err();
    let affected = match failed {
        Some(_) => Vec::new(),
        None => members.iter().map(|m| m.agent.name.clone()).collect(),
    };
    Ok(Applied {
        text,
        lost,
        affected,
        failed,
    })
}

/// Makes the team's folder and sets each member up, in turn.
fn set_up(
    team: &Team,
    members: &mut [Member],
    identity: &mut Identity,
    identity_path: &Path,
) -> anyhow::Result<()> {
    if let Some(shared) = &team.shared {
        make_shared(&team.name, shared)?;
    }
    for member in members {
        provision(member).with_context(|| {
            format!(
                "applying {}: IDs are saved; retry this apply to continue",
                member.agent.name
            )
        })?;
        identity.pending.remove(&member.agent.key());
        link_files::saved::write(identity_path, identity)?;
    }
    Ok(())
}

/// Those of the `agents` here that lose something as `before` becomes
/// `team`, or that lost something and haven't started since, as an apply
/// cut short leaves them. One whose settings can't be read is said, since
/// which agent it is isn't known.
fn losers(out: &mut Out, team: &Team, before: Option<&Team>, agents: &[String]) -> Vec<String> {
    let mut losers = Vec::new();
    for name in agents {
        let grants = sandbox_file::load(name);
        let granted = grants
            .as_ref()
            .is_ok_and(|grants| grants.spec.teams.contains_key(&team.name));
        let Some(id) = settings::id_of(name) else {
            losing::unknown(out, name, &team.name);
            continue;
        };
        // Granted a folder of a team it wasn't on: an earlier team's.
        let loses = match before.filter(|before| before.has(&id)) {
            Some(before) => losing::loses(name, &id, before, Some(team)),
            None => granted,
        };
        if loses || losses::behind(name) {
            losers.push(name.clone());
        }
    }
    losers
}

/// A team's file at `path`, its text and what it says: none when there's
/// none, an error when it can't be read as one.
fn read_team(path: &Path) -> anyhow::Result<Option<(String, link_agent_spec::TeamDefinition)>> {
    if !path.try_exists()? {
        return Ok(None);
    }
    let text = link_spec::read::<toml::Table>(path)?.text;
    let team = link_agent_spec::parse_team_definition(&text)?;
    Ok(Some((text, team)))
}

/// A team's file that can't be read, under a name beside it that says so,
/// which no team is read from. Dropped with no other made in its place, it
/// has its own name again.
struct Aside {
    path: PathBuf,
    at: PathBuf,
}

impl Aside {
    /// Sets the file at `path` aside, never over one that's there.
    fn set(path: &Path) -> anyhow::Result<Self> {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let mut at = path.with_file_name(format!("{name}.unreadable"));
        let mut n = 2;
        while at.symlink_metadata().is_ok() {
            at = path.with_file_name(format!("{name}.unreadable-{n}"));
            n += 1;
        }
        std::fs::rename(path, &at).with_context(|| format!("setting {} aside", path.display()))?;
        Ok(Self {
            path: path.to_path_buf(),
            at,
        })
    }
}

impl Drop for Aside {
    fn drop(&mut self) {
        if self.path.symlink_metadata().is_err()
            && let Err(err) = std::fs::rename(&self.at, &self.path)
        {
            link_format::aside_failed(&format!("put {} back", self.path.display()), &err);
        }
    }
}

fn provision(member: &mut Member) -> anyhow::Result<()> {
    if let Some(spec) = &member.definition
        && let Some(harness) = &spec.harness
    {
        link_agent::adapter::Adapter::find_or_add(&harness.name)?;
        member.agent.harness = Some(harness.name.clone());
    }
    // Membership alone grants none of the folder: `lnk agent team add
    // --write` and `--read` grant it.
    member.agent.save()?;
    Ok(())
}

/// A shared folder that meets what you run is yours to give: what members
/// write there runs as you. Asked as it's chosen, before anything is made.
pub(super) fn yours_to_share(
    out: &mut Out,
    source: &link_spec::Read<link_agent_spec::TeamFile>,
) -> Result<(), link_format::Report> {
    let desired = link_agent_spec::parse_team_definition(&source.text)?;
    let Some(shared) = &desired.shared else {
        return Ok(());
    };
    // One that can't be read says nothing of what was chosen: asked again.
    let was = match read_team(&settings::team_path(&desired.name)) {
        Ok(Some((_, team))) => team.shared,
        Ok(None) | Err(_) => None, // Ask: the safe side.
    };
    if was.as_ref() == Some(shared) {
        return Ok(());
    }
    let Some(dir) = link_sandbox_contract::runs_from(shared) else {
        return Ok(());
    };
    let refused = link_format::Report::error(link_format::sentence!(
        "Only you share {}, in your own terminal: what's written there runs as you.",
        link_format::Path::new(shared)
    ))
    .exit(link_format::Exit::Usage);
    if link_sandbox_contract::run_by_an_agents_tool() || !out.can_ask() {
        return Err(refused);
    }
    let asked = link_format::Question::confirm(
        link_format::sentence!(
            "Let the team share {}? It meets {}, so what members write there runs as you.",
            link_format::Path::new(shared),
            link_format::Path::new(&dir)
        ),
        false,
    );
    match out.ask(asked)? {
        true => Ok(()),
        false => Err(refused),
    }
}
