//! Rank fusion retains source evidence; passage selection follows fusion.

use crate::cli::{
    SearchAlgorithm, SearchCandidate, SearchContribution, SearchEngine, SearchEvidenceStrategy,
    SearchFused, SearchPassageEvidence,
};
use anyhow::{Result, ensure};
use link_actions::value::Validate;

/// The ordinary search's algorithm, declared separately from retrieval.
pub fn current() -> &'static SearchAlgorithm {
    static ALGORITHM: std::sync::LazyLock<SearchAlgorithm> = std::sync::LazyLock::new(|| {
        parse(include_str!("algorithm.toml")).expect("the declared algorithm is valid")
    });
    &ALGORITHM
}

/// Read the algorithm through the same typed validation used by search.
pub fn parse(text: &str) -> Result<SearchAlgorithm> {
    let algorithm = toml::from_str(text)?;
    validate(&algorithm)?;
    Ok(algorithm)
}

pub(crate) fn validate(algorithm: &SearchAlgorithm) -> Result<()> {
    algorithm.validate("algorithm")?;
    ensure!(
        algorithm.rank_offset.is_finite()
            && algorithm.words_weight.is_finite()
            && algorithm.meaning_weight.is_finite()
            && algorithm.recency.words.is_finite()
            && algorithm.recency.meaning.is_finite(),
        "algorithm values must be finite"
    );
    ensure!(
        algorithm.words_weight > 0.0 || algorithm.meaning_weight > 0.0,
        "at least one engine must contribute"
    );
    Ok(())
}

/// Each engine votes once per document. Shared passage identities retain
/// both contributions without creating another passage or another vote.
pub fn combine(
    words: &[SearchCandidate],
    meaning: &[SearchCandidate],
    algorithm: &SearchAlgorithm,
) -> Vec<SearchFused> {
    let mut fused: Vec<SearchFused> = Vec::new();
    for candidate in words.iter().chain(meaning) {
        let weight = match candidate.engine {
            SearchEngine::Words => algorithm.words_weight,
            SearchEngine::Meaning => algorithm.meaning_weight,
        };
        if weight == 0.0 {
            continue;
        }
        let document = candidate.source.document;
        let at = match fused.iter().position(|f| f.document == document) {
            Some(at) => at,
            None => {
                fused.push(SearchFused {
                    document,
                    score: 0.0,
                    passages: Vec::new(),
                });
                fused.len() - 1
            }
        };
        let found = &mut fused[at];
        if found.passages.iter().any(|passage| {
            passage
                .contributions
                .iter()
                .any(|c| c.engine == candidate.engine)
        }) {
            continue;
        }
        found.score += weight / (algorithm.rank_offset + f64::from(candidate.rank));
        let at = match found.passages.iter().position(|p| {
            p.source == candidate.source && p.path == candidate.path && p.line == candidate.line
        }) {
            Some(at) => at,
            None => {
                found.passages.push(SearchPassageEvidence {
                    path: candidate.path.clone(),
                    line: candidate.line,
                    source: candidate.source.clone(),
                    contributions: Vec::new(),
                });
                found.passages.len() - 1
            }
        };
        found.passages[at].contributions.push(SearchContribution {
            engine: candidate.engine,
            rank: candidate.rank,
            score: candidate.score,
        });
    }
    // Stable ties retain the same word-list then meaning-list order as
    // the reference reciprocal rank fusion.
    fused.sort_by(|a, b| b.score.total_cmp(&a.score));
    fused
}

/// Order retained passages without comparing scores from different engines.
/// Best rank breaks equal ranks by meaning, then by indexed source position.
pub(crate) fn order(passages: &mut [SearchPassageEvidence], strategy: SearchEvidenceStrategy) {
    let key = |p: &SearchPassageEvidence| priority(contribution(p, strategy), strategy);
    passages.sort_by_key(|p| (key(p), p.line, p.source.passage));
}

pub(crate) fn contribution(
    passage: &SearchPassageEvidence,
    strategy: SearchEvidenceStrategy,
) -> &SearchContribution {
    passage
        .contributions
        .iter()
        .min_by_key(|c| priority(c, strategy))
        .expect("a retained passage has a contribution")
}

