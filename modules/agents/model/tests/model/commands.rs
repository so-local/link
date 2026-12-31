use link_test_kit::{env, programs, temp::TempDir};

#[test]
fn owner_inspection_without_a_model_is_usage_with_an_honest_way_on() {
    let home = TempDir::new("model-owner-missing-name");
    let output = env::command(env!("CARGO_BIN_EXE_lnk-model"), &home)
        .args(["show", "--json"])
        .env_remove("LNK_MODEL_URL")
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    assert!(output.stdout.is_empty(), "{output:?}");
    assert!(said.contains("Name a model"), "{said}");
    assert!(said.contains("lnk model list"), "{said}");
    assert!(!said.contains("lists known model facts"), "{said}");
    assert!(!said.contains("Report it:"), "{said}");
}

#[test]
fn inspection_refuses_invalid_names_as_usage_before_asking_a_namespace() {
    let home = TempDir::new("model-invalid-name");
    for name in ["", "bad name", "bad?name", "a/../b", "a//b"] {
        let output = env::command(env!("CARGO_BIN_EXE_lnk-model"), &home)
            .args(["show", name, "--json"])
            .env("LNK_MODEL_URL", "http://127.0.0.1:1/unused")
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.code(), Some(2), "{name:?}: {output:?}");
        assert!(output.stdout.is_empty(), "{output:?}");
        assert!(said.contains("Invalid model name"), "{said}");
        assert!(!said.contains("Report it:"), "{said}");
    }
}

#[test]
fn owner_inspection_returns_the_typed_model_in_json() {
    let home = TempDir::new("model-owner-json");
    for (model, known) in [("claude-haiku-5-5", true), ("test-unknown-model", false)] {
        let output = env::command(programs::programs().join("lnk-model"), &home)
            .args(["show", model, "--json"])
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        let shown: link_model_contract::show::Shown =
            serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(shown.name, model);
        assert_eq!(shown.facts.is_some(), known);
        if let Some(facts) = shown.facts {
            assert!(facts.window.unwrap() > 0);
        }
    }
}

#[test]
fn recommendation_without_a_matching_machine_keeps_its_valid_reply() {
    let home = TempDir::new("model-recommend-json");
    let output = env::command(programs::programs().join("lnk-model"), &home)
        .args(["list", "--fit", "--json"])
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let reply: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    // The names that fit, none when nothing does.
    let names = reply.as_array().unwrap();
    // Link recommends a local model only on an Apple Silicon Mac.
    if cfg!(not(target_os = "macos")) {
        assert!(names.is_empty(), "{reply}");
    }
    assert!(names.len() <= 1, "{reply}");
    for name in names {
        assert!(!name.as_str().unwrap().is_empty(), "{reply}");
    }
}

fn list(home: &TempDir, policy: Option<&str>, args: &[&str]) -> std::process::Output {
    if let Some(text) = policy {
        let path = home.path().join(".lnk/safe/models/policy.toml");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    env::command(env!("CARGO_BIN_EXE_lnk-model"), home)
        .args(["recommendations", "list"])
        .args(args)
        .output()
        .unwrap()
}

#[test]
fn a_recommendation_preview_reads_its_spec_and_overlays_its_field_flags() {
    let home = TempDir::new("recommendation-preview");
    let path = home.join("recommendations.toml");
    let source = "schema = 1\n[filter]\nmax_price = 0\n";
    std::fs::write(&path, source).unwrap();
    let spec = path.to_str().unwrap();
    let refused = list(
        &home,
        None,
        &["anthropic", "--all", "--json", "--spec", spec],
    );
    assert_eq!(refused.status.code(), Some(2), "{refused:?}");
    assert!(String::from_utf8_lossy(&refused.stderr).contains("max_price"));
    let output = list(
        &home,
        None,
        &[
            "anthropic",
            "--all",
            "--json",
            "--spec",
            spec,
            "--filter.max_price",
            "20",
        ],
    );
    assert!(output.status.success(), "{output:?}");
    let rows: Vec<serde_json::Value> = serde_json::from_slice(&output.stdout).unwrap();
    assert!(!rows.is_empty(), "{rows:?}");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), source);
    assert!(!home.join(".lnk/safe/models/policy.toml").exists());
}

#[test]
fn a_bad_policy_value_is_a_clean_refusal_naming_file_line_key_and_value() {
    for (line, key, value) in [
        ("pick = \"best\"", "pick", "best"),
        ("data = \"bogus\"", "data", "bogus"),
        ("license = \"weird\"", "license", "weird"),
    ] {
        let home = TempDir::new("model-bad-policy");
        let output = list(
            &home,
            Some(&format!("schema = 1\n[filter]\n{line}\n")),
            &["openrouter"],
        );
        let said = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.code(), Some(2), "{key}: {said}");
        for part in ["policy.toml", "line 3", key, value] {
            assert!(said.contains(part), "{key}: {said}");
        }
        assert!(!said.contains("Report it:"), "{said}");
        assert!(!said.contains("TOML parse error"), "{said}");
    }
}

