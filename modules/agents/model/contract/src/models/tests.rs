use super::*;

/// Lookup, on figures of its own: what the release's refresh brings
/// changes none of it.
#[test]
fn a_model_by_any_of_its_names() {
    let link = parse(
        "schema = 1\n[model.\"claude-sonnet-5-6\"]\nwindow = 1000000\n\
         [model.\"claude-sonnet-4-6\"]\nwindow = 900000\n\
         [model.\"claude-haiku-4-5\"]\nwindow = 200000\n\
         [model.\"gpt-4o\"]\nwindow = 128000\n\
         [model.\"gpt-5\"]\nwindow = 400000\n",
    )
    .unwrap();
    let window = |name: &str| link.find(name).and_then(|facts| facts.window);
    assert_eq!(window("claude-sonnet-5-6"), Some(1_000_000));
    assert_eq!(window("anthropic/claude-sonnet-4.6"), Some(900_000));
    assert_eq!(window("claude-haiku-4-5-20251001"), Some(200_000));
    assert_eq!(window("gpt-4o-2024-08-06"), Some(128_000));
    assert_eq!(window("openai/gpt-5"), Some(400_000));
    assert_eq!(window("qwen3:8b"), None);
    assert_eq!(window("claude-sonnet-5-6-x"), None);
    assert_eq!(plain("Anthropic/Claude-Sonnet-4.6"), "claude-sonnet-4-6");
    assert_eq!(plain("2024-08-06"), "2024-08-06");
}
/// Link's file describes only current models: none it retired, and
/// the model that replaces each.
#[test]
fn links_file_describes_no_retired_model() {
    let link = link();
    assert!(!retired().is_empty());
    for (old, now) in retired() {
        assert_eq!(*old, plain(old), "{old} is named by its plain name");
        assert!(link.find(old).is_none(), "{old} is retired");
        assert!(link.model.contains_key(now), "{old}'s {now} is described");
        assert!(!retired().contains_key(&plain(now)), "{now} is retired");
    }
}

#[test]
fn yours_wins_field_by_field() {
    let link = parse(
        "schema = 1\n[model.m]\nwindow = 200000\nanswer = 8000\nthinking = \"effort\"\n\
         price = { input = 1.0, output = 2.0 }\n",
    )
    .unwrap();
    let yours = parse("schema = 1\n[model.\"router/M\"]\nwindow = 300000\n").unwrap();
    let known = facts("m", &link, &yours).unwrap();
    assert_eq!(known.facts.window, Some(300_000));
    assert_eq!(known.facts.answer, Some(8_000));
    assert_eq!(known.facts.thinking, Some(Thinks::Effort));
    assert_eq!(known.yours, ["window"]);
    // A model only you know.
    let new = facts("router/M", &File::default(), &yours).unwrap();
    assert_eq!(new.facts.window, Some(300_000));
    assert_eq!(new.facts.answer, None);
    assert!(facts("other", &link, &yours).is_none());
}

#[test]
fn a_wrong_figure_is_refused() {
    for bad in [
        "schema = 1\n[model.m]\nwindow = 10\n",
        "schema = 1\n[model.m]\nanswer = 1\n",
        "schema = 1\n[model.m]\nprice = { input = -1.0, output = 1.0 }\n",
        "schema = 1\n[model.m]\nwindows = 100000\n",
        "schema = 1\n[model.\"\"]\nwindow = 100000\n",
        "schema = 1\n[model.m]\nthinking = \"lots\"\n",
    ] {
        assert!(parse(bad).is_err(), "{bad}");
    }
}

