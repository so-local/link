//! [`Reader::search`]: matches by words and by meaning, merged, each with
//! its snippet, copies dropped. By words, the passages holding every word
//! first, then those holding the rarer words, until a deadline.

use super::*;
use crate::cli::{
    SearchAlgorithm, SearchEngine, SearchObservation, SearchSemanticState, SearchStages,
};

mod copying;

/// A search's answer, a page of it: its hits, whether it stopped ranking
/// at its deadline, and whether more may match than it ranks.
#[derive(Debug, Default)]
pub struct Searched {
    pub hits: Vec<Hit>,
    /// Ranking stopped at the search's deadline
    /// ([`crate::opinions::Opinions::deadline`]): what's here is the best
    /// of what it ranked, and more may match.
    pub stopped: bool,
    /// More documents match than either way ranks ([`RANKED`]).
    pub beyond: bool,
    /// Evidence entries skipped when their indexed location or loaded
    /// passage bytes no longer matched; independent of ranking bounds.
    pub stale_evidence: u64,
}

/// What a search by words found: each document by its best passage
/// (its id, its passage, the passage's line, how it ranks), those holding
/// every word first; whether it stopped at its deadline; and whether it
/// found more documents than it ranks.
struct ByWords {
    ranked: Vec<(i64, i64, usize, Ranked)>,
    stopped: bool,
    beyond: bool,
}

impl Reader {
    /// The best `limit` matches for `query` among the documents `filter`
    /// lets through (a kind, or none: every document): by its words and,
    /// when on, by its meaning, merged. A document ranks by its best
    /// passage. The hit's `line` is where its shown snippet starts.
    pub fn search(&self, query: &str, filter: impl Into<Filter>, limit: usize) -> Result<Vec<Hit>> {
        Ok(self.search_from(query, filter, 0, limit)?.hits)
    }

    /// [`Reader::search`], from the `from`th of what it ranks (a hit's
    /// [`Hit::at`] carries on after it): those before are passed over
    /// unread, but for their passages' hashes, so a copy of one is never
    /// shown again.
    pub fn search_from(
        &self,
        query: &str,
        filter: impl Into<Filter>,
        from: usize,
        limit: usize,
    ) -> Result<Searched> {
        let filter = filter.into();
        self.search_from_observed(
            query,
            filter,
            from,
            limit,
            crate::algorithm::current(),
            None,
        )
    }

    /// The same search with its engine candidates retained for evaluation.
    /// Ordinary tool calls never collect this diagnostic data.
    pub fn search_observed(
        &self,
        query: &str,
        filter: impl Into<Filter>,
        limit: usize,
    ) -> Result<(Searched, SearchObservation)> {
        self.search_with_algorithm(query, filter, limit, crate::algorithm::current())
    }

    /// Evaluate a declared algorithm over the same bounded engine retrieval.
    pub fn search_with_algorithm(
        &self,
        query: &str,
        filter: impl Into<Filter>,
        limit: usize,
        algorithm: &SearchAlgorithm,
    ) -> Result<(Searched, SearchObservation)> {
        crate::algorithm::validate(algorithm)?;
        let (semantic_state, semantic_model) = match self.common.semantic.state() {
            State::Off(_) => (SearchSemanticState::Off, None),
            State::Starting(model) => (SearchSemanticState::Starting, Some(model)),
            State::On(embedder) => (SearchSemanticState::On, Some(embedder.model().to_string())),
        };
        let mut observed = SearchObservation {
            words: Vec::new(),
            meaning: Vec::new(),
            semantic_state,
            semantic_model,
            semantic_error: None,
            selected: Vec::new(),
            context: Vec::new(),
            stale_evidence: 0,
            stages: SearchStages {
                words_us: 0,
                embed_us: 0,
                scan_us: 0,
                rescore_us: 0,
                show_us: 0,
            },
        };
        let result = self.search_from_observed(
            query,
            filter.into(),
            0,
            limit,
            algorithm,
            Some(&mut observed),
        )?;
        Ok((result, observed))
    }

