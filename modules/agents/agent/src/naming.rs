//! People name agents; actions take their IDs. Every agent action names
//! its agent by its ID, `agent:<id>`, so what may act on it is checked by
//! the agent itself, whatever it's called. On the command line a person
//! types the agent's name, and [`lookup`], which this program gives the
//! command-line parser for the kind `agent` before it reads a command,
//! finds that name in the person's agents and gives the parser the ID.
//! [`name_of`] goes back: the agent an ID names, by the name this
//! machine's commands keep its files under.
//!
//! A name with settings on this machine is the agent here, at once,
//! asking no other place. Any other name is looked up live, in the
//! listing `lnk agent list` gives: a name is unique within its place,
//! and one meaning agents in two other places is refused, naming each,
//! so `--agent` takes an ID (`agent:<id>`) or `<name>@<place>` to
//! choose. [`hosted`] says which account hosts the
//! agent a name found, where a cloud account that hosts agents runs it,
//! so every action on it goes there (`agent-call`).

use anyhow::anyhow;
use link_agent::cli::Command;
use link_agent::moved;
use link_agent::settings::{self, Settings, ids};

/// The agent's name `typed` means: its name in small letters, which is all
/// a name has, its place kept as typed. One changed so is kept for
/// [`take_typed`], and anything no name could be made of stays as typed,
/// for its refusal to name.
pub(crate) fn taken_small(typed: &str) -> String {
    let name = typed.split('@').next().unwrap_or(typed);
    let small = name.to_ascii_lowercase();
    if small == name || link_machine::machine::check_name(&small).is_err() {
        return typed.to_string();
    }
    TAKEN
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert((name.to_string(), small.clone()));
    format!("{small}{}", &typed[name.len()..])
}

/// The names [`taken_small`] changed this run, not yet said.
static TAKEN: std::sync::Mutex<std::collections::BTreeSet<(String, String)>> =
    std::sync::Mutex::new(std::collections::BTreeSet::new());

/// Takes each name `command` was typed with as its agent's name, and says
/// each one changed, those the command line looked up with them.
pub(crate) fn take_typed(out: &mut link_format::Out, command: &mut Command) {
    match command {
        Command::AgentCreate(args) => args.name = taken_small(&args.name),
        Command::AgentShow(args) => args.name = args.name.as_deref().map(taken_small),
        Command::AgentDelete(args) => args.name = taken_small(&args.name),
        _ => {}
    }
    let taken = std::mem::take(&mut *TAKEN.lock().unwrap_or_else(|e| e.into_inner()));
    for (typed, small) in taken {
        out.block(link_format::Report::warning(link_format::sentence!(
            "{} is taken as {}: an agent's name is in small letters.",
            typed,
            small
        )));
    }
}

/// The ID of the agent named `name`, written `agent:<id>`: an agent here
/// by its settings, else one that moved from here by its note, else one
/// of the person's agents anywhere they list (`lnk agent list`).
pub(crate) fn lookup(name: &str) -> Result<String, String> {
    let name = &taken_small(name);
    let found = id_of(name).map_err(|why| format!("{why:#}"))?;
    let id = found.id.clone();
    TYPED
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .push((found, name.to_string()));
    Ok(id)
}

/// [`lookup`], a failure said where the command wouldn't say it: that
/// no agent has the name is its own refusal.
pub(crate) fn lookup_aside(name: &str, what: &str) {
    if let Err(why) = lookup(name)
        && !why.contains(crate::moving::NO_AGENT)
    {
        link_format::aside_failed(what, &why);
    }
}

/// [`lookup`] for `lnk agent migrate`, whose `--agent` also names the agent
/// that comes: a name no agent here has is that one's, so nothing else is
/// asked about it. The ID the command line needs for it is this run's alone
/// ([`name_of`] gives the name back); its own is minted as it's made.
pub(crate) fn lookup_or_new(name: &str) -> Result<String, String> {
    let name = &taken_small(name);
    let new = !name.contains('@')
        && link_machine::machine::check_name(name).is_ok()
        && !Settings::path_of(name).exists();
    if !new {
        return lookup(name);
    }
    let minted = link_files::random_token().map_err(|why| format!("naming {name}: {why}"))?;
    let id = ids::written(&minted[..12]);
    let found = Found {
        id: id.clone(),
        at: Where::Nowhere,
    };
    TYPED
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .push((found, name.to_string()));
    Ok(id)
}

