//! Real model outputs are replayed; candidate lists stay fixed across algorithms.

use std::collections::{BTreeMap, HashSet};
use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

use anyhow::{Context, Result, ensure};
use link_actions::value::Validate;
use link_memory_tool::Index;
use link_memory_tool::cli::{
    EvaluationAlgorithm, EvaluationAlgorithms, EvaluationComparison, EvaluationComparisonInference,
    EvaluationComparisonResult, EvaluationRecording, EvaluationSuite, SearchSemanticState,
};
use link_memory_tool::semantic::{Embedder, Http};
use link_test_kit::{TempDir, gate};

pub(super) fn suites() -> Vec<EvaluationSuite> {
    vec![
        super::suite(),
        super::parse(include_str!("passages.toml")),
        super::parse(include_str!("answers.toml")),
        super::parse(include_str!("checks.toml")),
    ]
}

/// The recording at `path` (`recording.json` unless
/// `LNK_TEST_MEMORY_EMBEDDINGS` names another), and its vectors by input,
/// read from the `.f32` file beside it.
pub(super) fn load(path: &Path) -> Result<(EvaluationRecording, BTreeMap<String, Vec<f32>>)> {
    let recording: EvaluationRecording = serde_json::from_slice(
        &std::fs::read(path).with_context(|| format!("reading {}", path.display()))?,
    )?;
    let rows = std::fs::read(vectors_path(path))
        .with_context(|| format!("reading the vectors beside {}", path.display()))?;
    let kept = recording.kept as usize;
    ensure!(
        rows.len() == recording.inputs.len() * kept * 4,
        "recorded vectors don't match the recording's inputs"
    );
    let vectors = recording
        .inputs
        .iter()
        .cloned()
        .zip(rows.chunks_exact(kept * 4).map(|row| {
            row.as_chunks::<4>()
                .0
                .iter()
                .map(|v| f32::from_le_bytes(*v))
                .collect()
        }))
        .collect();
    validate_recording(&recording, &vectors)?;
    Ok((recording, vectors))
}

/// Writes `recording` and its `vectors`, cut to its `kept` dimensions.
pub(super) fn save(
    path: &Path,
    recording: &EvaluationRecording,
    vectors: &BTreeMap<String, Vec<f32>>,
) -> Result<()> {
    validate_recording(recording, vectors)?;
    let kept = recording.kept as usize;
    let mut rows = Vec::with_capacity(recording.inputs.len() * kept * 4);
    for input in &recording.inputs {
        let vector = vectors.get(input).context("recorded input has no vector")?;
        rows.extend(vector[..kept].iter().flat_map(|v| v.to_le_bytes()));
    }
    std::fs::write(vectors_path(path), rows)?;
    std::fs::write(path, serde_json::to_vec_pretty(recording)?)?;
    Ok(())
}

/// The recording to replay: `LNK_TEST_MEMORY_EMBEDDINGS`, else the one
/// checked in.
pub(super) fn recording_path() -> std::path::PathBuf {
    std::env::var_os("LNK_TEST_MEMORY_EMBEDDINGS")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| {
            Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/quality/recording.json")
        })
}

fn vectors_path(path: &Path) -> std::path::PathBuf {
    path.with_extension("f32")
}

fn validate_recording(
    recording: &EvaluationRecording,
    vectors: &BTreeMap<String, Vec<f32>>,
) -> Result<()> {
    recording.validate("recording")?;
    ensure!(
        u64::from(recording.kept) <= u64::from(recording.provenance.dimensions),
        "a recording keeps no more dimensions than its model gives"
    );
    let inputs: HashSet<&String> = recording.inputs.iter().collect();
    ensure!(
        inputs.len() == recording.inputs.len(),
        "duplicate recorded input"
    );
    for input in &recording.inputs {
        let vector = vectors.get(input).context("recorded input has no vector")?;
        ensure!(
            vector.len() >= recording.kept as usize,
            "recorded dimensions differ"
        );
        ensure!(
            vector.iter().all(|v| v.is_finite()),
            "recorded vector must be finite"
        );
    }
    let embedded: u64 = recording.calls.iter().map(|call| call.inputs).sum();
    ensure!(
        embedded >= recording.inputs.len() as u64,
        "recorded calls embedded fewer inputs than recorded"
    );
    Ok(())
}

pub(super) struct Recorded {
    model: String,
    vectors: BTreeMap<String, Vec<f32>>,
    queries: Option<Http>,
}

impl Recorded {
    pub(super) fn new(
        recording: &EvaluationRecording,
        vectors: BTreeMap<String, Vec<f32>>,
    ) -> Result<Self> {
        let model = recording
            .provenance
            .index_model
            .as_deref()
            .unwrap_or(&recording.provenance.model);
        ensure!(
            recording.provenance.query_prefix == link_memory_tool::semantic::query_text(model, ""),
            "a recording's queries carry the instruction memory gives its model"
        );
        Ok(Self {
            model: format!(
                "{}:{}",
                recording
                    .provenance
                    .index_model
                    .as_deref()
                    .unwrap_or(&recording.provenance.model),
                recording.provenance.revision
            ),
            vectors,
            queries: None,
        })
    }