    fn search_from_observed(
        &self,
        query: &str,
        filter: Filter,
        from: usize,
        limit: usize,
        algorithm: &SearchAlgorithm,
        mut observed: Option<&mut SearchObservation>,
    ) -> Result<Searched> {
        let terms = self.common.words.terms(query);
        if terms.is_empty() {
            bail!("search for some words");
        }
        let deadline = std::time::Instant::now()
            + std::time::Duration::from_millis(
                self.common
                    .deadline_ms
                    .load(std::sync::atomic::Ordering::Relaxed),
            );
        let mut stages = SearchStages {
            words_us: 0,
            embed_us: 0,
            scan_us: 0,
            rescore_us: 0,
            show_us: 0,
        };
        let began = std::time::Instant::now();
        let words = self.by_words(&terms, &filter, deadline, algorithm.recency.words)?;
        stages.words_us = micros(began);
        // What its words matched is embedded next, while any waits.
        if !matches!(self.common.semantic.state(), State::Off(_)) && crate::queue::waits(&self.db)?
        {
            let matched = words.ranked.iter().map(|(_, passage, ..)| *passage);
            self.common.semantic.has_matched(matched.collect());
        }
        let words_found = self.candidates(
            words.ranked.iter().map(|(id, passage, line, rank)| {
                (*id, *passage, *line, rank.score, rank.path.as_str())
            }),
            SearchEngine::Words,
        )?;
        let mut meaning = match self.by_meaning(query, &filter, &mut stages) {
            Ok(found) => found,
            Err(error) => {
                crate::warn(link_format::sentence!("Meaning search failed."), &error);
                if let Some(observed) = observed.as_deref_mut() {
                    observed.semantic_state = SearchSemanticState::Failed;
                    observed.semantic_error = Some(error.to_string());
                }
                Vec::new()
            }
        };
        by_recency(
            &mut meaning,
            |m| &m.3,
            |best| best - algorithm.recency.meaning,
        );
        let meaning_found = self.candidates(
            meaning.iter().map(|(id, passage, line, rank)| {
                (*id, *passage, *line, rank.score, rank.path.as_str())
            }),
            SearchEngine::Meaning,
        )?;
        let showing = std::time::Instant::now();
        let missing = words.ranked.len() + meaning.len() - words_found.len() - meaning_found.len();
        if let Some(observed) = observed.as_deref_mut() {
            observed.words = words_found.clone();
            observed.meaning = meaning_found.clone();
            observed.stale_evidence = missing as u64;
        }
        let mut searched = Searched {
            stopped: words.stopped,
            beyond: words.beyond || meaning.len() >= RANKED,
            stale_evidence: missing as u64,
            ..Searched::default()
        };
        let hits = &mut searched.hits;
        // Each kept hit's passages, to know a copy of it, and which of
        // them are shown.
        let mut kept: Vec<(Passages, Option<usize>)> = Vec::new();
        let fused = crate::algorithm::combine(&words_found, &meaning_found, algorithm);
        for (at, found) in fused.into_iter().enumerate() {
            if hits.len() == limit {
                break;
            }
            let id = found.document as i64;
            // A copy of one kept: named on it, not shown again.
            let these = self.passages_of(id)?;
            let relevant = found
                .passages
                .iter()
                .map(|p| u64::from_str_radix(&p.source.hash, 16).map(|hash| hash as i64))
                .collect::<std::result::Result<Vec<_>, _>>()
                .context("retained passage hash")?;
            if let Some((_, shown)) = kept
                .iter()
                .find(|k| copying::duplicate(&k.0, &these, &relevant))
            {
                if let Some(i) = shown {
                    let path: String = self.db.query_row(
                        "SELECT path FROM documents WHERE id = ?1",
                        [id],
                        |row| row.get(0),
                    )?;
                    hits[*i].copies.push(path);
                }
                continue;
            }
            if at < from {
                kept.push((these, None));
                continue;
            }
            let (shown, stale) = self.evidence_hit(
                &terms,
                found,
                at,
                algorithm.evidence,
                algorithm.context.as_ref(),
                observed.as_deref_mut(),
            )?;
            searched.stale_evidence += stale;
            if let Some(observed) = observed.as_deref_mut() {
                observed.stale_evidence += stale;
            }
            let Some(hit) = shown else {
                continue;
            };
            kept.push((these, Some(hits.len())));
            hits.push(hit);
        }
        if let Some(observed) = observed {
            stages.show_us = micros(showing);
            observed.stages = stages;
        }
        Ok(searched)
    }

