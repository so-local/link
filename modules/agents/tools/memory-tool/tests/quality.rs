//! The fixed quality baseline: judged sources and queries are data in
//! quality/baseline.toml. Observation uses the ordinary search pipeline.

mod metrics;
mod real;
mod record;
mod scale;
mod standard;

use std::collections::HashSet;
use std::path::{Component, Path};
use std::time::{Instant, UNIX_EPOCH};

use link_actions::value::{Validate, Words};
use link_memory_tool::cli::{
    EvaluationQueryReport, EvaluationReport, EvaluationResult, EvaluationResultMatched,
    EvaluationSplit, EvaluationSuite,
};
use link_memory_tool::{Filter, Index, Kind, parse_time};

fn suite() -> EvaluationSuite {
    parse(include_str!("quality/baseline.toml"))
}

fn parse(text: &str) -> EvaluationSuite {
    let suite: EvaluationSuite = toml::from_str(text).unwrap();
    suite.validate("evaluation").unwrap();
    let mut paths = HashSet::new();
    for doc in &suite.documents {
        assert!(paths.insert(&doc.path), "duplicate source {}", doc.path);
        let mut components = Path::new(&doc.path).components();
        assert!(
            matches!(components.next(), Some(Component::Normal(name)) if name == "memory" || name == "chats")
        );
        assert!(components.all(|part| matches!(part, Component::Normal(_))));
        parse_time(&doc.modified).unwrap();
    }
    let mut ids = HashSet::new();
    for question in &suite.questions {
        assert!(ids.insert(&question.id), "duplicate query {}", question.id);
        let mut judged = HashSet::new();
        for judgment in &question.judgments {
            let doc = suite
                .documents
                .iter()
                .find(|d| d.path == judgment.path)
                .expect("judged source exists");
            assert!(judged.insert(&doc.text), "an exact copy is judged twice");
            assert!(
                doc.text.contains(&judgment.evidence),
                "{}: evidence is in its source",
                question.id
            );
        }
    }
    assert!(
        suite.minimum_first
            <= suite
                .questions
                .iter()
                .filter(|q| q.split == EvaluationSplit::Regression)
                .count() as u64
    );
    suite
}

fn write(root: &Path, suite: &EvaluationSuite) {
    for doc in &suite.documents {
        let path = root.join(&doc.path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, &doc.text).unwrap();
        let modified = parse_time(&doc.modified).unwrap() as u64;
        std::fs::File::options()
            .write(true)
            .open(path)
            .unwrap()
            .set_modified(UNIX_EPOCH + std::time::Duration::from_secs(modified))
            .unwrap();
    }
}

#[test]
fn search_finds_what_it_should_first() {
    let suite = suite();
    let root = link_test_kit::TempDir::new("quality");
    write(&root, &suite);
    let mut index = Index::open(&root, None).unwrap();
    index.refresh().unwrap();
    let report = report(&index, &suite, link_memory_tool::algorithm::current());
    println!("{}", serde_json::to_string(&report).unwrap());
    assert_gates(&suite, &report);
}

fn assert_gates(suite: &EvaluationSuite, report: &EvaluationReport) {
    let regression = || {
        report
            .questions
            .iter()
            .filter(|q| q.split == EvaluationSplit::Regression)
    };
    let first = regression()
        .filter(|q| q.metrics.reciprocal_rank == Some(1.0))
        .count() as u64;
    let evidence = regression()
        .filter(|q| q.metrics.evidence_recall == Some(1.0))
        .count() as u64;
    assert!(
        first >= suite.minimum_first,
        "first-result regression: {first} < {}",
        suite.minimum_first
    );
    assert!(
        evidence >= suite.minimum_evidence,
        "shown-evidence regression: {evidence} < {}",
        suite.minimum_evidence
    );
}

fn report(
    index: &Index,
    suite: &EvaluationSuite,
    algorithm: &link_memory_tool::cli::SearchAlgorithm,
) -> EvaluationReport {
    let mut reports = Vec::new();
    for question in &suite.questions {
        let filter = Filter {
            kind: question.kind.map(|k| Kind::parse(k.word()).unwrap()),
            under: question.under.clone(),
            since: question.since.as_deref().map(|s| parse_time(s).unwrap()),
            until: None,
        };
        let started = Instant::now();
        let (searched, observation) = index
            .reader()
            .search_with_algorithm(&question.query, filter.clone(), 50, algorithm)
            .unwrap();
        let elapsed_us = u64::try_from(started.elapsed().as_micros()).unwrap();
        // The observer preserves the ordinary path's order, source choice,
        // snippets, copy handling, and continuation positions.
        if algorithm == link_memory_tool::algorithm::current() {
            let ordinary = index.search(&question.query, filter, 50).unwrap();
            assert_eq!(
                serde_json::to_value(&searched.hits).unwrap(),
                serde_json::to_value(&ordinary).unwrap()
            );
            assert_eq!(
                searched.hits.iter().map(|h| h.at).collect::<Vec<_>>(),
                ordinary.iter().map(|h| h.at).collect::<Vec<_>>()
            );
        }
        assert_eq!(observation.selected.len(), searched.hits.len());
        let score = metrics::measure(suite, question, &searched.hits, &observation);
        // Every existing exact-copy regression stays a hard assertion.
        let mut texts = HashSet::new();
        for hit in searched.hits.iter().take(3) {
            // Scale reports judge a fixed subset of a generated corpus.
            // The fixed suite still checks every one of its exact copies.
            let Some(document) = suite.documents.iter().find(|d| d.path == hit.path) else {
                continue;
            };
            let text = &document.text;
            assert!(texts.insert(text), "{}: a copy appeared twice", question.id);
        }
        reports.push(EvaluationQueryReport {
            id: question.id.clone(),
            category: question.category.clone(),
            split: question.split,
            elapsed_us,
            stopped: searched.stopped,
            beyond: searched.beyond,
            observation,
            metrics: score,
            results: searched
                .hits
                .iter()
                .map(|hit| EvaluationResult {
                    path: hit.path.clone(),
                    line: u32::try_from(hit.line).unwrap(),
                    snippet: hit.snippet.clone(),
                    matched: EvaluationResultMatched::from_word(hit.matched).unwrap(),
                })
                .collect(),
        });
    }
    let report = EvaluationReport {
        suite: suite.name.clone(),
        cutoff: suite.cutoff,
        questions: reports,
    };
    report.validate("report").unwrap();
    report
}
