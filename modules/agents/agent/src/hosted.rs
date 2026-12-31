//! Cloud accounts that run agents: an account whose adapter answers
//! the `agent-*` commands of `link_agent_place` runs agents itself,
//! with no box. `lnk agent move <account>` moves one there, `lnk agent
//! list` finds those it hosts (`agent-list`), and `lnk storage` reaches
//! their Home through it. What an adapter answers is untrusted: every
//! name, ID and time is checked before it's shown or used.

use link_format::WithinExt;
use std::process::Stdio;

use anyhow::{anyhow, bail};
use link_agent_place::{self as cloud, Account, HostedAgent, Refused, Reply, Request};
use link_secretive::Duplicate;
use serde::{Deserialize, Serialize};

/// Your cloud accounts (`lnk cloud list --json`), by their names; none,
/// the failure said, when that can't say.
pub fn accounts() -> Vec<String> {
    #[derive(Deserialize)]
    struct Listed {
        name: String,
    }
    if !link_core::module_present("cloud") {
        return Vec::new();
    }
    crate::answered::json_of::<Vec<Listed>>(
        link_core::lnk()
            .args(["cloud", "list", "--json"])
            .stdin(Stdio::null()),
        "lnk cloud list --json",
    )
    // `json_of` says its failure where it happens.
    .map_or_else(Vec::new, |a| a.into_iter().map(|a| a.name).collect())
}

/// Whether `account` runs agents: its adapter answers `agent-runs`
/// with `runs_agents: true`. One with no such command, or that fails,
/// runs none.
pub fn runs_agents(account: &Account) -> bool {
    let request = Request {
        account: account.duplicate(),
        ..Request::default()
    };
    cloud::call_quietly(&account.kind, "agent-runs", &request)
        .is_ok_and(|reply| reply.runs_agents == Some(true))
}

/// Each of your cloud accounts that runs agents, as each answered
/// `agent-runs` once ([`RunsAgents`]), so an account that doesn't (aws,
/// gcp) is asked once, never again.
pub fn hosting() -> Vec<Account> {
    let mut kept = RunsAgents::load();
    let accounts: Vec<Account> = accounts()
        .iter()
        .filter_map(|name| cloud::account(name))
        .collect();
    let learned = accounts
        .iter()
        .fold(false, |learned, account| kept.learn(account) | learned);
    if learned {
        link_format::Reported::reported(kept.save(), "save the accounts that run agents");
    }
    accounts
        .into_iter()
        .filter(|account| kept.of(account))
        .collect()
}

/// `~/.lnk/safe/agents/places/runs-agents.toml`: whether each account
/// runs agents, as its adapter answered `agent-runs` once
/// ([`runs_agents`]), by name, with the kind and identity it was asked
/// as: an account connected again as another is asked again.
#[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct RunsAgents {
    #[serde(default)]
    pub accounts: std::collections::BTreeMap<String, RunsAgentsAnswer>,
}

/// What an account answered `agent-runs`, and as which account.
#[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct RunsAgentsAnswer {
    pub kind: String,
    pub identity: String,
    pub runs_agents: bool,
}

link_files::specification!(RunsAgents, include_str!("runs_agents.schema.toml"));

/// The agents run elsewhere, which an upgrade converts.
pub(crate) fn saved() -> link_files::upgrade::Saved {
    link_files::upgrade::Saved::of::<RunsAgents>()
}

impl RunsAgents {
    /// Its file, where its schema's `[[files]]` says, so the upgrade
    /// that converts it finds it where it's written.
    pub fn path() -> anyhow::Result<std::path::PathBuf> {
        use link_files::schema::Specification;
        let name = Self::format().files[0]
            .path
            .clone()
            .within("the accounts' answers' schema names its file")?;
        Ok(link_files::layout::Hidden::AgentPlaces
            .try_path()?
            .join(name))
    }

    /// What's kept; none, the failure said, when it can't be read, so
    /// each is asked again.
    pub fn load() -> Self {
        match Self::path().and_then(|path| link_files::saved::read(&path)) {
            Ok(kept) => kept,
            Err(err) => {
                link_format::aside_failed("read which accounts run agents", &format!("{err:#}"));
                Self::default()
            }
        }
    }

