//! `lnk agent migrate`: an agent someone already has, from a harness
//! installed outside Link (OpenClaw, Hermes, DeepSeek), brought under Link
//! with its harness. What the install keeps is the adapter's typed list
//! (`lnk-<name> traces`); the plan is said in full and journaled
//! ([`crate::journal`]) before anything is done; each step is then done
//! and said, the original left working until `lnk agent migrate --clean`.
//! An install of several agents (OpenClaw's agent folders, Hermes's
//! profiles) becomes as many agents of Link's, each with its own journal.

use link_format::WithinExt;
use link_harness_contract::harness::traces::Sent;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use anyhow::{bail, ensure};
use link_files::Relative;
use link_harness_contract::harness::traces::{Kind, OWN, Trace};

use crate::journal::{Before, Journal, Step};
use crate::settings::Settings;

pub mod cleaning;
mod copying;
mod finding;
pub mod only_there;
pub mod out;
mod programs;
pub mod route;
mod scrubbing;
pub mod sealing;
mod secrets;
mod undoing;
pub mod unread;
pub mod variables;
use copying::bring_linked_files;
use copying::{Rules, copy_live, link_on_the_way};
pub use copying::{copy_checked, rewrite};
use copying::{is_main_database, present, remove};
pub use finding::{Agent, Found, Place, find, find_of};
pub use scrubbing::left_in_copy;
use scrubbing::take_out;
pub use sealing::value_of;
pub use secrets::Secrets;
use secrets::{keep_assignments, model_key_of, secret_of, secrets_files, secrets_of};
pub use undoing::{
    clear_beside, clear_partial, hand_on_from, stopped_partway, stopped_places, stopped_service,
    stopped_services, turn_back_on, turn_every_back_on, undo,
};
pub use variables::connection_of;
use variables::{Made, Why};

/// The harnesses `migrate` looks for, in the order it offers them.
pub const HARNESSES: &[&str] = &["openclaw", "hermes", "deepseek"];

/// What a migration of `agent`, of an install, does, in order: the agent
/// made, the install's own service stopped first when `service` (one
/// agent's plan holds it), its home and settings copied, its hosted
/// model's key made its own, and each other secret taken out of its copy:
/// its `.env`'s, then `stored`, those its harness's own store keeps.
pub fn plan(
    agent: &Agent,
    home: &Path,
    service: bool,
    stored: &[(String, link_secretive::Secret)],
    sent: &[Sent],
) -> anyhow::Result<Vec<Step>> {
    let mut steps = vec![Step::Agent];
    if service {
        for place in agent.places.iter().filter(|p| p.kind == Kind::Service) {
            steps.push(Step::Service {
                at: place.at.clone(),
            });
        }
    }
    let homes: Vec<&Relative> = agent
        .places
        .iter()
        .filter(|p| p.kind == Kind::Home)
        .map(|p| &p.at)
        .collect();
    let inside_home = |at: &Relative| {
        homes
            .iter()
            .any(|h| *h != at && Path::new(at.as_str()).starts_with(h.as_str()))
    };
    for place in &agent.places {
        let whole = matches!(place.kind, Kind::Home | Kind::Config | Kind::Shared)
            && !inside_home(&place.at);
        if whole || place.kind == Kind::Agent {
            steps.push(Step::Copy {
                from: place.at.clone(),
                to: place.lands.clone(),
                // Other agents' parts; a running harness's locks and runtime
                // files, which it makes again where it runs next; and what
                // its installer put down, its own code, as Link installs it.
                leaving: agent
                    .leaving
                    .iter()
                    .chain(
                        agent
                            .places
                            .iter()
                            .filter(|p| {
                                matches!(p.kind, Kind::Lock | Kind::Package) && p.at != place.at
                            })
                            .map(|p| &p.at),
                    )
                    .filter(|l| whole && Path::new(l.as_str()).starts_with(place.at.as_str()))
                    .cloned()
                    .collect(),
            });
        }
    }
    let mut env = Vec::new();
    for place in agent.places.iter().filter(|p| p.kind == Kind::Secrets) {
        env.extend(env_file(&place.at.under(home))?);
    }
    for (name, made) in variables::made_with(&env, stored, sent) {
        match made {
            Made::Model { .. } => steps.push(Step::Model { name }),
            Made::Sealed(_) => steps.push(Step::Sealed { name, before: None }),
            Made::Left(_) => steps.push(Step::Secret { name, kept: false }),
            Made::Connection { .. } => steps.push(Step::Connection { name }),
            Made::Setting => {}
        }
    }
    Ok(steps)
}

