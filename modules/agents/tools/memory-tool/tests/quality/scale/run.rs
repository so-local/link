use std::path::Path;
use std::sync::Arc;
use std::time::{Instant, UNIX_EPOCH};

use anyhow::{Context, Result, ensure};
use link_actions::value::Validate;
use link_memory_tool::cli::{
    EvaluationScaleInference, EvaluationScaleReport, EvaluationScaleSettings, EvaluationScaleStage,
    EvaluationSuite,
};
use link_memory_tool::{Filter, Index};
use link_test_kit::TempDir;

use super::{data, resources};

fn micros(started: Instant) -> u64 {
    u64::try_from(started.elapsed().as_micros()).unwrap()
}

fn write(path: &Path, text: &str, settings: &EvaluationScaleSettings) -> Result<()> {
    std::fs::create_dir_all(path.parent().context("source parent")?)?;
    std::fs::write(path, text)?;
    let when = link_memory_tool::parse_time(&settings.modified)? as u64;
    std::fs::File::options()
        .write(true)
        .open(path)?
        .set_modified(UNIX_EPOCH + std::time::Duration::from_secs(when))?;
    Ok(())
}

fn validate(settings: &EvaluationScaleSettings) -> Result<()> {
    settings.validate("scale")?;
    ensure!(
        settings.available_fraction.is_finite()
            && settings.index_allowance.is_finite()
            && settings.index_margin.is_finite(),
        "finite disk budget"
    );
    ensure!(
        settings.passages_per_file as u16 <= settings.vocabulary,
        "file passages exceed the vocabulary"
    );
    ensure!(
        settings.checkpoints.last() == Some(&1.0)
            && settings.checkpoints.windows(2).all(|w| w[0] < w[1]),
        "checkpoints must increase to one"
    );
    Ok(())
}

fn long_suite(settings: &EvaluationScaleSettings, atoms: &[String]) -> EvaluationSuite {
    let mut suite = super::super::suite();
    let prototype = suite.questions[0].clone();
    suite.name = "scale-long-evidence".into();
    suite.minimum_first = 0;
    suite.minimum_evidence = settings.long_files.into();
    suite.documents.clear();
    suite.questions.clear();
    for n in 0..settings.long_files {
        let path = format!("memory/scale-long/ledger-{n}.md");
        suite
            .documents
            .push(link_memory_tool::cli::EvaluationDocument {
                path: path.clone(),
                modified: settings.modified.clone(),
                text: data::long_document(n.into(), settings, atoms),
            });
        let mut question = prototype.clone();
        question.id = format!("scale-long-{n}");
        question.query = settings.long_query.replace("{id}", &format!("{n:04}"));
        question.category = "long-source".into();
        question.split = link_memory_tool::cli::EvaluationSplit::Regression;
        question.judgments.truncate(1);
        question.judgments[0].path = path;
        question.judgments[0].evidence = settings.long_quote.clone();
        suite.questions.push(question);
    }
    suite
}

