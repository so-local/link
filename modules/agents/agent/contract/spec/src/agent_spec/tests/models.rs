//! Intelligence recommendations stay separate from exact choices and thinking.

use super::*;
use link_model_contract::policy::Level;

/// A level is the models that reach its score floor, on the
/// service the owner chose, and chooses no service or maker.
#[test]
fn levels_resolve_per_service_without_choosing_one() {
    for (level, anthropic) in [
        ("min", "claude-haiku-5-5"),
        ("low", "claude-haiku-5-5"),
        ("medium", "claude-sonnet-5-6"),
        ("high", "claude-sonnet-5-6"),
        ("max", "claude-opus-5-6"),
    ] {
        let own = parse(&format!("[model]\nlevel='{level}'")).unwrap();
        let resolved = resolve(Some(&own), &[], &known("main")).unwrap();
        assert_eq!(
            resolved.model_for("anthropic").default.as_deref(),
            Some(anthropic),
            "{level}"
        );
        assert!(resolved.spec.model.as_ref().unwrap().service.is_none());
        assert!(resolved.spec.model.as_ref().unwrap().maker.is_none());
    }
}

#[test]
fn exact_choices_and_custom_aliases_survive_a_recommendation() {
    let own = parse("[model]\nlevel='high'\ndefault='openai/gpt-6-luna'\nthinking='low'\n[model.aliases]\nmedium='gpt-6-luna'").unwrap();
    let resolved = resolve(Some(&own), &[], &known("main")).unwrap();
    let model = resolved.model_for("openai");
    assert_eq!(model.level, Some(Level::High));
    assert_eq!(model.default.as_deref(), Some("gpt-6-luna"));
    assert_eq!(model.thinking, Some(Thinking::Low));
    assert_eq!(resolved.spec.model_named("medium"), "gpt-6-luna");
}

#[test]
fn a_custom_default_keeps_its_declared_model_and_service() {
    let spec = parse(
        "[model]\nservice='openrouter'\ndefault='favorite'\n\
         [model.aliases]\nfavorite='openai/gpt-6-luna'\n",
    )
    .unwrap();
    assert_eq!(
        spec.model_for("openrouter").default.as_deref(),
        Some("openai/gpt-6-luna")
    );
    assert_eq!(
        spec.model_on("favorite", "openrouter").unwrap(),
        "openai/gpt-6-luna"
    );
    for text in [
        "[model]\ndefault='favorite'\n",
        "[model]\ndefault='favorite'\n[model.aliases]\nfavorite='another-alias'\n",
        "[model]\ndefault='favorite'\n[model.aliases]\nfavorite='google/gemini-3.5-flash-lite'\n",
    ] {
        assert!(parse(text).is_err(), "{text}");
    }
}

#[test]
fn invalid_levels_and_service_maker_inputs_are_refused() {
    for text in [
        "[model]\nlevel='highest'",
        "[model]\nlevel=2",
        "[model]\nservice='OpenAI'",
        "[model]\nservice=''",
        "[model]\nmaker='https://example.com'",
        "[model]\nservice='anthropic'\nmaker='openai'",
    ] {
        assert!(parse(text).is_err(), "{text}");
    }
}

#[test]
fn a_maker_is_named_by_key_or_name_in_any_case() {
    for text in [
        "[model]\nmaker='Google'",
        "[model]\nmaker='Mistral AI'",
        "[model]\nservice='openai'\nmaker='OpenAI'",
    ] {
        assert!(parse(text).is_ok(), "{text}");
    }
}

#[test]
fn runtime_levels_keep_the_service_and_missing_levels_stay_missing() {
    let mut spec = parse("").unwrap();
    for (input, service, expected) in [
        ("local/stand-in-b", "local", "stand-in-b"),
        (
            "anthropic/claude-sonnet-5-6",
            "anthropic",
            "claude-sonnet-5-6",
        ),
        (
            "openrouter/deepseek/deepseek-v4",
            "openrouter",
            "deepseek/deepseek-v4",
        ),
        ("b", "local", "b"),
    ] {
        assert_eq!(spec.model_on(input, service).unwrap(), expected);
    }
    spec.model.get_or_insert_with(Default::default).aliases =
        [("medium".to_string(), "amazon/ergo-1.0".to_string())].into();
    assert_eq!(
        spec.model_on("medium", "openrouter").unwrap(),
        "amazon/ergo-1.0"
    );
    let missing = spec.model_on("high", "openrouter").unwrap_err().to_string();
    assert!(
        missing.contains("no high-level recommendation"),
        "{missing}"
    );
    assert_eq!(
        spec.model_on("openrouter/openai/gpt-6-luna", "openrouter")
            .unwrap(),
        "openai/gpt-6-luna"
    );
    assert_eq!(
        spec.model_on("openai/gpt-6-luna", "openrouter").unwrap(),
        "openai/gpt-6-luna"
    );
    assert_eq!(
        spec.model_on("local/qwen3:8b", "ollama").unwrap(),
        "qwen3:8b"
    );
    assert!(spec.model_on("openai/gpt-6-luna", "anthropic").is_err());
    assert!(spec.model_on("local/qwen3:8b", "openrouter").is_err());
}

/// A role in a provider's table that names another provider's model is
/// refused, naming the provider's own role, never silently left out.
#[test]
fn a_role_in_another_providers_table_is_refused() {
    let why = format!(
        "{:#}",
        parse("[model.openai]\ndefault = \"default\"\n").unwrap_err()
    );
    assert!(
        why.contains("[model.openai]") && why.contains("(openai)"),
        "{why}"
    );
    let why = format!(
        "{:#}",
        parse("[model.local]\ndefault = \"coding\"\n").unwrap_err()
    );
    assert!(why.contains("as local names it"), "{why}");
    assert!(parse("[model.openai]\ndefault = \"openai\"\n").is_ok());
    assert!(parse("[model.openai]\ndefault = \"gpt-6-luna\"\n").is_ok());
}

/// A retired model a specification names is read as its successor while
/// its group lasts, and the file isn't rewritten.
#[test]
fn a_retired_model_reads_as_its_successor() {
    let (old, now) = link_model_contract::retired()
        .iter()
        .find(|(old, _)| old.starts_with("claude-"))
        .unwrap();
    let text = format!("[model]\ndefault = \"anthropic/{old}\"\nallow = [\"anthropic/{old}\"]\n");
    let own = parse(&text).unwrap();
    let model = own.model.unwrap();
    assert_eq!(model.default, Some(format!("anthropic/{now}")));
    assert_eq!(model.allow, Some(vec![format!("anthropic/{now}")]));
    // In a maker's table, as that maker names it, too.
    let own = parse(&format!("[model.anthropic]\ndefault = \"{old}\"\n")).unwrap();
    assert_eq!(
        own.model.unwrap().anthropic.unwrap().default.as_ref(),
        Some(now)
    );
}

/// A router names models its own way, so a retired model in a router's
/// table is refused at once, naming its successor, never followed to an
/// ID the router doesn't know.
#[test]
fn a_retired_model_in_a_routers_table_is_refused() {
    let (old, now) = link_model_contract::retired()
        .iter()
        .find(|(old, _)| old.starts_with("claude-"))
        .unwrap();
    let text = format!("[model.openrouter]\ndefault = \"anthropic/{old}\"\n");
    let why = format!("{:#}", parse(&text).unwrap_err());
    assert!(
        why.contains(now.as_str()) && why.contains("openrouter"),
        "{why}"
    );
}
