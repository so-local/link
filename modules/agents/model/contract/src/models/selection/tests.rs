use super::{Provider, Route};

#[test]
fn provider_ids_are_exact_and_not_limited_to_shipped_facts() {
    assert!(
        super::name("claude-haiku-5.5")
            .unwrap_err()
            .contains("claude-haiku-5-5")
    );
    assert!(super::name("anthropic/claude-haiku-5.5").is_ok());
    assert!(super::offered("future-model", &["future-model".into()]).is_ok());
    assert!(super::offered("future-model-typo", &["future-model".into()]).is_err());
    assert!(super::name("../secret").is_err());
}

#[test]
fn a_selected_service_accepts_native_ids_without_inferring_a_global_route() {
    let native = "deepseek/deepseek-v4";
    assert!(Route::parse(native).is_err());
    let selected = Route::on_provider(native, "openrouter").unwrap();
    assert_eq!(selected.provider, Provider::OpenRouter);
    assert_eq!(selected.id, native);
    assert_eq!(
        Route::on_provider("openai/gpt-6-luna", "openrouter")
            .unwrap()
            .to_string(),
        "openrouter/openai/gpt-6-luna"
    );
    assert_eq!(
        Route::on_provider("local/qwen3:8b", "ollama").unwrap().id,
        "qwen3:8b"
    );
    assert!(Route::on_provider("local/qwen3:8b", "openrouter").is_err());
    assert!(Route::on_provider("anthropic/claude-sonnet-5-6", "openai").is_err());
    assert!(Route::on_provider("../secret", "openai").is_err());
}

fn route(input: &str) -> (Provider, String, String) {
    let r = Route::parse_with(input, example).unwrap();
    (r.provider, r.id.clone(), r.to_string())
}

fn refused(input: &str) -> String {
    Route::parse_with(input, example).unwrap_err()
}

/// A router a module adds, as a fixture declares it under the name only
/// a module provides.
fn example(name: &str) -> Option<(&'static str, &'static super::Declared)> {
    static EXAMPLE: std::sync::LazyLock<super::Declared> =
        std::sync::LazyLock::new(|| super::Declared {
            title: "Example Models".into(),
            base_url: "https://models.gw.example/v1".into(),
            speaks: "openai".into(),
            key_prefix: "ex_key_".into(),
            account_url: None,
        });
    (name == "link").then(|| ("link", &*EXAMPLE))
}

const EXAMPLE: Provider = Provider::Declared {
    name: "link",
    title: "Example Models",
};

/// Every way an ID can say who serves it: a maker's own API, a router
/// serving a maker's model or one of its own, a router a module adds,
/// and this machine.
#[test]
fn each_id_goes_to_the_provider_it_names() {
    for (input, provider, id) in [
        (
            "anthropic/claude-sonnet-5-6",
            Provider::Anthropic,
            "claude-sonnet-5-6",
        ),
        ("openai/gpt-6-luna", Provider::OpenAi, "gpt-6-luna"),
        ("openai/gpt-6.2-sol", Provider::OpenAi, "gpt-6.2-sol"),
        (
            "openrouter/anthropic/claude-haiku-5.5",
            Provider::OpenRouter,
            "anthropic/claude-haiku-5.5",
        ),
        (
            "openrouter/deepseek/deepseek-v4",
            Provider::OpenRouter,
            "deepseek/deepseek-v4",
        ),
        ("openrouter/auto", Provider::OpenRouter, "openrouter/auto"),
        ("link/auto", EXAMPLE, "auto"),
        (
            "link/anthropic/claude-haiku-5-5",
            EXAMPLE,
            "anthropic/claude-haiku-5-5",
        ),
        ("local/qwen3:8b", Provider::Local, "qwen3:8b"),
        (
            "local/hf.co/org/model:q4",
            Provider::Local,
            "hf.co/org/model:q4",
        ),
    ] {
        assert_eq!(route(input), (provider, id.into(), input.into()), "{input}");
    }
}

/// A router a module adds is said by its name; with no installed module
/// adding it, an ID naming it is refused, never sent to OpenRouter.
#[test]
fn a_provided_router_goes_to_its_module_or_is_refused() {
    assert_eq!(EXAMPLE.title(), "Example Models");
    assert_eq!(
        Route::parse_with("link/auto", |_| None).unwrap_err(),
        "no installed module provides link models"
    );
}

/// A name with no maker is refused, naming its maker's spelling where
/// its own name says it: nothing is looked for here or sent anywhere
/// it doesn't say.
#[test]
fn a_bare_name_is_refused_naming_its_maker() {
    for (input, says) in [
        ("claude-sonnet-5-6", "say anthropic/claude-sonnet-5-6"),
        ("gpt-6.2-sol", "say openai/gpt-6.2-sol"),
        ("o4-mini", "say openai/o4-mini"),
        ("qwen3:8b", "say local/qwen3:8b"),
    ] {
        let why = refused(input);
        assert!(why.contains(says), "{input}: {why}");
    }
    assert!(Route::parse("").is_err());
}

