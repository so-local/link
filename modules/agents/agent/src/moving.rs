//! `lnk agent move`, `send`, `receive`, `pause`, `resume`, `left`,
//! `deliver` and `backup`: an agent, from one machine to another. `move`
//! runs on your computer: it upgrades `lnk` on a box that runs another version, then
//! moves the agent in two phases. The copy, while the agent answers:
//! that machine's `lnk agent state-send --phase copy` piped into the other's
//! `lnk agent receive --phase copy` (through `lnk box run` for a box, over
//! SSH), its files and memory's index into staging there. The switch, in
//! seconds: the agent paused where it is (`lnk agent pause`), what changed
//! since the copy and everything else of it piped the same way, put in
//! place and started there. Once it answers there with its ID, the
//! machine it left deletes its copy (`left`) and keeps a note of where it
//! went. A switch that fails leaves the agent answering where it was
//! (`lnk agent resume`), and the other end with nothing. One place runs
//! each agent at a time; the others stay where they are.
//!
//! To or from a cloud account that hosts agents
//! ([`hosted`](link_agent::hosted)), the account's adapter takes
//! the place of the other machine's `send` and `receive` (`agent-in`,
//! `agent-receive`, `agent-out`, `agent-send`, `agent-left`, `agent-abort`):
//! `move` only pipes.

use std::process::Command;

use anyhow::anyhow;
use link_agent::adapter::Adapter;
use link_agent::grants::Grants;
use link_agent::sandbox_file::Sandbox;
use link_agent::settings::{self, Settings};
use link_secretive::Duplicate;
use link_secretive::Secret;
use serde::{Deserialize, Serialize};

pub(crate) mod away;
pub(crate) mod backups;
pub(crate) mod buckets;
pub(crate) mod claim;
pub(crate) mod delivering;
pub(crate) mod journal;
pub(crate) mod machines;
pub(crate) mod receiving;
pub(crate) mod said;
pub(crate) mod sending;
pub(crate) mod teams;

/// Asks before agent `name` is made in `account`, a cloud that hosts
/// agents (`lnk agent create --cloud`, `lnk agent move --cloud`): the
/// cloud runs it and keeps its files, billed by that cloud, so it's made
/// only once you say yes (`yes`, `--yes`).
pub(crate) fn hosted_billed(
    out: &mut link_format::Out,
    account: &str,
    name: &str,
    yes: bool,
) -> Result<(), link_format::Report> {
    use link_format::{Name, prose, sentence};
    link_env_contract::remote::billed(
        out,
        account,
        sentence!(
            "Make the agent {} in {}, billed by that cloud?",
            Name::new("agent", name),
            Name::new("cloud", account)
        ),
        prose!(
            "The cloud runs it and keeps its files, billed at its rates until you move it away or delete it."
        ),
        yes,
    )
}

/// The line `move` sends `receive` before the stream: what the machine
/// in the middle adds. Its secrets ([`Sent`]) cross only in `sealed`,
/// sealed to the key `receive` made for the switch and said.
#[derive(Default, Serialize, Deserialize)]
pub(crate) struct Header {
    /// A key for a hosted model, when the agent's model can't come along.
    #[serde(skip)]
    key: Option<Secret>,
    /// `key` and `bucket_credentials`, sealed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    sealed: Option<link_secretive::Sealed<Secret<Vec<u8>>>>,
    /// Where its traffic leaves from there (`settings.upstream`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    upstream: Option<String>,
    /// For a box: a credential reaching only each of the agent's buckets
    /// (`lnk storage keys`), by cloud.
    #[serde(skip)]
    bucket_credentials: Option<link_secretive::Secret<link_secretive::Json>>,
    /// What you granted the agent, when it leaves the machine running the
    /// move. Otherwise the stream's say is taken only in part
    /// ([`transfer::settle_sandbox`](link_agent::transfer::settle_sandbox)):
    /// a box it comes from writes the stream.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    sandbox: Option<Sandbox>,
    /// What its harness needs, when the agent leaves the machine running
    /// the move: its grants there, with any need asked about there before
    /// it moved. They go with the agent, added to the harness's on the
    /// machine it goes to, which doesn't ask again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    grants: Option<Grants>,
    /// `lnk agent move --yes`: what its harness asks for there beyond
    /// Link's defaults is allowed.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    yes: bool,
    /// Each team a cloud hosting agents keeps that the agent is on, as the
    /// machine running the move read it from that cloud: its file and
    /// where its relay and folder service are, kept where it goes, which
    /// may have no account of its own to ask.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    teams: Vec<link_agent::hosted_teams::Carried>,
}