    pub fn save(&self) -> anyhow::Result<()> {
        let path = Self::path()?;
        if let Some(dir) = path.parent() {
            link_files::create_private_dir(dir)?;
        }
        link_files::saved::write(&path, self).within(format!("writing {}", path.display()))
    }

    /// Whether `account` runs agents: as kept for it, else asked of its
    /// adapter now and kept. True when it changed what's kept.
    pub fn learn(&mut self, account: &Account) -> bool {
        if self
            .accounts
            .get(&account.name)
            .is_some_and(|kept| kept.is(account))
        {
            return false;
        }
        let answer = RunsAgentsAnswer {
            kind: account.kind.clone(),
            identity: identity(account).to_string(),
            runs_agents: runs_agents(account),
        };
        self.accounts.insert(account.name.clone(), answer);
        true
    }

    pub fn of(&self, account: &Account) -> bool {
        self.accounts
            .get(&account.name)
            .is_some_and(|kept| kept.is(account) && kept.runs_agents)
    }
}

impl RunsAgentsAnswer {
    /// Whether it was asked of `account` as it's connected now.
    fn is(&self, account: &Account) -> bool {
        self.kind == account.kind && self.identity == identity(account)
    }
}

/// Who `account` signs in as: its identity, else its login.
fn identity(account: &Account) -> &str {
    match account.identity.is_empty() {
        true => &account.login,
        false => &account.identity,
    }
}

/// Account `account`'s adapter command `command`, with what `more` puts
/// in the request: its reply, what it said on stderr kept for the error.
pub fn call(
    account: &Account,
    command: &str,
    more: impl FnOnce(&mut Request),
) -> anyhow::Result<Reply> {
    let mut request = Request {
        account: account.duplicate(),
        ..Request::default()
    };
    more(&mut request);
    cloud::call_quietly(&account.kind, command, &request)
}

/// Move `move_id` in `account` ended (`agent-abort`): how it ended, or an
/// error when that can't be told.
pub fn abort(account: &Account, move_id: &str) -> anyhow::Result<cloud::Ended> {
    let request = Request {
        account: account.duplicate(),
        r#move: Some(move_id.to_string()),
        ..Request::default()
    };
    cloud::abort(&account.kind, &request)
}

/// Move `move_id` in `account` taken back ([`abort`]): an error when it had
/// switched already, or it can't be told.
pub fn undo(account: &Account, move_id: &str) -> anyhow::Result<()> {
    match abort(account, move_id)? {
        cloud::Ended::Undone(_) => Ok(()),
        cloud::Ended::Switched(at) => bail!(
            "the move had switched already: the agent answers on {}",
            link_format::clean(&at.machine)
        ),
    }
}

/// What [`check_member_move`] found of the teams accounts hosting agents
/// keep.
#[derive(Debug, Default)]
pub struct MemberTeams {
    /// Every such team, by ID: a copy of one's file here isn't a team kept
    /// here.
    pub kept_there: std::collections::BTreeSet<String>,
}

/// An error, the whole team's move, when agent `id`, a member of a team
/// an account hosting agents keeps, goes alone where that team's
/// guarantees can't hold ([`link_agent_team::moving::check`]): `to` says
/// where it goes from each account. The ways back are the ones its
/// `agent-team list` says reach each team from a machine (its folder
/// service), the roster is its team's file there now, and `own`
/// is the agent's sandbox file's grants of the teams' folders when it's
/// here. An account that answers no team commands keeps no team of its.
pub fn check_member_move(
    id: &str,
    own: Option<&std::collections::BTreeMap<String, link_harness_contract::harness::TeamFolders>>,
    to: impl Fn(&Account) -> link_agent_team::moving::Toward,
) -> anyhow::Result<MemberTeams> {
    use link_agent_place::teams::Action;
    use link_agent_team::moving::{Kept, Verdict, Ways, check, keeps_every};
    let mut found = MemberTeams::default();
    for account in hosting() {
        let to = to(&account);
        let reply = match call(&account, "agent-team", |r| {
            r.team = Some(Action::List(link_agent_place::teams::TeamActionList {}))
        }) {
            Ok(reply) => reply,
            Err(err) => {
                link_format::daemon::warn!(
                    "{} didn't list the teams it keeps: {err:#}",
                    account.name
                );
                continue;
            }
        };
        for listed in reply.team.and_then(|t| t.teams).unwrap_or_default() {
            link_machine::machine::check_id(&listed.id)?;
            found.kept_there.insert(listed.id.clone());
            if keeps_every(to) || !listed.members.iter().any(|member| member == id) {
                continue;
            }
            let mut ways = Ways::default();
            if listed.files.is_some() {
                ways.folder.insert(listed.id.clone());
            }
            let team = team_file(&account, &listed)?;
            let grant = own.map(|own| own.get(&team.name).cloned().unwrap_or_default());
            if let Verdict::Refuses(refusal) =
                check(&team, Kept::Hosted, id, grant.as_ref(), to, &ways)?
            {
                return Err(refusal.into());
            }
        }
    }
    Ok(found)
}

