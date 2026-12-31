//! Every team command on a team a cloud account hosts, as one typed call
//! through that account's adapter's `agent-call`, as a hosted agent's
//! commands go: the team named by its ID, `group:<id>`, found in the
//! account's own listing (`agent.team.list`), and what the account
//! answered shown. Only a team's move goes through `agent-team`
//! ([`call`]).
use anyhow::{anyhow, ensure};
use link_agent::{cli, hosted, settings};
use link_agent_place::{
    Account,
    teams::{Action, Reply},
};
use link_format::{Done, Exit, Foreign, Name, Out, Report, Table, Value, WithinExt, cmd, sentence};
use serde::Deserialize;

mod inspecting;
pub(super) use inspecting::{delete, show};

/// `action`, a step of a team's move, through `account`'s `agent-team`.
pub(super) fn call(account: &Account, action: Action) -> anyhow::Result<Reply> {
    hosted::call(account, "agent-team", |r| r.team = Some(action))?
        .team
        .within("this cloud doesn't answer team commands")
}

/// A team a cloud account hosts, as its listing answers it.
#[derive(Clone, Debug)]
pub(super) struct Hosted {
    /// Its ID, bare.
    pub id: String,
    pub name: String,
    /// Its members, by their names on it.
    pub members: Vec<String>,
}

impl Hosted {
    /// Its ID as a call names it, `group:<id>`.
    pub fn resource(&self) -> String {
        link_agent_team::resource(&self.id)
    }
}

/// Action `action` with `args`, taken on `account` as a typed call
/// through its adapter's `agent-call`, and with `spec` its specification:
/// what it answered.
pub(super) fn rest(
    account: &Account,
    action: &str,
    args: serde_json::Value,
    spec: Option<serde_json::Value>,
) -> anyhow::Result<serde_json::Value> {
    let mut call = hosted::call_of(account, action, args, None)?;
    if let Some(spec) = spec {
        call.spec = spec;
    }
    let sent = link_agent_place::send_blocking(account, &call, |_| Ok(()))?;
    hosted::output(&account.name, sent)
}

/// `lnk agent team create <team> --cloud <account> --archive <file>`:
/// the team's archive sent whole to the account, which makes its members
/// and the team, all or none, under the name given, and says what's
/// left to connect.
pub(super) fn import(
    out: &mut Out,
    cloud: &str,
    team: Option<&str>,
    archive: &std::path::Path,
) -> Result<Done, Report> {
    let account = link_agent_place::account(cloud).ok_or_else(|| {
        link_format::refused(anyhow!(
            "no cloud account named {cloud:?} here: lnk cloud list lists yours"
        ))
    })?;
    let archive = std::path::absolute(archive).within("finding the archive")?;
    if !archive.is_file() {
        return Err(Report::error(sentence!(
            "There's no archive at {}.",
            Foreign::new(&archive.display().to_string())
        ))
        .exit(Exit::Usage)
        .next(cmd!("lnk archive export"), "write a team's archive"));
    }
    let Some(team) = team else {
        return Err(Report::error(sentence!(
            "A team made from its archive on a cloud takes its name."
        ))
        .exit(Exit::Usage)
        .next(
            cmd!("lnk agent team create <team> --cloud <cloud> --archive <file>"),
            "name the new team",
        ));
    };
    let (args, spec) = import_call(team, &archive);
    let answered = rest(&account, "agent.team.create", args, spec)?;
    out.answer(&answered);
    Ok(Done::shown())
}

/// What `lnk agent team create <team> --cloud --archive <archive>`
/// sends: its arguments and its specification, the team specification
/// the action binds, naming the team alone, since the archive says the
/// rest.
fn import_call(
    team: &str,
    archive: &std::path::Path,
) -> (serde_json::Value, Option<serde_json::Value>) {
    let args = serde_json::json!({"archive": archive.to_string_lossy(), "team": team});
    (args, Some(serde_json::json!({ "name": team })))
}

/// Action `action` with `args` on `account`, its report shown.
fn act(
    out: &mut Out,
    account: &Account,
    action: &str,
    args: serde_json::Value,
) -> Result<Done, Report> {
    let answered = rest(account, action, args, None)?;
    out.answer(&answered);
    Ok(Done::shown())
}