#[test]
fn a_release_refreshes_the_figures_and_keeps_the_rest() {
    let current = parse(
        "schema = 1\n[model.\"claude-sonnet-5-6\"]\nwindow = 200000\nanswer = 64000\n\
         thinking = \"adaptive\"\n\
         [model.\"gpt-6.2-sol\"]\nwindow = 1050000\nthinking = \"effort\"\n",
    )
    .unwrap();
    let model = |id: &str, window: u64, reasoning: bool| {
        serde_json::json!({"id": id, "context_length": window, "created": 1_796_083_200, "architecture": {"output_modalities": ["text"]},
            "top_provider": {"max_completion_tokens": 128000},
            "pricing": {"prompt": "0.000002", "completion": "0.00001",
                "input_cache_read": "0.0000002"},
            "supported_parameters": if reasoning { vec!["reasoning", "tools"] } else { vec!["tools"] }})
    };
    let mut data = vec![
        model("anthropic/claude-sonnet-5.6", 1_000_000, true),
        model("openai/gpt-7-sol", 2_000_000, true),
        model("meta-llama/llama-9", 131_072, false),
        model("anthropic/claude-haiku-4.5", 200_000, true),
        model("claude-opus-4-8-20260101", 1_000_000, true),
        model("anthropic/claude-sonnet-4.5", 1_000_000, true),
        model("anthropic/claude-3.5-haiku", 200_000, false),
        model("openai/gpt-4o-mini", 128_000, false),
        model("openai/gpt-6-sol", 1_050_000, true),
        model("anthropic/claude-mythos-5.2", 1_000_000, true),
        serde_json::json!({"id": "openrouter/auto", "context_length": 2000000,
            "pricing": {"prompt": "-1", "completion": "-1"}}),
        serde_json::json!({"id": "tiny", "context_length": 10}),
    ];
    for n in 0..10 {
        data.push(model(&format!("x/filler-{n}"), 8192, false));
    }
    let (refreshed, refused) =
        refresh(&current, &serde_json::json!({ "data": data }), "2026-12-21").unwrap();
    assert!(refused.is_empty(), "{refused:?}");
    // Matched by its plain name: its figures new, how it thinks kept.
    let sonnet = &refreshed.model["claude-sonnet-5-6"];
    assert_eq!(sonnet.window, Some(1_000_000));
    assert_eq!(sonnet.answer, Some(128_000));
    assert_eq!(sonnet.thinking, Some(Thinks::Adaptive));
    let price = sonnet.price.unwrap();
    assert_eq!(
        (price.input, price.output, price.cached),
        (2.0, 10.0, Some(0.2))
    );
    assert!(!refreshed.model.contains_key("anthropic/claude-sonnet-5.6"));
    // New ones by their own name.
    assert_eq!(refreshed.model["gpt-7-sol"].thinking, Some(Thinks::Effort));
    assert_eq!(
        refreshed.model["meta-llama/llama-9"].thinking,
        Some(Thinks::No)
    );
    // A router's price that isn't one is no price; nonsense is left out.
    assert!(!refreshed.model.contains_key("openrouter/auto"));
    assert!(!refreshed.model.contains_key("tiny"));
    // An older generation of a first party's line stays out, as does
    // a line Link doesn't describe; a newer generation enters.
    for old in [
        "anthropic/claude-sonnet-4.5",
        "anthropic/claude-3.5-haiku",
        "openai/gpt-4o-mini",
        "openai/gpt-6-sol",
        "anthropic/claude-mythos-5.2",
    ] {
        assert!(!refreshed.model.contains_key(old), "{old}");
    }
    // A retired model stays out, under any router's name for it.
    assert!(
        refreshed
            .model
            .keys()
            .all(|name| !retired().contains_key(&plain(name)))
    );
    // Printed, it reads back the same; too few models is refused.
    let printed = print("# head", &refreshed).unwrap();
    assert_eq!(parse(&printed).unwrap(), refreshed);
    assert!(refresh(&current, &serde_json::json!({"data": []}), "2026-12-21").is_err());
    // Link's own file prints as it reads.
    let link = link();
    assert_eq!(
        parse(&print(&head(LINK_MODELS), &link).unwrap()).unwrap(),
        link
    );
}

/// A refresh that would shrink a window past half, or move a price
/// tenfold, to nothing or from nothing, keeps the reviewed figures
/// and says so; a model new to the file is taken as listed.
#[test]
fn a_refresh_is_bound_by_the_reviewed_file() {
    let current = parse(
        "schema = 1\n[model.a]\nwindow = 200000\nprice = { input = 3.0, output = 15.0, cached = 0.3 }\n\
         [model.b]\nwindow = 200000\nprice = { input = 3.0, output = 15.0 }\n\
         [model.c]\nwindow = 200000\nprice = { input = 3.0, output = 15.0 }\n\
         [model.d]\nwindow = 200000\nprice = { input = 3.0, output = 15.0 }\n",
    )
    .unwrap();
    let model = |id: &str, window: u64, input: &str, output: &str| {
        serde_json::json!({"id": id, "context_length": window, "created": 1_796_083_200, "architecture": {"output_modalities": ["text"]},
            "supported_parameters": ["tools"],
            "pricing": {"prompt": input, "completion": output}})
    };
    let mut data = vec![
        model("x/a", 1024, "0.000003", "0.000015"),
        model("x/b", 200_000, "0", "0"),
        model("x/c", 200_000, "0.01", "0.000015"),
        model("x/d", 128_000, "0.000002", "0.00002"),
    ];
    for n in 0..10 {
        data.push(model(&format!("x/new-{n}"), 8192, "0.000001", "0.000001"));
    }
    let (refreshed, refused) =
        refresh(&current, &serde_json::json!({ "data": data }), "2026-12-21").unwrap();
    for name in ["a", "b", "c"] {
        assert_eq!(refreshed.model[name], current.model[name], "{name}");
    }
    assert_eq!(refused.len(), 3, "{refused:?}");
    assert!(
        refused[0].contains("window would go from 200000 to 1024"),
        "{refused:?}"
    );
    // Within bounds: taken.
    let d = &refreshed.model["d"];
    assert_eq!(d.window, Some(128_000));
    assert_eq!(d.price.map(|p| (p.input, p.output)), Some((2.0, 20.0)));
    assert_eq!(refreshed.model["x/new-0"].window, Some(8192));
}