/// The names and values in a `.env`-style file, each value whole however
/// many lines it spans ([`link_harness_contract::env_file`]).
pub fn env_file(path: &Path) -> anyhow::Result<Vec<(String, link_secretive::Secret)>> {
    let text = std::fs::read_to_string(path).within(format!("reading {}", path.display()))?;
    Ok(link_harness_contract::env_file::entries(&text)
        .iter()
        .map(|entry| {
            (
                entry.name.to_string(),
                link_secretive::Secret::new(entry.value.to_string()),
            )
        })
        .collect())
}

/// The words that name each line of `.env`-style file `path` that wasn't
/// read as a variable, by its number, never by what it holds: none when
/// every line was.
fn unread_words(path: &Path) -> Option<String> {
    let at = link_settings::folders::tilde(path);
    let lines = match std::fs::read_to_string(path) {
        Ok(text) => link_harness_contract::env_file::unread(&text),
        Err(err) => return Some(format!("{at} can't be read: {err}.")),
    };
    let numbers: Vec<String> = lines.iter().map(usize::to_string).collect();
    let (last, before) = numbers.split_last()?;
    let (which, are) = match before.is_empty() {
        true => (format!("Line {last}"), "is"),
        false => (format!("Lines {} and {last}", before.join(", ")), "are"),
    };
    Some(format!(
        "{which} of {at} {are} no variable Link can read, so what's there stays in the original \
         alone: check that no key is on it, as one wrapped over lines with no quotes is."
    ))
}

