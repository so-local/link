//! Measures retrieval separately from ordering and the evidence shown.

use std::collections::{HashMap, HashSet};

use link_memory_tool::Hit;
use link_memory_tool::cli::{
    EvaluationMetrics, EvaluationQuestion, EvaluationSuite, SearchObservation, SearchSemanticState,
};

/// Exact copies count as one relevant source. Near copies retain their
/// own identity because the changed sentence can contain the answer.
fn canonical<'a>(suite: &'a EvaluationSuite, path: &'a str) -> &'a str {
    let Some(document) = suite.documents.iter().find(|d| d.path == path) else {
        return path;
    };
    &suite
        .documents
        .iter()
        .find(|d| d.text == document.text)
        .expect("source itself")
        .path
}

pub(super) fn plain(text: &str) -> String {
    text.replace("**", "")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

pub(super) fn measure(
    suite: &EvaluationSuite,
    question: &EvaluationQuestion,
    hits: &[Hit],
    observed: &SearchObservation,
) -> EvaluationMetrics {
    let expected: HashMap<_, _> = question
        .judgments
        .iter()
        .map(|j| (canonical(suite, &j.path), j))
        .collect();
    let cutoff = usize::from(suite.cutoff);
    if expected.is_empty() {
        return EvaluationMetrics {
            words_recall: None,
            meaning_recall: None,
            union_recall: None,
            candidate_evidence_recall: None,
            expanded_evidence_recall: None,
            result_recall: None,
            ndcg: None,
            reciprocal_rank: None,
            evidence_recall: None,
            unexpected_results: hits.len().min(cutoff) as u64,
        };
    }
    let relevant = |paths: &HashSet<&str>| {
        paths.iter().filter(|p| expected.contains_key(**p)).count() as f64 / expected.len() as f64
    };
    let words: HashSet<_> = observed
        .words
        .iter()
        .map(|c| canonical(suite, &c.path))
        .collect();
    let meaning: HashSet<_> = observed
        .meaning
        .iter()
        .map(|c| canonical(suite, &c.path))
        .collect();
    let union = words.union(&meaning).copied().collect();
    let has_quote = |path: &str, start: u64, end: u64| {
        let Some(judgment) = expected.get(canonical(suite, path)) else {
            return false;
        };
        let text = &suite
            .documents
            .iter()
            .find(|d| d.path == path)
            .unwrap()
            .text;
        if end > text.len() as u64 || start > end {
            return false;
        }
        plain(&String::from_utf8_lossy(
            &text.as_bytes()[start as usize..end as usize],
        ))
        .contains(&plain(&judgment.evidence))
    };
    let candidates: HashSet<_> = observed
        .words
        .iter()
        .chain(&observed.meaning)
        .filter(|c| has_quote(&c.path, c.source.start, c.source.end))
        .map(|c| canonical(suite, &c.path))
        .collect();
    let mut expanded = candidates.clone();
    expanded.extend(
        observed
            .context
            .iter()
            .filter(|c| has_quote(&c.path, c.source.start, c.source.end))
            .map(|c| canonical(suite, &c.path)),
    );
    let mut seen = HashSet::new();
    let mut evidence = HashSet::new();
    let mut dcg = 0.0;
    let mut reciprocal_rank = 0.0;
    for (rank, hit) in hits.iter().enumerate() {
        let path = canonical(suite, &hit.path);
        let judgment = expected.get(path);
        if reciprocal_rank == 0.0 && judgment.is_some() {
            reciprocal_rank = 1.0 / (rank + 1) as f64;
        }
        if rank >= cutoff || !seen.insert(path) {
            continue;
        }
        if let Some(judgment) = judgment {
            dcg += (2_f64.powi(i32::from(judgment.grade)) - 1.0) / ((rank + 2) as f64).log2();
            if plain(&hit.snippet).contains(&plain(&judgment.evidence)) {
                evidence.insert(path);
            }
        }
    }
    let mut grades: Vec<_> = expected.values().map(|j| j.grade).collect();
    grades.sort_unstable_by(|a, b| b.cmp(a));
    let ideal: f64 = grades
        .iter()
        .take(cutoff)
        .enumerate()
        .map(|(rank, grade)| (2_f64.powi(i32::from(*grade)) - 1.0) / ((rank + 2) as f64).log2())
        .sum();
    EvaluationMetrics {
        words_recall: Some(relevant(&words)),
        meaning_recall: (observed.semantic_state == SearchSemanticState::On)
            .then(|| relevant(&meaning)),
        union_recall: Some(relevant(&union)),
        candidate_evidence_recall: Some(relevant(&candidates)),
        expanded_evidence_recall: Some(relevant(&expanded)),
        result_recall: Some(relevant(&seen)),
        ndcg: Some(dcg / ideal),
        reciprocal_rank: Some(reciprocal_rank),
        evidence_recall: Some(evidence.len() as f64 / expected.len() as f64),
        unexpected_results: 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use link_memory_tool::Kind;
    use link_memory_tool::cli::{
        EvaluationSplit, SearchCandidate, SearchEngine, SearchSource, SearchSourceKind,
    };

    fn suite() -> EvaluationSuite {
        toml::from_str(
            r#"
name = "metrics"
cutoff = 2
minimum_first = 0
minimum_evidence = 0
[[documents]]
path = "memory/a.md"
modified = "2026-01-01"
text = "Approved decision."
[[documents]]
path = "memory/a-copy.md"
modified = "2026-01-01"
text = "Approved decision."
[[documents]]
path = "memory/b.md"
modified = "2026-01-01"
text = "Earlier proposal."
[[questions]]
id = "decision"
query = "approved decision"
category = "decision"
split = "regression"
[[questions.judgments]]
path = "memory/a.md"
grade = 3
evidence = "Approved decision."
[[questions.judgments]]
path = "memory/b.md"
grade = 1
evidence = "Earlier proposal."
"#,
        )
        .unwrap()
    }

    fn hit(path: &str, snippet: &str) -> Hit {
        Hit {
            path: path.into(),
            kind: Kind::File,
            title: path.into(),
            modified: 0,
            snippet: snippet.into(),
            matched: "words",
            line: 1,
            best_line: None,
            copies: Vec::new(),
            at: 0,
        }
    }

    fn observation() -> SearchObservation {
        SearchObservation {
            stages: link_memory_tool::cli::SearchStages {
                words_us: 0,
                embed_us: 0,
                scan_us: 0,
                rescore_us: 0,
                show_us: 0,
            },
            words: vec![SearchCandidate {
                path: "memory/a.md".into(),
                line: 1,
                score: 1.0,
                rank: 1,
                engine: SearchEngine::Words,
                source: SearchSource {
                    kind: SearchSourceKind::Text,
                    document: 1,
                    passage: 1,
                    start: 0,
                    end: 18,
                    hash: "0000000000000000".into(),
                    document_hash: "0000000000000000".into(),
                },
            }],
            meaning: vec![SearchCandidate {
                path: "memory/b.md".into(),
                line: 1,
                score: 0.5,
                rank: 1,
                engine: SearchEngine::Meaning,
                source: SearchSource {
                    kind: SearchSourceKind::Text,
                    document: 2,
                    passage: 2,
                    start: 0,
                    end: 17,
                    hash: "0000000000000000".into(),
                    document_hash: "0000000000000000".into(),
                },
            }],
            semantic_state: SearchSemanticState::On,
            semantic_model: Some("fake".into()),
            semantic_error: None,
            selected: Vec::new(),
            context: Vec::new(),
            stale_evidence: 0,
        }
    }

    #[test]
    fn grades_ordering_evidence_and_each_engine_separately() {
        let suite = suite();
        let question = &suite.questions[0];
        let perfect = [
            hit("memory/a.md", "**Approved** decision."),
            hit("memory/b.md", "Earlier proposal."),
        ];
        let score = measure(&suite, question, &perfect, &observation());
        assert_eq!(score.ndcg, Some(1.0));
        assert_eq!(score.evidence_recall, Some(1.0));
        assert_eq!(score.words_recall, Some(0.5));
        assert_eq!(score.meaning_recall, Some(0.5));
        assert_eq!(score.union_recall, Some(1.0));
        let reversed = [
            hit("memory/b.md", "Wrong excerpt."),
            hit("memory/a.md", "Approved decision."),
        ];
        let score = measure(&suite, question, &reversed, &observation());
        let expected = (1.0 + 7.0 / 3_f64.log2()) / (7.0 + 1.0 / 3_f64.log2());
        assert!((score.ndcg.unwrap() - expected).abs() < 1e-12);
        assert_eq!(score.evidence_recall, Some(0.5));
    }

    #[test]
    fn copies_do_not_inflate_recall_or_gain() {
        let suite = suite();
        let repeated = [
            hit("memory/a-copy.md", "Approved decision."),
            hit("memory/a.md", "Approved decision."),
        ];
        let score = measure(&suite, &suite.questions[0], &repeated, &observation());
        assert_eq!(score.result_recall, Some(0.5));
        assert!(score.ndcg.unwrap() < 1.0);
        assert_eq!(score.evidence_recall, Some(0.5));
    }

    #[test]
    fn unavailable_meaning_and_no_answer_remain_explicit() {
        let suite = suite();
        let mut observed = observation();
        observed.meaning.clear();
        observed.semantic_state = SearchSemanticState::Off;
        let missed = measure(&suite, &suite.questions[0], &[], &observed);
        assert_eq!(missed.meaning_recall, None);
        assert_eq!(missed.result_recall, Some(0.0));
        assert_eq!(missed.ndcg, Some(0.0));
        assert_eq!(missed.reciprocal_rank, Some(0.0));
        let mut question = suite.questions[0].clone();
        question.split = EvaluationSplit::HeldOut;
        question.judgments.clear();
        let negative = measure(
            &suite,
            &question,
            &[hit("memory/b.md", "Earlier proposal.")],
            &observed,
        );
        assert_eq!(negative.ndcg, None);
        assert_eq!(negative.words_recall, None);
        assert_eq!(negative.unexpected_results, 1);
    }
}
