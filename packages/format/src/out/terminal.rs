//! A write to the terminal that fails: said nowhere, since the terminal
//! is where it would be said.

/// What became of a write to the terminal, standard error or standard
/// output. A failure there has no reader left to tell (a closed pipe, a
/// terminal hung up), and saying it would be one more write to the same
/// place, so it ends here, the one place that drops it.
pub(crate) fn shown(written: std::io::Result<()>) {
    drop(written);
}
