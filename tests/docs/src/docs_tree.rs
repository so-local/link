//! What `lnk-docs-tree` does: write a workspace's generated references,
//! site outlines and README indexes, or check that they're fresh.

use std::path::{Path, PathBuf};

use crate::Tree;
use crate::navigation::Navigation;

/// Writes every stale file of the workspace at `root`, or without `write`
/// refuses a stale or unreachable page and writes nothing.
pub fn run(root: &Path, write: bool) -> Result<(), String> {
    // The references first, so the indexes below list a page they add.
    let references = crate::references::files(root).map_err(|e| format!("{e:#}"))?;
    if write {
        let changed = references.write(root).map_err(|e| format!("{e:#}"))?;
        println!("{changed} generated references updated");
    }
    // The indexed workspace's own list, which says what is data there;
    // this check's own where the root holds none.
    let large = crate::large_files_of(root)?
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("large-files.toml"));
    let tree = Tree::read(root, false, &large);
    let navigation = Navigation::new(&tree);
    let updates = navigation.updates()?;
    if write {
        for update in &updates {
            std::fs::write(&update.path, &update.text)
                .map_err(|e| format!("{}: {e}", update.path.display()))?;
        }
        println!(
            "{} documents; {} navigation files updated",
            navigation.document_count(),
            updates.len()
        );
        return Ok(());
    }
    for update in &updates {
        eprintln!("{}: missing or stale navigation", tree.shown(&update.path));
    }
    let problems = references.problems(root).map_err(|e| format!("{e:#}"))?;
    for problem in &problems {
        eprintln!("{problem}");
    }
    let unreachable = navigation.unreachable();
    for path in &unreachable {
        eprintln!("{}: no reading path from README.md", tree.shown(path));
    }
    println!(
        "{} documents; {} stale indexes; {} unreachable documents",
        navigation.document_count(),
        updates.len(),
        unreachable.len()
    );
    if updates.is_empty() && unreachable.is_empty() && problems.is_empty() {
        Ok(())
    } else {
        Err("run again with --write to regenerate navigation and references".into())
    }
}