    /// The documents holding `terms`, best first, each by its best
    /// passage ([`ByWords`]), ranked by Tantivy's BM25
    /// ([`crate::index::words`]). Those whose passages hold every word come
    /// first. When too few do, those holding any of the rarer words follow:
    /// a word in more than `rank-common` of the passages (`limits.toml`) is
    /// left out when the query has rarer ones. A word of the document's
    /// title adds to its best passage's score, and a document only its
    /// title matches ranks with the second. Ranking stops at `deadline`
    /// with what it has.
    fn by_words(
        &self,
        terms: &[String],
        filter: &Filter,
        deadline: std::time::Instant,
        recency: f64,
    ) -> Result<ByWords> {
        let words = &self.common.words;
        let searcher = words.searcher();
        let limits = crate::limits::limits();
        let allowed = self.allowed(filter)?;
        let lets = |document: i64| allowed.as_ref().is_none_or(|a| a.contains(&document));
        // Every word.
        let every = words.best(&searcher, terms, true, &lets, RANKED, deadline)?;
        let scored = |best: &crate::index::words::Best| {
            self.common
                .scored
                .fetch_add(best.scored, std::sync::atomic::Ordering::Relaxed);
        };
        scored(&every);
        let mut stopped = every.stopped;
        let mut beyond = every.beyond;
        let found_every: HashSet<i64> = every.found.iter().map(|f| f.document).collect();
        // Then the rarer words, while too few hold every one.
        let mut holding = Vec::with_capacity(terms.len());
        for term in terms {
            holding.push(words.holding(&searcher, term)?);
        }
        let all = self.passages()?;
        let common = |holding: u64| holding as f64 > all as f64 * limits.rank_common;
        // A word no passage holds is no rarer word to rank by.
        let rarer = holding.iter().any(|n| *n > 0 && !common(*n));
        let mut any = Vec::new();
        let asked: Vec<String> = terms
            .iter()
            .zip(&holding)
            .filter(|(_, n)| !rarer || !common(**n))
            .map(|(term, _)| term.clone())
            .collect();
        if found_every.len() < RANKED && terms.len() > 1 && !stopped {
            let unfound = |document: i64| lets(document) && !found_every.contains(&document);
            let found = words.best(&searcher, &asked, false, &unfound, RANKED, deadline)?;
            scored(&found);
            stopped |= found.stopped;
            beyond |= found.beyond;
            any = found.found;
        }
        // Each title holding a word adds the rarity of those it holds,
        // summed, times the title's weight; a document no passage of which
        // holds one ranks by its title alone, from its first passage.
        let mut rarity: HashMap<&str, f64> = HashMap::new();
        for (term, n) in terms.iter().zip(&holding) {
            rarity.insert(term, words.rarity(&searcher, *n)?);
        }
        let weigh_title = |title: &str| {
            limits.rank_title
                * words
                    .in_title(title, terms)
                    .iter()
                    .map(|t| rarity.get(t.as_str()).copied().unwrap_or(0.0))
                    .sum::<f64>()
        };
        if !stopped {
            let found: HashSet<i64> = found_every
                .iter()
                .copied()
                .chain(any.iter().map(|f| f.document))
                .collect();
            let untitled = |document: i64| lets(document) && !found.contains(&document);
            let titled = words.titled(&searcher, terms, &untitled, RANKED, deadline)?;
            scored(&titled);
            stopped |= titled.stopped;
            let mut first = self.db.prepare_cached(
                "SELECT id FROM passages WHERE document = ?1 ORDER BY start LIMIT 1",
            )?;
            for found in titled.found {
                let passage: Option<i64> = first
                    .query_row([found.document], |row| row.get(0))
                    .optional()?;
                if let Some(passage) = passage {
                    any.push(crate::index::words::Found {
                        passage,
                        score: 0.0,
                        ..found
                    });
                }
            }
        }
        // Each group, each document by its best passage, best first: a
        // conversation's shown where it last says it as well.
        let mut of = self.db.prepare_cached(
            "SELECT p.line, d.modified, d.path, d.title, d.kind
             FROM passages p JOIN documents d ON d.id = p.document
             WHERE p.id = ?1 AND d.id = ?2",
        )?;
        let mut group =
            |found: Vec<crate::index::words::Found>, asked: (&[String], bool)| -> Result<Vec<_>> {
                let mut ranked = Vec::with_capacity(found.len());
                for mut found in found {
                    let row: Option<(i64, i64, String, String, String)> = of
                        .query_row([found.passage, found.document], |row| {
                            Ok((
                                row.get(0)?,
                                row.get(1)?,
                                row.get(2)?,
                                row.get(3)?,
                                row.get(4)?,
                            ))
                        })
                        .optional()?;
                    // Gone since Tantivy's searcher was taken.
                    let Some((mut line, modified, path, title, kind)) = row else {
                        continue;
                    };
                    if kind == Kind::Conversation.as_str()
                        && found.score > 0.0
                        && let Some((passage, at)) =
                            self.newest_as_well(&searcher, asked, &found, recency)?
                    {
                        (found.passage, line) = (passage, at);
                    }
                    let ranked_as = Ranked {
                        score: found.score + weigh_title(&title),
                        modified,
                        path,
                    };
                    ranked.push((
                        found.document,
                        found.passage,
                        line.max(1) as usize,
                        ranked_as,
                    ));
                }
                ranked.sort_by(|a, b| b.3.score.total_cmp(&a.3.score).then(a.0.cmp(&b.0)));
                ranked.truncate(RANKED);
                by_recency(&mut ranked, |w| &w.3, |best| best - best.abs() * recency);
                Ok(ranked)
            };
        let mut ranked = group(every.found, (terms, true))?;
        let rest = group(any, (&asked, false))?;
        ranked.extend(rest);
        beyond |= ranked.len() > RANKED;
        ranked.truncate(RANKED);
        Ok(ByWords {
            ranked,
            stopped,
            beyond,
        })
    }

