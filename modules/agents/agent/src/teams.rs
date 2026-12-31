//! `lnk agent team`: teams of your agents. A team is a file of its own
//! (`~/Link/Safe/Teams/<team>.toml`): its members by ID, each with a
//! name in it and a purpose, a folder they share, and the opinions they
//! share beneath each agent's spec (`link_agent_spec::Team`).
//!
//! What a member reaches of the shared folder is its own grant, in its
//! sandbox file (`[teams.<team>]`). Whom it may send to is read
//! from the teams' files: by its scheduler at its start, and by each
//! bridge again as a message comes. A change takes effect at each
//! member's next start, which these commands make for the members that
//! run, so nothing changes inside a turn.

pub(crate) mod aside;
mod boxed;
mod constants;
pub(crate) mod defining;
mod grants;
mod lifecycle;
mod losing;
use losing::drop_grant;
mod memory;
pub(crate) mod moving;
mod remote;
mod showing;
mod specifying;
mod talking;
mod undoing;

pub(crate) use aside::put_aside;
use grants::{grant_of, no_grant};
pub(crate) use moving::finishing;
pub(crate) use remote::hosted_teams;
use showing::{in_order, list, reach, show};

use link_format::WithinExt;
use std::collections::{BTreeSet, HashMap};
use std::path::Path;

use link_agent::cli;
use link_agent::losses;
use link_agent::sandbox_file;
use link_agent::service;
use link_agent::settings::{self, Settings};
use link_agent_spec::Team;
use link_format::{
    Done, Exit, Foreign, Name, Note, Out, Path as Where, Question, Report, Section, Sentence,
    Table, Value, cmd, phrase, prose, sentence, states,
};
use link_harness_contract::harness::{TeamFolders, WHOLE};

use crate::restarting::{Lost, lose};

states! {
    /// Whether a team member's agent runs.
    enum Member {
        Running("running") => Good,
        Stopped("stopped") => Quiet,
        Away("not on this machine") => Quiet,
    }
}

/// Whether `command` is a team's: its agents are named in the command.
pub(crate) fn owns(command: &cli::Command) -> bool {
    use cli::Command as C;
    matches!(
        command,
        C::TeamStart(_)
            | C::TeamStop(_)
            | C::TeamCreate(_)
            | C::TeamAdd(_)
            | C::TeamRemove(_)
            | C::TeamMemberAdd(_)
            | C::TeamBackup(_)
            | C::TeamRestore(_)
            | C::TeamJoin(_)
            | C::TeamLeave(_)
            | C::TeamMove(_)
            | C::TeamReceive(_)
            | C::TeamStateSend(_)
            | C::TeamLeft(_)
            | C::TeamList(_)
            | C::TeamDelete(_)
            | C::TeamShow(_)
            | C::TeamMemoryStart(_)
            | C::TeamMemoryStop(_)
    ) || matches!(command, C::ChatSend(send) if send.team.is_some())
}