/// The teams `account` hosts, as its `agent.team.list` answers them,
/// each checked.
fn teams_of(account: &Account) -> anyhow::Result<Vec<Hosted>> {
    #[derive(Deserialize)]
    struct Listed {
        teams: Vec<Team>,
    }
    #[derive(Deserialize)]
    struct Team {
        name: String,
        resource: String,
        members: Vec<Member>,
    }
    #[derive(Deserialize)]
    struct Member {
        name: String,
    }
    let listed: Listed = serde_json::from_value(rest(
        account,
        "agent.team.list",
        serde_json::json!({}),
        None,
    )?)
    .within(format!(
        "the teams {} listed",
        link_format::clean(&account.name)
    ))?;
    listed
        .teams
        .into_iter()
        .map(|team| {
            let id = team
                .resource
                .strip_prefix(&format!("{}:", link_agent_team::KIND))
                .within("a listed team isn't named by its ID")?
                .to_string();
            link_machine::machine::check_id(&id)?;
            link_machine::machine::check_name(&team.name)?;
            Ok(Hosted {
                id,
                name: team.name,
                members: team.members.into_iter().map(|m| m.name).collect(),
            })
        })
        .collect()
}

/// The teams `account` keeps, as its `agent-team list` answers them for
/// a team's move, which goes through `agent-team` alone.
fn moving_teams_of(account: &Account) -> anyhow::Result<Vec<Hosted>> {
    call(
        account,
        Action::List(link_agent_place::teams::TeamActionList {}),
    )?
    .teams
    .unwrap_or_default()
    .into_iter()
    .map(|team| {
        link_machine::machine::check_id(&team.id)?;
        link_machine::machine::check_name(&team.name)?;
        // A move names its members by their IDs, in its movement.
        Ok(Hosted {
            id: team.id,
            name: team.name,
            members: Vec::new(),
        })
    })
    .collect()
}

/// The hosted team `named` names, `team` or `team@account`, by its name
/// or its ID, and the account hosting it, as the account's own listing
/// (`agent.team.list`) answers.
pub(super) fn find(named: &str) -> anyhow::Result<(Account, Hosted)> {
    find_by(named, teams_of)
}

/// [`find`], for a team's move: as the account's `agent-team list`
/// answers, the move's own step.
pub(super) fn find_moving(named: &str) -> anyhow::Result<(Account, Hosted)> {
    find_by(named, moving_teams_of)
}

fn find_by(
    named: &str,
    teams_of: impl Fn(&Account) -> anyhow::Result<Vec<Hosted>>,
) -> anyhow::Result<(Account, Hosted)> {
    let (name, account) = named
        .rsplit_once('@')
        .map_or((named, None), |(n, a)| (n, Some(a)));
    let accounts = match account {
        Some(account) => {
            vec![link_agent_place::account(account).within("no such cloud account")?]
        }
        None => hosted::hosting(),
    };
    let mut found = Vec::new();
    for account in accounts {
        let teams = match teams_of(&account) {
            Ok(teams) => teams,
            Err(e) if named.contains('@') => return Err(e),
            Err(_) => continue,
        };
        for team in teams {
            if team.name == name || team.id == name {
                found.push((account.duplicate(), team));
            }
        }
    }
    ensure!(
        found.len() <= 1,
        "more than one cloud has this team: name team@account"
    );
    found.pop().ok_or_else(|| {
        link_format::refused(anyhow!(
            "no team of that name here or in a cloud (lnk agent team list shows them)"
        ))
    })
}
use link_secretive::Duplicate;

/// The team specification `file` applied by cloud account `cloud`
/// (`agent.team.create` with it as the call's specification): the
/// account's report, holding the file it keeps.
pub(super) fn apply(out: &mut Out, cloud: &str, file: &str) -> Result<Done, Report> {
    let desired = link_agent_spec::parse_team_definition(file)?;
    let account = link_agent_place::account(cloud).within("no such cloud account")?;
    let mut table: toml::Table = toml::from_str(file).within("reading the team's specification")?;
    table.remove("schema");
    table.remove("kind");
    let spec = serde_json::to_value(&table).within("writing the team's specification")?;
    let answered = rest(
        &account,
        "agent.team.create",
        serde_json::json!({"team": desired.name}),
        Some(spec),
    )?;
    out.answer(&answered);
    Ok(Done::shown())
}