/// Aliases of one entry can't walk it past the bound a step at a
/// time: several, none its own id, leave it as reviewed; its own id
/// listed is the one taken; a longest answer more than halved is
/// refused too.
#[test]
fn aliases_cant_chain_a_refresh_past_its_bound() {
    let current = parse(
        "schema = 1\n[model.claude-x]\nwindow = 1000000\nanswer = 64000\n\
         [model.claude-y]\nwindow = 200000\n\
         [model.claude-z]\nwindow = 200000\nanswer = 64000\n",
    )
    .unwrap();
    let model = |id: &str, window: u64, answer: u64| {
        serde_json::json!({"id": id, "context_length": window, "created": 1_796_083_200, "architecture": {"output_modalities": ["text"]},
            "supported_parameters": ["tools"],
            "pricing": {"prompt": "0.000002", "completion": "0.00001"},
            "top_provider": {"max_completion_tokens": answer}})
    };
    let mut data = vec![
        model("a/claude-x", 600_000, 64000),
        model("b/claude-x", 360_000, 64000),
        model("c/claude-x-20260101", 200_000, 64000),
        model("claude-y", 150_000, 8192),
        model("a/claude-y", 1024, 8192),
        model("claude-z", 200_000, 1024),
    ];
    for n in 0..10 {
        data.push(model(&format!("x/new-{n}"), 8192, 1024));
    }
    let (refreshed, refused) =
        refresh(&current, &serde_json::json!({ "data": data }), "2026-12-21").unwrap();
    assert_eq!(refreshed.model["claude-x"], current.model["claude-x"]);
    assert_eq!(refreshed.model["claude-y"].window, Some(150_000));
    assert_eq!(refreshed.model["claude-z"], current.model["claude-z"]);
    assert!(
        refused.iter().any(|r| r.contains("more than one model")),
        "{refused:?}"
    );
    assert!(
        refused.iter().any(|r| r.contains("longest answer")),
        "{refused:?}"
    );
}

#[test]
fn a_long_prompt_costs_its_jumps_price() {
    let file = parse(
        "schema = 1\n[model.m]\nwindow = 1000000\n\
         price = { input = 0.1, output = 0.5, cached = 0.01 }\n\
         above = [{ tokens = 100000, price = { input = 0.5, output = 2.5, cached = 0.05 } }]\n",
    )
    .unwrap();
    let facts = &file.model["m"];
    assert_eq!(facts.first_jump(), Some(100_000));
    assert_eq!(facts.price_at(100_000).unwrap().input, 0.1);
    assert_eq!(facts.price_at(100_001).unwrap().input, 0.5);
    assert_eq!(facts.price_at(100_001).unwrap().cached, Some(0.05));
    // Printed, it reads back the same.
    let printed = print("# m", &file).unwrap();
    assert!(
        printed.contains("above = [{ tokens = 100000, price = {"),
        "{printed}"
    );
    // Jumps lowest first, within the window, from a price.
    for wrong in [
        "schema = 1\n[model.m]\nprice = { input = 1.0, output = 1.0 }\n\
         above = [{ tokens = 200, price = { input = 2.0, output = 2.0 } }, \
         { tokens = 100, price = { input = 3.0, output = 3.0 } }]\n",
        "schema = 1\n[model.m]\nwindow = 100000\nprice = { input = 1.0, output = 1.0 }\n\
         above = [{ tokens = 100000, price = { input = 2.0, output = 2.0 } }]\n",
        "schema = 1\n[model.m]\nabove = [{ tokens = 100, price = { input = 2.0, output = 2.0 } }]\n",
    ] {
        assert!(parse(wrong).is_err(), "{wrong}");
    }
}