#[test]
fn list_errors_advise_the_flags_list_takes() {
    let home = TempDir::new("model-list-advice");
    let output = list(
        &home,
        Some("schema = 1\n[filter]\nweights = \"open\"\nmax_price = 0.0001\n"),
        &["openrouter"],
    );
    let said = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(2), "{said}");
    assert!(!said.contains("--model."), "{said}");
    assert!(
        said.contains("--maker") || said.contains("another service"),
        "{said}"
    );
}

#[test]
fn a_maker_is_named_by_key_or_by_the_name_the_table_prints() {
    let home = TempDir::new("model-maker-name");
    for name in ["google", "Google", "GOOGLE"] {
        let output = list(&home, None, &["openrouter", "--maker", name]);
        assert_eq!(output.status.code(), Some(0), "{name}: {output:?}");
        assert!(String::from_utf8_lossy(&output.stdout).contains("Gemini"));
    }
    let output = list(&home, None, &["openrouter", "--maker", "nobody"]);
    let said = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(2), "{said}");
    assert!(said.contains("No maker with key or name"), "{said}");
    assert!(
        said.contains("google") && said.contains("anthropic"),
        "{said}"
    );
}

/// The rows of `--all --json`, as JSON objects.
fn all_rows(home: &TempDir, policy: Option<&str>, args: &[&str]) -> Vec<serde_json::Value> {
    let mut asked = vec!["openrouter", "--all", "--json"];
    asked.extend_from_slice(args);
    let output = list(home, policy, &asked);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let rows: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    rows.as_array().unwrap().clone()
}

fn ids(rows: &[serde_json::Value]) -> Vec<String> {
    rows.iter()
        .map(|r| r["id"].as_str().unwrap().to_string())
        .collect()
}

#[test]
fn the_full_list_holds_exactly_the_models_the_filters_leave() {
    let open = Some("schema = 1\n[filter]\nweights = \"open\"\n");
    let home = TempDir::new("model-all-open");
    let everything = all_rows(&TempDir::new("model-all-plain"), None, &[]);
    let rows = all_rows(&home, open, &[]);
    assert!(
        !rows.is_empty() && rows.len() < everything.len(),
        "{} of {} rows",
        rows.len(),
        everything.len()
    );
    for row in &rows {
        assert_eq!(row["weights"], "open", "{row}");
        assert!(
            row.get("excluded").is_none() && row.get("excluded_by").is_none(),
            "{row}"
        );
    }
    let said =
        String::from_utf8_lossy(&list(&home, open, &["openrouter", "--all"]).stdout).to_string();
    assert!(!said.contains("filtered by"), "{said}");
    assert!(!said.contains("Claude Fable"), "{said}");
    assert!(said.lines().any(|l| l.starts_with("Kimi K3 ")), "{said}");
    // The short table's rows are among them.
    let short = list(&home, open, &["openrouter", "--json"]);
    let short: serde_json::Value = serde_json::from_slice(&short.stdout).unwrap();
    let held = ids(&rows);
    for id in ids(short.as_array().unwrap()) {
        assert!(held.contains(&id), "{id} is not in {held:?}");
    }
    // With no policy it lists everything, and marks nothing.
    let plain = String::from_utf8_lossy(
        &list(
            &TempDir::new("model-all-none"),
            None,
            &["openrouter", "--all"],
        )
        .stdout,
    )
    .to_string();
    assert!(!plain.contains("filtered by"), "{plain}");
    assert!(
        plain.lines().any(|l| l.starts_with("Claude Fable")),
        "{plain}"
    );
}

#[test]
fn the_full_list_drops_models_outside_a_window_you_set() {
    let none = all_rows(&TempDir::new("model-all-no-window"), None, &[]);
    let policy = Some("schema = 1\n[filter]\nwindow_months = 1\n");
    let kept = all_rows(&TempDir::new("model-all-window"), policy, &[]);
    assert!(
        kept.len() < none.len(),
        "a one month window keeps {} of {} rows",
        kept.len(),
        none.len()
    );
}

#[test]
fn a_maker_on_the_command_line_is_a_policy_filter_everywhere() {
    let same = |maker: &str, args: &[&str]| {
        let policy = format!("schema = 1\n[filter]\nmakers = [\"{maker}\"]\n");
        let mut flagged = args.to_vec();
        flagged.extend(["--maker", maker]);
        let by_flag = list(&TempDir::new("model-maker-flag"), None, &flagged);
        let by_policy = list(&TempDir::new("model-maker-policy"), Some(&policy), args);
        assert_eq!(
            by_flag.status.code(),
            by_policy.status.code(),
            "{maker} {args:?}: {by_flag:?} against {by_policy:?}"
        );
        // A refusal reads the same too, whoever set the filter.
        for (flag, file, what) in [
            (&by_flag.stdout, &by_policy.stdout, "stdout"),
            (&by_flag.stderr, &by_policy.stderr, "stderr"),
        ] {
            assert_eq!(
                String::from_utf8_lossy(flag),
                String::from_utf8_lossy(file),
                "{maker} {args:?} {what}"
            );
        }
    };
    // Every maker is checked in the contract's tests. Here: liquid, whose
    // models are all guesses, and one that is not, through each view.
    for maker in ["liquid", "google"] {
        for args in [
            vec!["openrouter", "--level", "low"],
            vec!["openrouter", "--all"],
            vec!["openrouter", "--all", "--json"],
        ] {
            same(maker, &args);
        }
    }
}

