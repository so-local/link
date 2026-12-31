//! A test asks each of Link's tool servers what it says to a model
//! (`link_repository_check::tool_texts`).

use std::path::Path;

#[test]
fn every_tool_server_of_links_is_asked_what_it_says() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let problems = link_repository_check::tool_texts::problems(&root);
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}
