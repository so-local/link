//! Standard retrieval benchmarks, run by hand against a live local model:
//! LongMemEval for memory of past conversations and BEIR's SciFact for
//! documents. Each downloads its data at run time from a pinned revision,
//! never checked in, and scores memory's ranking by the dataset's own
//! protocol, so its numbers compare with those published for it.

mod beir;
mod cache;
mod dates;
mod longmemeval;

use std::path::{Path, PathBuf};
use std::time::Instant;

use anyhow::{Context, Result};
use link_actions::value::{Validate, Words};
use link_memory_tool::cli::{
    EvaluationBenchmarkMetric, EvaluationBenchmarkReport, EvaluationBenchmarkSettings,
    EvaluationDatasetFile,
};

/// The settings at `LNK_TEST_MEMORY_BENCHMARK`, else `default`.
fn settings(default: &str) -> Result<EvaluationBenchmarkSettings> {
    let text = match std::env::var_os("LNK_TEST_MEMORY_BENCHMARK") {
        Some(path) => std::fs::read_to_string(path)?,
        None => default.to_string(),
    };
    let settings: EvaluationBenchmarkSettings = toml::from_str(&text)?;
    settings.validate("benchmark")?;
    Ok(settings)
}

/// Where downloads and vectors are kept between runs: the target folder,
/// which git ignores.
fn kept() -> Result<PathBuf> {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("memory-benchmarks");
    std::fs::create_dir_all(&folder)?;
    Ok(folder)
}

/// The file of `role`, downloaded once and kept, streamed to disk as it
/// comes.
fn download(settings: &EvaluationBenchmarkSettings, role: &str) -> Result<PathBuf> {
    let file = file(&settings.dataset.files, role)?;
    let name: String = file
        .url
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '.' {
                c
            } else {
                '-'
            }
        })
        .collect();
    let path = kept()?.join(name);
    if path.is_file() {
        return Ok(path);
    }
    println!("downloading {}", file.url);
    let client = link_fetch::blocking::Client::builder()
        .follow_redirects(5)
        .timeout(std::time::Duration::from_secs(3600))
        .build()?;
    let mut answer = client
        .get(&file.url)
        .limit(settings.download_max_bytes)
        .stream()
        .with_context(|| format!("downloading {}", file.url))?;
    let partial = path.with_extension("part");
    std::io::copy(&mut answer, &mut std::fs::File::create(&partial)?)
        .with_context(|| format!("downloading {}", file.url))?;
    std::fs::rename(&partial, &path)?;
    Ok(path)
}

fn file<'a>(files: &'a [EvaluationDatasetFile], role: &str) -> Result<&'a EvaluationDatasetFile> {
    files
        .iter()
        .find(|f| f.role.word() == role)
        .with_context(|| format!("the dataset names no {role} file"))
}

/// One question's scores at every cutoff, from the ranked documents and
/// the judged ones with their grades: LongMemEval's `recall_any`,
/// `recall_all` and `ndcg_any`, and graded nDCG as BEIR scores it.
fn score(
    ranked: &[String],
    judged: &std::collections::HashMap<String, f64>,
    cutoffs: &[u8],
) -> Vec<EvaluationBenchmarkMetric> {
    let mut out = Vec::new();
    for &k in cutoffs {
        let k = usize::from(k);
        let top = &ranked[..ranked.len().min(k)];
        let found = top.iter().filter(|d| judged.contains_key(*d)).count();
        let any = f64::from(u8::from(found > 0));
        let all = f64::from(u8::from(found == judged.len() && !judged.is_empty()));
        let gains: Vec<f64> = top
            .iter()
            .map(|d| judged.get(d).copied().unwrap_or(0.0))
            .collect();
        let binary: Vec<f64> = gains
            .iter()
            .map(|g| f64::from(u8::from(*g > 0.0)))
            .collect();
        let mut ideal: Vec<f64> = judged.values().copied().collect();
        ideal.sort_by(|a, b| b.total_cmp(a));
        ideal.truncate(k);
        let ideal_binary: Vec<f64> = ideal
            .iter()
            .map(|g| f64::from(u8::from(*g > 0.0)))
            .collect();
        for (name, value) in [
            ("recall_any", any),
            ("recall_all", all),
            ("ndcg_any", ndcg(&binary, &ideal_binary)),
            ("ndcg", ndcg(&gains, &ideal)),
        ] {
            out.push(EvaluationBenchmarkMetric {
                name: <link_memory_tool::cli::EvaluationBenchmarkMetricName as Words>::from_word(
                    name,
                )
                .expect("a declared metric"),
                cutoff: k as u64,
                value,
            });
        }
    }
    out
}

