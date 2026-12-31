//! What of a kept source is there alone, so cleaning it would lose it:
//! what a finished migration left behind, by its name, never its value,
//! and where it can go. `lnk agent migrate --clean` says it before it
//! removes anything.

use std::collections::BTreeSet;
use std::os::unix::fs::MetadataExt;

use super::cleaning::{Cleaning, brought_by};
use super::*;
use crate::adapter::Adapter;
use crate::migrated::{Kept, Record};

/// One thing only a kept source holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OnlyThere {
    /// Its name: a variable, a schedule, a file.
    pub what: String,
    /// Where it is.
    pub at: PathBuf,
    /// Where it can go, in words.
    pub to: String,
}

/// How many changed files are named one by one.
const NAMED: usize = 10;

/// What a variable's name ends in where a commented value of it is likely
/// a key someone turned off, not a setting's example.
const SECRET_ENDS: [&str; 5] = ["KEY", "TOKEN", "SECRET", "PASSWORD", "CREDENTIALS"];

/// What of the install `record` kept, `found` as it is now, is there alone
/// and goes by `cleaning`, in home folder `home`. `records` are those of
/// every source not cleaned yet.
pub fn of_install(
    record: &Record,
    records: &[Record],
    found: Option<&Found>,
    cleaning: &Cleaning,
    home: &Path,
) -> anyhow::Result<Vec<OnlyThere>> {
    let mut only = Vec::new();
    let Some(found) = found else {
        return Ok(only);
    };
    let adapter = Adapter::find_or_add(&found.harness)?;
    let look = Look {
        adapter: &adapter,
        records,
        going: sealing::going(records)?,
        cleaning,
        home,
    };
    for agent in &found.agents {
        // The agents brought in share a home: what each has goes with it.
        let brought = |record: &&Record| brought_by(record, agent);
        if let Some(of) = Some(record)
            .filter(brought)
            .or_else(|| records.iter().find(brought))
        {
            look.at(of, agent, &mut only)?;
        }
    }
    let mut named = BTreeSet::new();
    only.retain(|one| named.insert((one.what.clone(), one.at.clone())));
    if let Some(copied) = record.copied {
        let locks = found.own().places.iter().filter(|p| p.kind == Kind::Lock);
        let locks: Vec<PathBuf> = locks.map(|p| p.at.under(home)).collect();
        // Link moved each service it turned off: none of that is a change.
        let services = link_files::layout::Hidden::StoppedServices.try_path()?;
        let sources: Vec<PathBuf> = cleaning
            .goes
            .iter()
            .filter(|at| !at.starts_with(&services))
            .cloned()
            .collect();
        only.extend(changed(&sources, copied, &|at| {
            locks.iter().any(|lock| lock == at)
        })?);
    }
    Ok(only)
}

/// Where [`of_install`] looks.
struct Look<'a> {
    adapter: &'a Adapter,
    records: &'a [Record],
    going: Vec<link_agent_identity::access::Principal>,
    cleaning: &'a Cleaning,
    home: &'a Path,
}

