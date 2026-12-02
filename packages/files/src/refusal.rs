//! What a person gave, refused: an error a person can act on, never a
//! fault of Link's to report. It lives here, the lowest package, so every
//! package can mark its own; `link-format` re-exports it and makes a
//! report from it a usage error.

/// What a person gave, refused: a spec file or a flag that doesn't read.
/// It reads as its cause did, line for line ([`refused`]).
#[derive(Debug)]
pub struct Refused(pub anyhow::Error);

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl std::error::Error for Refused {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        self.0.source()
    }
}

/// `err`, marked as [`Refused`]: what the person gave, not Link.
pub fn refused(err: anyhow::Error) -> anyhow::Error {
    match err.chain().any(|c| c.is::<Refused>()) {
        true => err,
        false => anyhow::Error::new(Refused(err)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_refusal_is_marked_once_and_reads_as_its_cause() {
        let once = refused(anyhow::anyhow!("no box named web"));
        assert_eq!(once.to_string(), "no box named web");
        let twice = refused(once);
        assert_eq!(twice.chain().filter(|c| c.is::<Refused>()).count(), 1);
    }
}
