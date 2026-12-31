//! Every readymade agent in `agents/` starts blank: no row, list item or
//! filled field in its Home, so it never holds an example its owner never
//! gave, comes with the tools `readymades.toml` pins for it, and carries
//! the workspace's license files
//! (`link_repository_check::readymades`, by `readymades.toml`).

use std::path::Path;

use link_repository_check::readymades::{
    Picture, drawing, entries, license_problems, listing_problems, problems, tool_problems,
};

#[test]
fn every_readymade_home_holds_only_headings_and_empty_fields() {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    let root = here.join("../..").canonicalize().unwrap();
    let problems = problems(&root, &here.join("readymades.toml"));
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

#[test]
fn every_readymade_ships_the_tools_it_pins() {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    let root = here.join("../..").canonicalize().unwrap();
    let problems = tool_problems(&root, &here.join("readymades.toml"));
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

#[test]
fn every_readymade_carries_the_workspace_licenses() {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    let root = here.join("../..").canonicalize().unwrap();
    let problems = license_problems(&root, &here.join("readymades.toml"));
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

#[test]
fn every_readymade_names_a_job_its_needs_and_a_picture_in_the_style() {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    let root = here.join("../..").canonicalize().unwrap();
    let problems = listing_problems(&root, &here.join("readymades.toml"));
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

#[test]
fn a_picture_holds_only_the_styles_shapes() {
    let rules = Picture {
        view_box: "0 0 512 512".into(),
        elements: vec!["svg".into(), "rect".into()],
        max_bytes: 200,
    };
    let good = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 512 512"><rect width="512" height="512" fill="#5B6BD6"/></svg>"##;
    assert!(
        drawing(good, &rules).is_empty(),
        "{:?}",
        drawing(good, &rules)
    );
    let text = good.replace("<rect", "<text>hi</text><rect");
    let found = drawing(&text, &rules);
    assert!(found.iter().any(|p| p.contains("<text>")), "{found:?}");
    let wrong = good.replace("0 0 512 512", "0 0 24 24");
    assert!(!drawing(&wrong, &rules).is_empty());
}

#[test]
fn a_csv_holds_its_header_and_no_row() {
    assert!(entries("log.csv", "date,food\n").is_empty());
    let found = entries("foods.csv", "food,kcal\nOats,379\n\n");
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].starts_with("2: a row"), "{found:?}");
}

#[test]
fn markdown_holds_headings_table_headers_and_empty_fields() {
    let blank = "# Plan\n\nWhat it holds: one line each.\n\nstatus:  <!-- \"active\" -->\nweeks: \n\n\
                 | zone | name |\n|---|---|\n\n## Notes\n";
    assert!(
        entries("plan.md", blank).is_empty(),
        "{:?}",
        entries("plan.md", blank)
    );
    let filled = "# Shopping\n\n- pasta\n2. tomatoes\n\n| zone | name |\n|---|---|\n| Z1 | Recovery |\n\
                  status: none\nweeks: 0\n";
    let found = entries("shopping.md", filled);
    let lines: Vec<&str> = found.iter().map(|f| f.split(':').next().unwrap()).collect();
    assert_eq!(lines, ["3", "4", "8", "9", "10"], "{found:?}");
}

#[test]
fn toml_holds_only_empty_values() {
    let blank =
        "onboarded = false\nname = \"\"\nweight_kg = 0.0\n[availability]\ndays = []\nminutes = 0\n";
    assert!(entries("profile.toml", blank).is_empty());
    let found = entries(
        "profile.toml",
        "name = \"Ana\"\n[[goals]]\ntitle = \"\"\n[health]\nmax_hr_bpm = 190\n",
    );
    assert_eq!(found.len(), 3, "{found:?}");
    assert!(found.iter().any(|f| f.contains("`name`")), "{found:?}");
    assert!(found.iter().any(|f| f.contains("`goals`")), "{found:?}");
    assert!(
        found.iter().any(|f| f.contains("`health.max_hr_bpm`")),
        "{found:?}"
    );
}

#[test]
fn a_home_file_of_another_kind_is_refused() {
    assert_eq!(entries("photo.png", "").len(), 1);
}

/// A readymade recommends a level and its archive asks for a model choice,
/// without choosing a service or pinning a provider-specific model.
#[test]
fn every_readymade_recommends_a_level_and_needs_a_model() {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    let root = here.join("../..").canonicalize().unwrap();
    let archives = root.join("agents/readymade");
    let mut seen = 0;
    for archive in std::fs::read_dir(&archives).unwrap().flatten() {
        let folder = archive.path();
        if !folder.join("archive.toml").exists() {
            continue;
        }
        let manifest: toml::Table = std::fs::read_to_string(folder.join("archive.toml"))
            .unwrap()
            .parse()
            .unwrap();
        let needs = manifest["needs"].as_array().unwrap();
        assert!(
            needs.iter().any(|need| need.as_str() == Some("Model")),
            "{}: no model choice",
            folder.display()
        );
        for agent in std::fs::read_dir(folder.join("Safe/Agents"))
            .unwrap()
            .flatten()
        {
            let settings = agent.path().join("agent.toml");
            let table: toml::Table = std::fs::read_to_string(&settings).unwrap().parse().unwrap();
            let model = table["behavior"]["model"].as_table().unwrap();
            assert!(
                matches!(
                    model.get("level").and_then(toml::Value::as_str),
                    Some("low" | "medium" | "high")
                ),
                "{}: no valid level",
                settings.display()
            );
            for field in ["default", "service", "maker"] {
                assert!(
                    !model.contains_key(field),
                    "{}: chooses {field}",
                    settings.display()
                );
            }
            for provider in ["anthropic", "openai", "openrouter", "local", "ollama"] {
                assert!(
                    model
                        .get(provider)
                        .and_then(|table| table.get("default"))
                        .is_none(),
                    "{}: pins {provider}'s model",
                    settings.display()
                );
            }
            seen += 1;
        }
    }
    assert!(seen > 0, "the readymade audit read no agents");
}
