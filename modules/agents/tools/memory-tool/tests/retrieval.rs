//! Controlled retrieval regressions found by the materialized scale workload.

use std::sync::Arc;

use link_memory_tool::{Index, semantic::Embedder};
use link_test_kit::TempDir;

#[test]
fn near_copies_with_distinct_query_evidence_both_remain_available() {
    let root = TempDir::new("query-near-copies");
    std::fs::create_dir_all(root.join("memory")).unwrap();
    let mut shared = "# Reference archive\n\n".to_string();
    for n in 0..40 {
        shared.push_str(&format!(
            "## Shared section {n}\n\nCatalog material number {n}.\n\n"
        ));
    }
    let a =
        format!("{shared}## Meridian retention\n\nThe Meridian retention period is seven years.\n");
    let b =
        format!("{shared}## Meridian retention\n\nThe Meridian retention period is nine years.\n");
    std::fs::write(root.join("memory/a.md"), &a).unwrap();
    std::fs::write(root.join("memory/b.md"), &b).unwrap();
    let mut index = Index::open(&root, None).unwrap();
    index.refresh().unwrap();
    let query = "Meridian retention";
    let hits = index.search(query, None, 10).unwrap();
    assert_eq!(
        hits.len(),
        2,
        "a changed relevant passage must not be hidden"
    );
    assert!(hits.iter().any(|h| h.snippet.contains("seven years")));
    assert!(hits.iter().any(|h| h.snippet.contains("nine years")));
    std::fs::write(root.join("memory/copy.md"), &a).unwrap();
    index.refresh().unwrap();
    let hits = index.search(query, None, 10).unwrap();
    assert_eq!(hits.len(), 2, "the exact copy still appears once");
    let copied = hits
        .iter()
        .find(|h| h.snippet.contains("seven years"))
        .unwrap();
    assert_eq!(copied.copies.len(), 1);
    let page = index
        .reader()
        .search_from(query, None, hits[0].at, 10)
        .unwrap();
    assert_eq!(page.hits.len(), 1);
    assert_ne!(page.hits[0].path, hits[0].path);
}

struct Crowded;

impl Embedder for Crowded {
    fn model(&self) -> &str {
        // Use the normal first-dimension adapter with controlled vectors.
        link_memory_tool::semantic::DEFAULT_MODEL
    }
    fn embed(&self, texts: &[String]) -> anyhow::Result<Vec<Vec<f32>>> {
        let dimensions = link_memory_tool::opinions::Opinions::default().dimensions as usize;
        Ok(texts
            .iter()
            .map(|text| {
                if text == "unseen concept query" {
                    let mut vector = vec![0.01; dimensions];
                    vector[0] = 1.0;
                    vector
                } else if text.contains("Distinct marker") {
                    let mut vector = vec![0.01; dimensions];
                    vector[0] = 1.0;
                    vector[1] = -0.01;
                    vector
                } else {
                    let mut vector = vec![1.0; dimensions];
                    vector[0] = 0.00001;
                    vector
                }
            })
            .collect())
    }
}

#[test]
fn repeated_coarse_codes_do_not_hide_a_better_distinct_meaning_match() {
    let root = TempDir::new("meaning-code-crowding");
    std::fs::create_dir_all(root.join("memory")).unwrap();
    for n in 0..link_memory_tool::limits::limits().rescore + 16 {
        std::fs::write(
            root.join(format!("memory/noise-{n}.md")),
            format!("# Noise {n}\n\nCatalog record number {n}.\n"),
        )
        .unwrap();
    }
    std::fs::write(
        root.join("memory/needle.md"),
        "# Correct record\n\nDistinct marker ready.\n",
    )
    .unwrap();
    let mut index = Index::open(&root, None).unwrap();
    index.refresh().unwrap();
    index.embed_with(Arc::new(Crowded)).unwrap();
    while index.embed_pending(128).unwrap() > 0 {}
    let (result, observed) = index
        .reader()
        .search_observed("unseen concept query", None, 5)
        .unwrap();
    assert!(observed.words.is_empty());
    assert_eq!(result.hits[0].path, "memory/needle.md");
    let slot = 16 + u64::from(index.opinions().dimensions);
    assert!(index.small_read() <= link_memory_tool::limits::limits().rescore as u64 * slot);
}

/// Vectors where a passage mentioning "near" sits nearer the query than
/// any other, each with its own code, and one mentioning "faint" sits
/// farther but still matches.
struct Folders;

