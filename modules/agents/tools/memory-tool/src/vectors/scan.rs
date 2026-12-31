//! Bounded coarse candidates, the raw nearest slots and the nearest
//! distinct codes, from one pass over the codes' file.

use std::collections::{BinaryHeap, HashSet};

use anyhow::{Context, Result};

use super::{Kept, Mapped, code};

/// What one pass over the codes found: the nearest slots, and the nearest
/// slots with distinct codes, each `(differing bits, slot)`, fewest first.
pub struct Scanned {
    pub nearest: Vec<(u32, u64)>,
    pub distinct: Vec<(u32, u64)>,
}

impl Kept {
    /// The `nearest` nearest slots by code distance, and the `distinct`
    /// nearest slots whose codes differ from each other's, so repeated
    /// coarse matches can't fill the second pool. One pass reads each
    /// code once, from the file mapped, never read into memory. With
    /// `allowed`, a bit for each slot, only the slots it sets compete, so a
    /// narrow filter keeps its own nearest passages.
    pub fn scan(
        &self,
        slots: u64,
        query: &[f32],
        nearest: usize,
        distinct: usize,
        allowed: Option<&[u64]>,
    ) -> Result<Scanned> {
        let mut found = Scanned {
            nearest: Vec::new(),
            distinct: Vec::new(),
        };
        let asked = code(query);
        let bytes = self.code_bytes();
        let file = match std::fs::File::open(&self.codes) {
            Ok(file) => file,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(found),
            Err(err) => return Err(err).context("opening the vectors' codes"),
        };
        let length = (file.metadata()?.len() / bytes as u64).min(slots) as usize * bytes;
        if length == 0 || nearest + distinct == 0 {
            return Ok(found);
        }
        let mapped = Mapped::of(&file, length)?;
        let mut near: BinaryHeap<(u32, u64)> = BinaryHeap::with_capacity(nearest + 1);
        let mut far: BinaryHeap<(u32, u64)> = BinaryHeap::with_capacity(distinct + 1);
        // The codes in `far`, by their slot's bytes in the mapped file.
        let mut codes: HashSet<&[u8]> = HashSet::with_capacity(distinct + 1);
        let all = mapped.bytes();
        for (slot, mine) in all.chunks_exact(bytes).enumerate() {
            if let Some(allowed) = allowed
                && allowed
                    .get(slot / 64)
                    .is_none_or(|word| word >> (slot % 64) & 1 == 0)
            {
                continue;
            }
            let differ = distance(mine, &asked);
            let slot = slot as u64;
            if nearest > 0 && (near.len() < nearest || near.peek().is_some_and(|w| differ < w.0)) {
                if near.len() == nearest {
                    near.pop();
                }
                near.push((differ, slot));
            }
            // Distance first: most slots are too far for either pool, and
            // only a slot near enough is looked up among the codes kept.
            if distinct == 0
                || (far.len() == distinct && far.peek().is_some_and(|w| differ >= w.0))
                || codes.contains(mine)
            {
                continue;
            }
            if far.len() == distinct
                && let Some((_, removed)) = far.pop()
            {
                let at = removed as usize * bytes;
                codes.remove(&all[at..at + bytes]);
            }
            codes.insert(mine);
            far.push((differ, slot));
        }
        found.nearest = near.into_sorted_vec();
        found.distinct = far.into_sorted_vec();
        Ok(found)
    }
}

/// The bits that differ between two codes of the same length, eight bytes
/// at a time.
fn distance(mine: &[u8], asked: &[u8]) -> u32 {
    let (wide_mine, rest_mine) = mine.as_chunks::<8>();
    let (wide_asked, rest_asked) = asked.as_chunks::<8>();
    let wide: u32 = wide_mine
        .iter()
        .zip(wide_asked)
        .map(|(a, b)| (u64::from_le_bytes(*a) ^ u64::from_le_bytes(*b)).count_ones())
        .sum();
    let rest: u32 = rest_mine
        .iter()
        .zip(rest_asked)
        .map(|(a, b)| (a ^ b).count_ones())
        .sum();
    wide + rest
}

#[cfg(test)]
mod tests {
    use super::distance;

    #[test]
    fn distance_counts_differing_bits_past_whole_words() {
        let a = [0xffu8; 13];
        let mut b = [0xffu8; 13];
        b[0] = 0xfe;
        b[12] = 0x0f;
        assert_eq!(distance(&a, &b), 5);
        assert_eq!(distance(&a, &a), 0);
    }
}