fn measure(
    index: &Index,
    suites: &[EvaluationSuite],
    repetitions: u8,
) -> Result<(
    Vec<link_memory_tool::cli::EvaluationReport>,
    Vec<link_memory_tool::cli::EvaluationScaleLatency>,
)> {
    let mut quality = Vec::new();
    for suite in suites {
        quality.push(super::super::report(
            index,
            suite,
            link_memory_tool::algorithm::current(),
        ));
    }
    let mut cited = Vec::new();
    for (suite, report) in suites.iter().zip(&quality) {
        for question in &report.questions {
            for hit in question.results.iter().take(usize::from(suite.cutoff)) {
                if !suite.documents.iter().any(|d| d.path == hit.path) || hit.snippet.is_empty() {
                    continue;
                }
                let began = Instant::now();
                let lines = link_memory_tool::algorithm::current()
                    .context
                    .as_ref()
                    .map_or(link_memory_tool::semantic::CHUNK, |c| usize::from(c.bytes))
                    + 1;
                let read = index
                    .read(&hit.path, hit.line as usize, Some(lines), None)?
                    .context("a cited source cannot be read back")?;
                let snippet = hit
                    .snippet
                    .replace(&link_memory_tool::limits::limits().snippet_ellipsis, "");
                ensure!(
                    super::super::metrics::plain(&read.text)
                        .contains(&super::super::metrics::plain(&snippet)),
                    "{}: shown evidence is absent at its cited source line",
                    question.id
                );
                cited.push(micros(began));
            }
        }
    }
    let first = quality
        .iter()
        .flat_map(|r| r.questions.iter().map(|q| q.elapsed_us))
        .collect();
    let mut times = vec![resources::latency("search-first-after-indexing", first)];
    if !cited.is_empty() {
        times.push(resources::latency("judged-source-readback", cited));
    }
    let mut warm = Vec::new();
    // Each stage of the warm searches, by its operation's name.
    let mut stages: [(&str, Vec<u64>); 5] = [
        ("search-warm-words", Vec::new()),
        ("search-warm-embed", Vec::new()),
        ("search-warm-scan", Vec::new()),
        ("search-warm-rescore", Vec::new()),
        ("search-warm-show", Vec::new()),
    ];
    let mut reads = Vec::new();
    let mut lists = Vec::new();
    let mut links = Vec::new();
    for _ in 0..repetitions {
        for suite in suites {
            for question in &suite.questions {
                let started = Instant::now();
                let filter = Filter {
                    kind: question.kind.map(|kind| {
                        use link_actions::value::Words;
                        link_memory_tool::Kind::parse(kind.word()).unwrap()
                    }),
                    under: question.under.clone(),
                    since: question
                        .since
                        .as_deref()
                        .map(link_memory_tool::parse_time)
                        .transpose()?,
                    until: None,
                };
                let (result, observed) =
                    index.reader().search_observed(&question.query, filter, 5)?;
                ensure!(
                    !result.stopped,
                    "warm word retrieval exceeded its ranking budget"
                );
                ensure!(
                    observed.semantic_state == link_memory_tool::cli::SearchSemanticState::On
                        && observed.semantic_error.is_none(),
                    "warm meaning retrieval failed"
                );
                std::hint::black_box(result);
                warm.push(micros(started));
                let took = &observed.stages;
                for ((_, times), us) in stages.iter_mut().zip([
                    took.words_us,
                    took.embed_us,
                    took.scan_us,
                    took.rescore_us,
                    took.show_us,
                ]) {
                    times.push(us);
                }
            }
        }
        let document = &suites[0].documents[0];
        let started = Instant::now();
        ensure!(
            index.read(&document.path, 1, Some(8), None)?.is_some(),
            "indexed source was unreadable"
        );
        reads.push(micros(started));
        let started = Instant::now();
        let listing = index.list(
            &Filter {
                under: Some("memory/answers".into()),
                ..Filter::default()
            },
            20,
        )?;
        ensure!(
            listing
                .documents
                .iter()
                .all(|d| d.path.starts_with("memory/answers/")),
            "list escaped its filter"
        );
        lists.push(micros(started));
        let started = Instant::now();
        ensure!(
            index
                .links(
                    &suites
                        .iter()
                        .flat_map(|s| &s.documents)
                        .find(|d| d.text.contains("]("))
                        .context("linked source fixture")?
                        .path
                )?
                .is_some_and(|links| !links.to.is_empty()),
            "indexed link did not reach its target"
        );
        links.push(micros(started));
    }
    times.extend([resources::latency("search-warm", warm)]);
    times.extend(
        stages
            .into_iter()
            .map(|(operation, us)| resources::latency(operation, us)),
    );
    times.extend([
        resources::latency("read", reads),
        resources::latency("list-under", lists),
        resources::latency("links", links),
    ]);
    Ok((quality, times))
}

fn save(report: &EvaluationScaleReport) -> Result<()> {
    report.validate("scale report")?;
    let text = serde_json::to_string(report)?;
    if let Some(path) = &report.settings.output {
        std::fs::write(path, &text)?;
    }
    println!("{text}");
    Ok(())
}

