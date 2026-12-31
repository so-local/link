use super::*;

/// What [`Lines`] refuses in `text`, line by line, as the reasons.
fn linted(text: &str) -> Vec<String> {
    let mut lines = Lines::default();
    text.lines()
        .flat_map(|line| lines.refused(line))
        .map(|refusal| refusal.why)
        .collect()
}

#[test]
fn a_line_names_its_ids_whole() {
    assert_eq!(
        ids(
            "--model.default anthropic/claude-haiku-5-5 or `openrouter/anthropic/claude-haiku-5.5`"
        ),
        [
            "anthropic/claude-haiku-5-5",
            "openrouter/anthropic/claude-haiku-5.5"
        ]
    );
    assert_eq!(
        ids("default = \"claude-sonnet-5-6\""),
        ["claude-sonnet-5-6"]
    );
    assert!(ids("a gpt is a model; claude- alone isn't").is_empty());
    assert!(ids("my-claude-notes").is_empty());
}

/// A retired model is refused wherever it is; a misspelling only where
/// it's sent to its maker, never in a router's own spelling.
#[test]
fn retired_and_misspelled_ids_are_refused() {
    let (old, now) = super::super::retired().iter().next().unwrap();
    let why = refused(&format!("anthropic/{old}")).unwrap();
    assert!(why.contains(now.as_str()), "{why}");
    assert!(refused(&format!("openrouter/anthropic/{old}")).is_some());
    assert!(
        refused("anthropic/claude-haiku-5.5")
            .unwrap()
            .contains("claude-haiku-5-5")
    );
    assert!(refused("claude-haiku-5.5").is_some());
    assert!(refused("openrouter/anthropic/claude-haiku-5.5").is_none());
    assert!(refused("anthropic/claude-haiku-5-5").is_none());
    // A model newer than Link's facts is no misspelling.
    assert!(refused("anthropic/claude-haiku-6").is_none());
}

/// A router's spelling is decided by the ID's own first part, the
/// router's table it stands in, or the router's key or flag it's set
/// by, never by a line merely naming the router.
#[test]
fn a_routers_spelling_is_known_by_its_prefix_table_or_key() {
    assert!(linted("[model.openrouter]\ndefault = \"anthropic/claude-haiku-5.5\"").is_empty());
    assert!(linted("roles = { openrouter = \"anthropic/claude-haiku-5.5\" }").is_empty());
    assert!(linted("{'openrouter': 'anthropic/claude-haiku-5.5'}").is_empty());
    assert!(linted("--model.openrouter.default anthropic/claude-haiku-5.5").is_empty());
    assert_eq!(
        linted("OpenRouter is a router; anthropic/claude-haiku-5.5 is no ID").len(),
        1
    );
    // A table after a router's is its own again.
    assert_eq!(
        linted("[model.openrouter]\n[model.anthropic]\ndefault = \"claude-haiku-5.5\"").len(),
        1
    );
}

#[test]
fn catalogue_router_ids_keep_their_native_spelling_and_retirement_checks() {
    let native = "anthropic/claude-haiku-5-5".replace("5-5", "5.5");
    for line in [
        format!("routed = {native:?}"),
        format!("listed = {{ source = \"https://openrouter.ai/api/v1/models ({native})\" }}"),
        format!(
            "score = {{ source = \"https://openrouter.ai/api/v1/models ({native}) benchmarks.artificial_analysis.intelligence_index\" }}"
        ),
    ] {
        assert!(linted(&line).is_empty(), "{line}: {:?}", linted(&line));
    }
    for line in [
        format!("[model.anthropic]\ndefault = {native:?}"),
        format!("source = \"https://other.example/models ({native})\""),
        format!("note = \"https://openrouter.ai/api/v1/models ({native})\""),
    ] {
        assert!(!linted(&line).is_empty(), "{line}");
    }
    let (old, _) = super::super::retired().iter().next().unwrap();
    for line in [
        format!("routed = \"anthropic/{old}\""),
        format!(
            "listed = {{ source = \"https://openrouter.ai/api/v1/models (anthropic/{old})\" }}"
        ),
    ] {
        assert!(!linted(&line).is_empty(), "{line}");
    }
}

/// A model flag or field is set by an ID that names who serves it, or a
/// role; a bare or makerless one is refused, and a value made at run
/// time is unread.
#[test]
fn a_model_set_names_a_maker_or_a_role() {
    for refused in [
        "lnk agent start --model.default claude-haiku-5-5",
        "lnk agent start --model.default=test-standin --yes",
        "lnk agent start --model.default 'deepseek/deepseek-v4-pro'",
        "lnk agent start --model.fallback_model gpt-6-luna",
        "[model]\ndefault = \"claude-sonnet-5-6\"",
        "[agents.main.model]\nfallback_model = 'gpt-6-luna'",
        "[model]\nallow = [\"anthropic/claude-haiku-5-5\", \"qwen3:8b\"]",
        "[model.aliases]\nhigh = \"claude-opus-5-6\"",
        "[model.openai]\ndefault = \"default\"",
        "--model.anthropic.default claude-haiku-5.5",
        "[model.anthropic]\nallow = [\"anthropic/claude-haiku-5-5\"]",
    ] {
        assert_eq!(linted(refused).len(), 1, "{refused}: {:?}", linted(refused));
    }
    for taken in [
        "lnk agent start --model.default anthropic/claude-haiku-5-5",
        "lnk agent start --model.default local/test-standin --yes",
        "lnk agent start --model.default openrouter/deepseek/deepseek-v4-pro",
        "lnk agent start --model.default default",
        "lnk agent start --model.default \"$TEST_MODEL\" --model.default <model>",
        "lnk agent start --model.thinking low",
        "lnk agent start --model.default link/auto",
        "lnk model serve --model qwen3 --port 9100",
        "opts=\"--model.default --model.fallback --model.local.allow --port\"",
        "Route::of_saved(\"openrouter\", \"anthropic/claude-haiku-5.5\")",
        "[model]\ndefault = \"coding\"\nthinking = \"low\"",
        "[model.anthropic]\ndefault = \"claude-sonnet-5-6\"",
        "[model.openai]\ndefault = \"openai\"",
        "[model.ollama]\ndefault = \"qwen3:8b\"",
        "[model.aliases]\nhigh = \"anthropic/claude-opus-5-6\"",
        "[tool.web]\ndefault = \"claude-sonnet-5-6\"",
        "```toml\n[model]\n```\ndefault = \"x\"",
    ] {
        assert!(linted(taken).is_empty(), "{taken}: {:?}", linted(taken));
    }
}

/// What the lint reads a file's settings by: a line commented out sets
/// nothing, and the table a line opens still holds the next.
#[test]
fn a_comment_sets_nothing() {
    let mut lines = Lines::default();
    assert!(lines.set("# --model.default claude-haiku-5-5").is_empty());
    assert!(lines.set("[model]").is_empty());
    let set = lines.set("default = 'test-standin'");
    assert_eq!(set.len(), 1, "{set:?}");
    assert_eq!(set[0].id, "test-standin");
}

#[test]
fn links_own_choice_names_a_role() {
    assert!(typed("default = \"coding\"").is_none());
    assert!(typed("fallback_model = 'default'").is_none());
    assert!(
        typed("default = \"anthropic/claude-sonnet-5-6\"")
            .unwrap()
            .contains("coding")
    );
    assert!(typed("default = \"claude-sonnet-5-6\"   # why").is_some());
    assert!(typed("transcribe = \"gpt-4o-mini-transcribe\"").is_none());
    assert!(typed("thinking = \"low\"").is_none());
}