#[test]
fn a_price_counts_the_cache() {
    let price = Price {
        input: 2.0,
        output: 10.0,
        cached: Some(0.2),
        thinking: None,
    };
    let tokens = Tokens {
        uncached: Some(500_000),
        cache_read: Some(500_000),
        output: Some(100_000),
        ..Tokens::default()
    };
    let cost = price.of(&tokens, &[]).unwrap();
    assert!((cost - (1.0 + 0.1 + 1.0)).abs() < 1e-9, "{cost}");
    let plain = Price {
        cached: None,
        ..price
    };
    let tokens = Tokens {
        cache_read: Some(1_000),
        ..Tokens::default()
    };
    assert!((plain.of(&tokens, &[]).unwrap() - 0.002).abs() < 1e-12);
}

const SOURCED: &str = "schema = 1\n\
    [index]\nname = \"Artificial Analysis Intelligence Index\"\nversion = \"v5.1\"\ndated = \"2026-12\"\n\
    [maker.acme]\nname = \"Acme\"\ncountry = { value = \"US\", source = \"its filing\", checked = \"2026-12-21\" }\n\
    [model.m]\nwindow = 100000\nprice = { input = 1.0, output = 2.0 }\n\
    listed = { source = \"catalogue\", checked = \"2026-12-21\" }\nmaker = \"acme\"\n\
    weights = \"open\"\ntools = true\nreleased = \"2026-11-02\"\n\
    license = { name = \"mit\", source = \"its terms\", checked = \"2026-12-21\" }\n\
    score = { value = 41.5, version = \"v5.1\", source = \"the index\", checked = \"2026-12-21\" }\n";

#[test]
fn sourced_facts_read_back_as_printed_and_audit_clean() {
    let file = parse(SOURCED).unwrap();
    assert_eq!(file.model["m"].license.as_ref().unwrap().name, "mit");
    assert!(file.audit("2026-12-21", 183).is_empty());
    let printed = print("", &file).unwrap();
    assert_eq!(parse(&printed).unwrap(), file);
}

#[test]
fn the_audit_names_each_fact_it_cannot_trust() {
    let mut file = parse(SOURCED).unwrap();
    assert_eq!(
        file.audit("2027-09-01", 183).len(),
        4,
        "four facts are stale"
    );
    file.model
        .get_mut("m")
        .unwrap()
        .score
        .as_mut()
        .unwrap()
        .version = "v5.0".into();
    file.model.get_mut("m").unwrap().maker = Some("other".into());
    let problems = file.audit("2026-12-21", 183).join("\n");
    assert!(problems.contains("not the pinned index"), "{problems}");
    assert!(
        problems.contains("maker other is not in the maker table"),
        "{problems}"
    );
}

#[test]
fn an_unsourced_or_wrong_fact_is_refused() {
    for (from, to) in [
        ("source = \"its terms\", ", ""),
        (
            "checked = \"2026-12-21\" }\nscore",
            "checked = \"soon\" }\nscore",
        ),
        ("value = 41.5", "value = 141.5"),
        ("weights = \"open\"", "weights = \"free\""),
        ("license = { name = \"mit\"", "license = { name = \"\""),
        ("released = \"2026-11-02\"", "released = \"November\""),
        ("value = \"US\"", "value = \"USA\""),
        ("[maker.acme]", "[maker.\"Acme Inc\"]"),
    ] {
        assert!(SOURCED.contains(from), "{from}");
        assert!(parse(&SOURCED.replacen(from, to, 1)).is_err(), "{to}");
    }
}

#[test]
fn a_listing_is_recorded_whole_with_its_source_and_day() {
    let current = parse("schema = 1\n[model.\"claude-sonnet-5-6\"]\nwindow = 200000\n").unwrap();
    let listed = |id: &str, name: &str, open: bool| {
        serde_json::json!({"id": id, "name": name, "context_length": 128000, "created": 1_790_000_000, "architecture": {"output_modalities": ["text"]},
            "is_open_weight": open,
            "pricing": {"prompt": "0.000002", "completion": "0.00001"},
            "supported_parameters": ["tools"]})
    };
    let mut data = vec![
        listed(
            "anthropic/claude-sonnet-5.6",
            "Anthropic: Claude Sonnet 5.6",
            false,
        ),
        listed("acme/open-1", "Acme: Open 1", true),
    ];
    for n in 0..10 {
        data.push(serde_json::json!({"id": format!("x/filler-{n}"), "context_length": 8192}));
    }
    let (file, refused) =
        refresh(&current, &serde_json::json!({ "data": data }), "2026-12-21").unwrap();
    assert!(refused.is_empty(), "{refused:?}");
    let sonnet = &file.model["claude-sonnet-5-6"];
    assert_eq!(
        sonnet.routed.as_deref(),
        Some("anthropic/claude-sonnet-5.6")
    );
    assert_eq!(sonnet.maker.as_deref(), Some("anthropic"));
    assert_eq!(sonnet.weights, Some(Weights::Closed));
    assert_eq!(sonnet.tools, Some(true));
    assert_eq!(sonnet.listed.as_ref().unwrap().checked, "2026-12-21");
    let open = &file.model["acme/open-1"];
    assert_eq!(
        (open.weights, open.routed.as_ref()),
        (Some(Weights::Open), None)
    );
    assert_eq!(file.maker["acme"].name, "Acme");
    // A listing says nothing of a score, a license or a country.
    assert!(open.score.is_none() && open.license.is_none());
    assert!(file.maker["acme"].country.is_none());
    // A listing missing a field is no source for the others.
    // A listing with no modality, tools or price is no model to hold.
    assert!(!file.model.contains_key("x/filler-0"));
}

