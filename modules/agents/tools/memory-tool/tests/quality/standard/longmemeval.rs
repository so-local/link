//! LongMemEval: each question searches its own history of past chat
//! sessions, scored at session granularity by the benchmark's own
//! retrieval protocol (`src/retrieval` in its repository). A session is
//! one document of its user turns, and a correct one is a session holding
//! evidence: an answer session with a user turn marked `has_answer`.
//! Questions with no answer (`_abs`) are left out of the score, as the
//! protocol leaves them, and their top results reported apart.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;
use std::time::{Instant, UNIX_EPOCH};

use anyhow::{Context, Result, ensure};
use link_memory_tool::cli::{
    EvaluationBenchmarkGroup, EvaluationBenchmarkReport, EvaluationConfidence,
};
use link_memory_tool::{Filter, Index};
use link_test_kit::TempDir;
use serde::Deserialize;

/// One question as the dataset holds it: only the fields the protocol reads.
#[derive(Deserialize)]
struct Instance {
    question_id: String,
    question_type: String,
    question: String,
    question_date: String,
    haystack_dates: Vec<String>,
    haystack_session_ids: Vec<String>,
    haystack_sessions: Vec<Vec<Turn>>,
}

#[derive(Deserialize)]
struct Turn {
    role: String,
    content: String,
    #[serde(default)]
    has_answer: bool,
}

#[test]
#[ignore = "downloads LongMemEval and embeds it with a live local model"]
fn longmemeval() -> Result<()> {
    let settings = super::settings(include_str!("../longmemeval.toml"))?;
    let algorithm = settings
        .algorithm
        .clone()
        .unwrap_or_else(|| link_memory_tool::algorithm::current().clone());
    let instances = super::download(&settings, "instances")?;
    let take = settings.questions.map_or(usize::MAX, |n| n as usize);
    let cache = Arc::new(super::cache::Cached::open(
        &super::kept()?.join("longmemeval.vectors"),
        &settings.endpoint,
        &super::query_prefix(&settings),
    )?);
    let mut scores = Vec::new();
    let mut by_type: BTreeMap<String, Vec<Vec<_>>> = BTreeMap::new();
    let mut confidence = Vec::new();
    let mut searches = Vec::new();
    let mut spans = 0;
    let mut stages: [Vec<u64>; 5] = Default::default();
    let (mut skipped, mut documents, mut passages) = (0, 0, 0);
    let began = Instant::now();
    each(&instances, take, |n, instance| {
        let root = TempDir::new("longmemeval");
        // Neutral names: a session's ID says whether it holds the answer.
        let mut judged = HashMap::new();
        for (i, ((id, date), session)) in instance
            .haystack_session_ids
            .iter()
            .zip(&instance.haystack_dates)
            .zip(&instance.haystack_sessions)
            .enumerate()
        {
            let user: Vec<&Turn> = session.iter().filter(|t| t.role == "user").collect();
            let path = format!("memory/s{i}.md");
            let text = user
                .iter()
                .map(|t| t.content.trim())
                .collect::<Vec<_>>()
                .join("\n\n");
            let file = root.join(&path);
            std::fs::create_dir_all(file.parent().context("a session's folder")?)?;
            std::fs::write(&file, text)?;
            std::fs::File::options()
                .write(true)
                .open(&file)?
                .set_modified(UNIX_EPOCH + std::time::Duration::from_secs(seconds(date)?))?;
            if id.contains("answer") && user.iter().any(|t| t.has_answer) {
                judged.insert(path, 1.0);
            }
        }
        let abstains = instance.question_id.contains("_abs");
        if !abstains && judged.is_empty() {
            skipped += 1;
            return Ok(());
        }
        let state = TempDir::new("longmemeval-index");
        let file = state.join("index.sqlite");
        let mut index = Index::open(&root, Some(&file))?;
        index.refresh()?;
        index.embed_with(cache.clone())?;
        // Small batches, so a request stays well inside its deadline on a busy
        // machine.
        while index.embed_pending(64)? > 0 {}
        let (indexed, cut) = super::counts(&file)?;
        // Memory pauses indexing when the disk is short of its reserve:
        // a question asked of part of its history measures nothing.
        ensure!(
            indexed == instance.haystack_sessions.len() as u64,
            "{} indexed {indexed} of {} sessions: is the disk short?",
            instance.question_id,
            instance.haystack_sessions.len()
        );
        documents += indexed;
        passages += cut;
        let started = Instant::now();
        // Only the time questions, as the paper measures its own
        // time-aware search: the rest date all their sessions within days
        // of the question, so a span they name isn't on the calendar.
        let filter = match settings.read_dates {
            Some(true) if instance.question_type == "temporal-reasoning" => {
                let asked = i64::try_from(seconds(&instance.question_date)?)?;
                let span = super::dates::span(&instance.question, asked);
                spans += u64::from(span.is_some());
                Filter {
                    since: span.map(|s| s.0),
                    until: span.map(|s| s.1),
                    ..Filter::default()
                }
            }
            _ => Filter::default(),
        };
        let (result, observed) =
            index
                .reader()
                .search_with_algorithm(&instance.question, filter, 50, &algorithm)?;
        searches.push(super::micros(started));
        for (times, us) in stages.iter_mut().zip([
            observed.stages.words_us,
            observed.stages.embed_us,
            observed.stages.scan_us,
            observed.stages.rescore_us,
            observed.stages.show_us,
        ]) {
            times.push(us);
        }
        ensure!(
            observed.semantic_error.is_none(),
            "meaning search failed: {:?}",
            observed.semantic_error
        );
        let ranked: Vec<String> = result.hits.iter().map(|h| h.path.clone()).collect();
        confidence.push(EvaluationConfidence {
            id: instance.question_id.clone(),
            answerable: !abstains,
            top_meaning_score: observed.meaning.first().map_or(0.0, |c| c.score),
            found: ranked.first().is_some_and(|p| judged.contains_key(p)),
        });
        if abstains {
            skipped += 1;
            return Ok(());
        }
        let score = super::score(&ranked, &judged, &settings.cutoffs);
        by_type
            .entry(instance.question_type.clone())
            .or_default()
            .push(score.clone());
        scores.push(score);
        if (n + 1) % 25 == 0 {
            let spent = cache.spent()?;
            println!(
                "{} questions, {:.0} s; embedded {} texts in {:.0} s",
                n + 1,
                began.elapsed().as_secs_f64(),
                spent.inputs,
                spent.seconds
            );
        }
        Ok(())
    })?;
    let (os, arch, cpus, debug_assertions) = super::system();
    let mut latencies = vec![crate::quality::scale::resources::latency(
        "search", searches,
    )];
    for (name, times) in ["words", "embed", "scan", "rescore", "show"]
        .iter()
        .zip(stages)
    {
        latencies.push(crate::quality::scale::resources::latency(
            &format!("search-{name}"),
            times,
        ));
    }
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
        read_dates: settings.read_dates,
        spans: settings.read_dates.map(|_| spans),
        questions: scores.len() as u64,
        skipped,
        documents,
        passages,
        overall: super::mean(&scores),
        groups: by_type
            .into_iter()
            .map(|(group, scores)| EvaluationBenchmarkGroup {
                group,
                questions: scores.len() as u64,
                metrics: super::mean(&scores),
            })
            .collect(),
        embedding: cache.spent()?,
        latencies,
        confidence: Some(confidence),
    };
    super::finish(&settings, &report)
}

