//! The install of a harness on this machine, as a migration finds it: each
//! agent it holds, its places, and the services that run it.

use super::*;
use crate::adapter::Adapter;

/// An install found outside Link: its harness, and its agents, the
/// install's own first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub harness: String,
    pub agents: Vec<Agent>,
    /// Each home beside the install's whose settings are its own to the
    /// byte: a copy someone kept, not an agent.
    pub copies: Vec<Relative>,
}

/// One agent of an install, as a migration carries it: its name there
/// (none: the install's own), each place of the install's that's its, and
/// what of them is other agents', left out of its copy.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Agent {
    pub name: Option<String>,
    /// The harness's own id for it, where it has one beside others: a
    /// profile is its home's own agent.
    pub native: Option<String>,
    /// A home beside the install's with no service of its own, which may
    /// be a copy someone kept: brought in only where its owner says.
    pub unsure: bool,
    pub places: Vec<Place>,
    pub leaving: Vec<Relative>,
    /// Each service file its harness may run it by, there or not: Link may
    /// keep it off already.
    pub services: Vec<Relative>,
}

impl Agent {
    /// Whether `name` is its name in the install, as Link takes it or as its
    /// harness has it: a profile called as a home's own agent is, is it.
    pub fn called(&self, name: &str) -> bool {
        let there = self.name.as_deref();
        there == Some(name)
            || (name == OWN && self.native.is_none() && there == Some(own_profile().as_str()))
    }
}

/// What Link names a profile its harness calls [`OWN`].
fn own_profile() -> String {
    format!("{OWN}-profile")
}

/// One place of an install that's there, relative to the home folder,
/// and where it lands in its agent's harness home.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    pub kind: Kind,
    pub at: Relative,
    pub lands: Relative,
}

impl Found {
    /// The install's own agent.
    pub fn own(&self) -> &Agent {
        &self.agents[0]
    }

    /// Takes the word of agent `at`, a profile, that the install's service
    /// never runs it (`Written::alone`).
    pub fn runs_alone(&mut self, at: usize) {
        let shared = self.own().services.clone();
        let agent = &mut self.agents[at];
        if agent.name.is_some() && agent.native.is_none() {
            agent.services.retain(|service| !shared.contains(service));
            agent.places.retain(|place| !shared.contains(&place.at));
        }
    }
}

impl Agent {
    /// Its home's place.
    pub fn home(&self) -> Option<&Place> {
        self.places.iter().find(|p| p.kind == Kind::Home)
    }
}

