//! What of an agent is on a machine now, as that machine says: a move
//! reads it to finish what it left, or take it back. A copy of an agent
//! goes only once another place has said, in this run, that it has all of
//! it: that word is a [`Whole`], and nothing but an answer makes one.

use std::process::Stdio;

use anyhow::{anyhow, ensure};
use link_agent::moved::Place;
use link_agent::settings::Settings;
use link_agent_place::{Account, Ended, Reply};
use link_format::{Exit, Foreign, Name, Report, Sentence, cmd, prose, refused, sentence};

use super::machines::{cut_off, reach, waits};
use super::{lnk_at, place};

/// A place's own word, given in this run, that it has all of agent `id`:
/// what each removal of another copy of it asks for. It's made here alone,
/// from what that place answered, and is never saved: what an earlier run
/// noted, a listing, or a place that's silent or gone makes none.
#[derive(Debug)]
pub(crate) struct Whole {
    id: String,
    at: Place,
}

impl Whole {
    /// Where all of it is.
    pub(crate) fn place(&self) -> &Place {
        &self.at
    }

    /// Whether both are on one machine, by the ID each says it has.
    pub(crate) fn same_machine(&self, other: &Whole) -> bool {
        !self.at.cloud && self.at.id.is_some() && self.at.id == other.at.id
    }

    /// Whether it lets agent `id`'s copy at `other` go: it's of that agent,
    /// and from somewhere else.
    pub(crate) fn frees(&self, id: &str, other: &Option<String>) -> bool {
        let here = link_machine::installation::installation().ok();
        let same = match other {
            Some(name) => !self.at.cloud && self.at.name == *name,
            None => here.is_some_and(|here| self.at.id.as_ref() == Some(&here.id)),
        };
        self.id == id && !same
    }

    /// An account's, its `reply` to a switch saying agent `id` answers
    /// there.
    pub(crate) fn answers(account: &Account, id: &str, reply: &Reply) -> Option<Whole> {
        (reply.answers == Some(true)).then(|| Self::hosted(account, id))
    }

    /// An account's, a move of agent `id` to it having `ended` there.
    pub(crate) fn came(account: &Account, id: &str, ended: &Ended) -> Option<Whole> {
        matches!(ended, Ended::Switched(_)).then(|| Self::hosted(account, id))
    }

    /// An account's, a move of agent `id` from it `ended`, which answers
    /// there again.
    pub(crate) fn stayed(account: &Account, id: &str, ended: &Ended) -> Option<Whole> {
        matches!(ended, Ended::Undone(_)).then(|| Self::hosted(account, id))
    }

    fn hosted(account: &Account, id: &str) -> Whole {
        Whole {
            id: id.to_string(),
            at: Place::of_account(&account.name, None),
        }
    }
}

/// A place's own word, given in this run, that it has team `id`'s file and
/// folder: what each removal of them from another place asks for. A team's
/// file goes in place after its folder, so a place where an agent is on the
/// team has both.
#[derive(Debug)]
pub(crate) struct WholeTeam {
    id: String,
    at: Option<String>,
}

impl WholeTeam {
    /// `at`'s word on team `id`: none within when it answers without it,
    /// and none at all when it doesn't answer.
    pub(crate) fn asked(at: &Option<String>, id: &str) -> Option<Option<WholeTeam>> {
        let listed = listed(at)?;
        let resource = format!("group:{id}");
        let of = |agent: &serde_json::Value| {
            let teams = agent["teams"].as_array();
            teams.is_some_and(|teams| teams.iter().any(|team| team["resource"] == *resource))
        };
        let has = listed["agents"].as_array()?.iter().any(of);
        Some(has.then(|| WholeTeam {
            id: id.to_string(),
            at: at.clone(),
        }))
    }

    /// Whether it lets team `id`'s folder at `other` go: it's of that team,
    /// and from somewhere else.
    pub(crate) fn frees(&self, id: &str, other: &Option<String>) -> bool {
        self.id == id && self.at != *other
    }
}

/// What lets agent `id`'s copy on this machine go, as another place has all
/// of it: that place's word ([`Whole`]), or the move whose computer had it
/// (`lnk agent left --move`).
pub(crate) struct Leave {
    id: String,
}

impl Leave {
    /// `agent`'s here, by `whole`.
    pub(crate) fn by(agent: &Settings, whole: &Whole) -> anyhow::Result<Leave> {
        let id = agent.agent_id().unwrap_or_default();
        ensure!(
            whole.frees(id, &None),
            "nothing says {} is whole anywhere else: its copy here stays",
            agent.name
        );
        Ok(Leave { id: id.to_string() })
    }

