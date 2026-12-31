//! Explicit model choices, by role ([`ROLES`]): a specification or an
//! example names a role, so a new model is one line in the roles file.
//! Service and level recommendations are resolved separately.

use std::collections::BTreeMap;

use serde::Deserialize;

/// Link's roles file, `models.toml`, beside its facts.
pub const ROLES: &str = include_str!("models.toml");

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    #[allow(
        dead_code,
        reason = "the file's schema, read so a typo in it is refused"
    )]
    schema: u32,
    role: BTreeMap<String, String>,
}

/// Each role and the model ID it names, parsed once.
pub fn roles() -> &'static BTreeMap<String, String> {
    static ROLE_MODELS: std::sync::LazyLock<BTreeMap<String, String>> =
        std::sync::LazyLock::new(|| {
            toml::from_str::<File>(ROLES)
                .expect("models.toml is checked by its test")
                .role
        });
    &ROLE_MODELS
}

/// The model ID role `name` names, when it's a role.
pub fn role(name: &str) -> Option<&'static str> {
    roles().get(name).map(String::as_str)
}

/// The pinned role associated with `provider`: its own role, else the
/// `default` role where that provider serves it. The result is the
/// provider's native ID and never selects an agent's model service.
pub fn for_provider(provider: &str) -> Option<String> {
    let route = |name: &str| super::selection::Route::parse(role(name)?).ok();
    route(provider)
        .or_else(|| route(DEFAULT))
        .filter(|route| route.may_be(provider))
        .map(|route| route.id)
}

/// Why role `name` may not stand in `provider`'s table of `[model]`: the
/// model it names is another provider's, so it would be left out. Names
/// the roles that provider serves. None for a role it serves, or a name
/// that's no role (the provider's own name for a model).
pub fn misplaced(provider: &str, name: &str) -> Option<String> {
    let id = role(name)?;
    let serves =
        |id: &str| super::selection::Route::parse(id).is_ok_and(|route| route.may_be(provider));
    if serves(id) {
        return None;
    }
    let own: Vec<&str> = roles()
        .iter()
        .filter(|(_, id)| serves(id))
        .map(|(name, _)| name.as_str())
        .collect();
    let instead = match own.as_slice() {
        [] => format!("name a model as {provider} names it"),
        own => format!("name its role ({})", own.join(", ")),
    };
    Some(format!(
        "role {name} names {id}, not one of {provider}'s: {instead}"
    ))
}

/// The role Link chooses by when nothing says otherwise.
pub const DEFAULT: &str = "default";

#[cfg(test)]
mod tests {
    use super::*;

    /// Every role names a current model Link's facts describe, by an ID
    /// that says who serves it, and none is a retired one.
    #[test]
    fn every_role_names_a_current_described_model() {
        assert!(roles().contains_key(DEFAULT));
        for (role, id) in roles() {
            let route = super::super::selection::Route::parse(id)
                .unwrap_or_else(|why| panic!("{role} = {id}: {why}"));
            assert_eq!(route.to_string(), *id, "{role}");
            assert!(
                super::super::link().find(id).is_some(),
                "{role} = {id} is undescribed"
            );
            assert!(
                super::super::retiring::of(id).is_none(),
                "{role} = {id} is retired"
            );
            assert!(!role.contains('/'), "{role}: a role is one word");
        }
    }

    /// A key's model follows the roles: its provider's own role, else the
    /// default where it goes there, else none.
    #[test]
    fn a_providers_model_is_its_role() {
        let id = |role: &str| {
            super::super::selection::Route::parse(super::role(role).unwrap())
                .unwrap()
                .id
        };
        assert_eq!(for_provider("anthropic"), Some(id(DEFAULT)));
        assert_eq!(for_provider("openai"), Some(id("openai")));
        assert_eq!(for_provider("openrouter"), Some(id("openrouter")));
        assert_eq!(for_provider("local"), None);
    }

    /// A role names the provider's own roles where it stands in another's
    /// table.
    #[test]
    fn a_role_in_another_providers_table_is_misplaced() {
        assert!(misplaced("anthropic", DEFAULT).is_none());
        assert!(misplaced("openai", "gpt-6-luna").is_none());
        let why = misplaced("openai", DEFAULT).unwrap();
        assert!(why.contains("(openai)"), "{why}");
        let why = misplaced("ollama", "coding").unwrap();
        assert!(why.contains("as ollama names it"), "{why}");
    }
}
