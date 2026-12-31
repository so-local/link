//! A next step a command gives is one its module declares: the rule is
//! `link_repository_check::nexts`.

use std::path::Path;

#[test]
fn every_next_step_given_is_declared() {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    let root = here.join("../..").canonicalize().unwrap();
    let problems = link_repository_check::nexts::problems(&root);
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}