    /// `agent`'s here, by the move that names itself, the agent's ID and
    /// the machine that has it (`machine`, where that machine has an ID): a
    /// move asks for this only with that machine's word.
    pub(crate) fn told(
        agent: &Settings,
        (move_id, id): (Option<&str>, Option<&str>),
        machine: Option<&str>,
    ) -> Result<Leave, Report> {
        let shown = Name::new("agent", &agent.name);
        let (Some(_), Some(id)) = (move_id, id.filter(|id| agent.agent_id() == Some(*id))) else {
            return Err(Report::error(sentence!(
                "{} leaves here only with a move of it, once it's whole where it goes.",
                &shown
            ))
            .exit(Exit::Usage)
            .next(cmd!("lnk agent move --agent {}", &shown), "move it")
            .next(cmd!("lnk agent delete {}", &shown), "delete it here"));
        };
        let here = link_machine::installation::installation()?;
        if machine == Some(here.id.as_str()) {
            return Err(link_format::refused(anyhow!(
                "{} is said to be on this machine, which is where its copy would go from: it stays",
                agent.name
            ))
            .into());
        }
        Ok(Leave { id: id.to_string() })
    }

    /// Whether it's `agent`'s.
    pub(crate) fn lets_go(&self, agent: &Settings) -> bool {
        agent.agent_id() == Some(&self.id)
    }
}

/// Account `name`'s own word that it has agent `id`, as it lists its
/// agents: none when it doesn't.
pub(crate) fn hosted(name: &str, id: &str) -> Option<Whole> {
    let listed = link_agent::hosted::listed();
    let (account, agents) = listed
        .into_iter()
        .find(|(account, _)| account.name == name)?;
    agents
        .ok()?
        .iter()
        .any(|agent| agent.id == id)
        .then(|| Whole::hosted(&account, id))
}

impl There {
    /// That place's word that the agent answers there: a stopped copy, whose
    /// files are all there, gives none.
    pub(crate) fn answers(self) -> Option<Whole> {
        match self {
            There::Running(whole) => Some(whole),
            _ => None,
        }
    }

    /// That place's word that all of the agent's files are there, running
    /// or stopped: it says nothing of whether it answers.
    pub(crate) fn has_all(self) -> Option<Whole> {
        match self {
            There::Running(whole) | There::Stopped(whole) => Some(whole),
            _ => None,
        }
    }
}

/// What of agent `id` is on `to`, as it answers there once.
#[derive(Debug)]
pub(crate) enum There {
    /// Whole there, and running.
    Running(Whole),
    /// Whole there, stopped.
    Stopped(Whole),
    /// Only part of it is there: its removal has begun, so it's never whole
    /// again, or a restore of it hasn't finished.
    Partial,
    /// Not there: that machine answers, listing no agent of that ID.
    Absent,
    /// That machine answers, but not what of it is there: its status
    /// failed, and its list did or names it.
    Unknown,
    /// That machine doesn't answer.
    Unreachable,
}

/// What `to` answers of itself (`lnk agent list --here --json`): its own
/// agents and its installation ID. None when it doesn't answer as a list.
fn listed(to: &Option<String>) -> Option<serde_json::Value> {
    let mut list = link_core::lnk();
    if let Some(name) = to {
        list.args(["box", "run", name, "--"]);
    }
    list.args(["agent", "list", "--here", "--json"])
        .stdin(Stdio::null())
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| serde_json::from_slice(&o.stdout).ok())
}

/// Whether `to`'s own agents include agent `id`; none when it doesn't
/// answer as a list.
pub(crate) fn lists(to: &Option<String>, id: &str) -> Option<bool> {
    Some(entry(to, id)?.is_some())
}

/// Agent `id`'s entry among `to`'s own agents, if it has one; none at all
/// when `to` doesn't answer as a list.
fn entry(to: &Option<String>, id: &str) -> Option<Option<serde_json::Value>> {
    let listed = listed(to)?;
    let is = |agent: &&serde_json::Value| crate::listing::workload_of(agent).as_deref() == Some(id);
    Some(listed["agents"].as_array()?.iter().find(is).cloned())
}