/// The install of harness `harness` in home folder `home`, from its
/// adapter's `traces`: found when its home is there, with each agent it
/// holds. Only places in the home folder count: what's elsewhere (`/tmp`)
/// is the running harness's and stays.
pub fn find(harness: &str, traces: &[Trace], home: &Path, uid: &str) -> Option<Found> {
    let there = |path: PathBuf| {
        path.symlink_metadata().ok()?;
        Relative::within(home, &path)
    };
    let shared: Vec<Place> = traces
        .iter()
        .filter(|t| !matches!(t.kind, Kind::Agent | Kind::Profile) && !profiles_own(t))
        .filter_map(|t| {
            let at = there(t.at(home, uid))?;
            Some(Place {
                kind: t.kind,
                lands: at.clone(),
                at,
            })
        })
        .collect();
    let own_home = shared.iter().find(|p| p.kind == Kind::Home)?.at.clone();
    let parts = |kind: Kind, name: Option<&str>| -> Vec<Place> {
        traces
            .iter()
            .filter(|t| t.kind == kind)
            .filter_map(|t| {
                let at = there(t.of(home, uid, name))?;
                let lands = match t.kind {
                    Kind::Profile => own_home.clone(),
                    _ => Relative::within(home, &t.of(home, uid, None))?,
                };
                Some(Place {
                    kind: t.kind,
                    at,
                    lands,
                })
            })
            .collect()
    };
    let names = |kind: Kind| -> Vec<String> {
        let mut names: Vec<String> = traces
            .iter()
            .filter(|t| t.kind == kind)
            .flat_map(|t| names_of(t, home, uid))
            .collect();
        names.sort();
        names.dedup();
        names
    };
    // A profile beside the home whose settings are the install's own, to
    // the byte, is a copy someone kept, not another agent.
    let settings = shared.iter().find(|p| p.kind == Kind::Config);
    let copy = |at: &Relative| -> bool {
        let Some(settings) = settings else {
            return false;
        };
        let inside = Path::new(settings.at.as_str()).strip_prefix(own_home.as_str());
        !Path::new(at.as_str()).starts_with(own_home.as_str())
            && inside.is_ok_and(|inside| {
                matches!(
                    (
                        std::fs::read(settings.at.under(home)),
                        std::fs::read(at.under(home).join(inside)),
                    ),
                    (Ok(own), Ok(theirs)) if own == theirs
                )
            })
    };
    // Each by the name Link takes for it, the agents sharing the home
    // first: a profile named as one of them is another agent.
    let mut taken = BTreeSet::new();
    let mut others: Vec<(String, Vec<Place>, String)> = Vec::new();
    for raw in names(Kind::Agent) {
        let name = unused(&mut taken, link_name(&raw), "-agent");
        others.push((name, parts(Kind::Agent, Some(&raw)), raw));
    }
    let mut copies = Vec::new();
    for raw in names(Kind::Profile) {
        let parts = parts(Kind::Profile, Some(&raw));
        if parts.iter().any(|p| copy(&p.at)) {
            copies.extend(parts.into_iter().map(|p| p.at));
            continue;
        }
        let name = match link_name(&raw) {
            own if own == OWN => own_profile(),
            name => name,
        };
        let name = unused(&mut taken, name, "-profile");
        others.push((name, parts, raw));
    }
    others.sort_by(|a, b| a.0.cmp(&b.0));
    let all_parts: Vec<Relative> = others
        .iter()
        .flat_map(|(_, p, _)| p.iter().map(|p| p.at.clone()))
        .collect();
    // The install's runs every agent in its home, a profile there too, unless
    // it says it runs alone ([`Found::runs_alone`]). A profile's runs only it.
    let services = |profile: Option<&str>| -> Vec<Relative> {
        traces
            .iter()
            .filter(|t| t.kind == Kind::Service && profiles_own(t) == profile.is_some())
            .filter_map(|t| Relative::within(home, &t.of(home, uid, profile)))
            .collect()
    };
    let own_parts: Vec<Relative> = parts(Kind::Agent, None).into_iter().map(|p| p.at).collect();
    let mut agents = vec![Agent {
        name: None,
        native: None,
        unsure: false,
        places: shared.clone(),
        leaving: all_parts.clone(),
        services: services(None),
    }];
    for (name, parts, raw) in others {
        let profile = parts.iter().find(|p| p.kind == Kind::Profile);
        let inside = |at: &Relative| Path::new(at.as_str()).starts_with(own_home.as_str());
        agents.push(match profile {
            // A whole home of its own: its settings, secrets and login
            // where the install's own are in theirs.
            Some(Place { at, .. }) => Agent {
                name: Some(name),
                native: None,
                // One inside the install's home is the install's to run.
                unsure: !inside(at)
                    && !traces
                        .iter()
                        .any(|t| profiles_own(t) && there(t.of(home, uid, Some(&raw))).is_some()),
                places: traces
                    .iter()
                    .filter(|t| !matches!(t.kind, Kind::Agent | Kind::Profile))
                    .filter_map(|t| {
                        if t.kind == Kind::Service {
                            if !profiles_own(t) && !inside(at) {
                                return None;
                            }
                            let at = there(t.of(home, uid, Some(&raw)))?;
                            return Some(Place {
                                kind: t.kind,
                                lands: at.clone(),
                                at,
                            });
                        }
                        let own = Relative::within(home, &t.at(home, uid))?;
                        // What runs it is the install's, in its home or not.
                        let runs = matches!(t.kind, Kind::Program | Kind::Package);
                        let rest = Path::new(own.as_str()).strip_prefix(own_home.as_str());
                        let Some(rest) = rest.ok().filter(|_| !runs) else {
                            return shared.iter().find(|p| p.at == own).cloned();
                        };
                        let mine = Relative::within(home, &at.under(home).join(rest))?;
                        mine.under(home).symlink_metadata().ok()?;
                        Some(Place {
                            kind: t.kind,
                            at: mine,
                            lands: own,
                        })
                    })
                    .collect(),
                leaving: Vec::new(),
                services: match inside(at) {
                    true => [services(Some(&raw)), services(None)].concat(),
                    false => services(Some(&raw)),
                },
            },
            // Its part of the shared home, where the install's own agent's
            // is: the rest of the home with it, no other agent's.
            None => Agent {
                name: Some(name),
                native: Some(raw),
                unsure: false,
                places: shared.iter().cloned().chain(parts).collect(),
                leaving: all_parts.iter().chain(&own_parts).cloned().collect(),
                services: services(None),
            },
        });
    }
    Some(Found {
        harness: harness.to_string(),
        agents,
        copies,
    })
}