/// The file of team `listed`, as its account `account` answers now,
/// checked as the team its listing names.
fn team_file(
    account: &Account,
    listed: &link_agent_place::teams::HostedTeam,
) -> anyhow::Result<link_agent_spec::Team> {
    use link_agent_place::teams::Action;
    let file = call(account, "agent-team", |r| {
        r.team = Some(Action::Get(link_agent_place::teams::TeamActionGet {
            team: listed.id.clone(),
        }))
    })?
    .team
    .and_then(|t| t.file)
    .within("the cloud gave no team's file")?
    .file;
    link_machine::machine::check_id(&listed.id)?;
    link_machine::machine::check_name(&listed.name)?;
    let team = link_agent_spec::parse_team(&file)?;
    anyhow::ensure!(
        team.id == listed.id && team.name == listed.name,
        "the cloud returned another team's file"
    );
    Ok(team)
}

/// Every team the accounts hosting agents here list: an account that
/// doesn't answer is said in the log, and lists none.
pub fn listed_teams() -> Vec<link_agent_place::teams::HostedTeam> {
    use link_agent_place::teams::Action;
    let mut teams = Vec::new();
    for account in hosting() {
        match call(&account, "agent-team", |r| {
            r.team = Some(Action::List(link_agent_place::teams::TeamActionList {}))
        }) {
            Ok(reply) => teams.extend(reply.team.and_then(|t| t.teams).unwrap_or_default()),
            Err(err) => link_format::daemon::warn!(
                "{} didn't list the teams it keeps: {err:#}",
                account.name
            ),
        }
    }
    teams
}

/// A typed call of `action` with `args`, acting on `resource`, as
/// `account`'s customer: what `agent-call` carries
/// ([`link_agent_place::send`]).
pub fn call_of(
    account: &Account,
    action: &str,
    args: serde_json::Value,
    resource: Option<String>,
) -> anyhow::Result<cloud::Call> {
    Ok(cloud::Call {
        action: action
            .parse()
            .map_err(|err| anyhow::anyhow!("{action:?} isn't an action: {err}"))?,
        args,
        spec: serde_json::Value::Null,
        caller: account.identity.clone(),
        resource,
    })
}

/// What a call that came back as `sent` answered, from `account`: its
/// output when it completed, else why not, in a sentence. One the account
/// refused is marked [`link_format::Refused`]: the person's to put right,
/// never a fault of Link's to report. A call refused
/// before it was sent ([`cloud::Sent::Unsent`]) is
/// [`crate::hosted::Unsent`], for its caller to point elsewhere; one
/// refused for now ([`cloud::Sent::Later`]) is [`cloud::Later`], for its
/// caller to send again then.
pub fn output(account: &str, sent: cloud::Sent) -> anyhow::Result<serde_json::Value> {
    use link_actions::call::Outcome;
    let account = link_format::clean(account);
    match sent {
        cloud::Sent::Ended(Outcome::Completed { output }) => Ok(output),
        cloud::Sent::Ended(Outcome::Refused { reason } | Outcome::Declined { reason }) => Err(
            link_format::refused(anyhow!("{account}: {}", link_format::clean(&reason))),
        ),
        cloud::Sent::Ended(Outcome::Failed { reason } | Outcome::Interrupted { reason }) => {
            bail!("{account}: {}", link_format::clean(&reason))
        }
        cloud::Sent::Later(later) => Err(later.into()),
        cloud::Sent::Unsent(why) => Err(Unsent(why).into()),
    }
}