/// The installation ID `at` carries, as it says itself.
pub(crate) fn installation_of(at: &Option<String>) -> anyhow::Result<String> {
    let Some(name) = at else {
        return Ok(link_machine::installation::installation()?.id);
    };
    let listed = listed(at).ok_or_else(|| {
        refused(anyhow!(
            "couldn't read the installation ID of your box {name}: lnk box run {name} -- agent \
             list --here says why"
        ))
    })?;
    listed["installation"]
        .as_str()
        .and_then(|id| link_id::candidate_of(link_machine::installation::KIND, id))
        .map(str::to_string)
        .ok_or_else(|| {
            refused(anyhow!(
                "your box {name} doesn't say its installation ID, as a newer lnk there does: \
                 lnk box run {name} -- upgrade"
            ))
        })
}

/// Box `on` refused when it carries the installation ID `from` does, with
/// `didnt` said first. One home under two names has one copy of an agent,
/// so a move there would end by removing the only one; and what two homes
/// with one ID say of an agent can't be told apart.
pub(crate) fn refuse_same(didnt: &Sentence, from: &Option<String>, on: &str) -> Result<(), Report> {
    if installation_of(&Some(on.to_string()))? != installation_of(from)? {
        return Ok(());
    }
    Err(Report::error(didnt.clone())
        .why(prose!(
            "The Link folder of {} is the one {} uses, or a copy of it: both carry the same \
             installation ID, so the two can't be told apart.",
            Foreign::new(&place(&Some(on.to_string()))),
            Foreign::new(&place(from))
        ))
        .exit(Exit::Usage)
        .next(
            cmd!("lnk box create <cloud>"),
            "make a box, which has an ID of its own, and use that",
        )
        .next(cmd!("lnk agent list"), "see where each agent is"))
}

/// [`refuse_same`], before anything is asked or readied: whether `on` could
/// say. One that answers without its ID, as a new box without the agent
/// module does, is asked again once it's ready; one that can't run `lnk`
/// is refused now.
pub(crate) fn refuse_same_early(
    didnt: &Sentence,
    from: &Option<String>,
    on: &str,
) -> Result<bool, Report> {
    match installation_of(&Some(on.to_string())) {
        Ok(_) => refuse_same(didnt, from, on).map(|()| true),
        // Why is said when it's asked again, or by what reaches it now.
        Err(_) => Ok(reach(on).map(|()| false)?),
    }
}

/// [`There`] agent `name` (`id`) is on `to`: a box its cloud may be deleting
/// settles nothing, so it's as one that doesn't answer. Whether the agent
/// runs on one all the same is [`runs_on`]'s to say.
pub(crate) fn there(to: &Option<String>, name: &str, id: &str) -> There {
    if let Some(on) = to {
        match waits(on).and_then(|hold| cut_off(on, &hold)) {
            Ok(false) => {}
            Ok(true) => return There::Unreachable,
            Err(err) => {
                link_format::aside_failed(
                    "ask whether the box is being deleted",
                    &format!("{err:#}"),
                );
                return There::Unreachable;
            }
        }
    }
    asked(to, name, id)
}

/// Whether box `on` answers that agent `name` (`id`) runs there, a deletion
/// of the box cut off or not.
pub(crate) fn runs_on(on: &str, name: &str, id: &str) -> bool {
    asked(&Some(on.to_string()), name, id).answers().is_some()
}

/// What `to` itself answers of agent `name` (`id`).
fn asked(to: &Option<String>, name: &str, id: &str) -> There {
    let status = lnk_at(to, name, &["show", "--json"])
        .stdin(Stdio::null())
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| serde_json::from_slice::<serde_json::Value>(&o.stdout).ok());
    let Some(status) = status else {
        // No word of it: whether the box answers at all, then whether it
        // lists the agent. Only a list without it says it's absent.
        if let Some(name) = to
            && reach(name).is_err()
        {
            return There::Unreachable;
        }
        return match entry(to, id) {
            Some(None) => There::Absent,
            Some(Some(agent)) if agent["partial"] == true => There::Partial,
            _ => There::Unknown,
        };
    };
    // Another agent, or only a note there of where this one went.
    if crate::listing::workload_of(&status).as_deref() != Some(id) || !status["location"].is_null()
    {
        return There::Absent;
    }
    if status["partial"] == true {
        return There::Partial;
    }
    let at = Place {
        cloud: false,
        id: crate::listing::machine_of(&status),
        // A box by the name you type for it; this computer by its own.
        name: to.clone().unwrap_or_else(|| {
            status["machine"]["name"]
                .as_str()
                .unwrap_or("here")
                .to_string()
        }),
        owner: None,
    };
    let whole = Whole {
        id: id.to_string(),
        at,
    };
    match status["running"] == true {
        true => There::Running(whole),
        false => There::Stopped(whole),
    }
}