/// Calls `each` with each of the first `take` questions of the file at
/// `path`, read one at a time: the M set is too large to hold whole.
fn each(
    path: &std::path::Path,
    take: usize,
    mut each: impl FnMut(usize, &Instance) -> Result<()>,
) -> Result<()> {
    use serde::de::{Deserializer, Error, IgnoredAny, SeqAccess, Visitor};
    struct Questions<'a, F> {
        take: usize,
        each: &'a mut F,
    }
    impl<'de, F: FnMut(usize, &Instance) -> Result<()>> Visitor<'de> for Questions<'_, F> {
        type Value = ();
        fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
            f.write_str("a list of LongMemEval questions")
        }
        fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<(), A::Error> {
            let mut n = 0;
            while n < self.take {
                let Some(instance) = seq.next_element::<Instance>()? else {
                    return Ok(());
                };
                (self.each)(n, &instance).map_err(|e| A::Error::custom(format!("{e:#}")))?;
                n += 1;
            }
            // The rest are read past, unparsed, so the list still ends well.
            while seq.next_element::<IgnoredAny>()?.is_some() {}
            Ok(())
        }
    }
    let reader = std::io::BufReader::with_capacity(1 << 20, std::fs::File::open(path)?);
    serde_json::Deserializer::from_reader(reader).deserialize_seq(Questions {
        take,
        each: &mut each,
    })?;
    Ok(())
}

/// A session's date, `2023/05/20 (Sat) 02:21`, in seconds since 1970 (UTC).
fn seconds(date: &str) -> Result<u64> {
    let mut parts = date.split_whitespace();
    let day = parts.next().context("a session's date")?;
    let time = parts.nth(1).context("a session's time")?;
    let mut ymd = day.split('/').map(str::parse::<i64>);
    let (y, m, d) = (
        ymd.next().context("year")??,
        ymd.next().context("month")??,
        ymd.next().context("day")??,
    );
    let mut hm = time.split(':').map(str::parse::<i64>);
    let (h, min) = (hm.next().context("hour")??, hm.next().context("minute")??);
    // Days from the civil date (Howard Hinnant's algorithm).
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    Ok(u64::try_from(days * 86_400 + h * 3_600 + min * 60)?)
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_session_date_is_read_as_utc() {
        assert_eq!(
            super::seconds("2023/05/20 (Sat) 02:21").unwrap(),
            1_684_549_260
        );
        assert_eq!(super::seconds("1970/01/01 (Thu) 00:00").unwrap(), 0);
    }
}
