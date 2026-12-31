//! Retired model values, a migration channel: a model ID a specification,
//! setting, team or flag holds (a string whose type declares
//! `x-link-ref = "model"`) is read as its successor while its group of
//! [`RETIRED`] lasts, with a notice, and refused by name from its
//! `until` on. Every read follows it once this program says so
//! ([`follow_in_reads`]); the file is never rewritten.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Mutex, PoisonError};

use link_files::schema::references::{Follow, Reference};
use link_version::Version;
use serde::Deserialize;

/// The models Link's file no longer describes, in groups retired
/// together, each model by its [`super::plain`] name with the current
/// model of its line, as Link's file names it.
pub const RETIRED: &str = include_str!("retired.toml");

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    #[allow(
        dead_code,
        reason = "the file's schema, read so a typo in it is refused"
    )]
    schema: u32,
    retired: Vec<Group>,
}

/// Models retired together: read as their successors from `since`,
/// refused by name from `until`.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Group {
    pub since: Version,
    pub until: Version,
    pub models: BTreeMap<String, String>,
}

/// A retired model, as a saved ID names it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Retired {
    /// Its plain name.
    pub model: String,
    /// The plain name of the model that replaces it.
    pub now: String,
    pub since: Version,
    pub until: Version,
}

/// [`RETIRED`], parsed once.
pub fn groups() -> &'static [Group] {
    static GROUPS: std::sync::LazyLock<Vec<Group>> = std::sync::LazyLock::new(|| {
        toml::from_str::<File>(RETIRED)
            .expect("retired.toml is checked by its test")
            .retired
    });
    &GROUPS
}

/// Each retired model's plain name, and the model that replaces it.
pub fn retired() -> &'static BTreeMap<String, String> {
    static RETIRED_MODELS: std::sync::LazyLock<BTreeMap<String, String>> =
        std::sync::LazyLock::new(|| {
            groups()
                .iter()
                .flat_map(|group| group.models.clone())
                .collect()
        });
    &RETIRED_MODELS
}

/// The retirement of the model `id` names, by its plain name, under any
/// router's name for it.
pub fn of(id: &str) -> Option<Retired> {
    let model = super::plain(id);
    groups().iter().find_map(|group| {
        group.models.get(&model).map(|now| Retired {
            model: model.clone(),
            now: now.clone(),
            since: group.since.clone(),
            until: group.until.clone(),
        })
    })
}

/// The ID `id` is at release `release`: itself when it names no retired
/// model, its successor while its group lasts and it's sent to its maker
/// (`anthropic/claude-opus-4-8`, or a maker's table's
/// `claude-opus-4-8`), and refused by name otherwise. `table` is the
/// provider's table of `[model]` it stands in, if any: a router's names
/// models its own way, so a retired model there is refused at once.
pub fn follow_at(id: &str, release: &Version, table: Option<&str>) -> anyhow::Result<String> {
    let Some(retired) = of(id) else {
        return Ok(id.to_string());
    };
    let Retired {
        model, now, until, ..
    } = &retired;
    anyhow::ensure!(
        release < until,
        "{id} names {model}, retired since {}: name {now}'s ID instead",
        retired.since
    );
    if let Some(router) = table.filter(|table| is_router(table)) {
        anyhow::bail!(
            "{id} names {model}, retired since {}: name {now} as {router} names it",
            retired.since
        );
    }
    let (prefix, _) = id.rsplit_once('/').unwrap_or(("", id));
    let maker = match prefix {
        "" => true,
        prefix => super::selection::Route::parse(&format!("{prefix}/{now}")).is_ok_and(|route| {
            !route.id.contains('/') && route.provider != super::selection::Provider::Local
        }),
    };
    anyhow::ensure!(
        maker,
        "{id} names {model}, retired since {}: name {now} as {prefix} names it",
        retired.since
    );
    Ok(match prefix {
        "" => now.clone(),
        prefix => format!("{prefix}/{now}"),
    })
}

/// Whether a provider's table of `[model]` is a router's: OpenRouter's,
/// or one an installed module adds.
fn is_router(table: &str) -> bool {
    table == super::selection::Provider::OpenRouter.id() || super::providers::is_provided(table)
}