    /// Of `found`'s document's passages that `asked` (its terms, and
    /// whether each must match) matches within `recency` of its best,
    /// the latest, and its line: a conversation only grows, so what it
    /// says later is what's true now. None when its best is the latest.
    fn newest_as_well(
        &self,
        searcher: &tantivy::Searcher,
        (terms, every): (&[String], bool),
        found: &crate::index::words::Found,
        recency: f64,
    ) -> Result<Option<(i64, i64)>> {
        let least = found.score - found.score.abs() * recency;
        let words = &self.common.words;
        let matching = words.matching(searcher, terms, every, found.document, least)?;
        let mut at = self
            .db
            .prepare_cached("SELECT start, line FROM passages WHERE id = ?1 AND document = ?2")?;
        let mut newest: Option<(i64, i64, i64)> = None;
        for passage in matching {
            let row: Option<(i64, i64)> = at
                .query_row([passage, found.document], |row| {
                    Ok((row.get(0)?, row.get(1)?))
                })
                .optional()?;
            if let Some((start, line)) = row
                && newest.is_none_or(|(_, s, _)| start > s)
            {
                newest = Some((passage, start, line));
            }
        }
        Ok(newest
            .filter(|(passage, _, _)| *passage != found.passage)
            .map(|(passage, _, line)| (passage, line)))
    }

