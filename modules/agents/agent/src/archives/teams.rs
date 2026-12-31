//! A team's answers to the archive's questions, each from files alone.
//! A team is its file, `~/Link/Safe/Teams/<team>.toml`, and its folder,
//! `~/Link/Teams/<team>`, which holds the folder its members share, where
//! it has one. It brings each member along, labelled by its name on the
//! team, so an archive of a team holds its agents too. Its file goes with
//! its members' IDs as they were where it came from: adopted, each is
//! replaced by the ID of the agent that member became here, and the team
//! takes an ID of its own.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, anyhow, bail, ensure};
use link_archive_contract::{Adopt, Adopted, Carried, Fact, Missing, Replaced, Running, Thing};
use link_files::layout::{Home, map::Entry};
use link_harness_contract::harness::TeamFolders;

use crate::settings;

/// The kind an archive selects teams by, as `layout.toml` names it.
pub const KIND: &str = "team";

/// What a team keeps in its own folder that's this machine's, which an
/// archive leaves behind and an import never takes: the record of its
/// definition, and its memory's index, built again from its shared files.
fn machine_records() -> [&'static str; 2] {
    [settings::TEAM_DEFINITION_IDENTITY, "memory"]
}

/// `thing`'s file or folder of location `home`, none where it has none
/// (a team made with no folder).
fn located(thing: &Thing, home: Home) -> anyhow::Result<Option<&PathBuf>> {
    ensure!(
        thing.kind == KIND,
        "{} isn't a team: these answers carry teams",
        thing.kind
    );
    Ok(thing.folders.get(&Entry::Home(home).name()))
}

/// Its file, which every team has.
fn file_of(thing: &Thing) -> anyhow::Result<&PathBuf> {
    located(thing, Home::TeamSpecs)?.with_context(|| format!("team {} has no file", thing.name))
}

/// Its file's text and its definition, read strictly: its own type's
/// rules, a member of another account refused, each member an agent by
/// its ID, and its shared folder inside its own folder, there, which the
/// archive carries.
fn read(thing: &Thing) -> anyhow::Result<(String, link_agent_spec::TeamDefinition)> {
    let path = file_of(thing)?;
    let text = link_files::fs::read_control(path, link_spec::MAX_BYTES, "a team's file")?.text;
    let team = link_agent_spec::parse_team_definition(&text)
        .with_context(|| format!("reading team {}'s file", thing.name))?;
    for (name, member) in &team.members {
        if member.owner.is_some() {
            return Err(link_format::refused(anyhow!(
                "member {name} of team {} is another account's agent, and an archive carries a \
                 team of your own agents alone: lnk agent team remove {} --member {name} takes it \
                 off",
                thing.name,
                thing.name
            )));
        }
        if member.id.is_none() {
            return Err(link_format::refused(anyhow!(
                "member {name} of team {} has no agent yet: lnk agent team create --spec makes it",
                thing.name
            )));
        }
    }
    if let Some(shared) = &team.shared {
        let own = settings::team_dir(&thing.name);
        ensure!(
            shared.starts_with(&own),
            "team {}'s shared folder is {}, outside {}, which an archive carries alone",
            thing.name,
            shared.display(),
            own.display()
        );
        let folder = located(thing, Home::Teams)?;
        ensure!(
            folder.is_some_and(|folder| folder.is_dir()),
            "team {}'s folder {} isn't there",
            thing.name,
            own.display()
        );
    }
    Ok((text, team))
}

/// Where its shared folder is inside its own folder, `shared` for
/// `~/Link/Teams/<team>/shared`: none for a team with no shared folder.
fn shared_within(thing: &Thing, team: &link_agent_spec::TeamDefinition) -> Option<PathBuf> {
    let shared = team.shared.as_ref()?;
    shared
        .strip_prefix(settings::team_dir(&thing.name))
        .ok()
        .map(Path::to_path_buf)
}

/// `archive.check`: its file read with its own type, and its folder
/// there where it shares one.
/// It says its members in [`order`].
pub fn check(thing: &Thing) -> anyhow::Result<link_archive_contract::Checked> {
    let (text, team) = read(thing)?;
    Ok(link_archive_contract::Checked {
        order: order(&text, &team)?,
    })
}

