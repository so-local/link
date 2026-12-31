//! Explicit local inference capture. Normal tests never download or run a model.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use anyhow::{Context, Result, ensure};
use link_actions::value::Validate;
use link_memory_tool::Index;
use link_memory_tool::cli::{
    EvaluationCapture, EvaluationModelCall, EvaluationModelCallKind, EvaluationRecording,
};
use link_memory_tool::semantic::{Embedder, Http};
use link_test_kit::TempDir;

struct Capture {
    model: String,
    backend: Http,
    vectors: Mutex<BTreeMap<String, Vec<f32>>>,
    /// The inputs this capture asked for: all it records, so a reused
    /// recording's inputs no test asks for any more are left out.
    asked: Mutex<std::collections::BTreeSet<String>>,
    calls: Mutex<Vec<EvaluationModelCall>>,
}

impl Capture {
    fn request(&self, texts: &[String], query: bool) -> Result<Vec<Vec<f32>>> {
        let cache = self
            .vectors
            .lock()
            .map_err(|e| anyhow::anyhow!("capture lock: {e}"))?;
        let mut missing = Vec::new();
        for text in texts {
            if !cache.contains_key(text) && !missing.contains(text) {
                missing.push(text.clone());
            }
        }
        drop(cache);
        self.asked
            .lock()
            .map_err(|e| anyhow::anyhow!("capture asked: {e}"))?
            .extend(texts.iter().cloned());
        if !missing.is_empty() {
            let started = Instant::now();
            ensure!(!query || missing.len() == 1, "one query per request");
            let vectors = self.backend.embed(&missing)?;
            ensure!(vectors.len() == missing.len(), "model output count differs");
            let elapsed_us = u64::try_from(started.elapsed().as_micros())?;
            self.calls
                .lock()
                .map_err(|e| anyhow::anyhow!("capture calls: {e}"))?
                .push(EvaluationModelCall {
                    kind: if query {
                        EvaluationModelCallKind::Query
                    } else {
                        EvaluationModelCallKind::Documents
                    },
                    inputs: missing.len() as u64,
                    elapsed_us,
                });
            self.vectors
                .lock()
                .map_err(|e| anyhow::anyhow!("capture vectors: {e}"))?
                .extend(missing.into_iter().zip(vectors));
        }
        let cache = self
            .vectors
            .lock()
            .map_err(|e| anyhow::anyhow!("capture lock: {e}"))?;
        texts
            .iter()
            .map(|text| cache.get(text).cloned().context("captured vector"))
            .collect()
    }
}

impl Embedder for Capture {
    fn model(&self) -> &str {
        &self.model
    }
    fn embed(&self, texts: &[String]) -> Result<Vec<Vec<f32>>> {
        self.request(texts, false)
    }
    /// `text` after the instruction memory gives its model, as the
    /// replay asks for it.
    fn embed_query(&self, text: &str) -> Result<Vec<f32>> {
        let asked = link_memory_tool::semantic::query_text(&self.model, text);
        self.request(&[asked], true)?
            .pop()
            .context("captured query")
    }
}

pub(super) fn local_endpoint(endpoint: &str) -> Result<()> {
    let url = reqwest::Url::parse(endpoint)?;
    ensure!(
        url.scheme() == "http"
            && url.host_str() == Some("127.0.0.1")
            && url.username().is_empty()
            && url.password().is_none(),
        "capture requires an explicit loopback model endpoint"
    );
    Ok(())
}

#[test]
fn a_capture_endpoint_cannot_disguise_a_remote_host_as_loopback() {
    local_endpoint("http://127.0.0.1:1234").unwrap();
    for endpoint in [
        "https://127.0.0.1:1234",
        "http://127.0.0.1:1234@api.example.com",
        "http://127.0.0.1.example.com:1234",
        "http://user@127.0.0.1:1234",
    ] {
        assert!(local_endpoint(endpoint).is_err(), "{endpoint}");
    }
}

#[test]
#[ignore = "requires an explicitly configured real local model and output path"]
fn record_real_local_model_outputs() -> Result<()> {
    let path = std::env::var_os("LNK_TEST_MEMORY_CAPTURE")
        .context("set LNK_TEST_MEMORY_CAPTURE to the capture TOML")?;
    let spec: EvaluationCapture = toml::from_str(&std::fs::read_to_string(path)?)?;
    spec.validate("capture")?;
    local_endpoint(&spec.endpoint)?;
    let (vectors, calls) = if let Some(path) = &spec.reuse_recording {
        let (reused, vectors) = super::real::load(std::path::Path::new(path))?;
        // A query asked with another instruction is another input, embedded
        // anew; what no test asks for any more is left out below.
        let without_queries = |provenance| -> Result<serde_json::Value> {
            let mut value = serde_json::to_value(provenance)?;
            value
                .as_object_mut()
                .context("provenance is an object")?
                .remove("query_prefix");
            Ok(value)
        };
        ensure!(
            without_queries(&reused.provenance)? == without_queries(&spec.provenance)?,
            "reused model provenance differs"
        );

        (vectors, reused.calls)
    } else {
        (BTreeMap::new(), Vec::new())
    };
    let capture = Arc::new(Capture {
        model: format!(
            "{}:{}",
            spec.provenance
                .index_model
                .as_deref()
                .unwrap_or(&spec.provenance.model),
            spec.provenance.revision
        ),
        backend: Http::new(&spec.endpoint, &spec.provenance.model)?,
        vectors: Mutex::new(vectors),
        asked: Mutex::new(std::collections::BTreeSet::new()),
        calls: Mutex::new(calls),
    });
    for suite in super::real::suites()
        .into_iter()
        .chain([super::scale::vocabulary_suite()])
    {
        let root = TempDir::new("capture-real-model");
        super::write(&root, &suite);
        let mut index = Index::open(&root, None)?;
        index.refresh()?;
        index.embed_with(capture.clone())?;
        while index.embed_pending(8)? > 0 {}
        for question in &suite.questions {
            capture.embed_query(&question.query)?;
        }
    }
    let asked = capture
        .asked
        .lock()
        .map_err(|e| anyhow::anyhow!("capture asked: {e}"))?
        .clone();
    let mut vectors = capture
        .vectors
        .lock()
        .map_err(|e| anyhow::anyhow!("capture vectors: {e}"))?
        .clone();
    vectors.retain(|text, _| asked.contains(text));
    let recording = EvaluationRecording {
        provenance: spec.provenance,
        // All the index reads of a vector: Link's `[tool.memory] dimensions`.
        kept: u16::try_from(link_memory_tool::opinions::Opinions::link().dimensions)?,
        inputs: vectors.keys().cloned().collect(),
        calls: capture
            .calls
            .lock()
            .map_err(|e| anyhow::anyhow!("capture calls: {e}"))?
            .clone(),
    };
    super::real::save(std::path::Path::new(&spec.output), &recording, &vectors)?;
    println!(
        "{} recorded inputs written to {}",
        recording.inputs.len(),
        spec.output
    );
    Ok(())
}