/// Every one of Anthropic's models released two months ago, by your own
/// facts: none is inside a window of one, whatever it released since.
fn released_two_months_ago(home: &TempDir) {
    let now = std::time::SystemTime::now();
    let then = link_format::time::date(now - std::time::Duration::from_secs(60 * 86_400));
    let mut facts = String::from("schema = 1\n");
    for (name, known) in link_model_contract::link().model {
        if known.maker.as_deref() == Some("anthropic") {
            facts.push_str(&format!("[model.{name:?}]\nreleased = {then:?}\n"));
        }
    }
    let path = home.path().join(".lnk/safe/models/facts.toml");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, facts).unwrap();
}

#[test]
fn a_refusal_for_a_window_you_set_names_the_window() {
    for args in [vec!["anthropic"], vec!["anthropic", "--all"]] {
        let home = TempDir::new("model-window-refusal");
        released_two_months_ago(&home);
        let output = list(
            &home,
            Some("schema = 1\n[filter]\nwindow_months = 1\n"),
            &args,
        );
        let said = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.code(), Some(2), "{args:?}: {said}");
        assert!(said.contains("window_months"), "{args:?}: {said}");
        assert!(said.contains("loosen your filters"), "{args:?}: {said}");
    }
}

#[test]
fn a_lone_guess_is_chosen_only_when_nothing_listed_sits_above_it() {
    let home = TempDir::new("model-lone-guess");
    let said = |output: std::process::Output| {
        assert_eq!(output.status.code(), Some(0), "{output:?}");
        String::from_utf8_lossy(&output.stdout).to_string()
    };
    let high = said(list(&home, None, &["openai", "--level", "high"]));
    assert!(
        high.contains("No high model through openai, so showing max."),
        "{high}"
    );
    assert!(
        high.contains("GPT-6.3 Astra") && !high.contains("GPT-5.6 Cyber"),
        "{high}"
    );
    let open = Some("schema = 1\n[filter]\nweights = \"open\"\n");
    let alone = said(list(&home, open, &["openrouter", "--level", "high"]));
    assert!(!alone.contains("showing"), "{alone}");
    assert!(
        alone.contains("Kimi K3") && alone.contains("cheapest, recommended, top score"),
        "{alone}"
    );
    for level in ["medium", "max"] {
        let up = said(list(&home, open, &["openrouter", "--level", level]));
        assert!(
            up.contains(&format!(
                "No {level} model through openrouter under your filters, so showing high."
            )),
            "{up}"
        );
        assert!(up.contains("Kimi K3"), "{up}");
    }
}

#[test]
fn the_table_says_so_when_the_row_enter_accepts_has_a_guessed_score() {
    let home = TempDir::new("model-guess-note");
    let open = Some("schema = 1\n[filter]\nweights = \"open\"\n");
    let output = list(&home, open, &["openrouter", "--level", "medium"]);
    let said = String::from_utf8_lossy(&output.stdout);
    assert!(said.contains("This score is a guess"), "{said}");
    let plain = TempDir::new("model-guess-note-plain");
    let output = list(&plain, None, &["openrouter", "--level", "medium"]);
    let said = String::from_utf8_lossy(&output.stdout);
    assert!(!said.contains("This score is a guess"), "{said}");
}

#[test]
fn a_refusal_says_its_cause_and_the_list_command_adds_its_own_way_out() {
    let said = |policy: Option<&str>, args: &[&str]| {
        let home = TempDir::new("model-refusal-cause");
        released_two_months_ago(&home);
        let output = list(&home, policy, args);
        assert_eq!(output.status.code(), Some(2), "{args:?}: {output:?}");
        String::from_utf8_lossy(&output.stderr).to_string()
    };
    let guess = said(None, &["openrouter", "--level", "low", "--maker", "liquid"]);
    assert!(guess.contains("none can be chosen."), "{guess}");
    assert!(guess.contains("with --all"), "{guess}");
    // A window alone is blamed, though other filters are set beside it.
    let window = said(
        Some("schema = 1\n[filter]\nwindow_months = 1\nmax_price = 100.0\n"),
        &["anthropic"],
    );
    assert!(
        window.contains("window_months filter matches no model"),
        "{window}"
    );
    assert!(!window.contains("max_price"), "{window}");
    // A maker outside your policy's makers is said so.
    let outside = said(
        Some("schema = 1\n[filter]\nmakers = [\"google\"]\n"),
        &["openrouter", "--maker", "openai"],
    );
    assert!(
        outside.contains("not among your policy's makers"),
        "{outside}"
    );
    assert!(
        !outside.contains("makers filter matches no model"),
        "{outside}"
    );
}