/// The chat `named` names of agent `id`, which `account` hosts, by its ID
/// or its title (`agent.chat.list` there); named none, a new chat titled
/// `title` (`agent.chat.create`). An ID is taken as it is: the account
/// refuses one its agent hasn't.
pub async fn chat_of(
    account: &Account,
    id: &str,
    named: Option<&str>,
    title: Option<&str>,
) -> anyhow::Result<String> {
    #[derive(Deserialize)]
    struct Chat {
        id: String,
        title: Option<String>,
    }
    #[derive(Deserialize)]
    struct Chats {
        chats: Vec<Chat>,
    }
    let agent = crate::settings::ids::written(id);
    let ask = |action: &str, args: serde_json::Value| -> anyhow::Result<cloud::Call> {
        call_of(account, action, args, Some(agent.clone()))
    };
    let answered = |sent| output(&account.name, sent);
    match named {
        Some(named) if link_connection_contract::is_chat(named) => Ok(named.to_string()),
        Some(named) => {
            let call = ask(&ACTIONS.chat_list, serde_json::json!({"agent": agent}))?;
            let listed: Chats =
                serde_json::from_value(answered(cloud::send(account, &call, |_| Ok(())).await?)?)
                    .within("the chats the account listed")?;
            let titled: Vec<String> = listed
                .chats
                .into_iter()
                .filter(|chat| chat.title.as_deref() == Some(named))
                .map(|chat| chat.id)
                .collect();
            match &titled[..] {
                [one] => Ok(one.clone()),
                [] => bail!("its agent has no chat titled {}", link_format::clean(named)),
                many => bail!(
                    "{} chats are titled {}: {}; name one by its ID",
                    many.len(),
                    link_format::clean(named),
                    many.join(", ")
                ),
            }
        }
        None => {
            let mut args = serde_json::json!({"agent": agent});
            if let Some(title) = title {
                args["title"] = title.into();
            }
            let call = ask(&ACTIONS.chat_create, args)?;
            let made: Chat =
                serde_json::from_value(answered(cloud::send(account, &call, |_| Ok(())).await?)?)
                    .within("the chat the account created")?;
            Ok(made.id)
        }
    }
}

/// The actions called on an account that hosts agents
/// (`hosted_actions.toml`).
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Actions {
    list: String,
    chat_list: String,
    chat_create: String,
}

static ACTIONS: std::sync::LazyLock<Actions> = std::sync::LazyLock::new(|| {
    toml::from_str(include_str!("hosted_actions.toml")).expect("checked hosted_actions.toml")
});

/// A call an account's API can't take, refused before it was sent: why,
/// naming the action or its argument.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unsent(pub String);

impl std::fmt::Display for Unsent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Unsent {}

/// The agents `account` hosts for you, as its API lists them
/// (`agent.agent.list` through `agent-call`), each checked.
pub fn hosted_agents(account: &Account) -> anyhow::Result<Vec<HostedAgent>> {
    #[derive(Deserialize)]
    struct Listed {
        agents: Vec<Entry>,
    }
    #[derive(Deserialize)]
    struct Entry {
        name: String,
        workload: Option<String>,
        state: Option<String>,
    }
    let call = call_of(
        account,
        &ACTIONS.list,
        serde_json::Value::Object(Default::default()),
        None,
    )?;
    let sent = cloud::send_blocking(account, &call, |_| Ok(()))?;
    let listed: Listed = serde_json::from_value(output(&account.name, sent)?)
        .within(format!("what {} listed", link_format::clean(&account.name)))?;
    let agents: Vec<HostedAgent> = listed
        .agents
        .into_iter()
        .map(|entry| {
            let workload = entry.workload.within("a listed agent has no ID")?;
            Ok(HostedAgent {
                id: crate::settings::ids::parse(&workload)?,
                name: entry.name,
                owner: None,
                state: entry.state,
                since: None,
            })
        })
        .collect::<anyhow::Result<_>>()?;
    cloud::check_hosted(&agents)
        .within(format!("what {} listed", link_format::clean(&account.name)))?;
    Ok(agents)
}

