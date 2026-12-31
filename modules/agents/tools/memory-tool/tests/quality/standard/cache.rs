//! A live model's vectors, kept between runs in the target folder, so a
//! second run, or a comparison of query settings, embeds each document once.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::Path;
use std::sync::Mutex;
use std::time::Instant;

use anyhow::{Context, Result, ensure};
use link_memory_tool::cli::EvaluationBenchmarkEmbedding;
use link_memory_tool::semantic::{Embedder, Http};

/// The model as the index names it, cut to its first dimensions.
pub(super) const MODEL: &str = "qwen3-embedding:0.6b";

pub(super) struct Cached {
    http: Http,
    prefix: String,
    /// The dimensions kept of each vector: all the index reads.
    kept: usize,
    vectors: Mutex<HashMap<String, Vec<f32>>>,
    file: Mutex<std::fs::File>,
    spent: Mutex<EvaluationBenchmarkEmbedding>,
}

impl Cached {
    /// The vectors at `path`, with `endpoint` embedding what they lack, and
    /// `prefix` put before each query.
    pub(super) fn open(path: &Path, endpoint: &str, prefix: &str) -> Result<Cached> {
        crate::quality::record::local_endpoint(endpoint)?;
        let kept = link_memory_tool::opinions::Opinions::link().dimensions as usize;
        let mut vectors = HashMap::new();
        if path.is_file() {
            let mut bytes = Vec::new();
            std::fs::File::open(path)?.read_to_end(&mut bytes)?;
            let mut at = 0;
            while at < bytes.len() {
                let length = u32::from_le_bytes(bytes[at..at + 4].try_into()?) as usize;
                at += 4;
                let text = String::from_utf8(bytes[at..at + length].to_vec())?;
                at += length;
                let row = &bytes[at..at + kept * 4];
                at += kept * 4;
                let vector = row
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .map(|v| f32::from_le_bytes(*v))
                    .collect();
                vectors.insert(text, vector);
            }
        }
        let file = std::fs::File::options()
            .create(true)
            .append(true)
            .open(path)
            .with_context(|| format!("opening {}", path.display()))?;
        Ok(Cached {
            http: Http::new(endpoint, "Qwen/Qwen3-Embedding-0.6B")?,
            prefix: prefix.to_string(),
            kept,
            vectors: Mutex::new(vectors),
            file: Mutex::new(file),
            spent: Mutex::new(EvaluationBenchmarkEmbedding {
                inputs: 0,
                characters: 0,
                seconds: 0.0,
                cached: 0,
            }),
        })
    }

    /// What embedding cost so far.
    pub(super) fn spent(&self) -> Result<EvaluationBenchmarkEmbedding> {
        let spent = self.spent.lock().map_err(|e| anyhow::anyhow!("{e}"))?;
        Ok(EvaluationBenchmarkEmbedding {
            inputs: spent.inputs,
            characters: spent.characters,
            seconds: spent.seconds,
            cached: spent.cached,
        })
    }

    fn vectors(&self, texts: &[String], queries: bool) -> Result<Vec<Vec<f32>>> {
        let mut missing: Vec<String> = Vec::new();
        {
            let known = self.vectors.lock().map_err(|e| anyhow::anyhow!("{e}"))?;
            for text in texts {
                if !known.contains_key(text) && !missing.contains(text) {
                    missing.push(text.clone());
                }
            }
        }
        let mut spent = self.spent.lock().map_err(|e| anyhow::anyhow!("{e}"))?;
        if !queries {
            spent.cached += (texts.len() - missing.len()) as u64;
        }
        if !missing.is_empty() {
            let began = Instant::now();
            let found = self.http.embed(&missing)?;
            ensure!(
                found.len() == missing.len(),
                "the model gave too few vectors"
            );
            if !queries {
                spent.seconds += began.elapsed().as_secs_f64();
                spent.inputs += missing.len() as u64;
                spent.characters += missing
                    .iter()
                    .map(|t| t.chars().count() as u64)
                    .sum::<u64>();
            }
            let mut file = self.file.lock().map_err(|e| anyhow::anyhow!("{e}"))?;
            let mut known = self.vectors.lock().map_err(|e| anyhow::anyhow!("{e}"))?;
            for (text, vector) in missing.into_iter().zip(found) {
                ensure!(
                    vector.len() >= self.kept,
                    "the model gave too few dimensions"
                );
                let cut: Vec<f32> = vector[..self.kept].to_vec();
                let mut record = Vec::with_capacity(4 + text.len() + self.kept * 4);
                record.extend(u32::try_from(text.len())?.to_le_bytes());
                record.extend(text.as_bytes());
                record.extend(cut.iter().flat_map(|v| v.to_le_bytes()));
                file.write_all(&record)?;
                known.insert(text, cut);
            }
        }
        drop(spent);
        let known = self.vectors.lock().map_err(|e| anyhow::anyhow!("{e}"))?;
        texts
            .iter()
            .map(|text| known.get(text).cloned().context("embedded text"))
            .collect()
    }
}

impl Embedder for Cached {
    fn model(&self) -> &str {
        MODEL
    }

    fn embed(&self, texts: &[String]) -> Result<Vec<Vec<f32>>> {
        self.vectors(texts, false)
    }

    fn embed_query(&self, query: &str) -> Result<Vec<f32>> {
        let asked = format!("{}{query}", self.prefix);
        self.vectors(&[asked], true)?
            .pop()
            .context("the query's vector")
    }
}
