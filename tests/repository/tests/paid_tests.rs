//! Paid calls only by name: a test's file that reads a model provider's
//! key holds a test ignored as paid (the rule is
//! `link_repository_check::paid_tests`, its settings `paid-tests.toml`).

use std::path::Path;

use link_repository_check::paid_tests::{Listed, Paid, check};

/// A test's file in the shape of one that called a provider in any plain
/// run: a live twin of each case reading the key, and no ignore. The
/// key's name is put in by [`live`], so this file reads none itself.
const LIVE: &str = r#"
fn credential() -> Option<Secret> {
    Secret::from_env("{key}")
}

mod a_case {
    #[test]
    fn scripted() {}

    #[test]
    fn live() {}
}
"#;

/// [`LIVE`] reading Anthropic's key.
fn live() -> String {
    LIVE.replace("{key}", "ANTHROPIC_API_KEY")
}

// The rule's test of itself first: it refuses the live twin unignored and
// takes it once ignored as paid.
#[test]
fn a_test_reading_a_providers_key_is_ignored_as_paid() {
    let paid = Paid::new(&Listed::default());
    let live = live();
    let refused = paid.refused("service/tests/accounting.rs", &live);
    assert_eq!(refused.len(), 1, "{refused:?}");
    assert!(
        refused[0].starts_with("service/tests/accounting.rs:3: reads ANTHROPIC_API_KEY"),
        "{refused:?}"
    );
    let ignored = live.replace(
        "    #[test]\n    fn live",
        "    #[test]\n    #[ignore = \"a paid Anthropic call: run by name with --ignored\"]\n    fn live",
    );
    assert!(
        paid.refused("service/tests/accounting.rs", &ignored)
            .is_empty()
    );
    // A program's own code is no test's.
    assert!(paid.refused("service/src/upstream.rs", &live).is_empty());
    assert!(
        !paid
            .refused("service/src/upstream/tests.rs", &live)
            .is_empty()
    );
}

/// A key removed from a child's environment, set to a made-up value or
/// only named is no read; a fixture's settings naming it is one, and a
/// workspace's own variable counts too.
#[test]
fn only_a_read_counts() {
    let paid = Paid::new(&Listed::default());
    let kept = "command.env_remove(\"ANTHROPIC_API_KEY\");\n\
                command.env(\"OPENAI_API_KEY\", \"sk-made-up\");\n\
                // std::env::var(\"OPENROUTER_API_KEY\")\n\
                assert!(said.contains(\"ANTHROPIC_API_KEY\"));\n";
    assert!(paid.refused("tests/up.rs", kept).is_empty());
    let settings =
        "[anthropic]\nsecret = \"ANTHROPIC_API_KEY\"\nother = \"ANTHROPIC_API_KEY or none\"\n";
    assert_eq!(paid.reads("tests/one_box.toml", settings).len(), 1);
    let switch = "let on = std::env::var_os(\"MODEL_CALLS_ON\").is_some();\n";
    assert!(paid.reads("tests/live.rs", switch).is_empty());
    let added = Paid::new(&Listed::parse("variables = [\"MODEL_CALLS_ON\"]\n"));
    assert_eq!(added.reads("tests/live.rs", switch).len(), 1);
}

#[test]
fn no_test_pays_a_provider_in_a_plain_run() {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    let root = here.join("../..").canonicalize().unwrap();
    let problems = check(&root, &[], &Listed::default());
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}