/// A role's name is the ID Link's roles file gives it.
#[test]
fn a_role_is_the_model_it_names() {
    let coding = super::super::roles::role("coding").unwrap();
    assert_eq!(Route::parse("coding").unwrap().to_string(), coding);
}

/// A maker Link can't reach directly is refused, naming the routers that
/// serve it: nothing falls back to OpenRouter.
#[test]
fn an_unreached_maker_names_its_routers() {
    let why = refused("deepseek/deepseek-v4");
    assert!(why.contains("openrouter/deepseek/deepseek-v4"), "{why}");
    assert!(why.contains("link/deepseek/deepseek-v4"), "{why}");
}

/// A maker's or router's name in other letters, or a letter or two off,
/// is refused naming the right spelling: never taken as another maker's.
#[test]
fn a_misspelled_part_is_refused_with_its_spelling() {
    for (input, says) in [
        (
            "Anthropic/claude-haiku-5-5",
            "say anthropic/claude-haiku-5-5",
        ),
        (
            "ANTHROPIC/claude-haiku-5-5",
            "say anthropic/claude-haiku-5-5",
        ),
        ("OpenAI/gpt-6-luna", "say openai/gpt-6-luna"),
        ("OpenRouter/auto", "say openrouter/auto"),
        ("Local/qwen3:8b", "say local/qwen3:8b"),
        ("Link/auto", "say link/auto"),
        (
            "openrouter/DeepSeek/deepseek-v4",
            "say openrouter/deepseek/deepseek-v4",
        ),
        (
            "anthropc/claude-haiku-5-5",
            "did you mean anthropic/claude-haiku-5-5",
        ),
        ("opneai/gpt-6-luna", "did you mean openai/gpt-6-luna"),
        ("openroutr/auto", "did you mean openrouter/auto"),
    ] {
        let why = refused(input);
        assert!(why.contains(says), "{input}: {why}");
    }
}

#[test]
fn a_maker_never_takes_a_routers_name() {
    assert!(refused("anthropic/claude-haiku-5.5").contains("claude-haiku-5-5"));
    assert!(refused("openai/openai/gpt-6-luna").contains("openrouter/openai/gpt-6-luna"));
    assert!(Route::parse("local/").is_err());
    assert!(Route::parse("local/../secret").is_err());
    assert!(Route::parse("../secret").is_err());
}

/// Whatever its letters, no ID reaches OpenRouter unless its first part
/// is `openrouter`, exactly.
#[test]
fn no_id_reaches_openrouter_unnamed() {
    fn casings(word: &str) -> Vec<String> {
        let letters: Vec<char> = word.chars().collect();
        (0..1u32 << letters.len())
            .map(|mask| {
                letters
                    .iter()
                    .enumerate()
                    .map(|(i, c)| match mask >> i & 1 {
                        1 => c.to_ascii_uppercase(),
                        _ => *c,
                    })
                    .collect()
            })
            .collect()
    }
    for first in casings("anthropic")
        .into_iter()
        .chain(casings("openai"))
        .chain(["deepseek".into(), "x".into()])
    {
        for model in ["claude-sonnet-5-6", "gpt-6-luna", "x", "deepseek/x"] {
            let input = format!("{first}/{model}");
            if let Ok(route) = Route::parse_with(&input, example) {
                assert_ne!(route.provider, Provider::OpenRouter, "{input}");
            }
        }
    }
    for bare in ["claude-x", "gpt-x", "qwen3:8b", "deepseek-v4"] {
        assert!(Route::parse_with(bare, example).is_err(), "{bare}");
    }
}

#[test]
fn a_saved_model_reads_back_as_its_route() {
    assert_eq!(
        Route::of_saved("ollama", "qwen3:8b").unwrap().to_string(),
        "local/qwen3:8b"
    );
    assert_eq!(
        Route::of_saved("openrouter", "anthropic/claude-haiku-5.5")
            .unwrap()
            .to_string(),
        "openrouter/anthropic/claude-haiku-5.5"
    );
    assert_eq!(Route::of_saved("elsewhere", "x"), None);
    let saved = Route::parse("openai/gpt-6-luna").unwrap();
    assert!(saved.may_be("openai") && !saved.may_be("openrouter"));
    assert!(Route::parse("local/qwen3:8b").unwrap().may_be("ollama"));
}

#[test]
fn letters_apart() {
    assert_eq!(super::distance("anthropic", "anthropic"), 0);
    assert_eq!(super::distance("anthropc", "anthropic"), 1);
    assert_eq!(super::distance("opneai", "openai"), 2);
    assert!(super::distance("deepseek", "openai") > super::MISSPELLED);
}