/// What a lookup found: the agent's ID, written `agent:<id>`, and where
/// it was when this run looked.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Found {
    id: String,
    at: Where,
}

/// Where a lookup found an agent.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Where {
    /// On this machine, by its settings.
    Here,
    /// Hosted by this cloud account, which runs agents.
    Hosted(String),
    /// On another machine or a box.
    Elsewhere,
    /// Not made yet: it's about to come here.
    Nowhere,
}

impl Where {
    /// Hosted by `account` where `hosted` says it's a cloud account that
    /// runs agents, else elsewhere.
    fn of(account: Option<String>) -> Self {
        account.map_or(Where::Elsewhere, Where::Hosted)
    }
}

/// Each agent [`lookup`] found this run, by the name the person typed for
/// it (`main`, `main@host`): what this machine's commands take it by.
static TYPED: std::sync::Mutex<Vec<(Found, String)>> = std::sync::Mutex::new(Vec::new());

/// The cloud account hosting the agent named `name` this run, and the
/// agent's bare ID, where an account that hosts agents runs it: as this
/// run's lookup found it live, else, for one it found here or didn't
/// find, as the note of its move from here says. None for an agent on
/// this machine or a box.
pub(crate) fn hosted(name: &str) -> anyhow::Result<Option<(String, String)>> {
    if Settings::path_of(name).exists() {
        return Ok(None);
    }
    let typed = TYPED
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .find(|(_, typed)| typed == name)
        .map(|(found, _)| found.clone());
    if let Some(found) = typed {
        match found.at {
            Where::Hosted(account) => return Ok(Some((account, ids::parse(&found.id)?))),
            Where::Elsewhere | Where::Nowhere => return Ok(None),
            // Here when this run looked and gone since, as a chat that
            // waited out its move finds it: its note says where it went.
            Where::Here => {}
        }
    }
    Ok(moved::of_name(name)?
        .filter(|note| note.to.cloud)
        .and_then(|note| Some((note.to.name, note.id?))))
}

/// Agent `id`, `name`, which cloud account `account` hosts, noted for
/// this run by `<name>@<account>`: the name it's taken by from here on.
fn hosted_name(id: &str, name: &str, account: &str) -> String {
    let named = format!("{name}@{account}");
    TYPED.lock().unwrap_or_else(|e| e.into_inner()).push((
        Found {
            id: id.to_string(),
            at: Where::Hosted(account.to_string()),
        },
        named.clone(),
    ));
    named
}

fn id_of(named: &str) -> anyhow::Result<Found> {
    let (name, place) = match named.split_once('@') {
        Some((name, place)) => (name, Some(place)),
        None => (named, None),
    };
    if place.is_none() {
        let here = match settings::id_of(name) {
            // Its services still say it, for a stop.
            None => link_agent::service::held::id_of(name)?,
            here => here,
        };
        if here.is_none() && Settings::path_of(name).exists() {
            // Settings that don't read say why first; an agent made by
            // `lnk agent create` has its ID from then on.
            let settings = Settings::load_without_keys(name)?;
            return Err(link_format::refused(anyhow!(
                "agent {} has no ID: its settings were never saved by Link; lnk agent create makes an agent with one",
                settings.name
            )));
        }
        // An agent here is the one meant: no other place is asked.
        if let Some(id) = here {
            return Ok(Found {
                id: ids::written(&id),
                at: Where::Here,
            });
        }
        if let Some(found) = live(name)? {
            return Ok(found);
        }
    }
    // The agent on the machine this runs on, as a move names it: none
    // without its settings here, never one a note or another machine has.
    if place == Some("here") && !Settings::path_of(name).exists() {
        return Err(link_format::refused(anyhow!(
            "no agent named {name} on this machine: lnk agent list says where each agent is"
        )));
    }
    // One that moved from here, by its note, which keeps its ID while
    // where it went doesn't answer.
    if let Some(note) =
        moved::of_name(name)?.filter(|note| place.is_none_or(|place| note.to.name == place))
        && let Some(id) = &note.id
    {
        return Ok(Found {
            id: ids::written(id),
            at: Where::of(note.to.cloud.then(|| note.to.name.clone())),
        });
    }
    // One of the person's agents on another machine, as it answers.
    let found = crate::moving::find(Some(named))?;
    let id = found
        .id
        .ok_or_else(|| anyhow::anyhow!("agent {named} has no ID yet"))?;
    Ok(Found {
        id: ids::written(&id),
        at: Where::of(found.runs_agents.then_some(found.at).flatten()),
    })
}