#[test]
fn yours_wins_for_a_sourced_fact_too() {
    let link = parse(SOURCED).unwrap();
    let yours = parse(
        "schema = 1\n[model.m]\nlicense = { name = \"cc-by-nc-4.0\", source = \"mine\", checked = \"2026-12-22\" }\n",
    )
    .unwrap();
    let known = facts("m", &link, &yours).unwrap();
    assert_eq!(known.facts.license.unwrap().name, "cc-by-nc-4.0");
    assert_eq!(known.facts.score.unwrap().value, 41.5);
    assert_eq!(known.yours, ["license"]);
}

/// Link's own file is whole before it ships: every score from the one
/// index, every maker named, no fact read more
/// than the window ago.
#[test]
fn links_file_audits_clean() {
    let problems = link().audit(&today(), policy::window_days(policy::rules().recent_months));
    assert!(
        problems.is_empty(),
        "refresh these facts:\n{}",
        problems.join("\n")
    );
}

/// The levels are score floors, and each direct service's own models
/// land on them as the plan sets.
#[test]
fn links_direct_services_have_the_planned_levels() {
    use crate::declared::Level;
    use resolve::{Entry, entries};
    let file = link();
    let rules = policy::rules();
    let level_of = |service: &str, name: &str| {
        let all: Vec<Entry> = entries(&file, service);
        let e = all
            .iter()
            .find(|e| e.name == name)
            .unwrap_or_else(|| panic!("{service} {name}"));
        rules.level_of(e.level_score().unwrap())
    };
    for (service, name, level) in [
        ("anthropic", "Claude Haiku 5.5", Level::Low),
        ("anthropic", "Claude Sonnet 5.6", Level::High),
        ("anthropic", "Claude Opus 5.6", Level::Max),
        ("anthropic", "Claude Fable 5.2", Level::Max),
        ("openai", "GPT-6 Luna", Level::Low),
        ("openai", "GPT-6.2 Sol", Level::Medium),
        ("openai", "GPT-6.3 Astra", Level::Max),
    ] {
        assert_eq!(level_of(service, name), level, "{name}");
    }
}

/// The plan's table: placed models land on the levels it names.
#[test]
fn links_placed_models_land_on_the_planned_levels() {
    use crate::declared::Level;
    use resolve::entries;
    let file = link();
    let rules = policy::rules();
    let all = entries(&file, "openrouter");
    let mut seen = 0;
    for (name, level) in [
        ("Gemini 4 Argon", Level::High),
        ("Claude Mythos 5.2", Level::Max),
        ("GPT-6.2 Astra Pro", Level::Max),
        ("GPT-6.2 Sol Pro", Level::Medium),
        ("DeepSeek V4 Flash 0731", Level::Low),
        ("DeepSeek V4 Flash Vision Exp", Level::Low),
        ("DeepSeek V4 Pro 0813", Level::Low),
        ("Kimi K3", Level::High),
    ] {
        let e = all
            .iter()
            .find(|e| e.name == name)
            .unwrap_or_else(|| panic!("{name}"));
        assert_eq!(rules.level_of(e.level_score().unwrap()), level, "{name}");
        seen += 1;
    }
    assert_eq!(seen, 8);
}

#[test]
fn a_services_handling_names_its_clause_a_source_and_a_day() {
    let good = "schema = 1\n[handling.acme]\ntrains = false\nkeeps = true\nreading = \"No training.\"\nsource = \"https://acme.example/terms\"\nchecked = \"2026-12-21\"\n";
    assert!(parse(good).is_ok());
    assert!(parse(&good.replace("https://acme.example/terms", "")).is_err());
    assert!(parse(&good.replace("No training.", "")).is_err());
    assert!(parse(&good.replace("keeps = true\n", "")).is_err());
}