/// What of a [`Header`] is secret, as it's sealed.
#[derive(Default, Serialize, Deserialize)]
struct Sent {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[serde(with = "link_secretive::bare")]
    key: Option<Secret>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[serde(with = "link_secretive::bare")]
    bucket_credentials: Option<link_secretive::Secret<link_secretive::Json>>,
}

impl Header {
    /// What its secrets are sealed as.
    fn about() -> link_secretive::About {
        link_secretive::About {
            owner: "move".into(),
            kind: "header".into(),
            version: 1,
        }
    }

    /// As its line, its secrets sealed to `to`.
    fn sealed_to(&self, to: &link_secretive::SealTo) -> anyhow::Result<String> {
        let sent = Sent {
            key: self.key.duplicate(),
            bucket_credentials: self.bucket_credentials.duplicate(),
        };
        let sealed = link_secretive::Sealed::seal_json(&sent, to, Self::about())
            .map_err(|e| anyhow::anyhow!("{e}"))?;
        let line = Header {
            sealed: Some(sealed),
            upstream: self.upstream.clone(),
            sandbox: self.sandbox.clone(),
            grants: self.grants.clone(),
            yes: self.yes,
            teams: self.teams.clone(),
            ..Header::default()
        };
        Ok(serde_json::to_string(&line)?)
    }

    /// Its secrets, opened by `recipient` from what was sealed.
    /// Without a seal it carries none: its secrets are read nowhere else.
    fn open(&mut self, recipient: &link_secretive::Recipient) -> anyhow::Result<()> {
        let Some(sealed) = self.sealed.take() else {
            return Ok(());
        };
        let sent: Sent = recipient
            .open_json(&sealed, &Self::about())
            .map_err(|e| anyhow::anyhow!("opening what move sent first: {e}"))?;
        self.key = sent.key;
        self.bucket_credentials = sent.bucket_credentials;
        Ok(())
    }
}

/// Where: a box's name, or this computer.
fn place(at: &Option<String>) -> String {
    match at {
        Some(name) => format!("your box {name}"),
        None => "this computer".into(),
    }
}

/// Where, for a cloud account that hosts agents.
fn hosted_place(account: &str) -> String {
    format!("your cloud account {}", link_format::clean(account))
}

/// `-a <agent>` for an `lnk agent` command about agent `agent`.
pub fn naming(agent: &str) -> [&str; 2] {
    ["-a", agent]
}

/// `lnk agent <args>` about agent `agent`, where it is: here, or on a box
/// through `lnk box run`. It names the agent on the machine it runs on
/// (`<agent>@here`), so a machine without it refuses: a note there of
/// where the agent went never hands the move's own stop, left or pause on
/// to that place, which would act on the agent the move is to keep.
fn lnk_at(at: &Option<String>, agent: &str, args: &[&str]) -> Command {
    let mut command = link_core::lnk();
    if let Some(name) = at {
        command.args(["box", "run", name, "--"]);
    }
    command
        .args(["agent", "-a", &format!("{agent}@here")])
        .args(args);
    command
}

/// An agent, and where it runs.
pub struct Found {
    pub id: Option<String>,
    /// The service it acts as, its ID: its settings', or as the machine it
    /// runs on lists it.
    pub service: Option<String>,
    pub name: String,
    /// The box it runs on; none: here.
    pub at: Option<String>,
    /// Its harness, as the box it runs on says (`lnk agent list`); here,
    /// its settings'.
    pub harness: Option<String>,
    /// Its settings, when it's here.
    pub here: Option<Settings>,
    /// Whether `at` is a cloud account that runs it, not a box.
    pub runs_agents: bool,
}