/// The agent named `name`, which has no settings here, as the live
/// listing (`lnk agent list`) finds it: the one other place that lists
/// it; refused when it names agents in two places, naming each. None
/// when no place lists it, for a note of its move to say.
fn live(name: &str) -> anyhow::Result<Option<Found>> {
    let this = Some(link_machine::installation::installation()?.id);
    let gathered = crate::listing::gather(false, false)?;
    let mut seen: Vec<Option<String>> = Vec::new();
    // One agent in two places, its ID the same, is one agent moving:
    // listed once.
    let elsewhere: Vec<&serde_json::Value> = gathered
        .agents
        .iter()
        .filter(|agent| agent["location"].is_null() && agent["name"] == name)
        .filter(|agent| {
            let machine = crate::listing::machine_of(agent);
            machine.is_some() && machine != this || agent["machine"]["cloud"] == true
        })
        .filter(|agent| {
            let id = crate::listing::workload_of(agent);
            let new = id.is_none() || !seen.contains(&id);
            seen.push(id);
            new
        })
        .collect();
    let place = |agent: &serde_json::Value| -> String {
        format!(
            "{name}@{}",
            link_format::clean(agent["machine"]["name"].as_str().unwrap_or("?"))
        )
    };
    match elsewhere.as_slice() {
        [] => Ok(None),
        [one] => {
            let id = crate::listing::workload_of(one)
                .ok_or_else(|| anyhow::anyhow!("agent {} has no ID yet", place(one)))?;
            Ok(Some(Found {
                id: ids::written(&id),
                at: Where::of(
                    (one["machine"]["cloud"] == true)
                        .then(|| one["machine"]["name"].as_str().map(str::to_string))
                        .flatten(),
                ),
            }))
        }
        many => {
            let places: Vec<String> = many.iter().map(|agent| place(agent)).collect();
            Err(link_format::refused(anyhow::anyhow!(
                "{name} names agents in {} places: {}; choose one with --agent agent:<id> or <name>@<place> (lnk agent list shows each)",
                places.len(),
                places.join(", ")
            )))
        }
    }
}

/// The name of the agent `id` names, `agent:<id>`: as the person typed it
/// for this run's lookup, else the agent here that has it, or that moved
/// from here with it (`Settings::name_of`), else
/// the one of the person's agents on another machine that answers with
/// it, never a note of where one went.
pub(crate) fn name_of(id: &str) -> anyhow::Result<String> {
    let bare = ids::parse(id)?;
    if let Some((_, typed)) = TYPED
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .find(|(found, _)| found.id == id)
    {
        return Ok(typed.clone());
    }
    // One that moved from here to a cloud account that hosts agents:
    // named with that account, so an agent of its name here is never
    // taken for it, and every action on it goes there.
    if let Some(note) = moved::of_id(&bare)?.filter(|note| note.to.cloud) {
        return Ok(hosted_name(id, &note.name, &note.to.name));
    }
    let here = Settings::name_of(id);
    if here.is_ok() || moved::of_id(&bare)?.is_some() {
        return here;
    }
    let gathered = crate::listing::gather(false, true)?;
    let found = gathered
        .agents
        .iter()
        .filter(|agent| agent["location"].is_null())
        .find(|agent| crate::listing::workload_of(agent).as_deref() == Some(bare.as_str()));
    // Named with the machine it runs on, so no agent of its name anywhere
    // else is taken for it.
    if let Some(agent) = found
        .filter(|agent| agent["machine"]["cloud"] == true)
        .and_then(|agent| Some((agent["name"].as_str()?, agent["machine"]["name"].as_str()?)))
    {
        // An agent a cloud account hosts: the account keeps it, and every
        // action on it goes there.
        let (name, account) = agent;
        return Ok(hosted_name(id, name, account));
    }
    let named = found.and_then(|agent| {
        let name = agent["name"].as_str()?;
        let machine = agent["machine"]["name"]
            .as_str()
            .map(str::to_string)
            .or_else(|| crate::listing::machine_of(agent))?;
        Some(format!("{name}@{machine}"))
    });
    match named {
        Some(named) => Ok(named),
        None => here,
    }
}
/// Every Next `out` shows from here on names the agent it's about,
/// `name`, and runs on box `on` where it's there: with several agents
/// here, or another here than the one meant, a bare one is refused or acts
/// on the wrong one.
pub(crate) fn nexts_name(out: &mut link_format::Out, name: &str, on: Option<&str>) {
    let (name, on) = (name.to_string(), on.map(str::to_string));
    out.nexts_as(move |command| {
        let named = naming_agent(command, &name);
        match &on {
            Some(on) => named.on_box(link_format::Name::new("box", on).into()),
            None => named,
        }
    });
}