fn priority(c: &SearchContribution, strategy: SearchEvidenceStrategy) -> (u32, u32) {
    match strategy {
        SearchEvidenceStrategy::WordsFirst => (u32::from(c.engine != SearchEngine::Words), c.rank),
        SearchEvidenceStrategy::MeaningFirst => {
            (u32::from(c.engine != SearchEngine::Meaning), c.rank)
        }
        SearchEvidenceStrategy::BestRank => (c.rank, u32::from(c.engine != SearchEngine::Meaning)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli::{SearchSource, SearchSourceKind};

    fn reference() -> SearchAlgorithm {
        let trials: crate::cli::EvaluationAlgorithms =
            toml::from_str(include_str!("../tests/quality/algorithms.toml")).unwrap();
        trials
            .algorithms
            .into_iter()
            .find(|trial| trial.name == "reference")
            .expect("the frozen reference algorithm")
            .algorithm
    }

    fn candidate(document: u64, passage: u64, engine: SearchEngine, rank: u32) -> SearchCandidate {
        SearchCandidate {
            path: format!("memory/{document}.md"),
            line: 1,
            score: 1.0,
            rank,
            engine,
            source: SearchSource {
                kind: SearchSourceKind::Text,
                document,
                passage,
                start: 0,
                end: 20,
                hash: "0000000000000007".into(),
                document_hash: "0000000000000009".into(),
            },
        }
    }

    #[test]
    fn equal_weights_preserve_the_reference_document_ranking() {
        let words = [1, 2, 3];
        let meaning = [3, 1, 4];
        let make = |ids: &[i64], engine| {
            ids.iter()
                .enumerate()
                .map(|(rank, id)| candidate(*id as u64, *id as u64, engine, rank as u32 + 1))
                .collect::<Vec<_>>()
        };
        let found = combine(
            &make(&words, SearchEngine::Words),
            &make(&meaning, SearchEngine::Meaning),
            &reference(),
        );
        let expected = crate::semantic::fuse(&words, &meaning);
        assert_eq!(found.len(), expected.len());
        for (found, expected) in found.iter().zip(&expected) {
            assert_eq!(found.document as i64, expected.0);
            assert_eq!(found.score, expected.1);
        }
    }

    #[test]
    fn shared_passages_keep_both_contributions_and_each_engine_votes_once() {
        let words = candidate(1, 10, SearchEngine::Words, 1);
        let meaning = candidate(1, 10, SearchEngine::Meaning, 1);
        let mut repeated = words.clone();
        repeated.source.passage = 11;
        repeated.rank = 2;
        let fused = combine(&[words, repeated], &[meaning], &reference());
        assert_eq!(fused.len(), 1);
        assert_eq!(fused[0].passages.len(), 1);
        assert_eq!(fused[0].passages[0].contributions.len(), 2);
        assert_eq!(fused[0].score, 2.0 / 61.0);
    }

    #[test]
    fn different_locations_are_not_coalesced_into_one_source_anchor() {
        let words = candidate(1, 10, SearchEngine::Words, 1);
        let meaning = candidate(1, 10, SearchEngine::Meaning, 1);
        let mut moved = meaning.clone();
        moved.path = "memory/moved.md".into();
        let mut shifted = meaning;
        shifted.line = 2;
        for other in [moved, shifted] {
            let expected = (other.path.clone(), other.line);
            let fused = combine(std::slice::from_ref(&words), &[other], &reference());
            assert_eq!(fused[0].passages.len(), 2);
            let retained = &fused[0].passages[1];
            assert_eq!((&retained.path, retained.line), (&expected.0, expected.1));
        }
    }

    #[test]
    fn selection_uses_engine_ranks_without_calibrating_their_scores() {
        let mut words = candidate(1, 10, SearchEngine::Words, 4);
        words.score = 10000.0;
        let mut meaning = candidate(1, 11, SearchEngine::Meaning, 1);
        meaning.score = 0.01;
        let mut fused = combine(&[words], &[meaning], &reference()).remove(0);
        assert_eq!(fused.passages.len(), 2);
        order(&mut fused.passages, SearchEvidenceStrategy::WordsFirst);
        assert_eq!(fused.passages[0].source.passage, 10);
        order(&mut fused.passages, SearchEvidenceStrategy::BestRank);
        assert_eq!(fused.passages[0].source.passage, 11);
        order(&mut fused.passages, SearchEvidenceStrategy::MeaningFirst);
        assert_eq!(fused.passages[0].source.passage, 11);
    }

    #[test]
    fn disabled_engines_cannot_vote_or_supply_the_selected_passage() {
        let mut algorithm = reference();
        algorithm.meaning_weight = 0.0;
        let fused = combine(
            &[candidate(1, 10, SearchEngine::Words, 1)],
            &[candidate(1, 11, SearchEngine::Meaning, 1)],
            &algorithm,
        );
        assert_eq!(fused[0].passages.len(), 1);
        assert_eq!(fused[0].passages[0].source.passage, 10);
        assert_eq!(fused[0].score, 1.0 / 61.0);
        algorithm.words_weight = 0.0;
        assert!(validate(&algorithm).is_err());
        algorithm.words_weight = f64::NAN;
        assert!(validate(&algorithm).is_err());
    }

    #[test]
    fn declared_weights_change_document_fusion_without_changing_engine_ranks() {
        let words = [
            candidate(1, 10, SearchEngine::Words, 1),
            candidate(2, 20, SearchEngine::Words, 2),
        ];
        let meaning = [
            candidate(2, 20, SearchEngine::Meaning, 1),
            candidate(1, 10, SearchEngine::Meaning, 2),
        ];
        assert_eq!(combine(&words, &meaning, &reference())[0].document, 1);
        let mut algorithm = reference();
        algorithm.meaning_weight = 2.0;
        let fused = combine(&words, &meaning, &algorithm);
        assert_eq!(fused[0].document, 2);
        assert_eq!(fused[0].score, 1.0 / 62.0 + 2.0 / 61.0);
        assert_eq!(fused[0].passages[0].contributions[0].rank, 2);
        assert_eq!(fused[0].passages[0].contributions[1].rank, 1);
    }
}