/// `lnk agent team ...`.
pub async fn run(
    out: &mut Out,
    command: cli::Command,
    fields: &link_spec::FieldFlags,
) -> Result<Done, Report> {
    use cli::Command as C;
    // A team on one of your boxes: shown, started, stopped and talked to
    // there; changed only there.
    if let Some(done) = boxed::run(out, &command)? {
        return Ok(done);
    }
    let _control = match &command {
        C::ChatSend(_) | C::TeamList(_) | C::TeamShow(_) | C::TeamBackup(_) | C::TeamRestore(_) => {
            None
        }
        // A team move's own steps, which run inside the move holding it.
        C::TeamReceive(_) | C::TeamStateSend(_) | C::TeamLeft(_) => None,
        // A delete asks first, so that one that can't ask refuses at once
        // instead of queuing behind another team command's lock.
        C::TeamDelete(_) => None,
        _ => Some(control()?),
    };
    match command {
        C::TeamReceive(a) => {
            let phase = link_agent::transfer::Phase::of(a.phase.as_deref().unwrap_or("switch"))?;
            crate::moving::teams::receive(out, &a.team_id, phase, &a.r#move)?;
            Ok(Done::shown())
        }
        C::TeamStateSend(a) => {
            let phase = link_agent::transfer::Phase::of(a.phase.as_deref().unwrap_or("switch"))?;
            let held = crate::moving::sending::read_have(a.held.as_deref())?;
            crate::moving::teams::state_send(&a.team, phase, &a.r#move, &held)?;
            Ok(Done::shown())
        }
        C::TeamLeft(a) => {
            crate::moving::teams::left(&a.team, &a.team_id, a.r#move.as_deref(), a.undo)?;
            Ok(Done::shown())
        }
        C::TeamStart(a) => {
            lifecycle::run(out, cli::hosted_name(&a.team, a.cloud.as_deref()), true).await
        }
        C::TeamStop(a) => {
            lifecycle::run(out, cli::hosted_name(&a.team, a.cloud.as_deref()), false).await
        }
        C::ChatSend(args) => talking::run(out, args).await,
        C::TeamMemoryStart(args) if remote::is_remote(&args.team) => {
            remote::memory(out, &args.team, true)
        }
        C::TeamMemoryStop(args) if remote::is_remote(&args.team) => {
            remote::memory(out, &args.team, false)
        }
        C::TeamMemoryStart(args) => memory::run(out, &args.team, true).await,
        C::TeamMemoryStop(args) => memory::run(out, &args.team, false).await,
        C::TeamCreate(cli::TeamCreateArgs {
            team,
            spec: Some(spec),
            cloud,
            ..
        }) => specifying::apply(out, team.as_deref(), &spec, fields, cloud.as_deref()).await,
        C::TeamCreate(cli::TeamCreateArgs {
            team,
            archive: Some(archive),
            cloud,
            ..
        }) => match cloud {
            Some(cloud) => remote::import(out, &cloud, team.as_deref(), &archive),
            None => Err(Report::error(sentence!(
                "Only a cloud that hosts teams makes a team from an archive."
            ))
            .why(prose!("Here, import the archive."))
            .exit(Exit::Usage)
            .next(
                cmd!("lnk archive import {}", link_format::Path::new(&archive)),
                "bring a team in from its archive",
            )),
        },
        C::TeamCreate(cli::TeamCreateArgs {
            team,
            with,
            no_folder,
            cloud,
            write,
            read,
            ..
        }) => {
            if cloud.is_some() {
                return Err(Report::error(sentence!(
                    "A team a cloud hosts is made from its spec: give it with {}.",
                    cmd!("--spec <file>")
                ))
                .exit(Exit::Usage));
            }
            // Field flags are lines of a team spec: without one, they'd
            // be dropped, so they're refused, but `--lead`, which names
            // one of the agents given.
            let lead = fields.get(&["lead"]).and_then(toml::Value::as_str);
            if fields.table().keys().any(|key| key != "lead") {
                return Err(Report::error(sentence!(
                    "A team spec's field flags go over its file: give it with {}.",
                    cmd!("--spec <file>")
                ))
                .exit(Exit::Usage));
            }
            let Some(team) = team else {
                return Err(Report::error(sentence!(
                    "Name the team, or give its spec with {}.",
                    cmd!("--spec <file>")
                ))
                .exit(Exit::Usage));
            };
            let grant = grant_of(&write, &read)?;
            new(out, &team, &with, no_folder, lead, grant).await
        }
        C::TeamAdd(args) if remote::is_remote(&args.team) => remote::add(out, args),
        C::TeamAdd(cli::TeamAddArgs {
            team,
            member,
            purpose,
            r#as,
            write,
            read,
            ..
        }) => {
            let grant = grant_of(&write, &read)?;
            let added = add(&team, &member, r#as.as_deref(), purpose.as_deref(), grant).await?;
            let restarted = match added.roster {
                true => names_of(&team_now(&team)?, &by_id()?),
                false => added.changed.then(|| member.clone()).into_iter().collect(),
            };
            restart(out, added.lost, &restarted).await?;
            if let Some(note) = added.no_writer {
                out.block(note);
            }
            Ok(Done::success(added.said).changed(
                "Kept in the team's file",
                Where::new(settings::team_path(&team)),
            ))
        }
        C::TeamRemove(cli::TeamRemoveArgs {
            team,
            member,
            cloud,
            ..
        }) => {
            let team = cli::hosted_name(&team, cloud.as_deref());
            if remote::is_remote(&team) {
                remote::remove(out, &team, &member)
            } else {
                remove(out, &team, &member).await
            }
        }
        C::TeamMemberAdd(mut args) => {
            args.team = cli::hosted_name(&args.team, args.cloud.as_deref());
            remote::invite(out, args)
        }
        C::TeamBackup(a) => {
            remote::snapshot(out, &cli::hosted_name(&a.team, a.cloud.as_deref()), false)
        }
        C::TeamRestore(a) => {
            remote::snapshot(out, &cli::hosted_name(&a.team, a.cloud.as_deref()), true)
        }
        C::TeamJoin(a) => {
            remote::joining(out, joined(&a.team, &a.account, &a.cloud)?, &a.member, true)
        }
        C::TeamLeave(a) => remote::joining(
            out,
            joined(&a.team, &a.account, &a.cloud)?,
            &a.member,
            false,
        ),
        C::TeamMove(args) => moving::run(out, args),
        C::TeamList(args) => {
            let (done, teams) = list(out, args.json)?;
            let boxed = boxed::listed(out, args.json)?;
            let hosted = remote::listed(out, args.json)?;
            if args.json {
                link_actions::answer::reply::<link_agent_spec::declared::TeamsList>(
                    out,
                    &serde_json::json!({"teams": teams, "boxed": boxed, "hosted": hosted}),
                )?;
            }
            Ok(done)
        }
        C::TeamDelete(cli::TeamDeleteArgs {
            team, cloud, yes, ..
        }) => {
            let team = cli::hosted_name(&team, cloud.as_deref());
            if remote::is_remote(&team) {
                remote::delete(out, &team, yes)
            } else {
                delete(out, &team, yes).await
            }
        }
        C::TeamShow(cli::TeamShowArgs {
            team,
            cloud,
            member,
            json,
            ..
        }) => {
            let team = cli::hosted_name(&team, cloud.as_deref());
            if remote::is_remote(&team) {
                remote::show(out, &team, member.as_deref(), json)
            } else {
                show(out, &team, member.as_deref())
            }
        }
        _ => unreachable!("only a team's commands"),
    }
}

/// A team joined or left by another account's agent:
/// `<account>/<team>@<cloud>`.
fn joined(team: &str, account: &Option<String>, cloud: &Option<String>) -> Result<String, Report> {
    match (account, cloud) {
        (Some(account), Some(cloud)) => Ok(format!("{account}/{team}@{cloud}")),
        _ => Err(Report::error(sentence!(
            "Name the team's account and cloud: {} and {}.",
            cmd!("--account <account>"),
            cmd!("--cloud <cloud>")
        ))
        .exit(Exit::Usage)),
    }
}

/// The shared folder a new team is made with, as its file says it.
fn default_shared(team: &str) -> String {
    settings::shared_text(team, Path::new("shared"))
}

/// `lnk agent team create <team> [--with a --with b] [--write f]
/// [--read f] [--no-folder]`: each member named is granted `grant` of
/// the shared folder, or none of it.
async fn new(
    out: &mut Out,
    team: &str,
    agents: &[String],
    no_folder: bool,
    lead: Option<&str>,
    grant: Option<TeamFolders>,
) -> Result<Done, Report> {
    link_agent::settings::check_new_name("teams", team)?;
    let shown = Name::new("team", team);
    let path = settings::team_path(team);
    if path.exists() {
        return Err(
            Report::error(sentence!("There is a team {} already.", &shown))
                .exit(Exit::Usage)
                .next(cmd!("lnk agent team list"), "see it"),
        );
    }
    // Each agent there, before anything is written.
    for agent in agents {
        here(agent)?;
    }
    if let Some(lead) = lead {
        agents
            .iter()
            .any(|name| name == lead)
            .then_some(())
            .within("the lead must be one of the agents --with names")?;
    }
    let mut table = toml::Table::new();
    table.insert("id".into(), settings::ids::TEAMS.reserve()?.into());
    table.insert("name".into(), team.into());
    if !no_folder {
        let mut files = toml::Table::new();
        files.insert("shared".into(), default_shared(team).into());
        table.insert("files".into(), files.into());
    }
    if let Some(kept) = put_aside(team)? {
        out.block(left_there(team, &kept));
    }
    let mut taken = undoing::Taken::default();
    let made = match undoing::filled(out, team, &table, agents, lead, grant, &mut taken).await {
        Ok(made) => made,
        Err(err) => {
            taken.undo(out, team).await;
            return Err(err);
        }
    };
    restart(out, taken.lost, agents).await?;
    let mut done = Done::success(match &made.shared {
        Some(shared) => sentence!("Team {} is made, sharing {}.", &shown, Where::new(shared)),
        None => sentence!("Team {} is made.", &shown),
    })
    .changed("Kept in", Where::new(&path));
    if agents.is_empty() {
        done = done.next(
            cmd!(
                "lnk agent team add {} --member <agent> --purpose <purpose>",
                &shown
            ),
            "put an agent on it",
        );
    }
    Ok(done)
}

/// Puts agent `agent` on team `team` as `member` (its own name, else),
/// with `purpose`, granted `grant` of the shared folder; or, on it already,
/// changes those. With no `grant`, a new member reaches none of the
/// folder and one already on it keeps what it had.
async fn add(
    team: &str,
    agent: &str,
    member: Option<&str>,
    purpose: Option<&str>,
    grant: Option<TeamFolders>,
) -> Result<Added, Report> {
    let before = team_now(team)?;
    let mut settings = here(agent)?;
    let id = settings
        .agent_id()
        .map(str::to_string)
        .within("the agent has no ID")?;
    let member = member.unwrap_or(agent).to_string();
    link_machine::machine::check_name(&member).within("--as")?;
    if let Some(purpose) = purpose
        && (purpose.chars().count() > link_agent_spec::PURPOSE_MAX
            || purpose.chars().any(char::is_control))
    {
        return Err(Report::error(sentence!(
            "{} is one line of at most {} characters.",
            Foreign::new("--purpose"),
            link_agent_spec::PURPOSE_MAX as u64
        ))
        .exit(Exit::Usage));
    }
    if let Some(other) = before.members.get(&member)
        && other.id != id
    {
        return Err(Report::error(sentence!(
            "Team {} has a {} already.",
            Name::new("team", team),
            Name::new("member", &member)
        ))
        .exit(Exit::Usage)
        .next(
            cmd!(
                "lnk agent team add {} --member {} --as <name>",
                Name::new("team", team),
                Name::new("agent", agent)
            ),
            "give the agent another name there",
        ));
    }
    // Grants that can't be read refuse it here, before the team changes,
    // and are never written anew.
    sandbox_file::load(agent)?;
    // A member messages its teammates through its scheduler, whose caps
    // stop two that keep answering each other: on a team, it's on, for a
    // harness that reads who a message is from, the one that honors it.
    // Its harness is asked before anything changes, so nothing slow comes
    // between a grant taken and the agent's stop.
    let contract = link_agent::adapter::Adapter::find(settings.harness())
        .and_then(|adapter| adapter.contract());
    let honors = contract.as_ref().is_ok_and(|c| c.from);
    // One that writes only the folders its tools reach needs such a tool.
    let by_tool = contract.as_ref().is_ok_and(|c| c.folders);
    let mut table = read_team(team)?;
    let members = table
        .entry("member")
        .or_insert_with(|| toml::Table::new().into())
        .as_table_mut()
        .within("its [member] isn't a table")?;
    // Under another name before: renamed, its purpose kept unless given.
    let old_purpose = before.member(&id).and_then(|(_, m)| m.purpose.clone());
    if let Some((old, _)) = before.member(&id) {
        members.remove(old);
    }
    let mut entry = toml::Table::new();
    entry.insert("id".into(), id.clone().into());
    if let Some(purpose) = purpose.map(str::to_string).or(old_purpose) {
        entry.insert("purpose".into(), purpose.into());
    }
    members.insert(member.clone(), entry.into());
    if before
        .member(&id)
        .is_some_and(|(old, _)| before.lead.as_ref() == Some(old))
    {
        table.insert("lead".into(), member.clone().into());
    }
    let was = std::fs::read_to_string(settings::team_path(team)).within("reading the team")?;
    write_team(team, &table)?;
    let mut scheduled = false;
    let mut join = || -> Result<_, Report> {
        // A team whose opinions its own can't take is refused.
        settings.spec().map_err(|err| {
            Report::error(sentence!(
                "{} can't be on team {}.",
                Name::new("agent", agent),
                Name::new("team", team)
            ))
            .cause(err)
        })?;
        // Its grants with this one, which is what it's granted already where
        // none is given, and that one: one left under the team's name by an
        // earlier team is lost too.
        let member_before = before.member(&id).is_some();
        let granted = |mut sandbox: sandbox_file::Sandbox| -> anyhow::Result<_> {
            let had = sandbox.spec.teams.remove(team);
            let kept = had.clone().filter(|_| member_before);
            let grant = grant.clone().or(kept).unwrap_or_else(no_grant);
            if !grant.is_empty() {
                let teams = &mut sandbox.spec.teams;
                teams.insert(team.to_string(), grant.clone());
            }
            sandbox.check()?;
            Ok((sandbox, grant, had.unwrap_or_else(no_grant)))
        };
        // What it can't be granted is refused before anything else is made.
        let (_, grant_now, _) = granted(sandbox_file::load(agent)?)?;
        let now = team_now(team)?;
        if let Some(shared) = &now.shared {
            make_shared(team, shared)?;
            for folder in grant_now.write.iter().chain(&grant_now.read) {
                let folder = shared.join(folder);
                // Whatever is there stays: a link is never followed.
                if folder.symlink_metadata().is_err() {
                    std::fs::create_dir_all(&folder)
                        .within(format!("creating {}", folder.display()))?;
                }
            }
        }
        scheduled = honors
            && settings
                .set_tool_enabled("scheduler", true)
                .within("turning its scheduler on")?;
        // Its grant last: nothing that can fail comes between what it loses
        // and its stop.
        let given = settings.regrant(false, |read| {
            let (sandbox, grant, had) = granted(read?)?;
            let regranted = had != grant;
            anyhow::Ok((Some(sandbox), (grant, regranted)))
        })?;
        Ok((now, given))
    };
    let (now, ((grant, regranted), took)) = match join() {
        Ok(joined) => joined,
        // The team, and the agent, as they were.
        Err(err) => {
            undoing::file_back(team, &was);
            if scheduled {
                undoing::scheduler_off(agent);
            }
            return Err(err);
        }
    };
    let joined = before.member(&id).is_none();
    let renamed = before.member(&id).is_some_and(|(old, _)| *old != member);
    let purpose = match now.member(&id).and_then(|(_, m)| m.purpose.clone()) {
        Some(purpose) => Value::from(format!(" ({purpose})")),
        None => Value::from(""),
    };
    let reaches = match &now.shared {
        Some(_) => Value::from(format!(": {}", reach(&grant))),
        None => Value::from(""),
    };
    let lost = match took || losses::behind(agent) {
        true => lose(&[agent.to_string()]),
        false => Lost::default(),
    };
    let scheduler = match scheduled {
        true => Value::from(", its scheduler on for messages to its teammates"),
        false => Value::from(""),
    };
    Ok(Added {
        no_writer: grants::no_writer(agent, &settings, &grant, by_tool),
        said: sentence!(
            "{} is on team {} as {}{}{}{}.",
            Name::new("agent", agent),
            Name::new("team", team),
            Name::new("member", &member),
            purpose,
            reaches,
            scheduler
        ),
        changed: joined || regranted || scheduled,
        roster: joined || renamed,
        scheduled,
        lost,
    })
}

/// What [`add`] did: the sentence that says so, whether it changed the
/// agent's grant or settings, and whether it changed the team's roster.
/// A purpose alone changes none of them.
struct Added {
    said: Sentence,
    /// Said where it's given a folder to write and has no tool that could.
    no_writer: Option<Note>,
    /// Its grant or settings changed: it takes them at a start of its own.
    changed: bool,
    /// It joined, or took another name: each member's scheduler reads whom
    /// it may send to at its start, so every member takes it.
    roster: bool,
    /// Whether its scheduler was turned on for it.
    scheduled: bool,
    /// The agent, stopped where it no longer reaches some of what it was
    /// granted.
    lost: Lost,
}

/// `lnk agent team remove <team> --member <agent>`: the agent named, or
/// where none here has that name, the member the team's file names so,
/// which is how one deleted since is taken off.
async fn remove(out: &mut Out, team: &str, agent: &str) -> Result<Done, Report> {
    let before = team_now(team)?;
    let ids = by_id()?;
    let here = Settings::path_of(agent).exists();
    let named = here
        .then(|| before.member(&settings::key_of(agent)))
        .flatten()
        .or_else(|| {
            before
                .members
                .get_key_value(agent)
                .filter(|(_, member)| member.owner.is_none() && !ids.contains_key(&member.id))
        });
    let Some((member, entry)) = named else {
        // Taken off by a command cut short before it restarted.
        if here {
            crate::restarting::end_left(&[agent.to_string()]);
        }
        if here && losses::behind(agent) {
            restart(out, lose(&[agent.to_string()]), &[]).await?;
            return Ok(Done::success(sentence!(
                "{} is off team {} already, and is restarted without what it lost.",
                Name::new("agent", agent),
                Name::new("team", team)
            )));
        }
        return Err(Report::error(sentence!(
            "{} isn't on team {}.",
            Name::new("agent", agent),
            Name::new("team", team)
        ))
        .exit(Exit::Usage)
        .next(cmd!("lnk agent team list"), "see who is"));
    };
    let (member, id) = (member.clone(), entry.id.clone());
    // The agent named, where it's here, whatever the list of them says.
    let off: Vec<String> = match here {
        true => vec![agent.to_string()],
        false => ids.get(&id).cloned().into_iter().collect(),
    };
    let mut table = read_team(team)?;
    link_agent_spec::team_edits::remove(&mut table, &member)?;
    losses::losing(&off, || -> anyhow::Result<()> {
        write_team(team, &table)?;
        // It lost its grant and every other member a teammate.
        for agent in &off {
            drop_grant(out, agent, team);
        }
        Ok(())
    })?;
    restart(out, lose(&off), &names_of(&before, &ids)).await?;
    Ok(Done::success(sentence!(
        "{} is off team {}.",
        Name::new("agent", agent),
        Name::new("team", team)
    )))
}

/// Takes agent `id` off every team it's on (`lnk agent delete`): the
/// teams' names. A team that can't be read or written keeps it, and is
/// named with what takes it off.
pub fn leave_all(out: &mut Out, id: &str) -> Vec<String> {
    let _control = match control() {
        Ok(lock) => lock,
        Err(err) => {
            out.block(
                Report::warning(sentence!("The agent's teams could not be changed.")).cause(err),
            );
            return Vec::new();
        }
    };
    // One it can't read is its caller's to say.
    let teams = match settings::teams_read(id) {
        Ok((teams, _)) => teams,
        Err(err) => {
            out.block(
                Report::warning(sentence!("The agent's teams could not be changed.")).cause(err),
            );
            return Vec::new();
        }
    };
    let mut left = Vec::new();
    for name in teams.into_iter().map(|team| team.name) {
        match leave(&name, id) {
            Ok(true) => left.push(name),
            Ok(false) => {}
            Err(err) => {
                let shown = Name::new("team", &name);
                out.block(
                    Report::warning(sentence!(
                        "Team {} couldn't be changed, so it may still list the agent.",
                        &shown
                    ))
                    .why(Sentence::adopt(&format!("{err:#}")))
                    .next(
                        cmd!("lnk agent team remove {} --member <member>", &shown),
                        "take it off by its name there, once the team's file reads",
                    ),
                );
            }
        }
    }
    left
}

/// Takes agent `id` off team `name`, its lead too: whether it was on it.
fn leave(name: &str, id: &str) -> anyhow::Result<bool> {
    let team = team_now(name)?;
    let Some((member, _)) = team.member(id) else {
        return Ok(false);
    };
    let mut table = read_team(name)?;
    if let Some(members) = table.get_mut("member").and_then(toml::Value::as_table_mut) {
        members.remove(member);
    }
    if team.lead.as_ref() == Some(member) {
        table.remove("lead");
    }
    write_team(name, &table)?;
    Ok(true)
}

/// Restarts the running members of `teams`, each once, after an agent
/// left them all (`lnk agent delete`), so each takes the change.
pub async fn restart_after_leaving(out: &mut Out, teams: &[String]) -> Result<(), Report> {
    let ids = by_id()?;
    let names: Vec<String> = teams
        .iter()
        .filter_map(|t| team_now(t).ok())
        .flat_map(|t| names_of(&t, &ids))
        .collect();
    restart(out, Lost::default(), &names).await
}

/// `lnk agent team delete <team> [--yes]`.
async fn delete(out: &mut Out, team: &str, yes: bool) -> Result<Done, Report> {
    let gone = team_now(team)?;
    let shown = Name::new("team", team);
    let sure = Question::confirm(sentence!("Delete team {}?", &shown), false)
        .why(prose!(
            "Its {} members leave it; its folder is put aside.",
            Value::from(gone.members.len() as u64)
        ))
        .yes(yes);
    if !out.ask(sure)? {
        out.block(Note(sentence!("Nothing deleted.")));
        return Ok(Done::shown());
    }
    let _control = control()?;
    // The team may have gone while this waited for the lock.
    let gone = team_now(team)?;
    // Its members' grants go first, while its file still says who they
    // are, and they stop: whatever becomes of the rest, none runs on with
    // the team's folders, and none writes there as they move.
    let ids = by_id()?;
    let members = names_of(&gone, &ids);
    let mut losers = Vec::new();
    for (id, agent) in &ids {
        if settings::id_of(agent).is_none() {
            losing::unknown(out, agent, team);
        } else if gone.has(id) && losing::loses(agent, id, &gone, None) {
            losers.push(agent.clone());
        }
    }
    losers.sort();
    losses::losing(&losers, || -> anyhow::Result<()> {
        for agent in &losers {
            drop_grant(out, agent, team);
        }
        Ok(())
    })?;
    let lost = lose(&losers);
    crate::restarting::end_left(&members);
    crate::memory::forget_team(&gone);
    // Its folder is put aside, as a team's that left is, never left where
    // its name is taken: before its file goes, so the same command
    // finishes where it couldn't be.
    let folder = settings::team_dir(team);
    let removed = put_aside(team).and_then(|kept| {
        settings::ids::TEAMS.retire(&gone.id)?;
        std::fs::remove_file(settings::team_path(team))
            .within(format!("removing {}", settings::team_path(team).display()))?;
        Ok(kept)
    });
    let kept = match removed {
        Ok(kept) => kept,
        Err(err) => {
            // Each that didn't restart is said beside why the delete stopped.
            if let Err(also) = restart(out, lost, &[]).await {
                out.block(also);
            }
            return Err(err.into());
        }
    };
    let mut done = Done::success(sentence!("Team {} is deleted.", &shown));
    if let Some(kept) = kept {
        done = done.changed(
            "Its folder and shared files are kept aside, as a deleted agent's are",
            Where::new(kept),
        );
    }
    restart(out, lost, &members).await?;
    if let Some(shared) = gone
        .shared
        .as_ref()
        .filter(|shared| !shared.starts_with(&folder))
    {
        done = done.changed("Its shared folder stays where it is", Where::new(shared));
    }
    Ok(done)
}

/// Team `team` as its file says now.
fn team_now(team: &str) -> anyhow::Result<Team> {
    settings::team(team)
}

/// Every team CLI writer, including removal during agent deletion,
/// serializes on this one lock rather than a replaceable document.
fn control() -> anyhow::Result<std::fs::File> {
    link_files::lock_of(&settings::teams_dir().join(constants::CONTROL_LOCK))
}

/// Team `team`'s file as a table, to change.
fn read_team(team: &str) -> anyhow::Result<toml::Table> {
    let path = settings::team_path(team);
    let text = std::fs::read_to_string(&path).within(format!("reading {}", path.display()))?;
    toml::from_str(&text).within(format!("reading {}", path.display()))
}

/// Writes team `team`'s file from `table`, once it reads as a team's, its
/// members in the order its file here lists them, any new one after.
pub(crate) fn write_team(team: &str, table: &toml::Table) -> anyhow::Result<()> {
    let listed = match std::fs::read_to_string(settings::team_path(team)) {
        Ok(text) => link_agent_spec::listed_members(&text)?,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Vec::new(),
        Err(err) => return Err(err).within("reading the team's file"),
    };
    write_team_listed(team, table, &listed)
}

/// [`write_team`], its members in the order `listed` gives: a team that
/// came from another machine keeps the order its file there gave.
pub(crate) fn write_team_listed(
    team: &str,
    table: &toml::Table,
    listed: &[String],
) -> anyhow::Result<()> {
    let text = settings::team_file_text(team, table, listed)?;
    link_agent_spec::parse_team(&text).within("the team's file")?;
    let path = settings::team_path(team);
    link_files::create_private_dir(&settings::teams_dir())
        .within(format!("creating {}", settings::teams_dir().display()))?;
    link_files::write_private(&path, text.as_bytes()).within(format!("writing {}", path.display()))
}

/// The team's own folder and its shared folder, made: its own only the
/// user's, as what its tools keep is there.
fn make_shared(team: &str, shared: &Path) -> anyhow::Result<()> {
    let own = settings::team_dir(team);
    link_files::create_private_dir(&own).within(format!("creating {}", own.display()))?;
    std::fs::create_dir_all(shared).within(format!("creating {}", shared.display()))
}

/// What a new team `team` says of the folder that was there under its
/// name, now at `kept`.
fn left_there(team: &str, kept: &Path) -> Note {
    Note(sentence!(
        "A folder left under the name {} is put aside, so the new team starts with none of its files: {}.",
        Name::new("team", team),
        Where::new(kept)
    ))
}

/// Agent `name`'s settings, when it's here.
fn here(name: &str) -> Result<Settings, Report> {
    link_machine::machine::check_name(name)?;
    if !Settings::path_of(name).exists() {
        return Err(Report::error(sentence!(
            "There is no agent named {} here.",
            Name::new("agent", name)
        ))
        .exit(Exit::Usage)
        .next(cmd!("lnk agent list"), "see them"));
    }
    Ok(Settings::load(name)?)
}

/// Every agent here, by its ID: each agent's settings read once, for a
/// command, not once for each member it looks for.
fn by_id() -> anyhow::Result<HashMap<String, String>> {
    let mut ids = HashMap::new();
    for name in settings::names().within("listing the agents here")? {
        ids.entry(settings::key_of(&name)).or_insert(name);
    }
    Ok(ids)
}

/// The names of `team`'s members here, found in `ids` ([`by_id`]).
fn names_of(team: &Team, ids: &HashMap<String, String>) -> Vec<String> {
    team.members
        .values()
        .filter_map(|m| ids.get(&m.id).cloned())
        .collect()
}

/// Restarts each agent a team's change changed that runs, or is asleep,
/// once however often it's named, so each takes it at a start of its own:
/// those that `lost` something first, stopped for it already ([`lose`]),
/// then the `others`, whose grant, settings or teammates changed. Each is tried, whatever another's
/// restart does. One that lost something and can't restart is stopped
/// ([`crate::restarting`]); any other runs on as it was. An error names
/// those that didn't restart. A member the change didn't touch keeps
/// running.
async fn restart(out: &mut Out, mut lost: Lost, others: &[String]) -> Result<(), Report> {
    use crate::restarting::{self, Change};
    // One that's stopped may have been left so by a command cut short.
    restarting::end_left(others);
    // One that lost something by a command cut short loses it now.
    let behind: Vec<String> = others
        .iter()
        .filter(|name| !lost.has(name) && losses::behind(name))
        .cloned()
        .collect();
    lost.join(lose(&behind));
    let first: BTreeSet<&String> = lost.stopped.iter().chain(&lost.in_terminal).collect();
    let others: BTreeSet<String> = others
        .iter()
        .filter(|name| !first.contains(name))
        .cloned()
        .collect();
    let others: Vec<String> = others.into_iter().collect();
    let gave = restarting::serves_each(&others);
    let each = first
        .into_iter()
        .map(|name| (name.clone(), Change::Took, true))
        .chain(
            others
                .into_iter()
                .zip(gave)
                .map(|(name, serves)| (name, Change::Gave, serves)),
        );
    // One in a terminal can't be restarted from here: it takes the
    // change only when started again, so it's said.
    let mut restarted = Vec::new();
    for (name, change, serves) in each {
        if service::foreground_running(&name) {
            let shown = Name::new("agent", &name);
            let mut said = Report::warning(sentence!(
                "{} runs in a terminal, so it takes the team's change when you stop it and start it again.",
                &shown
            ));
            if change == Change::Took {
                said = said.next(
                    cmd!("lnk agent stop --agent {}", &shown),
                    "stop it, so it no longer has what it lost",
                );
            }
            out.block(said);
        } else if serves {
            restarted.push((name, change));
        }
    }
    if restarted.is_empty() {
        return Ok(());
    }
    let list = |names: Vec<&String>| {
        Value::List(
            names
                .into_iter()
                .map(|n| Name::new("agent", n).into())
                .collect(),
        )
    };
    out.block(Note(sentence!(
        "Restarting {} with it.",
        list(restarted.iter().map(|(name, _)| name).collect())
    )));
    let mut failed = Vec::new();
    for (name, change) in &restarted {
        if let Err(err) = restarting::restart(out, name, *change).await {
            out.block(restarting::warned(err));
            failed.push(name);
        }
    }
    if failed.is_empty() {
        return Ok(());
    }
    Err(Report::error(sentence!(
        "{} didn't restart with the team's change.",
        list(failed)
    ))
    .why(prose!("The change itself is made."))
    .next(
        cmd!("lnk agent start --agent <agent>"),
        "start one with it, once what stopped it is put right",
    ))
}