/// `lnk agent team start` and `stop` on a hosted team.
pub(super) fn lifecycle(out: &mut Out, named: &str, start: bool) -> Result<Done, Report> {
    let (account, team) = find(named)?;
    let action = if start {
        "agent.team.start"
    } else {
        "agent.team.stop"
    };
    act(
        out,
        &account,
        action,
        serde_json::json!({"team": team.resource()}),
    )
}

/// The agent `named` names on `account`, by its name or ID: its
/// `agent:<id>`.
fn agent_on(account: &Account, named: &str) -> anyhow::Result<String> {
    let agents = hosted::hosted_agents(account)?;
    let agent = agents
        .iter()
        .find(|a| a.id == named || a.name == named || settings::ids::written(&a.id) == named)
        .within(format!(
            "{} hosts no agent of yours by that name or ID",
            link_format::clean(&account.name)
        ))?;
    Ok(settings::ids::written(&agent.id))
}

/// `lnk agent team add` on a hosted team: an agent the same account
/// hosts put on it, or renamed or regranted there.
pub(super) fn add(out: &mut Out, args: cli::TeamAddArgs) -> Result<Done, Report> {
    let (account, team) = find(&args.team)?;
    let mut call = serde_json::json!({
        "team": team.resource(),
        "member": agent_on(&account, &args.member)?,
    });
    if let Some(name) = args.r#as {
        call["as"] = name.into();
    }
    if let Some(purpose) = args.purpose {
        call["purpose"] = purpose.into();
    }
    if !args.write.is_empty() {
        call["write"] = args.write.into();
    }
    if !args.read.is_empty() {
        call["read"] = args.read.into();
    }
    act(out, &account, "agent.team.add", call)
}

/// `lnk agent team-member add`: another account's agent invited to a
/// hosted team.
pub(super) fn invite(out: &mut Out, args: cli::TeamMemberAddArgs) -> Result<Done, Report> {
    let (account, team) = find(&args.team)?;
    let mut call = serde_json::json!({"team": team.resource(), "member": &args.member});
    if let Some(name) = args.r#as {
        call["as"] = name.into();
    }
    if let Some(purpose) = args.purpose {
        call["purpose"] = purpose.into();
    }
    if !args.write.is_empty() {
        call["write"] = args.write.into();
    }
    if !args.read.is_empty() {
        call["read"] = args.read.into();
    }
    act(out, &account, "agent.team-member.add", call)?;
    Ok(Done::shown().next(
        cmd!(
            "lnk agent team join <owner/team@cloud> --member {}",
            Name::new("agent", &args.member)
        ),
        "its owner must join before it can participate",
    ))
}

/// `lnk agent team remove` on a hosted team: the member taken off, by its
/// name on the team, its agent's name or ID, or `<owner>/<ID>`.
pub(super) fn remove(out: &mut Out, named: &str, member: &str) -> Result<Done, Report> {
    let (account, team) = find(named)?;
    let member = match team.members.iter().any(|m| m == member) || member.contains('/') {
        true => member.to_string(),
        false => agent_on(&account, member).unwrap_or_else(|_| member.to_string()),
    };
    act(
        out,
        &account,
        "agent.team.remove",
        serde_json::json!({"team": team.resource(), "member": member}),
    )
}

/// `lnk agent team-memory start` and `stop` on a hosted team.
pub(super) fn memory(out: &mut Out, named: &str, on: bool) -> Result<Done, Report> {
    let (account, team) = find(named)?;
    let action = if on {
        "agent.team-memory.start"
    } else {
        "agent.team-memory.stop"
    };
    act(
        out,
        &account,
        action,
        serde_json::json!({"team": team.resource()}),
    )
}

