//! Where a conversation last says what a search asks: of its passages
//! matching about as well as its best, the newest. A conversation only
//! grows, so what it says later is what's true now, and a fact the person
//! changed is found where it was changed, never where it was first said
//! ([`Words::matching`]).

use anyhow::Result;
use tantivy::query::{BooleanQuery, ConstScoreQuery, EnableScoring, Occur, Query, TermQuery};
use tantivy::schema::IndexRecordOption;
use tantivy::{Searcher, Term};

use super::words::{Stats, Tag, Words, query};

impl Words {
    /// The passages of `document` that `terms` match (each of them, with
    /// `every`) with a score of at least `least`, scored as
    /// [`Words::best`] scores them, by their IDs. Only the document's own
    /// postings are read: its term narrows the query, scoring nothing.
    pub(crate) fn matching(
        &self,
        searcher: &Searcher,
        terms: &[String],
        every: bool,
        document: i64,
        least: f64,
    ) -> Result<Vec<i64>> {
        let passages = self.count(searcher, Tag::Passage)?;
        let stats = Stats { searcher, passages };
        let only = TermQuery::new(
            Term::from_field_u64(self.fields.document, document as u64),
            IndexRecordOption::Basic,
        );
        let query = BooleanQuery::new(vec![
            (
                Occur::Must,
                Box::new(ConstScoreQuery::new(Box::new(only), 0.0)) as Box<dyn Query>,
            ),
            (Occur::Must, query(self.fields.body, terms, every)),
        ]);
        let weight = query.weight(EnableScoring::enabled_from_statistics_provider(
            &stats, searcher,
        ))?;
        let mut found = Vec::new();
        for segment in searcher.segment_readers() {
            let ids = segment.fast_fields().u64("passage")?;
            let alive = segment.alive_bitset();
            weight.for_each(segment, &mut |doc, score| {
                if !alive.is_some_and(|a| a.is_deleted(doc))
                    && f64::from(score) >= least
                    && let Some(id) = ids.first(doc)
                {
                    found.push(id as i64);
                }
            })?;
        }
        Ok(found)
    }
}