/// The words of agent `from`'s plan, of an install of harness
/// `harness`, a line each, before anything is done.
pub fn words(
    harness: &str,
    from: &Agent,
    steps: &[Step],
    agent: &str,
    harness_home: &Path,
    home: &Path,
    (stored, sent): (&[(String, link_secretive::Secret)], &[Sent]),
) -> Vec<String> {
    let tilde = link_settings::folders::tilde;
    let made = made_of(from, home, stored, sent);
    let brought = from;
    let mut lines = Vec::new();
    for step in steps {
        lines.push(match step {
            Step::Schedules { names, not_carried, .. } => schedules_line(names, not_carried),
            Step::Agent => format!("Making the agent {agent}, run by {harness} under Link."),
            Step::Switch { to } => format!("Switching {agent} to {to} under Link first, as lnk agent harness set does."),
            Step::Stop => format!("Stopping {agent} under Link, kept as it is."),
            Step::Beside { from, to } => format!("Renaming {} to {}.", tilde(&from.under(home)), tilde(&to.under(home))),
            Step::Write { from, to } => format!(
                "Writing {} to {} as {harness}'s own, each file checked where it lands, its paths naming where it is now.",
                tilde(&from.under(harness_home)),
                tilde(&to.under(home))
            ),
            Step::Native { home: at, .. } => format!(
                "Setting {harness} up to run {} on its own: its model key in its settings, its program, and its service turned on.",
                tilde(&at.under(home))
            ),
            Step::Copy { from, to, leaving } => format!(
                "Copying {} to {}{}, each file checked where it lands, its paths naming where it \
                 is now; each database copied whole by SQLite.",
                tilde(&from.under(home)),
                tilde(&to.under(harness_home)),
                left_of(brought, leaving)
            ),
            Step::Secret { name, kept: true } => format!(
                "Leaving {name} in the original's settings, as Link keeps another value by that \
                 name, or one for another host: that one stays as it is, and {agent} isn't given it."
            ),
            Step::Secret { name, .. } => format!(
                "Leaving {name} in the original's settings{}: lnk secret create {name} \
                 --internet-host <its host> keeps it sealed, then lnk secret add {name} --to \
                 agent:{agent} gives it.",
                // Another by this name may be the one made the model key.
                match made.iter().find_map(|(n, m)| match m {
                    Made::Left(why) if n == name => Some(why),
                    _ => None,
                }) {
                    Some(why) => why.said(agent),
                    _ => Why::Unknown.said(agent),
                }
            ),
            Step::Model { name } => format!(
                "Making {name} {agent}'s model key, kept in Link's secrets: its proxy adds it \
                 for its provider, and the harness never holds it."
            ),
            Step::Sealed { name, before } => format!(
                "Giving {name} to {agent} sealed for {}: its proxy adds it to calls there, and \
                 the harness never holds it.{}",
                match made.iter().find(|(n, _)| n == name).map(|(_, m)| m) {
                    Some(Made::Sealed(sealing)) => sealing.host.clone(),
                    _ => "its host".into(),
                },
                match before {
                    Some(Before::Replaced) => " It replaces the one Link keeps by that name.",
                    _ => "",
                }
            ),
            Step::Service { at } => format!(
                "Stopping its own service, {}, and keeping it from starting, so the original no \
                 longer runs: two would answer one bot. lnk agent delete {agent} turns it back on.",
                tilde(&at.under(home))
            ),
            Step::Connection { name } => format!(
                "Taking {name} out of the copy's settings: the bot goes to Link's connection \
                 from the original, and the harness never holds its token."
            ),
        });
    }
    lines.push(format!(
        "Under Link, {} runs in its sandbox: it writes its home and the agent's files \
         folder, and reaches the internet through Link's proxy, where before it reached your \
         whole computer. lnk agent show --permissions shows what it may do; lnk agent permission add \
         gives it more.",
        harness
    ));
    if steps.iter().any(|s| {
        matches!(
            s,
            Step::Secret { .. }
                | Step::Model { .. }
                | Step::Sealed { .. }
                | Step::Connection { .. }
        )
    }) {
        lines.push(
            "Each secret Link recognizes is taken out of the copy's settings, so the harness \
             never holds its value. A key it doesn't recognize, or can't tell the maker \
             of, stays in the copy and is no model's."
                .to_string(),
        );
    }
    lines.push(
        "If you started its gateway or server by hand, stop it yourself first: the original \
         would keep running too."
            .to_string(),
    );
    let secrets = from.places.iter().filter(|p| p.kind == Kind::Secrets);
    lines.extend(secrets.filter_map(|p| unread_words(&p.at.under(home))));
    for connection in connections(from, home, stored) {
        lines.push(format!(
            "Its {connection} bot goes to Link's connection once it's in, the token handed over: \
             you confirm the bot is yours there."
        ));
    }
    let at_home = from.home().map(|h| h.at.under(home));
    for place in &from.places {
        let path = place.at.under(home);
        let at = tilde(&path);
        match place.kind {
            // Its home is said to stay, and it's in there.
            Kind::Package if at_home.as_ref().is_some_and(|h| path.starts_with(h)) => {}
            Kind::Login => lines.push(format!(
                "Its own login, {at}, can't move: it's copied, and the original keeps working."
            )),
            Kind::Shared => lines.push(format!(
                "Other programs use {at} too: the agent gets a copy, and {at} is never removed."
            )),
            Kind::Program
            | Kind::Package
            | Kind::Cache
            | Kind::Log
            | Kind::Lock
            | Kind::Browser => lines.push(format!(
                "{at} stays where it is until lnk agent migrate --clean."
            )),
            _ => {}
        }
    }
    lines
}

