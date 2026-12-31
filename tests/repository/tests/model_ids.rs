//! No retired or misspelled model in a tracked file, and Link's own
//! specifications name roles: a file whose subject is one is listed in
//! `model-ids.toml`, which may shrink, never grow (the rule is
//! `link_repository_check::model_ids`).

use std::path::Path;

#[test]
fn no_retired_or_misspelled_model_and_links_choices_name_roles() {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    let root = here.join("../..").canonicalize().unwrap();
    let problems = link_repository_check::model_ids::check(&root, &here.join("model-ids.toml"));
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

/// Link's own specification names a role; another file's choice is the
/// lint's alone.
#[test]
fn an_own_specifications_choice_names_a_role() {
    let typed = "[model.anthropic]\ndefault = \"claude-sonnet-5-6\"\n";
    assert_eq!(
        link_repository_check::model_ids::refused("agents/readymade/coder/agent.toml", typed).len(),
        1
    );
    assert!(link_repository_check::model_ids::refused("docs/agent.toml", typed).is_empty());
    let role = "[model.anthropic]\ndefault = \"coding\"\n";
    assert!(
        link_repository_check::model_ids::refused("agents/readymade/coder/agent.toml", role)
            .is_empty()
    );
}