/// A model is held only while no newer model of its family replaces it,
/// and while the catalogue sets no expiration for it.
#[test]
fn a_model_with_an_expiration_or_successor_is_not_held() {
    let listing = |id: &str, expires: Option<&str>| {
        serde_json::json!({"id": id, "canonical_slug": id, "created": 1_796_083_200,
            "architecture": {"output_modalities": ["text"]},
            "supported_parameters": ["tools"],
            "pricing": {"prompt": "0.000002", "completion": "0.00001"},
            "expiration_date": expires})
    };
    let family =
        |id: &str, target: &str| serde_json::json!({"id": id, "alias_target": {"slug": target}});
    let listed = vec![
        family("~openai/gpt-sol-latest", "openai/gpt-6.2-sol"),
        family("~x-ai/grok-latest", "x-ai/grok-4.7"),
        family("~recursive/flint-latest:free", "recursive/flint-v1.1"),
        family("~moonshotai/kimi-pro-latest", "moonshotai/kimi-k3.1-pro"),
        // Two aliases of one family key: both targets stay current.
        family(
            "~deepseek/deepseek-flash-latest",
            "deepseek/deepseek-v4.1-flash-1214",
        ),
        family(
            "~deepseek/deepseek-v4-flash-latest",
            "deepseek/deepseek-v4-flash-0731",
        ),
    ];
    let families = Families::of(&listed);
    let held = |id: &str, expires: Option<&str>| {
        let model = listing(id, expires);
        admitted(&model, id, "2026-12-21", &families)
    };
    assert!(!held("openai/gpt-5.6-sol", None));
    assert!(held("openai/gpt-6.2-sol", None));
    assert!(!held("x-ai/grok-4.5", None));
    assert!(!held("x-ai/grok-4.6", None));
    assert!(held("x-ai/grok-4.7", None));
    assert!(held("moonshotai/kimi-k3.1-pro", None));
    assert!(held("deepseek/deepseek-v4.1-flash-1214", None));
    assert!(held("deepseek/deepseek-v4-flash-0731", None));
    assert!(!held("deepseek/deepseek-v4-flash-0501", None));
    // A family with no alias, and a variant that is its own family, stay.
    assert!(held("openai/gpt-6.2-sol-pro", None));
    assert!(held("recursive/flint-v1.1", None));
    // An expiration date alone deprecates a model.
    assert!(!held("google/gemini-3.7-flash", Some("2027-01-28")));
}

#[test]
fn a_refresh_keeps_a_replaced_models_facts_and_recommends_it_no_more() {
    let current = parse(
        "schema = 1\n[model.\"gpt-5.6-sol\"]\nwindow = 1000000\n[model.\"gpt-6.2-sol\"]\nwindow = 1000000\n",
    )
    .unwrap();
    let model = |id: &str| {
        serde_json::json!({"id": id, "canonical_slug": id, "context_length": 1_000_000,
            "created": 1_796_083_200, "architecture": {"output_modalities": ["text"]},
            "supported_parameters": ["tools"],
            "pricing": {"prompt": "0.000002", "completion": "0.00001"}})
    };
    let mut data = vec![
        model("openai/gpt-5.6-sol"),
        model("openai/gpt-6.2-sol"),
        serde_json::json!({"id": "~openai/gpt-sol-latest",
            "alias_target": {"slug": "openai/gpt-6.2-sol"}}),
    ];
    for n in 0..10 {
        data.push(model(&format!("x/filler-{n}")));
    }
    let (file, said) =
        refresh(&current, &serde_json::json!({ "data": data }), "2026-12-21").unwrap();
    // An agent that names it runs on the window and price it had.
    let old = &file.model["gpt-5.6-sol"];
    assert!(old.superseded && old.window == Some(1_000_000) && old.price.is_some());
    assert!(!file.model["gpt-6.2-sol"].superseded);
    let offered = resolve::entries(&file, "openai");
    let offered: Vec<&str> = offered.iter().map(|e| e.id.as_str()).collect();
    assert_eq!(offered, ["gpt-6.2-sol"]);
    let printed = print("", &file).unwrap();
    assert_eq!(parse(&printed).unwrap(), file, "{said:?}");
    // One Link never held doesn't enter once it's replaced.
    let fresh = parse("schema = 1\n[model.\"gpt-6.2-sol\"]\nwindow = 1000000\n").unwrap();
    let (file, _) = refresh(&fresh, &serde_json::json!({ "data": data }), "2026-12-21").unwrap();
    assert!(!file.model.contains_key("gpt-5.6-sol"));
}