/// What a copy's step says it leaves of `leaving`: the folders of the
/// install's other agents, and the harness's own program. Its locks and
/// runtime files go unsaid, made again where it runs.
fn left_of(from: &Agent, leaving: &[Relative]) -> String {
    let kind = |at: &Relative| from.places.iter().find(|p| p.at == *at).map(|p| p.kind);
    let others = leaving
        .iter()
        .filter(|at| !matches!(kind(at), Some(Kind::Lock | Kind::Package)))
        .count();
    let mut said = Vec::new();
    match others {
        0 => {}
        1 => said.push("a folder of another of its agents".to_string()),
        n => said.push(format!("{n} folders of its other agents")),
    }
    if leaving.iter().any(|at| kind(at) == Some(Kind::Package)) {
        said.push("its own program, which Link installs itself".to_string());
    }
    match said.is_empty() {
        true => String::new(),
        false => format!(" but {}", said.join(" and ")),
    }
}

/// What the schedules' step does, naming each it brings and each it can't.
fn schedules_line(names: &[String], not_carried: &[String]) -> String {
    let mut line = String::from("Carrying schedules into Link");
    if !names.is_empty() {
        line += &format!(": {}", names.join("; "));
    }
    line += ".";
    if !not_carried.is_empty() {
        line += &format!(" Not carried: {}.", not_carried.join("; "));
    }
    line += " Only the copied native source is cleared; the original install keeps its jobs.";
    if !names.is_empty() {
        line += " Its scheduler tool is turned on, so Link runs them.";
    }
    line
}

#[cfg(test)]
mod schedules_line_tests {
    #[test]
    fn an_empty_part_of_the_schedules_line_isnt_printed() {
        let line = super::schedules_line(&[], &[]);
        assert!(
            line.starts_with("Carrying schedules into Link. Only"),
            "{line}"
        );
        let line = super::schedules_line(&["a".into()], &[]);
        assert!(
            line.starts_with("Carrying schedules into Link: a. Only"),
            "{line}"
        );
    }
}

/// A step's progress line, from its line of the plan ([`words`]): what it
/// does, up to its first comma or colon, the rest of the line said already.
pub fn step_phrase(line: &str) -> link_format::Phrase {
    let end = [", ", ": "]
        .iter()
        .filter_map(|mark| line.find(mark))
        .min()
        .unwrap_or(line.len());
    let what = line[..end].trim_end_matches(['.', ':', ';']).to_string();
    link_format::phrase!("{}", what)
}

/// What Link makes of each variable of agent `from`'s secrets files, and
/// of `stored`, those its harness's own store keeps.
pub fn made_of(
    from: &Agent,
    home: &Path,
    stored: &[(String, link_secretive::Secret)],
    sent: &[Sent],
) -> Vec<(String, Made)> {
    let env: Vec<_> = from
        .places
        .iter()
        .filter(|p| p.kind == Kind::Secrets)
        .flat_map(|p| env_file(&p.at.under(home)).unwrap_or_default())
        .collect();
    variables::made_with(&env, stored, sent)
}

/// Each variable of agent `from`'s secrets, what Link makes of it for
/// `agent`, and where it's sent: said whole, as one may be used other
/// than its name says.
pub fn handed(
    from: &Agent,
    home: &Path,
    agent: &str,
    (stored, sent): (&[(String, link_secretive::Secret)], &[Sent]),
    steps: &[Step],
) -> Vec<[String; 3]> {
    made_of(from, home, stored, sent)
        .into_iter()
        .map(|(name, made)| {
            let (makes, to) = match made {
                Made::Sealed(_)
                    if steps.iter().any(
                        |s| matches!(s, Step::Secret { name: n, kept: true } if *n == name),
                    ) =>
                {
                    (
                        "left in the original".into(),
                        "nowhere: Link keeps another by its name".into(),
                    )
                }
                Made::Model { provider } => (
                    format!("{agent}'s model key"),
                    format!("{provider}'s API, added by its proxy"),
                ),
                Made::Connection { connection } => (
                    format!("its {connection} bot"),
                    format!("{connection}, by Link's connection"),
                ),
                Made::Sealed(sealing) => (
                    format!("a secret sealed for {agent}"),
                    format!("{}, in {}", sealing.host, sealing.header),
                ),
                Made::Setting => ("a setting, copied".into(), "nowhere: not a secret".into()),
                Made::Left(why) => ("left in the original".into(), why.listed()),
            };
            [name, makes, to]
        })
        .collect()
}

