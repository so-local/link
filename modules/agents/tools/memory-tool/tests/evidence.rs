//! Controlled embeddings prove passage integrity, not real model relevance.

use std::sync::Arc;

use link_memory_tool::Index;
use link_memory_tool::cli::{SearchEngine, SearchEvidenceStrategy};
use link_memory_tool::semantic::Embedder;
use link_test_kit::TempDir;

const QUERY: &str = "migration maintenance window";

struct Disagrees;

impl Embedder for Disagrees {
    fn model(&self) -> &str {
        "controlled-passage-disagreement"
    }

    fn embed(&self, texts: &[String]) -> anyhow::Result<Vec<Vec<f32>>> {
        Ok(texts
            .iter()
            .map(|text| {
                if text == QUERY || text.contains("Sunday at 04:00") {
                    vec![1.0, 0.0]
                } else {
                    vec![0.0, 1.0]
                }
            })
            .collect())
    }
}

#[test]
fn both_engines_keep_their_passages_until_the_algorithm_selects_evidence() {
    let root = TempDir::new("passage-disagreement");
    std::fs::create_dir_all(root.join("memory")).unwrap();
    std::fs::write(
        root.join("memory/migration.md"),
        "# Migration maintenance window\n\nAn archived draft has no approved schedule.\n\n\
         ## Approved window\n\nSunday at 04:00 UTC.\n",
    )
    .unwrap();
    let mut index = Index::open(&root, None).unwrap();
    index.refresh().unwrap();
    index.embed_with(Arc::new(Disagrees)).unwrap();
    while index.embed_pending(8).unwrap() > 0 {}
    let mut algorithm = link_memory_tool::algorithm::current().clone();
    // Isolate retained-candidate selection; context is exercised in context.rs.
    algorithm.context = None;
    algorithm.evidence = SearchEvidenceStrategy::WordsFirst;
    let (reference, before) = index
        .reader()
        .search_with_algorithm(QUERY, None, 1, &algorithm)
        .unwrap();
    assert!(!reference.hits[0].snippet.contains("04:00"));
    assert_eq!(before.words.len(), 1);
    assert_eq!(before.meaning.len(), 1);
    assert_ne!(
        before.words[0].source.passage,
        before.meaning[0].source.passage
    );
    algorithm.evidence = SearchEvidenceStrategy::BestRank;
    let (selected, after) = index
        .reader()
        .search_with_algorithm(QUERY, None, 1, &algorithm)
        .unwrap();
    assert_eq!(before.words, after.words);
    assert_eq!(before.meaning, after.meaning);
    assert_eq!(selected.hits[0].path, reference.hits[0].path);
    assert_eq!(selected.hits[0].matched, "both");
    assert!(selected.hits[0].snippet.contains("Sunday at 04:00"));
    assert_eq!(selected.hits[0].line, 7);
    assert_eq!(after.selected[0].engine, SearchEngine::Meaning);
    assert_eq!(after.selected[0].source, after.meaning[0].source);
    let read = index
        .read(&selected.hits[0].path, selected.hits[0].line, Some(1), None)
        .unwrap()
        .unwrap();
    assert!(read.text.contains("Sunday at 04:00"));
}

#[test]
fn changed_passage_bytes_are_not_shown_as_the_evidence_that_was_ranked() {
    let root = TempDir::new("stale-passage");
    std::fs::create_dir_all(root.join("memory")).unwrap();
    let path = root.join("memory/passport.md");
    std::fs::write(&path, "# Passport\n\nUse form DS82.\n").unwrap();
    let mut index = Index::open(&root, None).unwrap();
    index.refresh().unwrap();
    std::fs::write(&path, "# Passport\n\nUse form DS99.\n").unwrap();
    let (searched, observation) = index.reader().search_observed("passport", None, 1).unwrap();
    assert!(searched.hits.is_empty());
    assert!(!searched.beyond);
    assert_eq!(searched.stale_evidence, 1);
    assert_eq!(observation.stale_evidence, 1);
    assert!(observation.selected.is_empty());
}