    /// The documents `filter` lets through, by their IDs; none when it
    /// lets every document through.
    fn allowed(&self, filter: &Filter) -> Result<Option<HashSet<i64>>> {
        if *filter == Filter::default() {
            return Ok(None);
        }
        let mut statement = self.db.prepare_cached(&format!(
            "SELECT d.id FROM documents d WHERE {}",
            Filter::SQL
        ))?;
        let ids = statement
            .query_map(
                named_params! {":kind": filter.kind(), ":under": filter.under(),
                ":since": filter.since(), ":until": filter.until()},
                |row| row.get(0),
            )?
            .collect::<rusqlite::Result<HashSet<i64>>>()?;
        Ok(Some(ids))
    }

    /// A bit for each of the `slots` whose passage `filter` lets through,
    /// or none when nothing is filtered: so the scan by meaning ranks only
    /// what the filter allows, rather than filtering a global shortlist.
    fn allowed_slots(&self, filter: &Filter, slots: u64) -> Result<Option<Vec<u64>>> {
        if *filter == Filter::default() {
            return Ok(None);
        }
        let mut bits = vec![0u64; usize::try_from(slots.div_ceil(64))?];
        let mut statement = self.db.prepare_cached(&format!(
            "SELECT p.slot FROM passages p JOIN documents d ON d.id = p.document
             WHERE p.slot IS NOT NULL AND {}",
            Filter::SQL
        ))?;
        let found = statement.query_map(
            named_params! {":kind": filter.kind(), ":under": filter.under(),
            ":since": filter.since(), ":until": filter.until()},
            |row| row.get::<_, i64>(0),
        )?;
        for slot in found {
            let slot = usize::try_from(slot?)?;
            if let Some(word) = bits.get_mut(slot / 64) {
                *word |= 1 << (slot % 64);
            }
        }
        Ok(Some(bits))
    }

    /// How many passages the index holds, as counted while they're
    /// written.
    fn passages(&self) -> Result<u64> {
        Ok(self
            .db
            .query_row("SELECT value FROM meta WHERE key = 'passages'", [], |row| {
                row.get::<_, i64>(0)
            })
            .optional()?
            .unwrap_or(0)
            .max(0) as u64)
    }

    /// Document `id`'s passages' hashes, to know a copy of it.
    fn passages_of(&self, id: i64) -> Result<Passages> {
        let mut statement = self
            .db
            .prepare_cached("SELECT hash FROM passages WHERE document = ?1")?;
        let each = statement
            .query_map([id], |row| row.get(0))?
            .collect::<rusqlite::Result<HashSet<i64>>>()?;
        Ok(Passages { each })
    }