/// The agent `named` names (`name`, or `name@machine`), wherever it runs:
/// here, or on a box that answers `lnk agent list`. With no name, the
/// only agent here, else the only one anywhere.
pub fn find(named: Option<&str>) -> anyhow::Result<Found> {
    let (name, machine) = match named.and_then(|n| n.split_once('@')) {
        Some((name, machine)) => (Some(name), Some(machine)),
        None => (named, None),
    };
    let this = link_machine::installation::installation().ok();
    // As you name it (`@here`, or its name), and as a machine answers (its ID).
    let is_here = |m: &str| m == "here" || this.as_ref().is_some_and(|t| t.name == m || t.id == m);
    let this_id = |m: Option<String>| {
        this.as_ref()
            .is_some_and(|t| m.as_deref() == Some(t.id.as_str()))
    };
    let local = |name: &str| -> anyhow::Result<Found> {
        let settings = Settings::load(name)?;
        Ok(Found {
            id: settings.agent_id().map(str::to_string),
            service: settings.service.clone(),
            name: settings.name.clone(),
            at: None,
            harness: Some(settings.harness().to_string()),
            here: Some(settings),
            runs_agents: false,
        })
    };
    if let Some(name) = name {
        link_machine::machine::check_name(name)?;
        if machine.is_none_or(is_here) && Settings::path_of(name).exists() {
            return local(name);
        }
    } else if let [one] = settings::names()?.as_slice() {
        return local(one);
    }
    let agents = crate::listing::gather(false, true)?.agents;
    let matches: Vec<&serde_json::Value> = agents
        .iter()
        // An agent's own word, not a note of where it went.
        .filter(|a| a["location"].is_null())
        .filter(|a| name.is_none_or(|n| a["name"] == n))
        .filter(|a| {
            machine.is_none_or(|m| {
                a["machine"]["name"] == m || crate::listing::machine_of(a).as_deref() == Some(m)
            })
        })
        .collect();
    match matches.as_slice() {
        [one] => {
            let at = one["machine"]["name"].as_str().map(str::to_string);
            let name = one["name"].as_str().unwrap_or_default().to_string();
            if this_id(crate::listing::machine_of(one)) {
                return local(&name);
            }
            Ok(Found {
                id: crate::listing::workload_of(one),
                // As where it runs lists it, else as this computer noted
                // when it left.
                service: match crate::listing::service_of(one) {
                    Some(service) => Some(service),
                    None => match crate::listing::workload_of(one) {
                        Some(id) => crate::moved::of_id(&id)?.and_then(|note| note.service),
                        None => None,
                    },
                },
                name,
                at,
                harness: one["harness"].as_str().map(str::to_string),
                here: None,
                runs_agents: one["machine"]["cloud"] == true,
            })
        }
        [] => match name {
            Some(name) => match crate::moved::of_name(name)? {
                Some(note) => Err(link_format::refused(anyhow!(
                    "{name} runs on {}, which didn't answer: lnk box list shows whether it's up",
                    note.place()
                ))),
                None => Err(link_format::refused(anyhow!(
                    "no agent named {name} here or on your boxes: lnk agent list"
                ))),
            },
            None => Err(link_format::refused(anyhow!(
                "no agent here or on your boxes: lnk agent start makes one"
            ))),
        },
        many => {
            let agents = many
                .iter()
                .map(|a| {
                    let name = a["name"].as_str().unwrap_or_default().to_string();
                    let here = this_id(crate::listing::machine_of(a))
                        || a["machine"]["name"].as_str().is_none_or(is_here);
                    let id = crate::listing::workload_of(a);
                    Ok(Candidate {
                        typed: match here {
                            true => name,
                            false => format!(
                                "{name}@{}",
                                a["machine"]["name"].as_str().unwrap_or_default()
                            ),
                        },
                        here,
                        team: match &id {
                            Some(id) => team_of(id)?,
                            None => None,
                        },
                    })
                })
                .collect::<anyhow::Result<Vec<_>>>()?;
            Err(link_format::refused(anyhow::Error::new(Which { agents })))
        }
    }
}

/// The agent `lnk agent move <to>` moves, as [`find`] finds it: with no
/// one agent named, which, each with the move that takes it
/// ([`Which::moving`]).
fn find_moving(
    named: Option<&str>,
    to: &link_workplace::Target,
) -> Result<Found, link_format::Report> {
    find(named).map_err(|err| match Which::of(&err) {
        Some(which) => which.moving(to),
        None => link_format::Report::from(err),
    })
}