/// Each of your accounts that hosts agents, with the agents it lists for
/// you, or why it didn't answer.
pub fn listed() -> Vec<(Account, anyhow::Result<Vec<HostedAgent>>)> {
    hosting()
        .into_iter()
        .map(|account| {
            let agents = hosted_agents(&account);
            (account, agents)
        })
        .collect()
}

/// A team whose folder an account hosting agents keeps, as its
/// `agent-team list` says: the team's ID, its owner's account, and where
/// its folder service is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TeamFolderAt {
    pub id: String,
    pub owner: String,
    pub files: String,
}

/// Every team the accounts hosting agents keep a folder of and name a
/// folder service for, each checked, as they list them ([`listed_teams`]). An account
/// that doesn't answer is said in the log and keeps none, so its teams'
/// folders are reached as folders here until it answers again.
pub fn team_folders() -> Vec<TeamFolderAt> {
    listed_teams()
        .into_iter()
        .filter_map(|team| {
            let (owner, files) = (team.owner?, team.files?);
            let checked = link_machine::machine::check_id(&team.id).is_ok()
                && link_agent_contract::identity::check_owner(&owner).is_ok()
                && owner.starts_with("acct-");
            checked.then_some(TeamFolderAt {
                id: team.id,
                owner,
                files,
            })
        })
        .collect()
}

/// A move's ID from an adapter, checked.
pub fn move_of(reply: &Reply, command: &str) -> anyhow::Result<String> {
    let id = reply
        .r#move
        .clone()
        .within(format!("{command} named no move"))?;
    link_agent_contract::moving::check_move_id(&id)?;
    Ok(id)
}

/// A refusal as it's shown: why, as the cloud says it (cleaned), and
/// when the next move is allowed, as this machine's time ("the next move
/// is allowed at 14:05").
pub fn refused_text(account: &str, refused: &Refused) -> String {
    let why = link_format::clean(refused.why.trim());
    let why = match why.is_empty() {
        true => "no reason given".to_string(),
        false => why.chars().take(500).collect(),
    };
    let when = match refused.retry_at {
        Some(at) => format!(": the next move is allowed at {}", local_time(at)),
        None => String::new(),
    };
    format!(
        "{} refused the move ({why}){when}",
        link_format::clean(account)
    )
}

/// Unix seconds `at` as this machine's time of day, `14:05`, with its
/// date when it isn't today (`14:05 on 2026-10-12`).
pub fn local_time(at: u64) -> String {
    let (day, clock) = local(at);
    let (today, _) = local(crate::moved::now());
    match day == today {
        true => clock,
        false => format!("{clock} on {day}"),
    }
}

/// `YYYY-MM-DD` and `HH:MM` of Unix seconds `at`, this machine's time.
fn local(at: u64) -> (String, String) {
    let Ok(at) = at.try_into() else {
        return ("a far date".into(), "--:--".into());
    };
    // SAFETY: `tm` is written by localtime_r, which reads only `at`.
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    let ok = unsafe { !libc::localtime_r(&at, &mut tm).is_null() };
    match ok {
        true => (
            format!(
                "{:04}-{:02}-{:02}",
                tm.tm_year + 1900,
                tm.tm_mon + 1,
                tm.tm_mday
            ),
            format!("{:02}:{:02}", tm.tm_hour, tm.tm_min),
        ),
        false => ("a far date".into(), "--:--".into()),
    }
}