/// [`follow_at`] this release, outside any provider's table, saying so
/// when a name changed.
pub fn follow(id: &str) -> anyhow::Result<String> {
    follow_in(id, None)
}

/// [`follow`], for an ID standing in provider's table `table`.
fn follow_in(id: &str, table: Option<&str>) -> anyhow::Result<String> {
    let now = follow_at(id, &link_version::version(), table)?;
    if now != id && first_time(id) {
        use link_format::{Note, aside, sentence};
        aside(Note(sentence!(
            "{} is retired: read as {}.",
            id.to_string(),
            now.clone()
        )));
    }
    Ok(now)
}

/// Whether `id`'s retirement is still to be said: a command reads one
/// name several times and says it once.
fn first_time(id: &str) -> bool {
    static SAID: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());
    SAID.lock()
        .unwrap_or_else(PoisonError::into_inner)
        .insert(id.to_string())
}

/// What retirement says of a model's name, told the table it stands in.
struct Retiring;

impl Follow for Retiring {
    fn follow(&self, _: Reference, name: &str) -> anyhow::Result<String> {
        follow(name)
    }

    fn follow_within(&self, _: Reference, name: &str, within: &[String]) -> anyhow::Result<String> {
        follow_in(name, within.last().map(String::as_str))
    }
}

/// Says that this program's reads follow retired models: once, before a
/// specification, setting or team naming a model is read.
pub fn follow_in_reads() {
    link_files::schema::references::set_models(&Retiring);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release(text: &str) -> Version {
        text.parse().unwrap()
    }

    /// The file parses, each successor is current, and none is retired.
    #[test]
    fn every_retired_model_names_a_current_successor() {
        assert!(!groups().is_empty());
        for group in groups() {
            assert!(group.since < group.until, "{group:?}");
            for (old, now) in &group.models {
                assert_eq!(super::super::plain(old), *old, "{old} is a plain name");
                assert!(of(now).is_none(), "{now} is retired");
                assert!(
                    super::super::link().find(now).is_some(),
                    "{now} is undescribed"
                );
            }
        }
    }

    /// Sent to its maker, a retired model is its successor while its group
    /// lasts, and refused by name from its `until`; through a router, it's
    /// refused at once, naming its successor.
    #[test]
    fn a_retired_model_follows_until_its_release_then_is_refused() {
        let group = &groups()[0];
        let (old, now) = group
            .models
            .iter()
            .find(|(old, _)| old.starts_with("claude-"))
            .unwrap();
        let lasting = &group.since;
        assert_eq!(
            follow_at(&format!("anthropic/{old}"), lasting, None).unwrap(),
            format!("anthropic/{now}")
        );
        assert_eq!(follow_at(old, lasting, Some("anthropic")).unwrap(), *now);
        let refused = follow_at(&format!("anthropic/{old}"), &group.until, None).unwrap_err();
        assert!(refused.to_string().contains(now.as_str()), "{refused}");
        let routed = follow_at(&format!("openrouter/anthropic/{old}"), lasting, None).unwrap_err();
        assert!(routed.to_string().contains(now.as_str()), "{routed}");
        // A current model is as written.
        assert_eq!(
            follow_at("anthropic/claude-haiku-5-5", &release("9.0.0"), None).unwrap(),
            "anthropic/claude-haiku-5-5"
        );
    }

    /// In a router's table, a retired model is refused at once, naming
    /// its successor and the router: the router spells models its own
    /// way, so the maker's successor ID would be one it doesn't know.
    #[test]
    fn a_retired_model_in_a_routers_table_is_refused_at_once() {
        let group = &groups()[0];
        let (old, now) = group
            .models
            .iter()
            .find(|(old, _)| old.starts_with("claude-"))
            .unwrap();
        let routed = follow_at(
            &format!("anthropic/{old}"),
            &group.since,
            Some("openrouter"),
        )
        .unwrap_err()
        .to_string();
        assert!(
            routed.contains(now.as_str()) && routed.contains("openrouter"),
            "{routed}"
        );
        // A current model is as the router names it.
        let current = super::super::roles::role("openrouter")
            .and_then(|id| id.strip_prefix("openrouter/"))
            .unwrap();
        assert_eq!(
            follow_at(current, &group.since, Some("openrouter")).unwrap(),
            current
        );
    }
}
