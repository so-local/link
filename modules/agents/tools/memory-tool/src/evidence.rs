//! Engine candidates keep indexed source locations through rank fusion.

use crate::cli::{
    SearchCandidate, SearchContextSettings, SearchEngine, SearchEvidenceStrategy, SearchFused,
    SearchObservation, SearchSource, SearchSourceKind,
};
use crate::{Hit, Reader, kind_of};
use anyhow::{Context, Result, ensure};
use rusqlite::{OptionalExtension, params};

impl Reader {
    pub(crate) fn candidates<'a>(
        &self,
        ranked: impl Iterator<Item = (i64, i64, usize, f64, &'a str)>,
        engine: SearchEngine,
    ) -> Result<Vec<SearchCandidate>> {
        let mut source = self.db.prepare_cached(
            "SELECT p.start, p.end, p.hash, d.hash
             FROM passages p JOIN documents d ON d.id = p.document
             WHERE p.id = ?1 AND d.id = ?2 AND d.path = ?3 AND p.line = ?4",
        )?;
        let mut candidates = Vec::new();
        for (rank, (document, passage, line, score, path)) in ranked.enumerate() {
            let row: Option<(i64, i64, i64, i64)> = source
                .query_row(params![passage, document, path, line as i64], |row| {
                    Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
                })
                .optional()?;
            // Gone or moved since the engine read it. Never relabel its
            // old score as a different passage at a new source position.
            let Some((start, end, hash, document_hash)) = row else {
                continue;
            };
            ensure!(end >= start, "indexed passage ends before its start");
            candidates.push(SearchCandidate {
                path: path.to_string(),
                line: u32::try_from(line).context("candidate source line")?,
                score,
                rank: u32::try_from(rank + 1).context("candidate engine rank")?,
                engine,
                source: SearchSource {
                    kind: if start == end {
                        SearchSourceKind::TitleOnly
                    } else {
                        SearchSourceKind::Text
                    },
                    document: u64::try_from(document).context("candidate document identity")?,
                    passage: u64::try_from(passage).context("candidate passage identity")?,
                    start: u64::try_from(start).context("candidate start")?,
                    end: u64::try_from(end).context("candidate end")?,
                    hash: format!("{hash:016x}"),
                    document_hash: format!("{document_hash:016x}"),
                },
            });
        }
        Ok(candidates)
    }

    /// At most two bounded source reads: the selected passage, then the
    /// other engine's evidence when that source has changed or disappeared.
    pub(crate) fn evidence_hit(
        &self,
        terms: &[String],
        mut fused: SearchFused,
        at: usize,
        strategy: SearchEvidenceStrategy,
        context: Option<&SearchContextSettings>,
        observed: Option<&mut SearchObservation>,
    ) -> Result<(Option<Hit>, u64)> {
        let has = |engine| {
            fused
                .passages
                .iter()
                .any(|p| p.contributions.iter().any(|c| c.engine == engine))
        };
        let matched = match (has(SearchEngine::Words), has(SearchEngine::Meaning)) {
            (true, true) => "both",
            (true, false) => "words",
            _ => "meaning",
        };
        crate::algorithm::order(&mut fused.passages, strategy);
        let mut source = self.db.prepare_cached(
            "SELECT d.kind, d.title, d.modified FROM documents d
             JOIN passages p ON p.document = d.id
             WHERE d.id = ?1 AND p.id = ?2 AND d.path = ?3
               AND p.line = ?4 AND p.start = ?5 AND p.end = ?6
               AND p.hash = ?7 AND d.hash = ?8",
        )?;
        let mut stale = 0;
        let retained = fused.passages.clone();
        for passage in fused.passages {
            let chosen = crate::algorithm::contribution(&passage, strategy);
            let location = &passage.source;
            let row: Option<(String, String, i64)> = source
                .query_row(
                    params![
                        i64::try_from(location.document).context("document identity")?,
                        i64::try_from(location.passage).context("passage identity")?,
                        passage.path,
                        passage.line,
                        i64::try_from(location.start).context("passage start")?,
                        i64::try_from(location.end).context("passage end")?,
                        u64::from_str_radix(&location.hash, 16).context("passage hash")? as i64,
                        u64::from_str_radix(&location.document_hash, 16).context("document hash")?
                            as i64,
                    ],
                    |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
                )
                .optional()?;
            let Some((kind, title, modified)) = row else {
                stale += 1;
                continue;
            };
            let mut text_source = location.kind == SearchSourceKind::Text;
            let mut unread = None;
            let bytes = if text_source {
                crate::source::range(
                    &self.db,
                    self.common.files.as_ref(),
                    location.document as i64,
                    &passage.path,
                    location.start,
                    location.end,
                )
                // There, and not read now: found as it was, without its
                // text, and the search goes on.
                .unwrap_or_else(|err| {
                    unread = Some(format!("Its text can't be read now: {err:#}."));
                    text_source = false;
                    Some(Vec::new())
                })
            } else {
                // An unreadable conversation or empty document remains
                // discoverable by its indexed title, with no invented text.
                Some(Vec::new())
            };
            let Some(mut bytes) = bytes else {
                stale += 1;
                continue;
            };
            if text_source && format!("{:016x}", crate::semantic::hash(&bytes)) != location.hash {
                stale += 1;
                continue;
            }
            let (added, excerpt_line) = if text_source && let Some(context) = context {
                let (added, line, discarded) =
                    self.context_bytes(&passage, &retained, &mut bytes, context)?;
                stale += discarded;
                (added, line)
            } else {
                (Vec::new(), passage.line)
            };
            let text = String::from_utf8_lossy(&bytes);
            let highlight = if chosen.engine == SearchEngine::Words {
                terms
            } else {
                &[]
            };
            let (snippet, offset) = if added.is_empty() {
                crate::snippets::select(&text, highlight, |text| self.common.words.terms(text))
            } else {
                crate::snippets::expanded(&text, highlight, |text| self.common.words.terms(text))
            };
            let line = excerpt_line as usize + offset - 1;
            let best_line =
                crate::snippets::best_line(&text, terms, |text| self.common.words.terms(text))
                    .map(|best| excerpt_line as usize + best - 1)
                    .filter(|best| *best != line);
            if let Some(observed) = observed {
                observed.context.extend(added);
                observed.selected.push(SearchCandidate {
                    path: passage.path.clone(),
                    line: passage.line,
                    score: chosen.score,
                    rank: chosen.rank,
                    engine: chosen.engine,
                    source: passage.source.clone(),
                });
            }
            let hit = Hit {
                path: passage.path,
                kind: kind_of(&kind),
                title,
                modified: modified / 1_000_000_000,
                snippet: unread.unwrap_or(snippet),
                matched,
                line,
                best_line,
                copies: Vec::new(),
                at: at + 1,
            };
            return Ok((Some(hit), stale));
        }
        Ok((None, stale))
    }
}