    pub(super) fn live_queries(&mut self, endpoint: &str, model: &str) -> Result<()> {
        super::record::local_endpoint(endpoint)?;
        self.queries = Some(Http::new(endpoint, model)?);
        Ok(())
    }
}

impl Embedder for Recorded {
    fn model(&self) -> &str {
        &self.model
    }

    fn embed(&self, texts: &[String]) -> Result<Vec<Vec<f32>>> {
        texts
            .iter()
            .map(|text| {
                self.vectors
                    .get(text)
                    .cloned()
                    .with_context(|| format!("real recording has no vector for {text:?}"))
            })
            .collect()
    }

    /// `query` as memory asks its model to embed it, after the model's
    /// instruction (`src/models.toml`): live, or as recorded.
    fn embed_query(&self, query: &str) -> Result<Vec<f32>> {
        let asked = [link_memory_tool::semantic::query_text(&self.model, query)];
        match &self.queries {
            Some(backend) => backend.embed(&asked),
            None => self.embed(&asked),
        }?
        .pop()
        .context("recorded query")
    }
}

#[test]
fn real_model_algorithms_use_identical_candidate_pools() {
    let path = recording_path();
    if !path.is_file() {
        gate::lacks(
            "recorded real embeddings",
            "capture the pinned local model before this comparison",
            None,
        );
        return;
    }
    let (recording, vectors) = load(&path).unwrap();
    let recorded = Arc::new(Recorded::new(&recording, vectors).unwrap());
    let mut algorithms: EvaluationAlgorithms =
        toml::from_str(include_str!("algorithms.toml")).unwrap();
    algorithms.validate("algorithms").unwrap();
    let context: EvaluationAlgorithms =
        toml::from_str(include_str!("context-algorithms.toml")).unwrap();
    context.validate("context algorithms").unwrap();
    assert_eq!(context.timing_repetitions, algorithms.timing_repetitions);
    algorithms.algorithms.extend(context.algorithms);
    let selected: EvaluationAlgorithm = toml::from_str(include_str!("selected.toml")).unwrap();
    selected.validate("selected").unwrap();
    assert_eq!(
        &selected.algorithm,
        link_memory_tool::algorithm::current(),
        "the default must match the measured selection"
    );
    assert!(
        algorithms
            .algorithms
            .iter()
            .any(|trial| { trial.name == selected.name && trial.algorithm == selected.algorithm }),
        "the selected algorithm must be in the frozen comparison"
    );
    let mut results = Vec::new();
    for suite in suites() {
        let root = TempDir::new("real-model-quality");
        super::write(&root, &suite);
        let mut index = Index::open(&root, None).unwrap();
        index.refresh().unwrap();
        index.embed_with(recorded.clone()).unwrap();
        while index.embed_pending(8).unwrap() > 0 {}
        let mut reference = None;
        for trial in &algorithms.algorithms {
            let quality = super::report(&index, &suite, &trial.algorithm);
            for question in &quality.questions {
                assert_eq!(question.observation.semantic_state, SearchSemanticState::On);
                assert!(question.observation.semantic_error.is_none());
                assert_eq!(question.observation.stale_evidence, 0);
                assert!(!question.stopped, "{}: incomplete retrieval", question.id);
            }
            if trial.name == selected.name {
                super::assert_gates(&suite, &quality);
            }
            let pools: Vec<_> = quality
                .questions
                .iter()
                .map(|q| (&q.observation.words, &q.observation.meaning))
                .collect();
            let pools = serde_json::to_value(pools).unwrap();
            match &reference {
                None => reference = Some(pools),
                Some(reference) => {
                    assert_eq!(&pools, reference, "{}: retrieval changed", trial.name)
                }
            }
            let combine_ns = quality
                .questions
                .iter()
                .map(|question| {
                    let started = Instant::now();
                    for _ in 0..algorithms.timing_repetitions {
                        std::hint::black_box(link_memory_tool::algorithm::combine(
                            &question.observation.words,
                            &question.observation.meaning,
                            &trial.algorithm,
                        ));
                    }
                    u64::try_from(started.elapsed().as_nanos()).unwrap()
                        / u64::from(algorithms.timing_repetitions)
                })
                .collect();
            results.push(EvaluationComparisonResult {
                name: trial.name.clone(),
                algorithm: trial.algorithm.clone(),
                quality,
                combine_ns,
            });
        }
    }
    let comparison = EvaluationComparison {
        provenance: recording.provenance,
        inference: EvaluationComparisonInference::Recorded,
        results,
    };
    comparison.validate("comparison").unwrap();
    println!("{}", serde_json::to_string(&comparison).unwrap());
}
