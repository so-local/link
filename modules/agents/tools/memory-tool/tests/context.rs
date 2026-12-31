//! Neighboring source context retains identity, bounds, and truthful lines.

use link_memory_tool::Index;
use link_memory_tool::cli::EvaluationAlgorithms;
use link_test_kit::TempDir;
use std::sync::Arc;

const TEXT: &str = "# Satellite servicing\n\nThe archived satellite servicing draft is pending.\n\n## Approved window\n\nServicing starts Sunday at 04:00 UTC.\n\n## Checklist\n\nBring two spare batteries.\n";

fn algorithm() -> link_memory_tool::cli::SearchAlgorithm {
    let trials: EvaluationAlgorithms =
        toml::from_str(include_str!("quality/context-algorithms.toml")).unwrap();
    trials.algorithms.into_iter().next().unwrap().algorithm
}

fn open(root: &std::path::Path, text: &str) -> Index {
    std::fs::create_dir_all(root.join("memory")).unwrap();
    std::fs::write(root.join("memory/servicing.md"), text).unwrap();
    let mut index = Index::open(root, None).unwrap();
    index.refresh().unwrap();
    index
}

#[test]
fn adjacent_context_recovers_an_answer_without_changing_engine_candidates() {
    let root = TempDir::new("context-answer");
    let index = open(&root, TEXT);
    let expanded = algorithm();
    let mut reference = expanded.clone();
    reference.context = None;
    let search = |algorithm| {
        index
            .reader()
            .search_with_algorithm("satellite servicing", None, 1, algorithm)
            .unwrap()
    };
    let (before, original) = search(&reference);
    assert!(!before.hits[0].snippet.contains("04:00"));
    let (after, observed) = search(&expanded);
    assert!(after.hits[0].snippet.contains("04:00"));
    assert!(!after.hits[0].snippet.contains("batteries"));
    assert_eq!(observed.words, original.words);
    assert_eq!(observed.meaning, original.meaning);
    assert_eq!(observed.selected, original.selected);
    assert_eq!(observed.context.len(), 1);
    assert_eq!(
        observed.context[0].source.document,
        observed.selected[0].source.document
    );
    assert_ne!(
        observed.context[0].source.passage,
        observed.selected[0].source.passage
    );
    assert_eq!(after.hits[0].path, before.hits[0].path);
    assert_eq!(after.hits[0].line, 3);
    assert_eq!(
        TEXT.lines().nth(after.hits[0].line - 1).unwrap(),
        after.hits[0]
            .snippet
            .lines()
            .next()
            .unwrap()
            .replace("**", "")
    );
    let mut larger = expanded.clone();
    larger.context.as_mut().unwrap().passages = 2;
    let (two, observed) = search(&larger);
    assert!(two.hits[0].snippet.contains("batteries"));
    assert_eq!(observed.context.len(), 2);
}

#[test]
fn a_byte_bound_does_not_expand_across_a_large_gap() {
    let root = TempDir::new("context-byte-bound");
    let text = TEXT.replace(
        "\n\n## Approved",
        &format!("{}## Approved", "\n".repeat(32_768)),
    );
    let index = open(&root, &text);
    let (result, observed) = index
        .reader()
        .search_with_algorithm("satellite servicing", None, 1, &algorithm())
        .unwrap();
    assert!(observed.context.is_empty());
    assert!(!result.hits[0].snippet.contains("04:00"));
    assert_eq!(result.stale_evidence, 0);
}

#[test]
fn changed_neighbor_or_gap_bytes_leave_valid_original_evidence_available() {
    for changed in [
        TEXT.replace("Sunday", "Monday"),
        TEXT.replace("\n\n## Approved", "\nx## Approved"),
        TEXT.replace("\n\n## Approved", "\n ## Approved"),
    ] {
        let root = TempDir::new("context-stale");
        let index = open(&root, TEXT);
        std::fs::write(root.join("memory/servicing.md"), changed).unwrap();
        let (result, observed) = index
            .reader()
            .search_with_algorithm("satellite servicing", None, 1, &algorithm())
            .unwrap();
        assert_eq!(result.hits.len(), 1);
        assert!(result.hits[0].snippet.contains("pending"));
        assert!(!result.hits[0].snippet.contains("04:00"));
        assert!(observed.context.is_empty());
        assert_eq!(result.stale_evidence, 1);
    }
}

struct Chooses(&'static str);

impl link_memory_tool::semantic::Embedder for Chooses {
    fn model(&self) -> &str {
        "context-order-stand-in"
    }
    fn embed(&self, texts: &[String]) -> anyhow::Result<Vec<Vec<f32>>> {
        Ok(texts
            .iter()
            .map(|text| {
                if text == "satellite servicing" || text.contains(self.0) {
                    vec![1.0, 0.0]
                } else {
                    vec![0.0, 1.0]
                }
            })
            .collect())
    }
}

#[test]
fn both_engines_forward_evidence_fits_with_one_unscored_gap() {
    let root = TempDir::new("context-forward");
    let mut index = open(&root, TEXT);
    index
        .embed_with(Arc::new(Chooses("two spare batteries")))
        .unwrap();
    while index.embed_pending(8).unwrap() > 0 {}
    let (result, observed) = index
        .reader()
        .search_with_algorithm("satellite servicing", None, 1, &algorithm())
        .unwrap();
    assert_ne!(
        observed.words[0].source.passage,
        observed.meaning[0].source.passage
    );
    assert!(result.hits[0].snippet.contains("batteries"));
    assert!(result.hits[0].snippet.contains("pending"));
    assert_eq!(observed.context.len(), 2);
    assert_eq!(result.hits[0].line, 3);
}

#[test]
fn both_engines_backward_evidence_keeps_the_excerpt_start_line() {
    let root = TempDir::new("context-backward");
    let text = TEXT
        .replace("# Satellite servicing", "# Servicing record")
        .replace(
            "The archived satellite servicing draft",
            "The archived draft",
        )
        .replace("Bring two", "The satellite servicing team brings two");
    let mut index = open(&root, &text);
    index
        .embed_with(Arc::new(Chooses("archived draft")))
        .unwrap();
    while index.embed_pending(8).unwrap() > 0 {}
    let (result, observed) = index
        .reader()
        .search_with_algorithm("satellite servicing", None, 1, &algorithm())
        .unwrap();
    assert!(observed.words[0].line > observed.meaning[0].line);
    assert!(result.hits[0].snippet.contains("batteries"));
    assert!(result.hits[0].snippet.contains("pending"));
    assert_eq!(result.hits[0].line, 3);
}