impl Embedder for Folders {
    fn model(&self) -> &str {
        link_memory_tool::semantic::DEFAULT_MODEL
    }
    fn embed(&self, texts: &[String]) -> anyhow::Result<Vec<Vec<f32>>> {
        let dimensions = link_memory_tool::opinions::Opinions::default().dimensions as usize;
        Ok(texts
            .iter()
            .map(|text| {
                let mut vector = vec![-0.01; dimensions];
                vector[0] = 1.0;
                if text == "unseen concept query" {
                    return vector;
                }
                if text.contains("faint") {
                    // Most bits differ from the query's code.
                    for v in vector.iter_mut().skip(1).take(dimensions / 2) {
                        *v = 0.01;
                    }
                    return vector;
                }
                // A distinct code for each near passage, all close.
                let n: usize = text
                    .split_whitespace()
                    .find_map(|w| w.parse().ok())
                    .unwrap_or(0);
                for bit in 0..12 {
                    if n >> bit & 1 == 1 {
                        vector[1 + bit] = 0.01;
                    }
                }
                vector
            })
            .collect())
    }
}

#[test]
fn a_folder_filter_finds_a_meaning_match_past_the_global_shortlist() {
    let root = TempDir::new("meaning-filtered");
    std::fs::create_dir_all(root.join("memory/elsewhere")).unwrap();
    std::fs::create_dir_all(root.join("memory/wanted")).unwrap();
    for n in 0..link_memory_tool::limits::limits().rescore + 16 {
        std::fs::write(
            root.join(format!("memory/elsewhere/near-{n}.md")),
            format!("# Near\n\nnear record {n}\n"),
        )
        .unwrap();
    }
    std::fs::write(
        root.join("memory/wanted/faint.md"),
        "# Wanted\n\nfaint record\n",
    )
    .unwrap();
    let mut index = Index::open(&root, None).unwrap();
    index.refresh().unwrap();
    index.embed_with(Arc::new(Folders)).unwrap();
    while index.embed_pending(256).unwrap() > 0 {}
    let filter = link_memory_tool::Filter {
        under: Some("memory/wanted".into()),
        ..link_memory_tool::Filter::default()
    };
    let (result, observed) = index
        .reader()
        .search_observed("unseen concept query", filter, 5)
        .unwrap();
    assert!(observed.words.is_empty());
    assert_eq!(
        result.hits.first().map(|h| h.path.as_str()),
        Some("memory/wanted/faint.md"),
        "the only match in the folder"
    );
}

/// Vectors at a set cosine from the query: a passage mentioning "closest"
/// at 0.95, any other at 0.90.
struct Cosines;

impl Embedder for Cosines {
    fn model(&self) -> &str {
        link_memory_tool::semantic::DEFAULT_MODEL
    }
    fn embed(&self, texts: &[String]) -> anyhow::Result<Vec<Vec<f32>>> {
        let dimensions = link_memory_tool::opinions::Opinions::default().dimensions as usize;
        Ok(texts
            .iter()
            .map(|text| {
                let mut vector = vec![0.0; dimensions];
                vector[0] = 1.0;
                vector[1] = match (text.as_str(), text.contains("closest")) {
                    ("unseen concept query", _) => 0.0,
                    (_, true) => 0.3287,
                    (_, false) => 0.4843,
                };
                vector
            })
            .collect())
    }
}

#[test]
fn a_newer_document_never_outranks_a_clearly_closer_meaning() {
    let root = TempDir::new("meaning-recency");
    std::fs::create_dir_all(root.join("memory")).unwrap();
    let old = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_600_000_000);
    let new = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_780_000_000);
    for (name, text, modified) in [
        ("closest", "closest record", old),
        ("later-a", "later record", new),
        ("later-b", "later record too", new),
    ] {
        let path = root.join(format!("memory/{name}.md"));
        std::fs::write(&path, format!("# Record\n\n{text}\n")).unwrap();
        std::fs::File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(modified)
            .unwrap();
    }
    let mut index = Index::open(&root, None).unwrap();
    index.refresh().unwrap();
    index.embed_with(Arc::new(Cosines)).unwrap();
    while index.embed_pending(256).unwrap() > 0 {}
    let (result, observed) = index
        .reader()
        .search_observed(
            "unseen concept query",
            link_memory_tool::Filter::default(),
            5,
        )
        .unwrap();
    assert!(observed.words.is_empty());
    assert_eq!(
        result.hits.first().map(|h| h.path.as_str()),
        Some("memory/closest.md"),
        "a cosine of 0.95 beats 0.90, however much newer"
    );
}
