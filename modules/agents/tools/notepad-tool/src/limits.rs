//! Link Notepad's limits, as `limits.toml` sets them, read once.

/// Link Notepad's limits.
#[derive(Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Limits {
    /// The most the notes hold, in bytes, when `serve` isn't told.
    pub most: u64,
    /// The largest notes file read, in bytes.
    pub file_max: u64,
    /// The most times a note is written again after another writer
    /// changed the notes first.
    pub tries: usize,
}

/// Link Notepad's limits, as `limits.toml` sets them.
pub fn limits() -> &'static Limits {
    static LIMITS: std::sync::LazyLock<Limits> = std::sync::LazyLock::new(|| {
        let limits: Limits =
            toml::from_str(include_str!("limits.toml")).expect("Link Notepad's limits.toml");
        assert!(limits.most > 0 && limits.most <= limits.file_max && limits.tries > 0);
        limits
    });
    &LIMITS
}

#[cfg(test)]
mod tests {
    /// The limits read, and hold together.
    #[test]
    fn the_limits_read_and_hold_together() {
        let limits = super::limits();
        assert_eq!(limits.most, 4096);
    }
}