#[test]
fn a_listed_score_is_recorded_from_the_listing_and_never_invented() {
    let current = parse("schema = 1\n[model.\"claude-sonnet-5-6\"]\nwindow = 200000\n").unwrap();
    let listed = |id: &str, benchmarks: serde_json::Value| {
        serde_json::json!({"id": id, "name": "Maker: Model", "context_length": 128000,
            "created": 1_796_083_200, "is_open_weight": false,
            "architecture": {"output_modalities": ["text"]},
            "pricing": {"prompt": "0.000002", "completion": "0.00001"},
            "supported_parameters": ["tools"], "benchmarks": benchmarks})
    };
    let mut data = vec![
        listed(
            "acme/scored",
            serde_json::json!({"artificial_analysis": {"intelligence_index": 54}}),
        ),
        listed(
            "acme/blank",
            serde_json::json!({"artificial_analysis": {"intelligence_index": null}}),
        ),
        listed("acme/none", serde_json::Value::Null),
    ];
    for n in 0..10 {
        data.push(listed(&format!("x/filler-{n}"), serde_json::Value::Null));
    }
    let (file, refused) =
        refresh(&current, &serde_json::json!({ "data": data }), "2026-12-21").unwrap();
    assert!(refused.is_empty(), "{refused:?}");
    let scored = file.model["acme/scored"].score.as_ref().unwrap();
    assert_eq!(scored.value, 54.0);
    assert_eq!(scored.version, "listed 2026-12-21");
    assert!(scored.from.source.contains("acme/scored"));
    assert_eq!(scored.from.checked, "2026-12-21");
    assert!(file.model["acme/blank"].score.is_none());
    assert!(file.model["acme/none"].score.is_none());
    assert_eq!(file.index.as_ref().unwrap().version, "listed 2026-12-21");
    // It reads back, the pinned index naming the listing's day.
    assert_eq!(parse(&print("# head", &file).unwrap()).unwrap(), file);
}

/// Where the catalogue names no alias, a family keeps only its newest
/// model, and never merges sizes or one-word lines.
#[test]
fn a_family_without_an_alias_keeps_its_newest_and_never_merges_sizes() {
    let listing = |id: &str, created: i64| {
        serde_json::json!({"id": id, "canonical_slug": id, "created": created,
            "architecture": {"output_modalities": ["text"]},
            "supported_parameters": ["tools"],
            "pricing": {"prompt": "0.000002", "completion": "0.00001"}})
    };
    let (old, new) = (1_790_000_000, 1_796_083_200);
    let listed = vec![
        listing("openai/gpt-5.6-sol-pro", old),
        listing("openai/gpt-6.2-sol-pro", new),
        listing("qwen/qwen3.8-27b", old),
        listing("qwen/qwen4-35b-a3b", new),
        listing("google/gemma-3-27b-it", old),
        listing("google/gemma-4-12b-it", new),
        listing("acme/model-1", old),
        listing("acme/model-2", new),
        listing("acme/7", old),
        listing("acme/9", new),
    ];
    let families = Families::of(&listed);
    let kept = |id: &str| {
        let model = listed.iter().find(|m| m["id"] == id).unwrap();
        admitted(model, id, "2026-12-21", &families)
    };
    assert!(!kept("openai/gpt-5.6-sol-pro"));
    assert!(kept("openai/gpt-6.2-sol-pro"));
    // Two sizes of one line are two products: both stay.
    assert!(kept("qwen/qwen3.8-27b") && kept("qwen/qwen4-35b-a3b"));
    assert!(kept("google/gemma-3-27b-it") && kept("google/gemma-4-12b-it"));
    // A family of one word, or of none, is never merged.
    assert!(kept("acme/model-1") && kept("acme/model-2"));
    assert!(kept("acme/7") && kept("acme/9"));
    // The same line at one size is superseded by its newer generation.
    let more = vec![
        listing("qwen/qwen3.8-27b", old),
        listing("qwen/qwen4-27b", new),
    ];
    let families = Families::of(&more);
    assert!(!admitted(
        &more[0],
        "qwen/qwen3.8-27b",
        "2026-12-21",
        &families
    ));
    assert!(admitted(
        &more[1],
        "qwen/qwen4-27b",
        "2026-12-21",
        &families
    ));
}

#[test]
fn the_audit_refuses_a_held_model_past_its_expires_day() {
    let mut file = parse(SOURCED).unwrap();
    file.model.get_mut("m").unwrap().expires = Some("2026-12-20".into());
    let problems = file.audit("2026-12-21", 183).join("\n");
    assert!(problems.contains("past its expiry"), "{problems}");
    file.model.get_mut("m").unwrap().expires = Some("2027-01-01".into());
    assert!(file.audit("2026-12-21", 183).is_empty());
    let printed = print("", &file).unwrap();
    assert_eq!(parse(&printed).unwrap(), file);
}

