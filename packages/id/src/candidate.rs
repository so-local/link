//! The one candidate generator: a new ID's id, drawn at random, which
//! its owner reserves ([`crate::reserve`]) before it names anything.

use std::fs::File;
use std::io::Read;
use std::sync::OnceLock;

use crate::limits::limits;

/// The kernel's generator, as a file.
const KERNEL: &str = "/dev/urandom";

/// The kernel's generator, kept open from the first ID on, so a program
/// that has run out of files still draws one.
fn kernel() -> std::io::Result<&'static File> {
    static KEPT: OnceLock<File> = OnceLock::new();
    if let Some(kept) = KEPT.get() {
        return Ok(kept);
    }
    let opened = File::open(KERNEL)?;
    Ok(KEPT.get_or_init(|| opened))
}

/// The system's randomness failed, and how, so no candidate was drawn.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoRandomness(std::io::ErrorKind);

impl std::fmt::Display for NoRandomness {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "no randomness to draw a new ID from: {KERNEL}: {}",
            self.0
        )
    }
}

impl std::error::Error for NoRandomness {}

/// A new ID's candidate: `limits.toml`'s `candidate_length` bytes of its
/// `candidate_alphabet`, none likelier than another. Random, so two
/// owners' rarely meet, but only a reservation makes one an ID. It holds a
/// digit, one with none drawn again, so a name ending with an ID is told
/// from one ending with a word.
pub fn candidate() -> Result<String, NoRandomness> {
    loop {
        let id = draw()?;
        if id.bytes().any(|byte| byte.is_ascii_digit()) {
            return Ok(id);
        }
    }
}

/// Random bytes read at once: most IDs need no second read.
const READ: usize = 32;

/// `candidate_length` bytes of the alphabet, none likelier than another,
/// from the kernel's generator. A cryptographic library's own takes longer
/// to seed, once a process, than most programs that name a file run.
fn draw() -> Result<String, NoRandomness> {
    let limits = limits();
    let alphabet = limits.candidate_alphabet.as_bytes();
    // The largest multiple of the alphabet's size a byte holds: a byte
    // above it is drawn again, so no byte of the alphabet is likelier.
    let fair = 256 - 256 % alphabet.len();
    let mut kernel = kernel().map_err(|why| NoRandomness(why.kind()))?;
    let mut id = String::with_capacity(limits.candidate_length);
    while id.len() < limits.candidate_length {
        let mut bytes = [0u8; READ];
        kernel
            .read_exact(&mut bytes)
            .map_err(|why| NoRandomness(why.kind()))?;
        let left = limits.candidate_length - id.len();
        let fair = bytes
            .iter()
            .map(|byte| usize::from(*byte))
            .filter(|byte| *byte < fair);
        id.extend(
            fair.take(left)
                .map(|byte| char::from(alphabet[byte % alphabet.len()])),
        );
    }
    Ok(id)
}

/// Whether `id` is one [`candidate`] could have drawn.
pub fn is_candidate(id: &str) -> bool {
    let limits = limits();
    id.len() == limits.candidate_length
        && id
            .bytes()
            .all(|b| limits.candidate_alphabet.as_bytes().contains(&b))
}

#[cfg(test)]
mod tests {
    /// A new ID holds a digit, which no word does: a name that ends with
    /// one is told from a name that ends with a word.
    #[test]
    fn a_candidate_holds_a_digit() {
        for _ in 0..5_000 {
            let id = super::candidate().unwrap();
            assert!(super::is_candidate(&id), "{id}");
            assert!(id.bytes().any(|b| b.is_ascii_digit()), "{id}");
        }
    }

    /// Every byte of the alphabet is drawn at every place, none twice as
    /// often as another, and no ID comes twice.
    #[test]
    fn candidates_are_drawn_evenly_and_never_alike() {
        let limits = super::limits();
        let mut seen = std::collections::BTreeSet::new();
        let mut counts = vec![std::collections::BTreeMap::new(); limits.candidate_length];
        for _ in 0..20_000 {
            let id = super::draw().unwrap();
            for (place, byte) in id.bytes().enumerate() {
                *counts[place].entry(byte).or_insert(0usize) += 1;
            }
            assert!(seen.insert(id));
        }
        for place in counts {
            assert_eq!(place.len(), limits.candidate_alphabet.len());
            let (least, most) = (place.values().min(), place.values().max());
            assert!(most.unwrap() < &(least.unwrap() * 2), "{place:?}");
        }
    }
}