#[test]
fn changed_word_evidence_can_fall_back_to_the_retained_meaning_passage() {
    struct ChangesOnQuery(std::path::PathBuf);
    impl Embedder for ChangesOnQuery {
        fn model(&self) -> &str {
            "controlled-source-change"
        }
        fn embed(&self, texts: &[String]) -> anyhow::Result<Vec<Vec<f32>>> {
            Disagrees.embed(texts)
        }
        fn embed_query(&self, query: &str) -> anyhow::Result<Vec<f32>> {
            let text = std::fs::read_to_string(&self.0)?;
            std::fs::write(&self.0, text.replace("archived", "obsolete"))?;
            Disagrees.embed_query(query)
        }
    }
    let root = TempDir::new("retained-evidence-fallback");
    std::fs::create_dir_all(root.join("memory")).unwrap();
    let path = root.join("memory/migration.md");
    std::fs::write(
        &path,
        "# Migration maintenance window\n\nAn archived draft has no approved schedule.\n\n\
         ## Approved window\n\nSunday at 04:00 UTC.\n",
    )
    .unwrap();
    let mut index = Index::open(&root, None).unwrap();
    index.refresh().unwrap();
    index.embed_with(Arc::new(ChangesOnQuery(path))).unwrap();
    while index.embed_pending(8).unwrap() > 0 {}
    let mut algorithm = link_memory_tool::algorithm::current().clone();
    // Isolate retained-candidate selection; context is exercised in context.rs.
    algorithm.context = None;
    algorithm.evidence = SearchEvidenceStrategy::WordsFirst;
    let (searched, observed) = index
        .reader()
        .search_with_algorithm(QUERY, None, 1, &algorithm)
        .unwrap();
    assert_eq!(searched.stale_evidence, 1);
    assert_eq!(observed.stale_evidence, 1);
    assert_eq!(observed.selected[0].engine, SearchEngine::Meaning);
    assert!(searched.hits[0].snippet.contains("Sunday at 04:00"));
    assert_eq!(searched.hits[0].line, 7);
}

#[test]
fn an_index_version_change_during_meaning_preserves_the_word_anchor() {
    struct AdvancesVersion(std::path::PathBuf);
    impl Embedder for AdvancesVersion {
        fn model(&self) -> &str {
            "controlled-index-version-change"
        }
        fn embed(&self, texts: &[String]) -> anyhow::Result<Vec<Vec<f32>>> {
            Disagrees.embed(texts)
        }
        fn embed_query(&self, query: &str) -> anyhow::Result<Vec<f32>> {
            // Advance the indexed document version while leaving the
            // retained passage IDs and bytes alone.
            rusqlite::Connection::open(&self.0)?.execute(
                "UPDATE documents SET hash = CASE WHEN hash = 0 THEN 1 ELSE 0 END
                 WHERE path = 'memory/migration.md'",
                [],
            )?;
            Disagrees.embed_query(query)
        }
    }
    let root = TempDir::new("retained-index-version");
    std::fs::create_dir_all(root.join("memory")).unwrap();
    std::fs::write(
        root.join("memory/migration.md"),
        "# Migration maintenance window\n\nAn archived draft has no approved schedule.\n\n\
         ## Approved window\n\nSunday at 04:00 UTC.\n",
    )
    .unwrap();
    let state = root.join("index.sqlite");
    let mut index = Index::open(&root, Some(&state)).unwrap();
    index.refresh().unwrap();
    index.embed_with(Arc::new(AdvancesVersion(state))).unwrap();
    while index.embed_pending(8).unwrap() > 0 {}
    let mut algorithm = link_memory_tool::algorithm::current().clone();
    // Isolate retained-candidate selection; context is exercised in context.rs.
    algorithm.context = None;
    algorithm.evidence = SearchEvidenceStrategy::WordsFirst;
    let (searched, observed) = index
        .reader()
        .search_with_algorithm(QUERY, None, 1, &algorithm)
        .unwrap();
    assert_ne!(
        observed.words[0].source.document_hash,
        observed.meaning[0].source.document_hash
    );
    assert_eq!(searched.stale_evidence, 1);
    assert_eq!(observed.selected[0].engine, SearchEngine::Meaning);
    assert!(searched.hits[0].snippet.contains("Sunday at 04:00"));
    assert_eq!(searched.hits[0].line, 7);
}