/// `lnk agent team join` and `leave`: a hosted agent of yours on another
/// account's team, `<team owner>/<team>@<cloud account>`, by its
/// invitation there.
pub(super) fn joining(
    out: &mut Out,
    team: String,
    agent: &str,
    join: bool,
) -> Result<Done, Report> {
    let (named, account) = team
        .rsplit_once('@')
        .within("name <team owner>/<team>@<cloud account>")?;
    let (owner, _) = named
        .split_once('/')
        .within("name <team owner>/<team>@<cloud account>")?;
    link_agent_contract::identity::check_owner(owner)?;
    let account = link_agent_place::account(account).within("no such cloud account")?;
    let action = if join {
        "agent.team.join"
    } else {
        "agent.team.leave"
    };
    act(
        out,
        &account,
        action,
        serde_json::json!({"team": named, "member": agent_on(&account, agent)?}),
    )
}

/// Each team on a cloud account that hosts agents, by its shared folder
/// here, owned by its group (`group:<its ID>`), for `lnk storage`
/// ([`link_storage_contract::FOLDERS`]); an account that doesn't answer,
/// or a team that isn't plain, says none.
pub(crate) fn hosted_teams() -> Vec<link_storage_contract::Owned> {
    let mut teams = Vec::new();
    for account in hosted::hosting() {
        let Ok(listed) = teams_of(&account) else {
            continue;
        };
        for team in listed {
            let Ok(owner) = link_agent::owners::group(&team.id) else {
                continue;
            };
            teams.push(link_storage_contract::Owned {
                owner,
                root: shared(&team.name),
                name: team.name,
                running: None,
                account: Some(account.name.clone()),
            });
        }
    }
    teams
}

/// Hosted team `name`'s shared folder here.
fn shared(name: &str) -> std::path::PathBuf {
    link_files::home_dir()
        .join("Link/Teams")
        .join(name)
        .join("shared")
}

/// The hosted teams, for `lnk agent team list`: shown, or with `--json`
/// returned, each with its account and its folder here.
pub(super) fn listed(out: &mut Out, json: bool) -> Result<Vec<serde_json::Value>, Report> {
    let mut table = Table::new(["Team", "Members"], sentence!("No hosted teams."));
    let mut listed = Vec::new();
    for account in hosted::hosting() {
        let Ok(teams) = teams_of(&account) else {
            continue;
        };
        for team in teams {
            if json {
                listed.push(serde_json::json!({
                    "name": team.name, "resource": team.resource(),
                    "account": account.name, "members": team.members,
                    "shared": shared(&team.name),
                }));
            }
            table.row([
                Name::new("team", format!("{}@{}", team.name, account.name)).into(),
                Value::from(team.members.len() as u64),
            ]);
        }
    }
    if !json && !table.is_empty() {
        out.block(table);
    }
    Ok(listed)
}

pub(super) fn is_remote(team: &str) -> bool {
    team.contains('@') || !settings::team_path(team).exists()
}

/// `lnk agent team backup` and `restore`.
pub(super) fn snapshot(out: &mut Out, named: &str, restore: bool) -> Result<Done, Report> {
    let (account, team) = find(named)?;
    let action = if restore {
        "agent.team.restore"
    } else {
        "agent.team.backup"
    };
    act(
        out,
        &account,
        action,
        serde_json::json!({"team": team.resource()}),
    )
}

#[cfg(test)]
mod tests {
    /// A team made from its archive is sent with a specification the
    /// cloud reads as the team specification it binds, naming the team as
    /// its name argument does. A call with none carries an empty one, as
    /// the REST surfaces read it.
    #[test]
    fn a_team_made_from_its_archive_is_sent_a_specification_naming_it() {
        let (args, spec) = super::import_call("copy", std::path::Path::new("/t.tar.gz"));
        assert_eq!(args["team"], "copy");
        let spec = spec.unwrap_or_else(|| serde_json::json!({}));
        let read: link_agent_spec::declared::Team = serde_json::from_value(spec.clone())
            .unwrap_or_else(|err| panic!("{spec} isn't a team specification: {err}"));
        assert_eq!(read.name, "copy");
    }
}