/// A team's members in the order a person meets them, each by its name
/// on the team ([`crate::team_members::in_order`]).
pub fn order(text: &str, team: &link_agent_spec::TeamDefinition) -> anyhow::Result<Vec<String>> {
    crate::team_members::in_order(text, team.lead.as_deref(), team.members.keys())
}

/// `archive.running`: a team never runs; its members are asked each for
/// themselves, since it brings them along.
pub fn running(thing: &Thing) -> anyhow::Result<Running> {
    file_of(thing)?;
    Ok(Running { stop: None })
}

/// `archive.carry`: its file without its ID, which is this machine's, its
/// shared folder written from the Link folder as a new machine has it,
/// and its folder without [`machine_records`]; and each member's agent,
/// by its name here, brought along.
pub fn carry(asked: &link_archive_contract::Carry) -> anyhow::Result<Carried> {
    let thing = &asked.thing;
    let (text, team) = read(thing)?;
    let by_id: BTreeMap<String, String> = settings::names()?
        .into_iter()
        .filter_map(|name| Some((settings::id_of(&name)?, name)))
        .collect();
    let mut with = BTreeMap::new();
    for (name, member) in &team.members {
        let id = member.id.as_deref().unwrap_or_default();
        let agent = by_id.get(id).with_context(|| {
            format!(
                "member {name} of team {} is agent {id}, which isn't here, so it can't go with it",
                thing.name
            )
        })?;
        with.insert(name.clone(), format!("{}.{agent}", crate::archives::KIND));
    }
    let mut table: toml::Table = toml::from_str(&text)?;
    table.remove("id");
    set_shared(
        &mut table,
        &thing.name,
        shared_within(thing, &team).as_deref(),
    );
    let carried = asked
        .staging
        .join(link_files::layout::thing_file(&thing.name));
    write_team_text(&carried, &thing.name, &table, &order(&text, &team)?)?;
    let mut replaced = vec![Replaced {
        file: file_of(thing)?.clone(),
        with: Some(carried),
    }];
    if let Some(folder) = located(thing, Home::Teams)? {
        for record in machine_records() {
            let path = folder.join(record);
            if path.symlink_metadata().is_ok() {
                replaced.push(Replaced {
                    file: path,
                    with: None,
                });
            }
        }
    }
    Ok(Carried {
        replaced,
        with,
        ..Carried::default()
    })
}

/// Its file's `[files] shared`, `rest` inside the team `team`'s own
/// folder, where it has one.
fn set_shared(table: &mut toml::Table, team: &str, rest: Option<&Path>) {
    if let (Some(rest), Some(files)) = (
        rest,
        table.get_mut("files").and_then(toml::Value::as_table_mut),
    ) {
        files.insert("shared".into(), settings::shared_text(team, rest).into());
    }
}

/// `archive.missing`: nothing of its own; each member says what it needs.
pub fn missing(thing: &Thing) -> anyhow::Result<Missing> {
    file_of(thing)?;
    Ok(Missing::default())
}