/// The install `adapter`'s harness has in home folder `home`, as [`find`]
/// finds it, each profile that says so run by its own service alone.
pub fn find_of(adapter: &Adapter, home: &Path) -> anyhow::Result<Option<Found>> {
    let uid = link_service::user_id().unwrap_or_default();
    let Some(mut found) = find(&adapter.name, &adapter.traces(), home, &uid) else {
        return Ok(None);
    };
    for at in 0..found.agents.len() {
        let agent = &found.agents[at];
        if agent.name.is_some()
            && agent.native.is_none()
            && let Some(place) = agent.home()
            && adapter.written(&place.at.under(home))?.alone
        {
            found.runs_alone(at);
        }
    }
    Ok(Some(found))
}

/// Whether service `trace` is a profile's, its name in its path.
fn profiles_own(trace: &Trace) -> bool {
    trace.kind == Kind::Service && trace.path.contains("{agent}")
}

/// `raw`, a harness's name for an agent, as a name Link takes: lowercase
/// letters, digits and dashes, a letter first.
fn link_name(raw: &str) -> String {
    let name: String = raw
        .chars()
        .map(|c| match c.is_ascii_alphanumeric() {
            true => c.to_ascii_lowercase(),
            false => '-',
        })
        .collect();
    let name = name.trim_matches('-');
    match name.starts_with(|c: char| c.is_ascii_lowercase()) {
        true => name.to_string(),
        false => format!("agent-{name}"),
    }
}

/// `name`, or where another agent has it, `name` with `suffix`, then a
/// number: taken from here on.
fn unused(taken: &mut BTreeSet<String>, name: String, suffix: &str) -> String {
    let mut free = name.clone();
    let mut at = 1;
    while !taken.insert(free.clone()) {
        free = match at {
            1 => format!("{name}{suffix}"),
            _ => format!("{name}{suffix}-{at}"),
        };
        at += 1;
    }
    free
}

/// The names of the agents at trace `trace` other than the install's own:
/// each folder whose name fits its path's `{agent}` or `{-agent}`.
fn names_of(trace: &Trace, home: &Path, uid: &str) -> Vec<String> {
    const MARK: &str = "\u{1}";
    let marked = trace.of(home, uid, Some(MARK));
    let (Some(parent), Some(pattern)) =
        (marked.parent(), marked.file_name().and_then(|n| n.to_str()))
    else {
        return Vec::new();
    };
    let Some((before, after)) = pattern.split_once(MARK) else {
        return Vec::new();
    };
    let Ok(entries) = std::fs::read_dir(parent) else {
        return Vec::new();
    };
    let mut names: Vec<String> = entries
        .flatten()
        .filter(|e| e.path().is_dir())
        .filter(|e| {
            let ran = trace.ran.as_deref();
            ran.is_none_or(|ran| e.path().join(ran).exists())
        })
        .filter_map(|e| {
            let name = e.file_name().into_string().ok()?;
            let name = name.strip_prefix(before)?.strip_suffix(after)?;
            // `main` is the home's own agent; a profile so named is another.
            let own = trace.kind == Kind::Agent && name == OWN;
            (!name.is_empty() && !own).then(|| name.to_string())
        })
        .collect();
    names.sort();
    names
}
