//! No tracked file is larger than `sizes.toml`'s limit but those it holds
//! (`link_repository_check::sizes`), which the private workspace runs on
//! its own tree too.

use std::path::Path;

#[test]
fn no_tracked_file_is_larger_than_the_limit() {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    let sizes = link_repository_check::sizes::Sizes::read(&here.join("sizes.toml"));
    let problems = link_repository_check::sizes::problems(&here.join("../.."), &sizes);
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}