    /// The documents nearest `query` in meaning, best first, each by its
    /// nearest passage (its id and line); none when meaning is off or
    /// the model can't be reached. Every passage's code is compared with
    /// the query's, from the mapped codes' file, and the best few hundred
    /// rescored with their small vectors ([`crate::vectors`]): no vector is
    /// loaded whole.
    fn by_meaning(
        &self,
        query: &str,
        filter: &Filter,
        stages: &mut SearchStages,
    ) -> Result<Vec<(i64, i64, usize, Ranked)>> {
        let State::On(embedder) = self.common.semantic.state() else {
            return Ok(Vec::new());
        };
        let Some(kept) = crate::vectors::Kept::held(&self.db, &self.common.file, embedder.model())?
        else {
            return Ok(Vec::new());
        };
        // Embedded through this call's own reader: a model slow to answer
        // holds up no other call.
        let began = std::time::Instant::now();
        let asked = match embedder.embed_query(query) {
            Ok(asked) => kept.reduce(&semantic::normalized(asked)),
            // Said as it's off, not as a failure.
            Err(err) if self.common.semantic.gone(&err, embedder.model()) => {
                return Ok(Vec::new());
            }
            Err(err) => return Err(err),
        };
        stages.embed_us = micros(began);
        let began = std::time::Instant::now();
        let slots = crate::vectors::slots(&self.db)?;
        let limits = crate::limits::limits();
        let allowed = self.allowed_slots(filter, slots)?;
        let scanned = kept.scan(
            slots,
            &asked,
            limits.rescore - limits.rescore_diverse,
            limits.rescore_diverse,
            allowed.as_deref(),
        )?;
        let mut nearest = scanned.nearest;
        nearest.extend(scanned.distinct);
        stages.scan_us = micros(began);
        let began = std::time::Instant::now();
        nearest.sort_unstable();
        nearest.dedup_by_key(|candidate| candidate.1);
        let mut passage_of = self.db.prepare_cached(&format!(
            "SELECT p.id, p.document, p.line, d.modified, d.path
             FROM passages p JOIN documents d ON d.id = p.document
             WHERE p.slot = :slot AND {}",
            Filter::SQL
        ))?;
        // Each document's nearest passage, and its score.
        let mut best: HashMap<i64, (i64, usize, f64, i64, String)> = HashMap::new();
        for (_, slot) in nearest {
            let found: Option<(i64, i64, i64, i64, String)> = passage_of
                .query_row(
                    named_params! {":slot": slot as i64, ":kind": filter.kind(),
                    ":under": filter.under(), ":since": filter.since(), ":until": filter.until()},
                    |row| {
                        Ok((
                            row.get(0)?,
                            row.get(1)?,
                            row.get(2)?,
                            row.get(3)?,
                            row.get(4)?,
                        ))
                    },
                )
                .optional()?;
            let Some((passage, document, line, modified, path)) = found else {
                continue;
            };
            self.common.small_read.fetch_add(
                kept.small_read() as u64,
                std::sync::atomic::Ordering::Relaxed,
            );
            let Some(vector) = kept.read_small(slot, passage)? else {
                continue;
            };
            let score = f64::from(semantic::dot(&asked, &vector));
            // Unrelated, however it ranks.
            if score <= 0.0 {
                continue;
            }
            if best.get(&document).is_none_or(|b| score > b.2) {
                best.insert(document, (passage, line as usize, score, modified, path));
            }
        }
        let mut ranked: Vec<(i64, i64, usize, Ranked)> = best
            .into_iter()
            .map(|(document, (passage, line, score, modified, path))| {
                let ranked = Ranked {
                    score,
                    modified,
                    path,
                };
                (document, passage, line, ranked)
            })
            .collect();
        ranked.sort_by(|a, b| b.3.score.total_cmp(&a.3.score).then(a.0.cmp(&b.0)));
        ranked.truncate(RANKED);
        stages.rescore_us = micros(began);
        Ok(ranked)
    }
}

/// The microseconds since `began`, for a search's stages.
fn micros(began: std::time::Instant) -> u64 {
    u64::try_from(began.elapsed().as_micros()).unwrap_or(u64::MAX)
}

/// How well a document matched, for ranking: its score (higher is
/// better), when it last changed, its path.
struct Ranked {
    score: f64,
    modified: i64,
    path: String,
}

/// `items` best first, and among those that match about as well (each
/// at least `least(best)`, the best of them), the newest first; between
/// equals, the shorter path (the original, not `... copy`).
fn by_recency<T>(items: &mut [T], ranked: impl Fn(&T) -> &Ranked, least: impl Fn(f64) -> f64) {
    items.sort_by(|a, b| {
        let (a, b) = (ranked(a), ranked(b));
        b.score.total_cmp(&a.score)
    });
    let mut start = 0;
    while start < items.len() {
        let best = ranked(&items[start]).score;
        let end = start
            + items[start..]
                .iter()
                .take_while(|i| ranked(i).score >= least(best))
                .count();
        items[start..end].sort_by(|a, b| {
            let (a, b) = (ranked(a), ranked(b));
            b.modified
                .cmp(&a.modified)
                .then(a.path.len().cmp(&b.path.len()))
                .then(a.path.cmp(&b.path))
        });
        start = end;
    }
}

/// A document's passage hashes, compared before source reads or paging.
struct Passages {
    each: HashSet<i64>,
}
