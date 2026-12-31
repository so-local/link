//! Search snippets show the indexed evidence and point at its source line.

use link_memory_tool::Index;
use link_test_kit::TempDir;

fn index(text: &str) -> (TempDir, Index) {
    let root = TempDir::new("snippet-source");
    std::fs::create_dir_all(root.join("memory")).unwrap();
    std::fs::write(root.join("memory/note.md"), text).unwrap();
    let mut index = Index::open(&root, None).unwrap();
    index.refresh().unwrap();
    (root, index)
}

#[test]
fn a_title_match_shows_the_body_and_points_at_its_first_line() {
    let (_root, index) = index("# Passport renewal\n\nForm DS-82 and two photos are required.\n");
    let hits = index.search("passport renewal", None, 1).unwrap();
    assert_eq!(hits.len(), 1);
    assert!(hits[0].snippet.contains("DS-82"), "{hits:?}");
    assert_eq!(hits[0].line, 3);
    let read = index
        .read(&hits[0].path, hits[0].line, Some(1), None)
        .unwrap()
        .unwrap();
    assert!(read.text.contains("DS-82"));
}

#[test]
fn a_wrapped_answer_keeps_context_after_its_matching_line() {
    let (_root, index) =
        index("# Garden\n\nPlanting continues after frost.\nUse a raised bed for tomatoes.\n");
    let hits = index.search("plant", None, 1).unwrap();
    assert!(hits[0].snippet.contains("raised bed"), "{hits:?}");
    assert!(hits[0].snippet.contains("**Planting**"), "{hits:?}");
    assert_eq!(hits[0].line, 3);
}

#[test]
fn a_short_query_matches_words_instead_of_substrings() {
    let (_root, index) =
        index("# Policy\n\nThis policy excludes the old item.\nThe item is active.\n");
    let hits = index.search("is", None, 1).unwrap();
    assert_eq!(hits[0].line, 4, "{hits:?}");
    assert!(!hits[0].snippet.contains("**This**"), "{hits:?}");
    assert!(hits[0].snippet.contains("**is**"), "{hits:?}");
}

#[test]
fn accent_folding_and_stemming_use_the_indexs_words() {
    let (_root, index) = index("# Caf\u{e9}\n\nLes caf\u{e9}s ouvrent demain.\n");
    let hits = index.search("cafe", None, 1).unwrap();
    assert_eq!(hits[0].line, 3, "{hits:?}");
    assert!(hits[0].snippet.contains("**caf\u{e9}s**"), "{hits:?}");
}

#[test]
fn a_heading_without_a_body_remains_readable() {
    let (_root, index) = index("# Zebras\n");
    let hits = index.search("zebra", None, 1).unwrap();
    assert!(hits[0].snippet.contains("Zebras"));
    assert_eq!(hits[0].line, 1);
}
