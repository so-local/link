//! Copies collapse only when they preserve this query's retained evidence.

use super::{NEAR, NEAR_PASSAGES, Passages};

pub(super) fn duplicate(shown: &Passages, candidate: &Passages, relevant: &[i64]) -> bool {
    shown.each == candidate.each
        || (copies(shown, candidate) && relevant.iter().all(|hash| shown.each.contains(hash)))
}

/// Whether two documents' passages make them copies: all the same or,
/// with many, nearly all.
fn copies(a: &Passages, b: &Passages) -> bool {
    if a.each == b.each {
        return true;
    }
    if a.each.len().min(b.each.len()) < NEAR_PASSAGES {
        return false;
    }
    let shared = a.each.intersection(&b.each).count();
    let union = a.each.len() + b.each.len() - shared;
    shared as f64 / union as f64 >= NEAR
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copies_are_the_same_passages_or_many_and_nearly() {
        let of = |hashes: std::ops::Range<i64>| Passages {
            each: hashes.collect(),
        };
        assert!(copies(&of(0..3), &of(0..3)));
        // Short: only the same passages.
        assert!(!copies(&of(0..3), &of(0..4)));
        // Many: nearly all.
        assert!(copies(&of(0..40), &of(0..41)));
        assert!(!copies(&of(0..40), &of(10..50)));
    }
}