/// `lnk agent backup` (or, with `restore`, `lnk agent restore`) of agent
/// `note.name`, hosted by the account its note names: the host backs it
/// up where it runs, never stopping it, or restores its last backup.
pub fn backup(note: &crate::moved::Note, restore: bool) -> anyhow::Result<link_format::Done> {
    let name = &note.name;
    let place = note.place();
    let account = cloud::account(&note.to.name).ok_or_else(|| {
        link_format::refused(anyhow!(
            "{name} runs on {place}, which isn't a cloud account here: lnk cloud list"
        ))
    })?;
    let id = note
        .id
        .clone()
        .within(format!("the note of where {name} went has no ID"))?;
    let command = match restore {
        true => "agent-restore",
        false => "agent-backup",
    };
    let reply = call(&account, command, |r| {
        r.agent = Some(HostedAgent {
            id,
            name: name.clone(),
            ..HostedAgent::default()
        });
    })
    .map_err(|err| match err.is::<cloud::NoCommand>() {
        true => link_format::refused(anyhow!(
            "{place} keeps no backups of the agents it hosts: lnk agent move here --agent \
             {name} brings {name} back here"
        )),
        false => err,
    })?;
    let when = reply
        .at
        .map(local_time)
        .unwrap_or_else(|| "now".to_string());
    use link_format::{Done, Foreign, Name, sentence};
    let agent = Name::new("agent", name);
    Ok(match restore {
        true => Done::success(sentence!(
            "Restored {} on {} to its backup of {}.",
            &agent,
            Foreign::new(&place),
            Foreign::new(&when)
        )),
        false => Done::success(sentence!(
            "Backed up {} on {}, at {}.",
            &agent,
            Foreign::new(&place),
            Foreign::new(&when)
        )),
    })
}

/// Fails with `account`'s refusal, if `reply` is one.
pub fn unless_refused(account: &str, reply: &Reply) -> anyhow::Result<()> {
    if let Some(refused) = &reply.refused {
        bail!("{}", refused_text(account, refused));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The actions an account is called with read, each an action's name.
    #[test]
    fn the_hosted_actions_read() {
        for action in [&ACTIONS.list, &ACTIONS.chat_list, &ACTIONS.chat_create] {
            assert_eq!(action.split('.').count(), 3, "{action}");
        }
    }

    /// What a cloud account refused is its owner's to put right: said as it
    /// was, never as a fault of Link's to report. One that failed is.
    #[test]
    fn a_call_refused_is_never_a_bug_to_report() {
        use link_actions::call::Outcome;
        let ended = |outcome| {
            link_format::Report::from(output("link", cloud::Sent::Ended(outcome)).unwrap_err())
        };
        let reason = || "The file is 11 bytes, past the 10 a file may be".to_string();
        for outcome in [
            Outcome::Refused { reason: reason() },
            Outcome::Declined { reason: reason() },
        ] {
            let said = ended(outcome);
            assert!(!said.is_bug(), "{said:?}");
            assert!(
                said.headline.to_string().contains("11 bytes"),
                "{}",
                said.headline
            );
        }
        assert!(ended(Outcome::Failed { reason: reason() }).is_bug());
    }

    /// The file is where its schema says, so `lnk upgrade` finds it.
    #[test]
    fn the_answers_file_is_where_its_schema_says() {
        use link_files::schema::Specification;
        let place = &RunsAgents::format().files[0];
        assert_eq!(place.location, "lnk.agent-places");
        assert!(RunsAgents::path().unwrap().ends_with("runs-agents.toml"));
    }

    #[test]
    fn which_accounts_run_agents_is_kept_with_its_schema() {
        let mut kept = RunsAgents::default();
        kept.accounts.insert(
            "host".into(),
            RunsAgentsAnswer {
                kind: "link".into(),
                identity: "acct".into(),
                runs_agents: true,
            },
        );
        let text = link_files::saved::print(&kept).unwrap();
        assert!(text.starts_with("schema = 1\n"), "{text}");
        assert_eq!(link_files::saved::parse::<RunsAgents>(&text).unwrap(), kept);
    }

    #[test]
    fn a_refusal_says_why_and_when() {
        let refused = Refused {
            why: "no more moves today\u{1b}[2J".into(),
            retry_at: Some(crate::moved::now() + 60),
        };
        let text = refused_text("host", &refused);
        assert!(
            text.starts_with("host refused the move (no more moves today"),
            "{text}"
        );
        assert!(!text.contains('\u{1b}'), "{text}");
        assert!(text.contains(": the next move is allowed at "), "{text}");
        let (_, clock) = local(crate::moved::now() + 60);
        assert!(
            text.ends_with(&clock) || text.contains(&format!("{clock} on ")),
            "{text}"
        );
        let far = local_time(crate::moved::now() + 3 * 86400);
        assert!(far.contains(" on "), "{far}");
        let none = refused_text(
            "host",
            &Refused {
                why: String::new(),
                retry_at: None,
            },
        );
        assert_eq!(none, "host refused the move (no reason given)");
    }
}
