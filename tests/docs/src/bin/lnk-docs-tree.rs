//! Update persisted site outlines and README indexes, or check their freshness.

use std::path::PathBuf;
use std::process::ExitCode;

/// One of `--write` or `--check`, never neither: a run says which it is.
#[derive(clap::Parser)]
#[command(about = "Check or update site outlines and README indexes")]
#[command(group(clap::ArgGroup::new("mode").required(true).args(["write", "check"])))]
struct Cli {
    #[arg(long, default_value = ".")]
    root: PathBuf,
    /// Write every stale outline, index and generated reference.
    #[arg(long)]
    write: bool,
    /// Refuse a stale or unreachable page, writing nothing.
    #[arg(long)]
    check: bool,
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("docs-tree: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), String> {
    let Cli { root, write, check } = link_spec::entry::plain();
    debug_assert!(write != check, "the mode group takes exactly one");
    let root = root.canonicalize().map_err(|e| e.to_string())?;
    link_docs_check::docs_tree::run(&root, write)
}

#[cfg(test)]
link_test_kit::program!(unit);