impl Look<'_> {
    /// Adds to `only` what agent `agent` of an install, whose migration
    /// `record` is of, has alone in what goes: variables and schedules.
    fn at(&self, record: &Record, agent: &Agent, only: &mut Vec<OnlyThere>) -> anyhow::Result<()> {
        let (adapter, home) = (self.adapter, self.home);
        let goes = |at: &Path| self.cleaning.takes(at);
        let Some(own) = agent.home().filter(|h| goes(&h.at.under(home))) else {
            return Ok(());
        };
        let root = own.at.under(home);
        let harness = &adapter.name;
        // Through Link, only its model key went on: its new home has settings
        // of its own.
        let link = record.to == "link";
        let to = link_settings::folders::tilde(&match (link, &record.written) {
            (false, Some(written)) => written.home.under(home),
            _ => home.to_path_buf(),
        });
        // One that left Link since is kept there only until it's cleaned.
        let left = self
            .records
            .iter()
            .any(|r| r.agent == record.agent && r.kept == Kept::Agent);
        let settings =
            match link && !left && !record.deleted && Settings::path_of(&record.agent).exists() {
                true => Some(Settings::load_without_keys(&record.agent)?),
                false => None,
            };
        let mut copied: Vec<String> = Vec::new();
        let mut env = Vec::new();
        let mut files = Vec::new();
        for place in agent.places.iter().filter(|p| p.kind == Kind::Secrets) {
            let at = place.at.under(home);
            if !goes(&at) {
                continue;
            }
            if let Some(settings) = &settings {
                let copy = place.lands.under(&settings.box_of(harness));
                if copy.is_file() {
                    copied.extend(env_file(&copy)?.into_iter().map(|(name, _)| name));
                }
            }
            for (name, value) in env_file(&at)? {
                files.push((name.clone(), at.clone()));
                env.push((name, value));
            }
            let text = std::fs::read_to_string(&at).within(format!("reading {}", at.display()))?;
            for name in turned_off(&text) {
                only.push(OnlyThere {
                    what: format!("{name}, commented out"),
                    at: at.clone(),
                    to: "wherever you keep it".into(),
                });
            }
            for line in link_harness_contract::env_file::unread(&text) {
                only.push(OnlyThere {
                    what: format!("Line {line}, which is no variable"),
                    at: at.clone(),
                    to: "wherever you keep it".into(),
                });
            }
        }
        let (stored, sent) = adapter.stored(&root)?;
        let empty: Vec<String> = env
            .iter()
            .chain(&stored)
            .filter(|(_, value)| value.expose().trim().is_empty())
            .map(|(name, _)| name.clone())
            .collect();
        let made = variables::made_with(&env, &stored, &sent);
        for (name, made) in made {
            if empty.contains(&name) || copied.contains(&name) {
                continue;
            }
            if matches!(made, Made::Sealed(_) | Made::Left(_))
                && let Some((_, value)) = env.iter().chain(&stored).find(|(n, _)| *n == name)
                && self.kept_elsewhere(&name, value, settings.as_ref())?
            {
                continue;
            }
            let to = match (&made, &settings) {
                (Made::Model { .. }, _) if settings.is_some() || left || !link => continue,
                (Made::Connection { connection }, Some(agent)) => {
                    if agent.connections().iter().any(|c| c == connection) {
                        continue;
                    }
                    format!(
                        "Link, by lnk agent connect {connection} --agent {}",
                        record.agent
                    )
                }
                (_, Some(_)) => format!(
                    "Link, by lnk secret add {name} --to agent:{} --host <its host>",
                    record.agent
                ),
                (_, None) => format!("the settings in {to}"),
            };
            let at = files.iter().find(|(n, _)| *n == name).map(|(_, at)| at);
            only.push(OnlyThere {
                what: name,
                at: at.unwrap_or(&root).clone(),
                to,
            });
        }
        if adapter
            .contract()?
            .state
            .export
            .contains(&link_harness_contract::asp::Kind::Schedules)
        {
            let schedules = adapter.native_schedules(&root, agent.native.as_deref())?;
            // Under Link, those its migration said it couldn't carry: its copy
            // there holds the rest, until no agent does.
            let kept = link && settings.is_some();
            let carried = schedules.carried.into_iter().map(|s| s.name);
            let names = schedules.not_carried.into_iter().map(|s| s.name);
            for name in carried.filter(|_| !kept).chain(names) {
                only.push(OnlyThere {
                    what: format!("The schedule {name}"),
                    at: root.clone(),
                    to: match link {
                        true => "a schedule you ask the agent for".into(),
                        false => format!("the settings in {to}"),
                    },
                });
            }
        }
        Ok(())
    }

    /// Whether Link keeps variable `name` with `value`, or gives it to
    /// `agent`, and still will once each agent that left is cleaned.
    fn kept_elsewhere(
        &self,
        name: &str,
        value: &link_secretive::Secret,
        agent: Option<&Settings>,
    ) -> anyhow::Result<bool> {
        let Some(kept) = sealing::kept_as(name)?.filter(|kept| kept.outlives(&self.going)) else {
            return Ok(false);
        };
        let given = agent.map(|agent| kept.is_given(agent)).transpose()?;
        Ok(given == Some(true) || kept.holds(value)?)
    }
}

/// The variables a comment of `.env`-style `text` gives a value, that are
/// likely secrets someone turned off: no copy keeps a comment.
fn turned_off(text: &str) -> Vec<String> {
    let comments: Vec<&str> = text
        .lines()
        .filter_map(|line| line.trim_start().strip_prefix('#'))
        .map(|line| line.trim_start_matches(['#', ' ', '\t']))
        .collect();
    let secret = |name: &str| {
        let name = name.to_uppercase();
        SECRET_ENDS.iter().any(|end| name.ends_with(end))
    };
    link_harness_contract::env_file::entries(&comments.join("\n"))
        .iter()
        .filter(|entry| secret(entry.name) && !entry.value.trim().is_empty())
        .map(|entry| entry.name.to_string())
        .collect()
}