/// `archive.adopt`: a new team, with an ID of its own, from the file that
/// arrived. Its members are exactly the agents it brought (`with`), each
/// pointed at the ID of the agent it became here, and anything else is
/// refused, so an archive never puts an agent already here on its team.
/// Its name is the one chosen, its shared folder in its own folder here,
/// and each member's grant of that folder under the team's name here.
/// What its folder brought of [`machine_records`] is removed first.
pub fn adopt(asked: &Adopt) -> anyhow::Result<Adopted> {
    let thing = &asked.thing;
    let (name, was) = (&thing.name, &asked.was);
    let path = file_of(thing)?;
    ensure!(
        path == &settings::team_path(name),
        "{} isn't where team {name}'s file is here",
        path.display()
    );
    if let Some(folder) = located(thing, Home::Teams)? {
        for record in machine_records() {
            let arrived = folder.join(record);
            if arrived.is_dir() {
                std::fs::remove_dir_all(&arrived)?;
            } else if arrived.symlink_metadata().is_ok() {
                std::fs::remove_file(&arrived)?;
            }
        }
    }
    let text = link_files::fs::read_control(path, link_spec::MAX_BYTES, "a team's file")?.text;
    let team = link_agent_spec::parse_team_definition(&text)
        .with_context(|| format!("reading team {was}'s file"))?;
    // Every setting by its name, so one added to a team's file doesn't
    // build until it's decided here.
    let link_agent_spec::TeamDefinition {
        // Made again here, below.
        id: _,
        name: _,
        shared: _,
        // Agents it brought, each its own account's: [`members_here`]. An
        // archive with another account's was refused before it came.
        members: _,
        access: _,
        // Shown as what it is.
        lead: _,
        settings:
            link_agent_spec::TeamSettings {
                // Held to what an agent's own are: `opinions_here`.
                agent: _,
                memory:
                    link_agent_spec::TeamMemory {
                        enabled,
                        semantic,
                        daily_credits,
                        // Its own members, by its rules.
                        indexer: _,
                        payer: _,
                    },
            },
    } = &team;
    // Its order as it arrived, before its file is written again here.
    let in_order = order(&text, &team)?;
    let members = members_here(asked, &team)?;
    let mut table: toml::Table = toml::from_str(&text)?;
    table.insert("name".into(), name.clone().into());
    let rest = team.shared.as_ref().map(|shared| {
        shared
            .strip_prefix(settings::team_dir(was))
            .map(Path::to_path_buf)
            .unwrap_or_default()
    });
    set_shared(&mut table, name, rest.as_deref());
    // The opinions its members share, and each member's own there, name
    // no folder or chat here, as an agent's own spec doesn't.
    let mut notes = Vec::new();
    if *enabled {
        let spends = match (semantic, daily_credits) {
            (true, Some(credits)) => {
                format!(", spending up to {credits} credits a day to search by meaning")
            }
            _ => String::new(),
        };
        notes.push(format!(
            "Its members share a memory of its folder once it starts{spends}: lnk agent \
             team-memory stop {name} turns it off"
        ));
    }
    if let Some(shared) = table
        .get_mut("settings")
        .and_then(toml::Value::as_table_mut)
    {
        notes.extend(opinions_here(
            shared,
            "its members' shared opinions",
            "<member>",
        )?);
    }
    if let Some(entries) = table.get_mut("member").and_then(toml::Value::as_table_mut) {
        for (member, entry) in entries.iter_mut() {
            let (agent, id) = &members[member];
            let entry = entry
                .as_table_mut()
                .with_context(|| format!("[member.{member}] isn't a table"))?;
            entry.insert("id".into(), id.clone().into());
            notes.extend(opinions_here(entry, &format!("member {member}"), agent)?);
        }
    }
    // Its ID is reserved with its file aside under a name of Link's own,
    // since the ledger reads every team's file here and the one that
    // arrived has none yet; put back however the reserving ends.
    let aside = path.with_file_name(link_files::layout::temporary_name());
    std::fs::rename(path, &aside).with_context(|| format!("moving {}", path.display()))?;
    let id = settings::ids::TEAMS.reserve();
    std::fs::rename(&aside, path).with_context(|| format!("moving {}", path.display()))?;
    table.insert("id".into(), id?.into());
    write_team_text(path, name, &table, &in_order)?;
    if name != was {
        regrant(members.values().map(|(agent, _)| agent.as_str()), was, name)?;
    }
    let team = settings::team(name)?;
    if let Some(shared) = &team.shared {
        std::fs::create_dir_all(shared)
            .with_context(|| format!("creating {}", shared.display()))?;
    }
    let mut facts = Vec::new();
    if let Some(lead) = &team.lead {
        facts.push(Fact {
            label: "Lead".into(),
            values: vec![lead.clone()],
        });
    }
    // One list, in the team's order, as every command shows its members.
    facts.push(Fact {
        label: "Members".into(),
        values: in_order,
    });
    Ok(Adopted {
        facts,
        notes,
        next: format!("lnk agent team start {name}"),
        moves: Some(format!("lnk agent team move {name} --cloud <cloud>")),
        ..Adopted::default()
    })
}