/// The one team agent `id` is on, kept here or on one of your boxes: what
/// moves it, when the agent is a member.
fn team_of(id: &str) -> anyhow::Result<Option<String>> {
    if let [team] = settings::teams_of(id)?.as_slice() {
        return Ok(Some(team.name.clone()));
    }
    Ok(link_agent::box_teams::of_member(id)?.map(|(_, team)| team.name))
}

/// One of the agents a person may have meant.
#[derive(Debug, Clone, PartialEq)]
pub struct Candidate {
    /// As the person types it: its name for one here, `name@<box>` for
    /// one elsewhere, never an ID.
    pub typed: String,
    /// Whether it's on this computer.
    pub here: bool,
    /// The one team it's a member of, if it is.
    pub team: Option<String>,
}

/// No agent named and several yours, or a name more than one machine
/// answers to: a question the person answers by naming one, never a
/// fault of Link's ([`find`] marks it refused).
#[derive(Debug)]
pub struct Which {
    pub agents: Vec<Candidate>,
}

impl std::fmt::Display for Which {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let names: Vec<&str> = self.agents.iter().map(|a| a.typed.as_str()).collect();
        write!(
            f,
            "which agent? {}: name one with --agent <name>",
            names.join(", ")
        )
    }
}

impl std::error::Error for Which {}

impl Which {
    /// The [`Which`] `err` is, as [`find`] refuses it.
    pub fn of(err: &anyhow::Error) -> Option<&Which> {
        err.downcast_ref::<link_format::Refused>()
            .map_or(err, |refused| &refused.0)
            .downcast_ref::<Which>()
    }

    /// What `lnk agent move <to>` says with no one agent named: the agents
    /// it could move, each with its command, and their team's move first
    /// when they're all one team's. One already where it would go isn't
    /// a way on.
    pub fn moving(&self, to: &link_workplace::Target) -> link_format::Report {
        use link_format::{Command, Exit, Name, Report, Value, phrase, prose, sentence};
        let to_words: Vec<String> = to
            .to_string()
            .split_whitespace()
            .map(str::to_string)
            .collect();
        let movable: Vec<&Candidate> = self
            .agents
            .iter()
            .filter(|a| !(a.here && *to == link_workplace::Target::Here))
            .collect();
        let names = |agents: &[&Candidate]| {
            Value::List(
                agents
                    .iter()
                    .map(|a| Value::from(Name::new("agent", &a.typed)))
                    .collect(),
            )
        };
        if movable.is_empty() {
            let all: Vec<&Candidate> = self.agents.iter().collect();
            return Report::error(sentence!("Your agents are all on this computer already."))
                .why(prose!("{} run here.", names(&all)))
                .exit(Exit::Usage)
                .next(
                    link_format::cmd!("lnk agent list"),
                    "see where each agent is",
                );
        }
        let mut report = Report::error(sentence!("Name the agent to move."))
            .why(prose!("{} could each be the one.", names(&movable)))
            .exit(Exit::Usage);
        let command = |words: &[&str], after: &[&str]| {
            Command::typed(
                words
                    .iter()
                    .map(|w| w.to_string())
                    .chain(to_words.iter().cloned())
                    .chain(after.iter().map(|w| w.to_string())),
            )
        };
        if let Some(team) = movable[0].team.as_deref()
            && movable.iter().all(|a| a.team.as_deref() == Some(team))
        {
            report = report.next(
                command(&["lnk", "agent", "team", "move", team], &[]),
                phrase!("move team {} whole", Name::new("team", team)),
            );
        }
        for agent in &movable {
            report = report.next(
                command(&["lnk", "agent", "move"], &["--agent", &agent.typed]),
                phrase!("move {}", Name::new("agent", &agent.typed)),
            );
        }
        report
    }
}

/// What of harness `adapter`'s home is the agent's ([`Adapter::state`]),
/// with what each connection the harness speaks keeps there of its own: a
/// connection whose module installs its program in the home (`describe`'s
/// `cli`, as Signal's `signal-cli`) says it (`lnk-<connection> cli state
/// --json`, `{"state": ["~/..."]}`). One that doesn't answer adds none.
pub fn state_of(
    adapter: &Adapter,
    settings: &Settings,
) -> anyhow::Result<link_harness_contract::harness::State> {
    let mut state = adapter.state()?;
    let speaks = adapter.connections();
    for (name, connection) in &settings.connections {
        if !connection.about.cli || !speaks.contains(name) {
            continue;
        }
        state.include.extend(connection_state(name));
    }
    Ok(state)
}