#[test]
#[ignore = "explicitly creates and indexes a corpus sized to available disk space"]
fn search_quality_scales_to_available_disk() -> Result<()> {
    let settings = match std::env::var_os("LNK_TEST_MEMORY_SCALE") {
        Some(path) => toml::from_str(&std::fs::read_to_string(path)?)?,
        None => super::settings(),
    };
    validate(&settings)?;
    let (recording, vectors) = super::super::real::load(&super::super::real::recording_path())?;
    let mut replay = super::super::real::Recorded::new(&recording, vectors)?;
    if let Some(endpoint) = &settings.endpoint {
        replay.live_queries(endpoint, &recording.provenance.model)?;
    }
    let replay = Arc::new(replay);
    let root = TempDir::new("adaptive-memory-scale");
    let home = root.join("home");
    let state = root.join("state");
    std::fs::create_dir_all(&home)?;
    std::fs::create_dir_all(&state)?;
    let file = state.join("index.sqlite");
    let (capacity, available) = resources::disk(&home)?;
    let mut target = resources::budget(available, &settings)?;
    let atoms = data::atoms(&settings);
    let mut suites = vec![
        super::super::suite(),
        super::super::parse(include_str!("../answers.toml")),
        super::super::parse(include_str!("../checks.toml")),
    ];
    suites.push(super::super::parse(include_str!("../links.toml")));
    suites.push(long_suite(&settings, &atoms));
    for suite in &suites {
        super::super::write(&home, suite);
    }
    let mut report = EvaluationScaleReport {
        os: std::env::consts::OS.into(),
        arch: std::env::consts::ARCH.into(),
        cpus: std::thread::available_parallelism()?.get() as u64,
        debug_assertions: cfg!(debug_assertions),
        disk_capacity_bytes: capacity,
        disk_available_before_bytes: available,
        reserve_bytes: settings.reserve_bytes,
        target_source_allocated_bytes: target,
        index_allowance_used: settings.index_allowance,
        unique_recorded_inputs: recording.inputs.len() as u64,
        inference: if settings.endpoint.is_some() {
            EvaluationScaleInference::LiveQueryRecordedDocuments
        } else {
            EvaluationScaleInference::Recorded
        },
        provenance: recording.provenance,
        settings,
        algorithm: link_memory_tool::algorithm::current().clone(),
        stages: Vec::new(),
    };
    let mut n = 0_u64;
    let mut exhausted = false;
    let mut indexed_allocated = 0_u64;
    for checkpoint in report.settings.checkpoints.clone() {
        let began = Instant::now();
        let goal = (target as f64 * checkpoint) as u64;
        let (_, _, mut allocated) = resources::sizes(&home)?;
        while allocated < goal {
            if n.is_multiple_of(u64::from(report.settings.files_per_group)) {
                let (_, free) = resources::disk(&home)?;
                let remaining_index = ((allocated as f64 * report.index_allowance_used) as u64)
                    .saturating_sub(indexed_allocated);
                let room = report.settings.reserve_bytes + remaining_index;
                if free <= room {
                    exhausted = true;
                    break;
                }
                eprintln!(
                    "scale generation: files={n} source_allocated={allocated} available={free}"
                );
            }
            let text = data::document(n, &report.settings, &atoms);
            let path = home.join(format!(
                "memory/scale/{}/{n}.md",
                n / u64::from(report.settings.files_per_group)
            ));
            write(&path, &text, &report.settings)?;
            use std::os::unix::fs::MetadataExt;
            allocated += std::fs::metadata(path)?.blocks() * 512;
            n += 1;
        }
        let create_us = micros(began);
        let began = Instant::now();
        let mut index = Index::open(&home, Some(&file))?;
        index.spend(link_memory_tool::opinions::Opinions {
            reserve: report.reserve_bytes,
            ..index.opinions().clone()
        })?;
        index.refresh()?;
        let index_us = micros(began);
        let began = Instant::now();
        index.embed_with(replay.clone())?;
        let mut embedded = 0;
        loop {
            let batch = index.embed_pending(usize::from(report.settings.embedding_batch))?;
            if batch == 0 {
                break;
            }
            embedded += batch;
            if embedded.is_multiple_of(8192) {
                let (_, free) = resources::disk(&home)?;
                ensure!(
                    free >= report.reserve_bytes,
                    "embedding reached the free-space reserve"
                );
                eprintln!("scale embedding: {embedded} passages this stage");
            }
        }
        let embed_us = micros(began);
        let before_read = resources::process_reads()?;
        let before_small = index.small_read();
        let before_scored = index.scored();
        let (quality, latencies) = measure(&index, &suites, report.settings.repetitions)?;
        let process_read_bytes = resources::process_reads()?
            .zip(before_read)
            .map(|(after, before)| after - before);
        let database = rusqlite::Connection::open(&file)?;
        let (documents_indexed, passages_indexed, passages_embedded): (i64, i64, i64) = database.query_row(
            "SELECT (SELECT count(*) FROM documents), (SELECT count(*) FROM passages), (SELECT count(*) FROM passages WHERE slot IS NOT NULL)",
            [], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )?;
        let (documents_indexed, passages_indexed, passages_embedded) = (
            documents_indexed as u64,
            passages_indexed as u64,
            passages_embedded as u64,
        );
        let (unique_documents, unique_passage_texts): (i64, i64) = database.query_row(
            "SELECT (SELECT count(DISTINCT hash) FROM documents), (SELECT count(DISTINCT hash) FROM passages)",
            [], |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        let (files, source_bytes, source_allocated_bytes) = resources::sizes(&home)?;
        let (_, index_bytes, index_allocated_bytes) = resources::sizes(&state)?;
        indexed_allocated = index_allocated_bytes;
        let vector_bytes = link_memory_tool::vectors::files_of(&file)
            .iter()
            .map(|p| std::fs::metadata(p).map(|m| m.len()))
            .collect::<std::io::Result<Vec<_>>>()?
            .into_iter()
            .sum();
        let (_, available_bytes) = resources::disk(&home)?;
        let longest_lines = suites
            .last()
            .unwrap()
            .documents
            .iter()
            .map(|d| d.text.lines().count() as u64)
            .max()
            .unwrap();
        report.stages.push(EvaluationScaleStage {
            files,
            budget_source_bytes: goal,
            source_bytes,
            source_allocated_bytes,
            longest_lines,
            documents_indexed,
            unique_documents: unique_documents as u64,
            unique_passage_texts: unique_passage_texts as u64,
            passages_indexed,
            passages_embedded,
            index_bytes,
            index_allocated_bytes,
            vector_bytes,
            available_bytes,
            create_us,
            index_us,
            embed_us,
            peak_rss_bytes: resources::peak_rss()?,
            small_vector_read_bytes: index.small_read() - before_small,
            word_passages_scored: index.scored() - before_scored,
            process_read_bytes,
            latencies,
            quality,
        });
        if checkpoint < 1.0 {
            report.index_allowance_used = index_allocated_bytes as f64
                / source_allocated_bytes as f64
                * report.settings.index_margin;
            target =
                resources::budget_with(available, &report.settings, report.index_allowance_used)?;
            report.target_source_allocated_bytes = target;
        }
        save(&report)?;
        ensure!(
            passages_embedded == passages_indexed,
            "partial embedding coverage"
        );
        ensure!(
            documents_indexed == files,
            "some source files were not indexed"
        );
        ensure!(
            available_bytes >= report.reserve_bytes,
            "disk reserve was consumed"
        );
        for (suite, quality) in suites.iter().zip(&report.stages.last().unwrap().quality) {
            super::super::assert_gates(suite, quality);
            ensure!(
                quality.questions.iter().all(|q| !q.stopped
                    && q.observation.semantic_state
                        == link_memory_tool::cli::SearchSemanticState::On
                    && q.observation.semantic_error.is_none()),
                "incomplete or failed retrieval in scale quality"
            );
        }
        eprintln!(
            "scale stage complete: files={files} source={source_bytes} index={index_bytes} passages={passages_indexed}"
        );
        drop(database);
        drop(index);
        if exhausted {
            break;
        }
    }
    Ok(())
}