/// The files in `goes` changed after `copied`, in Unix milliseconds, but
/// those in a place `but` picks: the first few by name, then how many more.
fn changed(
    goes: &[PathBuf],
    copied: u64,
    but: &dyn Fn(&Path) -> bool,
) -> anyhow::Result<Vec<OnlyThere>> {
    let mut files = Vec::new();
    let mut left = goes.to_vec();
    while let Some(at) = left.pop() {
        if but(&at) {
            continue;
        }
        let reading = || format!("reading {}", at.display());
        let meta = match at.symlink_metadata() {
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => continue,
            meta => meta.within(reading())?,
        };
        if meta.is_dir() {
            for entry in std::fs::read_dir(&at).within(reading())? {
                left.push(entry.within(reading())?.path());
            }
        } else if meta.ctime() * 1000 + meta.ctime_nsec() / 1_000_000 > copied as i64 {
            files.push(at);
        }
    }
    files.sort();
    let more = files.len().saturating_sub(NAMED);
    let name = |what: String, at: PathBuf| OnlyThere {
        what,
        at,
        to: "wherever you keep it".into(),
    };
    let mut only: Vec<OnlyThere> = files
        .into_iter()
        .take(NAMED)
        .map(|at| name("A file changed since it was copied".into(), at))
        .collect();
    if more > 0 {
        only.push(name(
            format!("{more} more files changed since"),
            goes[0].clone(),
        ));
    }
    Ok(only)
}

/// What agent `record.agent`, kept under Link after it moved out, has there
/// alone: its bots, schedules and secrets, and conversations its new
/// harness takes none of.
pub fn of_agent(record: &Record) -> anyhow::Result<Vec<OnlyThere>> {
    let agent = Settings::load_without_keys(&record.agent)?;
    let (at, to) = (agent.dir(), &record.to);
    let settings = format!("{to}'s own settings");
    let mut only = Vec::new();
    let mut add = |what: String, to: &str| {
        only.push(OnlyThere {
            what,
            at: at.clone(),
            to: to.to_string(),
        });
    };
    for connection in agent.connections() {
        add(format!("The {} bot", agent.title(&connection)), &settings);
    }
    let schedules = agent.behavior.as_ref().and_then(|b| b.schedules.as_ref());
    for schedule in schedules.into_iter().flatten() {
        add(format!("The schedule {}", schedule.name), &settings);
    }
    let last = sealing::last_with(&agent, &originals(&record.agent)?)?;
    if let Some(service) = agent.service.as_deref() {
        let own = link_secret_contract::service_principal(service)?;
        for listed in link_secret_contract::list()? {
            if let Some(name) = &listed.name
                && !last.contains(name)
                && listed.to.iter().any(|grant| grant.principal == own)
            {
                add(format!("Its use of {name}"), &settings);
            }
        }
    }
    for name in last {
        add(format!("{name}, kept nowhere else"), "wherever you keep it");
    }
    // Hermes takes each conversation of another harness; these don't.
    if !Adapter::find_or_add(to)?
        .contract()?
        .state
        .import
        .contains(&link_harness_contract::asp::Kind::Sessions)
    {
        let homes = agent.boxes();
        let names = match std::fs::read_dir(&homes) {
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => None,
            entries => Some(entries.within(format!("reading {}", homes.display()))?),
        };
        let mut others = Vec::new();
        for entry in names.into_iter().flatten() {
            let name = entry
                .within(format!("reading {}", homes.display()))?
                .file_name();
            let name = name.to_string_lossy().into_owned();
            if name != *to {
                others.push(name);
            }
        }
        others.sort();
        for name in others {
            add(
                format!("Its conversations on {name}"),
                "a file, by lnk agent chat export",
            );
        }
    }
    Ok(only)
}

/// Every secret in the installs agent `agent`'s migrations kept, as they are
/// now, by its variable.
fn originals(agent: &str) -> anyhow::Result<Secrets> {
    let home = link_files::try_home_dir()?;
    let uid = link_service::user_id().unwrap_or_default();
    let mut held = Secrets::new();
    for record in Record::of(agent)? {
        let Kept::Install { harness, .. } = &record.kept else {
            continue;
        };
        let adapter = Adapter::find_or_add(harness)?;
        let Some(found) = find(harness, &adapter.traces(), &home, &uid) else {
            continue;
        };
        for from in found.agents.iter().filter(|a| brought_by(&record, a)) {
            for place in from.places.iter().filter(|p| p.kind == Kind::Secrets) {
                held.extend(env_file(&place.at.under(&home))?);
            }
            if let Some(own) = from.home() {
                held.extend(adapter.stored(&own.at.under(&home))?.0);
            }
        }
    }
    Ok(held)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_in_a_comment_is_named_and_an_example_is_not() {
        let text = "# OLD_TOKEN=abc\n#EMPTY_KEY=\n# LIMIT=90\nLIVE_KEY=x\n  # API_KEY='y'\n";
        assert_eq!(turned_off(text), ["OLD_TOKEN", "API_KEY"]);
    }
}
