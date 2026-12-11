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

/// A readymade's pinned models and its `needs` say the same providers:
/// every agent's `[behavior.model] default` names a hosted provider's
/// prefix (`anthropic/`, `openai/` or `openrouter/`), and its archive's
/// `needs` names that provider, so an owner with only another provider's
/// key is told before the agent starts, never by the agent's first call.
#[test]
fn every_readymades_pinned_model_is_a_provider_its_archive_needs() {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    let root = here.join("../..").canonicalize().unwrap();
    let archives = root.join("agents/readymade");
    let titles = [
        ("anthropic", "Anthropic"),
        ("openai", "OpenAI"),
        ("openrouter", "OpenRouter"),
    ];
    let mut problems = Vec::new();
    let mut pinned = 0;
    for archive in std::fs::read_dir(&archives).unwrap().flatten() {
        let folder = archive.path();
        let Ok(manifest) = std::fs::read_to_string(folder.join("archive.toml")) else {
            continue;
        };
        let name = archive.file_name().to_string_lossy().into_owned();
        let manifest: toml::Table = manifest.parse().unwrap();
        let needs: Vec<&str> = manifest["needs"]
            .as_array()
            .map(|all| all.iter().filter_map(|n| n.as_str()).collect())
            .unwrap_or_default();
        let agents = folder.join("Safe/Agents");
        for agent in std::fs::read_dir(&agents).unwrap().flatten() {
            let settings = agent.path().join("agent.toml");
            let Ok(text) = std::fs::read_to_string(&settings) else {
                continue;
            };
            let table: toml::Table = text.parse().unwrap();
            let Some(model) = table
                .get("behavior")
                .and_then(|b| b.get("model"))
                .and_then(|m| m.get("default"))
                .and_then(|d| d.as_str())
            else {
                continue;
            };
            pinned += 1;
            let who = format!("{name}/{}", agent.file_name().to_string_lossy());
            let prefix = model.split('/').next().unwrap_or_default();
            match titles.iter().find(|(id, _)| *id == prefix) {
                None => problems.push(format!(
                    "{who}: pins {model:?}, which names no hosted provider's prefix"
                )),
                Some((_, title)) if !needs.contains(title) => problems.push(format!(
                    "{who}: pins {model:?} but its archive's needs {needs:?} don't name {title}"
                )),
                Some(_) => {}
            }
        }
    }
    assert!(
        pinned > 0,
        "no readymade agent pins a model: the audit read nothing"
    );
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}
