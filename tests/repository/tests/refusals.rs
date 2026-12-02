//! An error that names the `lnk` command to run next is a refusal, never
//! a bug (the rule is `link_repository_check::refusals`).

use std::path::Path;

#[test]
fn an_expected_error_is_a_refusal() {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    let root = here.join("../..").canonicalize().unwrap();
    let listed = link_repository_check::refusals::Listed::parse(
        &std::fs::read_to_string(here.join("refusals.toml")).unwrap(),
    );
    let found = link_repository_check::refusals::check(
        &root,
        &["core", "packages", "modules", "interop"],
        &[],
        &listed,
    );
    assert!(found.is_empty(), "{}", found.join("\n"));
}
