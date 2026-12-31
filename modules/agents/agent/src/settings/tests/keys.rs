//! Hosted models' providers and keys: from a key's prefix, a model's
//! name, the provider's own variable or the saved one.

use super::*;

#[test]
fn a_hosted_models_key_comes_from_its_providers_variable_or_the_saved_one() {
    let local = Model {
        actions_url: None,
        names_requests: false,
        account_url: None,
        secret: None,
        provider: "ollama".into(),
        api_key: link_secretive::Secret::default(),
        name: Some("qwen3:8b".into()),
        base_url: Some("http://127.0.0.1:11434".into()),
    };
    let anthropic = Model {
        actions_url: None,
        names_requests: false,
        account_url: None,
        secret: None,
        provider: "anthropic".into(),
        api_key: "sk-ant-saved".to_string().into(),
        name: Some("claude-haiku-5-5".into()),
        base_url: None,
    };
    let env = |var: &str| (var == "ANTHROPIC_API_KEY").then(|| "sk-ant-env".to_string());
    let none = |_: &str| None;
    // From a local model, the variable of the provider it's sent to.
    assert_eq!(
        key_for_provider_in("anthropic", Some(&local), env),
        Some("sk-ant-env".to_string().into())
    );
    // The variable over the saved key.
    assert_eq!(
        key_for_provider_in("anthropic", Some(&anthropic), env),
        Some("sk-ant-env".to_string().into())
    );
    // Another of the same provider: the saved key, without a variable.
    assert_eq!(
        key_for_provider_in("anthropic", Some(&anthropic), none),
        Some("sk-ant-saved".to_string().into())
    );
    // Another provider's: never the saved key, nor another's variable.
    assert_eq!(key_for_provider_in("openai", Some(&anthropic), none), None);
    assert_eq!(key_for_provider_in("openai", Some(&anthropic), env), None);
    assert_eq!(key_for_provider_in("openrouter", None, env), None);
}

/// With only OpenRouter's variable set, a model of OpenAI's or Anthropic's
/// has no key, so it's asked for rather than sent through OpenRouter; a
/// saved OpenRouter key serves no other provider either.
#[test]
fn only_openrouters_key_never_serves_another_providers_model() {
    let only_openrouter =
        |var: &str| (var == "OPENROUTER_API_KEY").then(|| "sk-or-env".to_string());
    let openrouter = Model {
        actions_url: None,
        names_requests: false,
        account_url: None,
        secret: None,
        provider: "openrouter".into(),
        api_key: "sk-or-saved".to_string().into(),
        name: Some("openai/gpt-6.2-sol".into()),
        base_url: None,
    };
    for provider in ["openai", "anthropic"] {
        assert_eq!(key_for_provider_in(provider, None, only_openrouter), None);
        assert_eq!(
            key_for_provider_in(provider, Some(&openrouter), only_openrouter),
            None,
            "{provider} took an OpenRouter key"
        );
    }
    assert_eq!(
        key_for_provider_in("openrouter", None, only_openrouter),
        Some("sk-or-env".to_string().into())
    );
}

#[test]
fn providers_come_from_the_key() {
    assert_eq!(provider_of("sk-ant-api03-x"), Some("anthropic"));
    assert_eq!(provider_of("sk-or-v1-x"), Some("openrouter"));
    assert_eq!(provider_of("sk-proj-x"), Some("openai"));
    assert_eq!(provider_of("AIza..."), None);
}

#[test]
fn keys_come_from_the_providers_own_variables() {
    let vars = |set: &'static [(&'static str, &'static str)]| {
        move |var: &str| {
            set.iter()
                .find(|(v, _)| *v == var)
                .map(|(_, k)| k.to_string())
        }
    };
    let anthropic = Model {
        provider: "anthropic".into(),
        ..Model::default()
    };
    let local = Model {
        provider: "ollama".into(),
        ..Model::default()
    };
    let keys = |set| {
        keys_in(vars(set))
            .into_iter()
            .map(|k| k.var)
            .collect::<Vec<_>>()
    };
    // Nothing set: none.
    assert!(keys(&[]).is_empty());
    // An empty one is none too.
    assert!(keys(&[("OPENAI_API_KEY", " ")]).is_empty());
    // One set: that one, whichever provider.
    assert_eq!(keys(&[("OPENAI_API_KEY", "sk-1")]), ["OPENAI_API_KEY"]);
    // Several set, and no model: never refused, since a person with two
    // keys chooses between them when the start asks.
    let both = &[
        ("ANTHROPIC_API_KEY", "sk-ant-1"),
        ("OPENAI_API_KEY", "sk-1"),
    ];
    assert_eq!(keys(both), ["ANTHROPIC_API_KEY", "OPENAI_API_KEY"]);
    // A hosted model takes its own provider's, not another's.
    assert_eq!(
        key_in(&anthropic, vars(both)),
        Some("sk-ant-1".to_string().into())
    );
    assert_eq!(
        key_in(&anthropic, vars(&[("OPENAI_API_KEY", "sk-1")])),
        None
    );
    // A model on this computer takes none.
    assert_eq!(key_in(&local, vars(both)), None);
}