#[test]
fn the_report_says_which_levels_moved_and_why() {
    let before = crate::link().clone();
    let today = today();
    let same = report(&before, &before, &today);
    assert!(
        same.iter()
            .any(|l| l == "openai: every level keeps its model"),
        "{same:?}"
    );
    assert!(same.last().unwrap().contains("guessed of"));
    let top = resolve::recommend(
        &before,
        policy::rules(),
        &policy::shipped(),
        &resolve::Request {
            service: "openai",
            level: policy::Level::Max,
            maker: None,
            rows: 1,
            today: today_day(),
        },
    )
    .unwrap();
    let mut after = before.clone();
    after
        .model
        .retain(|_, facts| facts.routed.as_deref() != Some(&top.id));
    after.model.remove(&top.id);
    let moved = report(&before, &after, &today).join("\n");
    assert!(
        moved.contains(&format!("{} is no longer offered", top.name)),
        "{moved}"
    );
}

#[test]
fn a_weights_flag_read_elsewhere_is_kept_and_printed() {
    let text = format!(
        "{SOURCED}weights_read = {{ source = \"the maker's page\", checked = \"2026-12-21\" }}\n"
    );
    let file = parse(&text).unwrap();
    assert!(file.model["m"].weights_read.is_some());
    assert!(file.audit("2026-12-21", 183).is_empty());
    assert!(
        !file.audit("2027-09-01", 183).is_empty(),
        "read too long ago"
    );
    let printed = print("", &file).unwrap();
    assert_eq!(parse(&printed).unwrap(), file);
}

/// One model's facts read alone are what the whole file gives it, by
/// any of its names, and the schema read so is the current one.
#[test]
fn one_models_facts_are_read_alone_as_the_file_gives_them() {
    let link = link();
    for (name, facts) in &link.model {
        assert_eq!(one(LINK_MODELS, name).unwrap().as_ref(), Some(facts));
    }
    let (name, facts) = link.model.iter().next().unwrap();
    let asked = format!("router/{}", name.to_ascii_uppercase());
    assert_eq!(one(LINK_MODELS, &asked).unwrap().as_ref(), Some(facts));
    assert_eq!(one(LINK_MODELS, "unheard-of").unwrap(), None);
    let declared: toml::Table = include_str!("../models.schema.toml").parse().unwrap();
    assert_eq!(declared["current"].as_integer(), Some(SCHEMA));
    assert!(one("schema = 0\n", "m").is_err(), "an older schema");
    assert!(
        one("schema = 1\nmodels = 2\n", "m").is_err(),
        "an unknown key"
    );
    let small = "schema = 1\n[model.m]\nwindow = 10\n";
    assert!(one(small, "m").is_err(), "a window no model has");
}

#[test]
fn each_bucket_is_priced_at_its_own_price() {
    let price = Price {
        input: 3.0,
        output: 15.0,
        cached: Some(0.3),
        thinking: Some(20.0),
    };
    let cache = [
        Offer {
            lasts: "5m".into(),
            write: 1.25,
        },
        Offer {
            lasts: "1h".into(),
            write: 2.0,
        },
    ];
    let tokens = Tokens {
        uncached: Some(1_000_000),
        cache_read: Some(1_000_000),
        cache_write: BTreeMap::from([("5m".into(), 1_000_000), ("1h".into(), 1_000_000)]),
        cache_write_unsaid: None,
        output: Some(1_000_000),
        thinking: Some(1_000_000),
    };
    let dollars = price.of(&tokens, &cache).unwrap();
    assert!(
        (dollars - (3.0 + 0.3 + 3.75 + 6.0 + 15.0 + 20.0)).abs() < 1e-9,
        "{dollars}"
    );
    // Thinking left out of the price is the output's.
    let plain = Price {
        thinking: None,
        ..price
    };
    let dollars = plain.of(&tokens, &cache).unwrap();
    assert!(
        (dollars - (3.0 + 0.3 + 3.75 + 6.0 + 15.0 + 15.0)).abs() < 1e-9,
        "{dollars}"
    );
    // A write at a lifetime the cache doesn't offer leaves it unpriced,
    // and so does one at an unsaid lifetime whose offers differ.
    assert!(price.of(&tokens, &cache[..1]).is_err());
    let unsaid = Tokens {
        cache_write: BTreeMap::new(),
        cache_write_unsaid: Some(10),
        ..tokens.clone()
    };
    assert!(price.of(&unsaid, &cache).is_err());
    assert!(price.of(&unsaid, &cache[..1]).is_ok());
    // An unreported bucket costs nothing, and none is no tokens.
    assert_eq!(price.of(&Tokens::default(), &[]), Ok(0.0));
}