/// What connection `connection`'s module keeps in a harness's home (`lnk-<connection>
/// cli state --json`): `~/`-relative paths, none that leaves the home.
fn connection_state(connection: &str) -> Vec<String> {
    #[derive(serde::Deserialize)]
    struct Said {
        state: Vec<String>,
    }
    let Some(program) = link_core::find_module(connection) else {
        return Vec::new();
    };
    link_secretive::process::ours(program)
        .args(["cli", "state", "--json"])
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| serde_json::from_slice::<Said>(&o.stdout).ok())
        .map_or_else(Vec::new, |said| {
            said.state
                .into_iter()
                .filter(|path| {
                    path.strip_prefix("~/").is_some_and(|rest| {
                        !rest.is_empty()
                            && rest
                                .split('/')
                                .all(|part| !part.is_empty() && part != "." && part != "..")
                    })
                })
                .collect()
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use link_format::render::{Ctx, Footer, report};
    use link_workplace::Target;

    fn agent(typed: &str, here: bool, team: Option<&str>) -> Candidate {
        Candidate {
            typed: typed.into(),
            here,
            team: team.map(str::to_string),
        }
    }

    /// The report as a person reads it, with the footer a bug would end on.
    fn shown(which: &Which, to: &Target) -> String {
        let footer = Footer {
            version: "lnk 0.0.2".into(),
            platform: "linux x86_64".into(),
            command: "lnk agent move".into(),
            record: None,
        };
        report(&which.moving(to), Some(&footer), &Ctx::plain())
    }

    /// `lnk agent move --here --yes` with a team's six members here and
    /// none named once ended on "which agent? cdo@lnk-7k6rjkwrtffm, ..."
    /// and the crash footer (the Executive Suite journey's transcript).
    /// Each named as typed, a question with its Next, never a bug.
    #[test]
    fn which_agent_to_move_is_a_question_with_its_next() {
        let which = Which {
            agents: vec![
                agent("ceo@work", false, Some("company")),
                agent("cfo@work", false, Some("company")),
                agent("notes", true, None),
            ],
        };
        let said = shown(&which, &Target::Here);
        assert!(said.starts_with("✗ Name the agent to move.\n"), "{said}");
        assert!(!said.contains("Report it"), "{said}");
        assert!(!said.contains("lnk 0.0.2"), "{said}");
        // The team's move first, then each agent elsewhere; none here.
        let team = said
            .find("lnk agent team move company --here")
            .expect(&said);
        let ceo = said
            .find("lnk agent move --here --agent ceo@work")
            .expect(&said);
        assert!(team < ceo, "{said}");
        assert!(
            said.contains("lnk agent move --here --agent cfo@work"),
            "{said}"
        );
        assert!(!said.contains("--agent notes"), "{said}");
        assert_eq!(which.moving(&Target::Here).exit, link_format::Exit::Usage);
    }

    /// Every agent here already: nothing to move here, said with the list.
    #[test]
    fn every_agent_here_already_names_the_list() {
        let which = Which {
            agents: vec![
                agent("cdo", true, Some("company")),
                agent("ceo", true, Some("company")),
            ],
        };
        let said = shown(&which, &Target::Here);
        assert!(said.contains("all on this computer already"), "{said}");
        assert!(said.contains("cdo and ceo"), "{said}");
        assert!(said.contains("lnk agent list"), "{said}");
        assert!(!said.contains("Report it"), "{said}");
        // To a box, the team kept here moves whole, and each alone.
        let said = shown(&which, &Target::On("work".into()));
        assert!(
            said.contains("lnk agent team move company --on work"),
            "{said}"
        );
        assert!(
            said.contains("lnk agent move --on work --agent cdo"),
            "{said}"
        );
    }

    /// What `find` refuses with reads as a question everywhere, and the
    /// move finds its candidates in it.
    #[test]
    fn find_refuses_which_as_no_bug() {
        let err = link_format::refused(anyhow::Error::new(Which {
            agents: vec![agent("cdo", true, None), agent("cdo@work", false, None)],
        }));
        assert_eq!(Which::of(&err).map(|w| w.agents.len()), Some(2));
        let report = link_format::Report::from(err);
        assert!(!report.is_bug());
        assert!(report.headline.to_string().contains("cdo, cdo@work"));
    }
}