/// The first words of `lnk agent`'s commands that take no agent: those that
/// give it as their argument, list them all, or act on a team, which names
/// its own.
const NAMES_NONE: [&str; 7] = [
    "create",
    "delete",
    "list",
    "readymade",
    "team",
    "team-member",
    "team-memory",
];

/// `command` with `--agent <name>`, where it's one of `lnk agent`'s that
/// acts on an agent and names none.
fn naming_agent(command: &link_format::Command, name: &str) -> link_format::Command {
    use link_format::Word;
    // A placeholder is an argument, as any word that isn't a flag is.
    let words: Vec<&str> = command
        .words()
        .iter()
        .map(|word| match word {
            Word::Fixed(word) | Word::Value(word) => word.as_str(),
            Word::Placeholder(_) => "",
        })
        .take_while(|word| *word != "--")
        .collect();
    let ["lnk", "agent", own @ ..] = words.as_slice() else {
        return command.clone();
    };
    let argument = |at: usize| own.get(at).is_some_and(|word| !word.starts_with('-'));
    let another = match own {
        [] => true,
        // A harness's own act on the one named, else on the agent's.
        ["harness", verb, ..] if *verb != "set" => {
            matches!(*verb, "list" | "delete") || argument(2) || own.contains(&"--harness")
        }
        ["harness-permission", ..] => own.contains(&"--harness"),
        ["show" | "restore", ..] => argument(1),
        [first, ..] => first.starts_with('-') || NAMES_NONE.contains(first),
    };
    let named = own.iter().any(|word| {
        ["-a", "--agent", "--team", "--all", "--help"].contains(word)
            || word.starts_with("--agent=")
    });
    if another || named {
        return command.clone();
    }
    let name = link_format::Name::new("agent", name).into();
    command.clone().and_with("--agent {}", vec![name])
}

#[cfg(test)]
mod tests {
    /// Each Next that takes an agent names the one it's about, once.
    #[test]
    fn a_next_names_its_agent() {
        for (given, shown) in [
            (
                "lnk agent start --sandbox",
                "lnk agent start --sandbox --agent beta",
            ),
            ("lnk agent chat", "lnk agent chat --agent beta"),
            ("lnk agent show", "lnk agent show --agent beta"),
            ("lnk agent show main", "lnk agent show main"),
            (
                "lnk agent tool add <tool>",
                "lnk agent tool add <tool> --agent beta",
            ),
            (
                "lnk agent start --agent main",
                "lnk agent start --agent main",
            ),
            ("lnk agent start --all", "lnk agent start --all"),
            (
                "lnk agent chat send --team t",
                "lnk agent chat send --team t",
            ),
            ("lnk agent create main", "lnk agent create main"),
            ("lnk agent list", "lnk agent list"),
            ("lnk agent team show t", "lnk agent team show t"),
            ("lnk agent --help", "lnk agent --help"),
            ("lnk secret list", "lnk secret list"),
        ] {
            let given = link_format::Command::written(given);
            assert_eq!(super::naming_agent(&given, "beta").text(), shown);
        }
    }

    /// Each action that takes no agent is never given one.
    #[test]
    fn a_command_that_takes_no_agent_is_given_none() {
        let declared: toml::Table = include_str!("../actions.toml").parse().unwrap();
        let mut checked = 0;
        for (id, action) in declared["actions"].as_table().unwrap() {
            let takes = action.get("args").and_then(|args| args.get("agent"));
            if takes.and_then(toml::Value::as_bool) != Some(false) {
                continue;
            }
            let words = id.trim_start_matches("agent.").replace('.', " ");
            let given = link_format::Command::written(&format!("lnk agent {words}"));
            assert_eq!(super::naming_agent(&given, "beta"), given);
            checked += 1;
        }
        assert!(checked > 0);
    }
}