/// `table`'s `agent`, the opinions `whose` in a team's file, as they're
/// kept here ([`settings::arriving::behavior`]), and what to say of what
/// wasn't: `agent` is the agent its commands name.
fn opinions_here(table: &mut toml::Table, whose: &str, agent: &str) -> anyhow::Result<Vec<String>> {
    let Some(opinions) = table.get("agent") else {
        return Ok(Vec::new());
    };
    let mut opinions = opinions
        .as_table()
        .with_context(|| format!("{whose}: agent isn't a table"))?
        .clone();
    let schema = <link_agent_spec::Spec as link_files::schema::Specification>::format().current;
    opinions.insert("schema".into(), i64::from(schema).into());
    let kept = settings::arriving::behavior(
        &toml::to_string(&opinions)?,
        agent,
        settings::arriving::Maker::Another,
    )
    .with_context(|| format!("reading {whose}"))?;
    let mut here: toml::Table = toml::from_str(&kept.text)?;
    here.remove("schema");
    match here.is_empty() {
        true => table.remove("agent"),
        false => table.insert("agent".into(), here.into()),
    };
    let home = kept.files.map(|files| {
        let own = "a folder of its own";
        settings::arriving::home_note(&files.display().to_string(), own, agent)
    });
    Ok(home
        .into_iter()
        .chain(kept.notes)
        .map(|note| format!("From {whose}: {note}"))
        .collect())
}

/// Each member of `team`, by its name on the team: the agent it became
/// here and that agent's ID. The agents it brought are exactly its
/// members, each an agent: anything else refuses the team.
fn members_here(
    asked: &Adopt,
    team: &link_agent_spec::TeamDefinition,
) -> anyhow::Result<BTreeMap<String, (String, String)>> {
    let was = &asked.was;
    for label in asked.with.keys() {
        ensure!(
            team.members.contains_key(label),
            "team {was} brought {label}, which isn't one of its members"
        );
    }
    let mut members = BTreeMap::new();
    for member in team.members.keys() {
        let brought = asked
            .with
            .get(member)
            .ok_or_else(|| anyhow!("member {member} of team {was} didn't come with it"))?;
        let Some((kind, agent)) = brought.split_once('.') else {
            bail!("member {member} of team {was} came as {brought}, which isn't a thing");
        };
        ensure!(
            kind == crate::archives::KIND,
            "member {member} of team {was} came as {brought}, which isn't an agent"
        );
        let id = settings::id_of(agent)
            .with_context(|| format!("agent {agent}, member {member}, has no ID here"))?;
        members.insert(member.clone(), (agent.to_string(), id));
    }
    Ok(members)
}

/// Each of `agents`' grants of team `was`'s folder, under the team's name
/// here, `name`: those changed put back when a later one can't be.
fn regrant<'a>(agents: impl Iterator<Item = &'a str>, was: &str, name: &str) -> anyhow::Result<()> {
    let mut changed = Vec::new();
    for agent in agents {
        let renamed = crate::sandbox_file::change(
            agent,
            |read| {
                let mut sandbox = read?;
                let Some(grant) = sandbox.spec.teams.remove(was) else {
                    return anyhow::Ok((None, None));
                };
                let had = sandbox.spec.teams.insert(name.to_string(), grant);
                sandbox.check()?;
                Ok((Some(sandbox), Some(had)))
            },
            |_, _| Ok(()),
        );
        match renamed {
            Ok(Some(had)) => changed.push((agent, had)),
            Ok(None) => {}
            Err(err) => {
                for (agent, had) in changed {
                    link_format::Reported::reported(
                        put_back(agent, was, name, had),
                        "save the agent's sandbox file again",
                    );
                }
                return Err(err);
            }
        }
    }
    Ok(())
}

/// Agent `agent`'s grant of team `name`'s folder under `was` again, and
/// what `name` `had` before.
fn put_back(agent: &str, was: &str, name: &str, had: Option<TeamFolders>) -> anyhow::Result<()> {
    crate::sandbox_file::change(
        agent,
        |read| {
            let mut sandbox = read?;
            let grant = sandbox.spec.teams.remove(name);
            sandbox
                .spec
                .teams
                .extend(had.map(|had| (name.to_string(), had)));
            sandbox
                .spec
                .teams
                .extend(grant.map(|grant| (was.to_string(), grant)));
            Ok((Some(sandbox), ()))
        },
        |_, _| Ok(()),
    )
}

/// Writes team `team`'s file at `path` from `table`, its members in
/// `order`, as every team's file is written ([`settings::team_file_text`]).
fn write_team_text(
    path: &Path,
    team: &str,
    table: &toml::Table,
    order: &[String],
) -> anyhow::Result<()> {
    let text = settings::team_file_text(team, table, order)?;
    if let Some(parent) = path.parent() {
        link_files::create_private_dir(parent)
            .with_context(|| format!("creating {}", parent.display()))?;
    }
    link_files::write_private(path, text.as_bytes())
        .with_context(|| format!("writing {}", path.display()))
}