fn ndcg(gains: &[f64], ideal: &[f64]) -> f64 {
    let dcg = |g: &[f64]| -> f64 {
        g.iter()
            .enumerate()
            .map(|(i, g)| g / ((i + 2) as f64).log2())
            .sum()
    };
    let best = dcg(ideal);
    if best == 0.0 { 0.0 } else { dcg(gains) / best }
}

/// Each metric's mean over `scores`.
fn mean(scores: &[Vec<EvaluationBenchmarkMetric>]) -> Vec<EvaluationBenchmarkMetric> {
    let Some(first) = scores.first() else {
        return Vec::new();
    };
    first
        .iter()
        .enumerate()
        .map(|(i, m)| EvaluationBenchmarkMetric {
            name: m.name,
            cutoff: m.cutoff,
            value: scores.iter().map(|s| s[i].value).sum::<f64>() / scores.len() as f64,
        })
        .collect()
}

/// Writes `report` where the settings say, and prints its headline.
fn finish(
    settings: &EvaluationBenchmarkSettings,
    report: &EvaluationBenchmarkReport,
) -> Result<()> {
    report.validate("report")?;
    let text = serde_json::to_string_pretty(report)?;
    match &settings.output {
        Some(path) => std::fs::write(path, &text)?,
        None => println!("{text}"),
    }
    for metric in &report.overall {
        println!(
            "{} {}@{} = {:.4}",
            report.dataset,
            metric.name.word(),
            metric.cutoff,
            metric.value
        );
    }
    Ok(())
}

/// The running system as a report records it.
fn system() -> (String, String, u64, bool) {
    (
        std::env::consts::OS.to_string(),
        std::env::consts::ARCH.to_string(),
        std::thread::available_parallelism().map_or(1, |n| n.get() as u64),
        cfg!(debug_assertions),
    )
}

/// The documents and passages the index at `file` holds, every passage
/// embedded.
fn counts(file: &Path) -> Result<(u64, u64)> {
    let database = rusqlite::Connection::open(file)?;
    let (documents, passages, embedded): (i64, i64, i64) = database.query_row(
        "SELECT (SELECT count(*) FROM documents), (SELECT count(*) FROM passages), \
         (SELECT count(*) FROM passages WHERE slot IS NOT NULL)",
        [],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )?;
    anyhow::ensure!(embedded == passages, "partial embedding coverage");
    Ok((u64::try_from(documents)?, u64::try_from(passages)?))
}

/// What a run puts before each query: its settings' prefix, or else
/// memory's own instruction for the model (`src/models.toml`).
fn query_prefix(settings: &EvaluationBenchmarkSettings) -> String {
    settings
        .query_prefix
        .clone()
        .unwrap_or_else(|| link_memory_tool::semantic::query_text(cache::MODEL, ""))
}

fn micros(began: Instant) -> u64 {
    u64::try_from(began.elapsed().as_micros()).unwrap_or(u64::MAX)
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use link_actions::value::Words;

    #[test]
    fn scores_match_longmemevals_definitions() {
        let judged: HashMap<String, f64> = [("a".to_string(), 1.0), ("b".to_string(), 1.0)].into();
        let ranked: Vec<String> = ["x", "a", "y", "b"].iter().map(|s| s.to_string()).collect();
        let scores = super::score(&ranked, &judged, &[1, 3]);
        let value = |name: &str, k: u64| {
            scores
                .iter()
                .find(|m| m.name.word() == name && m.cutoff == k)
                .unwrap()
                .value
        };
        assert_eq!(value("recall_any", 1), 0.0);
        assert_eq!(value("recall_any", 3), 1.0);
        assert_eq!(value("recall_all", 3), 0.0);
        // One hit at rank 2 of an ideal two at ranks 1 and 2.
        let expected = (1.0 / 3f64.log2()) / (1.0 + 1.0 / 3f64.log2());
        assert!((value("ndcg_any", 3) - expected).abs() < 1e-12);
    }
}
