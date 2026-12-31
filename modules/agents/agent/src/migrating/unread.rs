//! The files of an install Link can't read: each comes as it is, and the
//! plan names it.

use super::*;

/// The lines of the plan `steps`, of an install in home folder `home`, that
/// name each file coming in as it is: `settings`, what its harness's adapter
/// can't read, and each database SQLite can't, looked at in `spool`.
pub fn words(
    steps: &[Step],
    home: &Path,
    settings: &[PathBuf],
    spool: &Path,
) -> anyhow::Result<Vec<String>> {
    let tilde = link_settings::folders::tilde;
    let mut lines: Vec<String> = settings
        .iter()
        .map(|path| {
            format!(
                "{} can't be read as settings: it's copied as it is. Check that no key is in it, \
                 as Link can't take out one it can't find.",
                tilde(path)
            )
        })
        .collect();
    for step in steps {
        let Step::Copy { from, leaving, .. } = step else {
            continue;
        };
        let leaving: Vec<PathBuf> = leaving.iter().map(|l| l.under(home)).collect();
        for path in databases(&from.under(home), &leaving)? {
            if crate::databases::is_unreadable(&path, spool)
                .within(format!("reading {}", path.display()))?
            {
                lines.push(format!(
                    "{} starts as a database and SQLite can't read it: it's copied as it is, and \
                     paths in it name where they were.",
                    tilde(&path)
                ));
            }
        }
    }
    Ok(lines)
}

/// Each database a copy of `from` takes, but what's in `leaving`: those a
/// link in it leads to among them, never through a linked folder.
fn databases(from: &Path, leaving: &[PathBuf]) -> anyhow::Result<Vec<PathBuf>> {
    let mut found = Vec::new();
    let mut left = vec![from.to_path_buf()];
    while let Some(at) = left.pop() {
        if leaving.contains(&at) {
            continue;
        }
        let reading = || format!("reading {}", at.display());
        // The home itself may be a link: its folder is what's copied.
        let meta = match at == from {
            true => at.metadata(),
            false => at.symlink_metadata(),
        };
        // Gone since it was listed, as a running harness's files go.
        let Some(meta) = present(meta).within(reading())? else {
            continue;
        };
        if meta.is_dir() {
            for entry in std::fs::read_dir(&at).within(reading())? {
                left.push(entry.within(reading())?.path());
            }
        } else if at.is_file() && is_main_database(&at) {
            found.push(at.canonicalize().within(reading())?);
        }
    }
    found.sort();
    found.dedup();
    Ok(found)
}
