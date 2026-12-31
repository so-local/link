//! A bounded contiguous window retains both engines' available evidence.

use anyhow::{Context, Result, ensure};
use rusqlite::params;

use crate::Reader;
use crate::cli::{SearchContextSettings, SearchPassageEvidence, SearchSourceKind, SearchSupport};

impl Reader {
    pub(crate) fn context_bytes(
        &self,
        anchor: &SearchPassageEvidence,
        retained: &[SearchPassageEvidence],
        bytes: &mut Vec<u8>,
        settings: &SearchContextSettings,
    ) -> Result<(Vec<SearchSupport>, u32, u64)> {
        let source = &anchor.source;
        let cap = u64::from(settings.bytes);
        if source.end.saturating_sub(source.start) >= cap {
            return Ok((Vec::new(), anchor.line, 0));
        }
        let eligible: Vec<_> = retained
            .iter()
            .filter(|p| {
                p.path == anchor.path
                    && p.source.document == source.document
                    && p.source.document_hash == source.document_hash
                    && p.source.kind == SearchSourceKind::Text
            })
            .collect();
        let first = eligible
            .iter()
            .map(|p| p.source.start)
            .min()
            .unwrap_or(source.start);
        let last = eligible
            .iter()
            .map(|p| p.source.end)
            .max()
            .unwrap_or(source.end);
        let first = if last.saturating_sub(first) <= cap {
            first
        } else {
            source.start
        };
        let mut candidates = self.context_candidates(anchor, &eligible, first, settings)?;
        // An earlier candidate separated by too many gaps must not push
        // the selected anchor outside the bounded window.
        if first < source.start && !candidates.iter().any(|p| p.source == *source) {
            candidates = self.context_candidates(anchor, &eligible, source.start, settings)?;
        }
        if !candidates.iter().any(|p| p.source == *source) {
            return Ok((Vec::new(), anchor.line, 1));
        }
        if candidates.len() <= 1 {
            return Ok((Vec::new(), anchor.line, 0));
        }
        let start = candidates[0].source.start;
        let end = candidates.last().unwrap().source.end;
        let first_line = candidates[0].line;
        // One extra bounded read covers the entire proposed window.
        // Every piece, including the original anchor, is revalidated.
        let Some(window) = crate::source::range(
            &self.db,
            self.common.files.as_ref(),
            source.document as i64,
            &anchor.path,
            start,
            end,
        )?
        else {
            return Ok((Vec::new(), anchor.line, 1));
        };
        let mut accepted = Vec::new();
        let mut consumed = 0;
        let mut anchor_seen = false;
        let mut stale = 0;
        for candidate in candidates {
            let range = candidate
                .source
                .start
                .checked_sub(start)
                .zip(candidate.source.end.checked_sub(start));
            let Some((from, to)) = range.filter(|(from, to)| {
                *from >= consumed as u64 && *to >= *from && *to <= window.len() as u64
            }) else {
                stale += 1;
                break;
            };
            let (from, to) = (from as usize, to as usize);
            if !window[consumed..from].iter().all(u8::is_ascii_whitespace)
                || first_line as usize + window[..from].iter().filter(|b| **b == b'\n').count()
                    != candidate.line as usize
                || format!("{:016x}", crate::semantic::hash(&window[from..to]))
                    != candidate.source.hash
            {
                stale += 1;
                break;
            }
            if candidate.source.passage == source.passage {
                if candidate.source != *source || &window[from..to] != bytes.as_slice() {
                    stale += 1;
                    break;
                }
                anchor_seen = true;
            } else {
                accepted.push(candidate);
            }
            consumed = to;
        }
        if !anchor_seen || accepted.is_empty() {
            return Ok((Vec::new(), anchor.line, stale));
        }
        *bytes = window[..consumed].to_vec();
        Ok((accepted, first_line, stale))
    }

    fn context_candidates(
        &self,
        anchor: &SearchPassageEvidence,
        known: &[&SearchPassageEvidence],
        start: u64,
        settings: &SearchContextSettings,
    ) -> Result<Vec<SearchSupport>> {
        let source = &anchor.source;
        let version = u64::from_str_radix(&source.document_hash, 16)? as i64;
        let mut statement = self.db.prepare_cached(
            "SELECT p.id, p.start, p.end, p.hash, p.line
             FROM passages p JOIN documents d ON d.id = p.document
             WHERE d.id = ?1 AND d.path = ?2 AND d.hash = ?3 AND p.start >= ?4
             ORDER BY p.start LIMIT ?5",
        )?;
        let mut candidates = Vec::new();
        let mut added = 0;
        let limit = usize::from(settings.passages) + known.len();
        for row in statement.query_map(
            params![
                source.document as i64,
                anchor.path,
                version,
                i64::try_from(start).context("context start")?,
                limit as i64
            ],
            |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, i64>(1)?,
                    row.get::<_, i64>(2)?,
                    row.get::<_, i64>(3)?,
                    row.get::<_, u32>(4)?,
                ))
            },
        )? {
            let (passage, from, end, hash, line) = row?;
            let passage = u64::try_from(passage).context("context passage identity")?;
            let from = u64::try_from(from).context("context start")?;
            let end = u64::try_from(end).context("context end")?;
            ensure!(end >= from, "context passage ends before its start");
            let mut next = source.clone();
            next.passage = passage;
            next.start = from;
            next.end = end;
            next.hash = format!("{hash:016x}");
            next.kind = SearchSourceKind::Text;
            if !known.iter().any(|p| p.source == next && p.line == line) {
                added += 1;
            }
            if added > settings.passages || end.saturating_sub(start) > u64::from(settings.bytes) {
                break;
            }
            candidates.push(SearchSupport {
                path: anchor.path.clone(),
                line,
                source: next,
            });
        }
        Ok(candidates)
    }
}
