//! A BEIR dataset: one index of every corpus document, each a file of its
//! title and text, searched with each judged test query and scored by
//! nDCG with the judgments' grades, as BEIR and MTEB score it.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Instant;

use anyhow::{Context, Result};
use link_memory_tool::cli::EvaluationBenchmarkReport;
use link_memory_tool::{Filter, Index};
use link_test_kit::TempDir;
use serde::Deserialize;

#[derive(Deserialize)]
struct Document {
    #[serde(rename = "_id")]
    id: String,
    #[serde(default)]
    title: String,
    text: String,
}

#[derive(Deserialize)]
struct Query {
    #[serde(rename = "_id")]
    id: String,
    text: String,
}

#[test]
#[ignore = "downloads BEIR's SciFact and embeds it with a live local model"]
fn scifact() -> Result<()> {
    let settings = super::settings(include_str!("../scifact.toml"))?;
    let algorithm = settings
        .algorithm
        .clone()
        .unwrap_or_else(|| link_memory_tool::algorithm::current().clone());
    let corpus: Vec<Document> = lines(&std::fs::read(super::download(&settings, "corpus")?)?)?;
    let queries: HashMap<String, String> =
        lines::<Query>(&std::fs::read(super::download(&settings, "queries")?)?)?
            .into_iter()
            .map(|q| (q.id, q.text))
            .collect();
    // Judgments: `query-id corpus-id score`, tab separated, under a header.
    let mut judged: HashMap<String, HashMap<String, f64>> = HashMap::new();
    for line in std::fs::read_to_string(super::download(&settings, "judgments")?)?
        .lines()
        .skip(1)
    {
        let mut fields = line.split('\t');
        let (query, document, grade) = (
            fields.next().context("a judgment's query")?,
            fields.next().context("a judgment's document")?,
            fields
                .next()
                .context("a judgment's grade")?
                .trim()
                .parse::<f64>()?,
        );
        judged
            .entry(query.to_string())
            .or_default()
            .insert(path(document), grade);
    }
    let root = TempDir::new("beir");
    for document in &corpus {
        let file = root.join(path(&document.id));
        std::fs::create_dir_all(file.parent().context("the corpus folder")?)?;
        std::fs::write(
            &file,
            format!("# {}\n\n{}\n", document.title.trim(), document.text.trim()),
        )?;
    }
    let cache = Arc::new(super::cache::Cached::open(
        &super::kept()?.join(format!("beir-{}.vectors", corpus.len())),
        &settings.endpoint,
        &super::query_prefix(&settings),
    )?);
    let state = TempDir::new("beir-index");
    let file = state.join("index.sqlite");
    let mut index = Index::open(&root, Some(&file))?;
    index.refresh()?;
    index.embed_with(cache.clone())?;
    let began = Instant::now();
    loop {
        let done = index.embed_pending(256)?;
        if done == 0 {
            break;
        }
        let spent = cache.spent()?;
        if spent.inputs % 1024 < 256 {
            println!(
                "embedded {} passages in {:.0} s ({:.0} s in all)",
                spent.inputs,
                spent.seconds,
                began.elapsed().as_secs_f64()
            );
        }
    }
    let (documents, passages) = super::counts(&file)?;
    let mut ids: Vec<&String> = judged.keys().collect();
    ids.sort();
    let take = settings.questions.map_or(ids.len(), |n| n as usize);
    let mut scores = Vec::new();
    let mut searches = Vec::new();
    for id in ids.into_iter().take(take) {
        let query = queries.get(id).with_context(|| format!("query {id}"))?;
        let started = Instant::now();
        let (result, observed) =
            index
                .reader()
                .search_with_algorithm(query, Filter::default(), 50, &algorithm)?;
        searches.push(super::micros(started));
        anyhow::ensure!(observed.semantic_error.is_none(), "meaning search failed");
        let ranked: Vec<String> = result.hits.iter().map(|h| h.path.clone()).collect();
        scores.push(super::score(&ranked, &judged[id], &settings.cutoffs));
    }
    let (os, arch, cpus, debug_assertions) = super::system();
    let report = EvaluationBenchmarkReport {
        dataset: settings.dataset.name.clone(),
        files: settings.dataset.files.clone(),
        os,
        arch,
        cpus,
        debug_assertions,
        inference: settings.inference.clone(),
        algorithm: algorithm.clone(),
        query_prefix: super::query_prefix(&settings),
        read_dates: None,
        spans: None,
        questions: scores.len() as u64,
        skipped: 0,
        documents,
        passages,
        overall: super::mean(&scores),
        groups: Vec::new(),
        embedding: cache.spent()?,
        latencies: vec![crate::quality::scale::resources::latency(
            "search", searches,
        )],
        confidence: None,
    };
    super::finish(&settings, &report)
}

/// A corpus document's file, by its ID.
fn path(id: &str) -> String {
    format!("memory/d{id}.md")
}

/// Each JSON line of `bytes`.
fn lines<T: serde::de::DeserializeOwned>(bytes: &[u8]) -> Result<Vec<T>> {
    std::str::from_utf8(bytes)?
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| serde_json::from_str(line).with_context(|| format!("reading {line:.80}")))
        .collect()
}