/// The connections whose tokens agent `from`'s secrets hold, each once.
pub fn connections(
    from: &Agent,
    home: &Path,
    stored: &[(String, link_secretive::Secret)],
) -> Vec<&'static str> {
    let mut connections = Vec::new();
    for (name, _) in held(from, home, stored) {
        if let Some(connection) = connection_of(&name)
            && !connections.contains(&connection)
        {
            connections.push(connection);
        }
    }
    connections
}

/// What agent `from`'s `.env` files hold, then its harness's own `stored`.
fn held(
    from: &Agent,
    home: &Path,
    stored: &[(String, link_secretive::Secret)],
) -> Vec<(String, link_secretive::Secret)> {
    let mut held = Vec::new();
    for place in from.places.iter().filter(|p| p.kind == Kind::Secrets) {
        held.extend(env_file(&place.at.under(home)).unwrap_or_default());
    }
    held.extend(stored.iter().map(|(n, v)| (n.clone(), v.duplicate())));
    held
}

/// The variables that hand connection `connection`'s tokens, from agent
/// `from`'s secrets, to its `connect`.
pub fn tokens_for(
    connection: &str,
    from: &Agent,
    home: &Path,
    stored: &[(String, link_secretive::Secret)],
) -> Vec<(&'static str, link_secretive::Secret)> {
    let mut tokens: Vec<(&'static str, link_secretive::Secret)> = Vec::new();
    for (name, value) in held(from, home, stored) {
        // The `.env`'s wins over its store's copy.
        if let Some(var) = variables::handed_as(&name, connection)
            && !tokens.iter().any(|(had, _)| *had == var)
        {
            tokens.push((var, value));
        }
    }
    tokens
}

/// Runs step `step` of agent `agent`'s migration from home folder `home`:
/// each schedule it left out, as one that changed since the plan showed it.
pub fn run(step: &Step, journal: &Journal, home: &Path) -> anyhow::Result<Vec<String>> {
    match step {
        Step::Schedules {
            at, agent, names, ..
        } => bring_schedules(journal, at, agent.as_deref(), names),
        step => run_step(step, journal, home).map(|()| Vec::new()),
    }
}

/// Brings in the schedules of `at`, the copy of native agent `native`, that
/// its owner agreed to, by what the plan showed of them (`names`): those it
/// left out.
fn bring_schedules(
    journal: &Journal,
    at: &Relative,
    native: Option<&str>,
    names: &[String],
) -> anyhow::Result<Vec<String>> {
    let agent = Settings::load_without_keys(&journal.agent)?;
    crate::schedules::recover(&agent)?;
    let adapter = crate::adapter::Adapter::find(&journal.harness)?;
    let root = at.under(&agent.box_of(&journal.harness));
    let mut schedules = adapter.native_schedules(&root, native)?;
    // Read again from the copy: one that changed since the plan isn't what
    // its owner agreed to.
    let known = crate::schedules::known(&agent)?;
    let mut left = Vec::new();
    for schedule in crate::schedules::offered(&known, &schedules.carried)? {
        let said = crate::schedules::said(&schedule);
        if !names.contains(&said) {
            schedules.carried.retain(|held| held.id != schedule.id);
            left.push(said);
        }
    }
    crate::schedules::import(&agent, &journal.harness, &root, native, &schedules)?;
    Ok(left)
}

fn run_step(step: &Step, journal: &Journal, home: &Path) -> anyhow::Result<()> {
    match step {
        Step::Schedules { .. } => bail!("its schedules are brought in by run"),
        Step::Agent => {
            let path = Settings::path_of(&journal.agent);
            if !path.exists() {
                let mut agent = Settings::new(&journal.agent);
                agent.id = Some(crate::settings::ids::workload(
                    &crate::settings::ids::reserve()?,
                )?);
                agent.harness = Some(journal.harness.clone());
                // What it brings is its person's own.
                crate::adapter::set_aside::never_ran(&journal.agent)?;
                agent.save()?;
            }
            Ok(())
        }
        Step::Copy { from, to, leaving } => {
            let agent = Settings::load_without_keys(&journal.agent)?;
            let harness_home = agent.box_of(&journal.harness);
            let target = to.under(&harness_home);
            let leaving: Vec<PathBuf> = leaving.iter().map(|l| l.under(home)).collect();
            let adapter = crate::adapter::Adapter::find(&journal.harness)?;
            let uid = link_service::user_id().unwrap_or_default();
            let traces = adapter.traces();
            let logs: Vec<PathBuf> = traces
                .iter()
                .filter(|t| t.kind == Kind::Log)
                .map(|t| t.at(home, &uid))
                .collect();
            // Each place of the install's in the copy, and each of the plan's.
            let landing: Vec<PathBuf> = traces
                .iter()
                .filter_map(|t| Relative::within(home, &t.at(home, &uid)))
                .chain(journal.entries.iter().filter_map(|e| match &e.step {
                    Step::Copy { to, .. } => Some(to.clone()),
                    _ => None,
                }))
                .map(|at| at.under(&harness_home))
                .collect();
            if let Some(link) = link_on_the_way(&harness_home, &target) {
                bail!(
                    "{} is a link, and what's copied to {} would land outside the copy",
                    link.display(),
                    target.display()
                );
            }
            let rules = Rules {
                leaving: &leaving,
                logs: &logs,
                landing: &landing,
            };
            let mut as_is = copy_live(&from.under(home), &target, &rules)?;
            as_is.extend(bring_linked_files(&from.under(home), &target)?);
            // A comment may hold a key someone turned off, which no name
            // would take out: the copy's secrets files keep none.
            for file in secrets_files(journal, home, &adapter, &harness_home) {
                keep_assignments(&file)
                    .within(format!("taking the comments out of {}", file.display()))?;
            }
            // Its settings and sessions name where it was: where it is
            // now, under Link, each copy of the plan where it landed.
            rewrite(
                &target,
                &moves(journal, home, &harness_home),
                &adapter.contract()?.identities,
                &as_is,
            )?;
            Ok(())
        }
        // Never given plain: an agent is given a secret sealed only, for a
        // host only its owner knows, and the original still holds it.
        Step::Secret { name, .. } | Step::Connection { name } => take_out(journal, home, name),
        Step::Sealed { name, before } => {
            let value = secret_of(journal, home, name)?;
            let agent = Settings::load_without_keys(&journal.agent)?;
            sealing::give(&agent, name, &value, *before)?;
            take_out(journal, home, name)
        }
        Step::Model { name } => {
            let value = model_key_of(journal, home, name)?;
            let mut agent = Settings::load(&journal.agent)?;
            if agent.model.is_none() {
                let provider = crate::settings::provider_of(value.expose())
                    .within(format!("{name} isn't a hosted model's key anymore"))?;
                // Its provider's model by Link's default, as a key alone gives.
                agent.model = Some(link_harness_contract::harness::Model {
                    actions_url: None,
                    names_requests: false,
                    account_url: None,
                    provider: provider.into(),
                    api_key: value.expose_map(|k| k.trim().to_string()),
                    name: None,
                    base_url: None,
                    secret: None,
                });
                agent.save()?;
            }
            take_out(journal, home, name)
        }
        Step::Switch { to } => {
            let status = link_core::lnk()
                .args(["agent", "-a", &journal.agent, "harness", "set", to, "--yes"])
                .arg("--during-migration")
                .args(
                    crate::adapter::set_aside::answered()
                        .into_iter()
                        .flat_map(|answer| answer.flag().split(' ')),
                )
                .status()
                .within("running lnk agent harness set")?;
            ensure!(
                status.success(),
                "switching the agent to {to} under Link stopped ({status})"
            );
            Ok(())
        }
        // Nothing of it runs while it's copied. All it left there but its
        // data is set aside first. Then who the agent is and its skills go
        // into the harness's home, as a start writes them, so what's written
        // out holds them though the harness never ran it.
        Step::Stop => {
            out::stop(&journal.agent)?;
            out::configure(journal)
        }
        Step::Beside { from, to } => {
            let (at, beside) = (from.under(home), to.under(home));
            // Renamed already, by a try that stopped: what's at its old name
            // now, if anything, is this move's own write.
            if beside.symlink_metadata().is_ok() {
                anyhow::ensure!(
                    at.symlink_metadata().is_err() || journal.wrote(from),
                    "{} is there already, and this move didn't make it: move it aside to carry on",
                    beside.display()
                );
                return Ok(());
            }
            std::fs::rename(&at, &beside).within(format!("renaming {}", at.display()))
        }
        Step::Write { from, to } => {
            // Again, whatever the journal says: a move carried on may find
            // it started since.
            out::stop(&journal.agent)?;
            out::turn_off(journal, home)?;
            out::make_way(journal, to, home)?;
            let agent = Settings::load_without_keys(&journal.agent)?;
            let harness_home = agent.box_of(&journal.harness);
            let adapter = crate::adapter::Adapter::find(&journal.harness)?;
            let contract = adapter.contract()?;
            let leave = contract.native.unwrap_or_default().leave;
            out::write(
                from,
                to,
                &harness_home,
                home,
                &leave,
                &contract.identities,
                &leaving_moves(journal, &harness_home, home),
            )?;
            programs::brought(journal, &adapter, to, home)
        }
        Step::Native { home: at, profile } => {
            // It runs in one place at a time.
            out::stop(&journal.agent)?;
            let agent = Settings::load(&journal.agent)?;
            let adapter = crate::adapter::Adapter::find(&journal.harness)?;
            let (at, profile) = (at.under(home), profile.as_deref());
            adapter.native_install(&at, profile, agent.model.as_ref())
        }
        Step::Service { at } => {
            let path = at.under(home);
            let label = service_label(&path);
            link_service::unload_other(&label);
            if path.exists() {
                let kept = stopped_service(at)?;
                if let Some(parent) = kept.parent() {
                    std::fs::create_dir_all(parent)?;
                }
                std::fs::rename(&path, &kept).within(format!("turning off {}", path.display()))?;
            }
            // Kept with the agent, so removing it turns the service back on.
            let mut agent = Settings::load(&journal.agent)?;
            if !agent.stopped_services.iter().any(|k| k == at.as_str()) {
                agent.stopped_services.push(at.as_str().to_string());
                agent.save()?;
            }
            Ok(())
        }
    }
}

/// Each copy of `journal`'s plan, where it was in home folder `home` and
/// where it lands in harness home `harness_home`, the deepest first, so
/// an agent's own folder is met before the home it was in.
pub fn moves(journal: &Journal, home: &Path, harness_home: &Path) -> Vec<(PathBuf, PathBuf)> {
    let mut moves: Vec<(PathBuf, PathBuf)> = journal
        .entries
        .iter()
        .filter_map(|e| match &e.step {
            Step::Copy { from, to, .. } => Some((from.under(home), to.under(harness_home))),
            _ => None,
        })
        .collect();
    moves.sort_by_key(|(from, _)| std::cmp::Reverse(from.components().count()));
    moves.dedup();
    moves
}

/// Each folder a move out writes, from harness home `harness_home` to
/// home folder `home`, the deepest first.
pub fn leaving_moves(
    journal: &Journal,
    harness_home: &Path,
    home: &Path,
) -> Vec<(PathBuf, PathBuf)> {
    let mut moves: Vec<(PathBuf, PathBuf)> = journal
        .entries
        .iter()
        .filter_map(|e| match &e.step {
            Step::Write { from, to } => Some((from.under(harness_home), to.under(home))),
            _ => None,
        })
        .collect();
    moves.sort_by_key(|(from, _)| std::cmp::Reverse(from.components().count()));
    moves
}

/// A service file's label: its name without `.plist` or `.service`.
fn service_label(path: &Path) -> String {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    name.trim_end_matches(".plist").to_string()
}

#[cfg(test)]
mod tests;
