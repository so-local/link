//! The folders of your own an agent's sandbox file names: what it reads,
//! writes, and keeps read only in those it writes.

use std::path::Path;

use anyhow::ensure;
use link_sandbox_contract::spec::Files;

use super::{AgentSandbox, of_yours};

/// An error for a folder of `files` no agent may be given, or one to keep
/// read only that's in no folder of yours it writes.
pub(super) fn check(files: &Files) -> anyhow::Result<()> {
    let lists = [
        (&files.read, "read"),
        (&files.write, "write"),
        (&files.keep, "keep"),
    ];
    for (folders, how) in lists {
        for folder in folders.iter().flatten() {
            check_one(folder, how)?;
        }
    }
    for kept in files.keep.iter().flatten() {
        let mut write = files.write.iter().flatten();
        ensure!(
            of_yours(kept) && write.any(|w| kept != w && Path::new(kept).starts_with(w)),
            "[files] keep {:?}: only a folder in one of yours it writes, named in write the same \
             way",
            link_format::clean(kept)
        );
    }
    Ok(())
}

/// An error unless `path`, a folder of your own an agent reads or writes
/// (`how`: `"~/Documents"`, or `"/srv/docs"` by its absolute path), names
/// one: each part a name, none `..`, and none in Link's own folders
/// (`~/Link`, `~/.lnk`, or those parts anywhere in an absolute path),
/// whose agents and settings no agent's grant reaches. Your whole home
/// (`"~"`) may be read, never written.
fn check_one(path: &str, how: &str) -> anyhow::Result<()> {
    let absolute = path.starts_with('/');
    let Some(rest) = path.strip_prefix("~/").or(path.strip_prefix('/')) else {
        ensure!(
            path != "~" || how == "read",
            "[files] {how} {:?}: write a folder of your home (\"~/Downloads\"), never all of it",
            link_format::clean(path)
        );
        return Ok(());
    };
    let parts: Vec<&str> = rest.trim_end_matches('/').split('/').collect();
    ensure!(
        parts.iter().all(|part| !part.is_empty()
            && *part != "."
            && *part != ".."
            && !part.chars().any(char::is_control)),
        "[files] {how} {:?}: a folder of your home, from ~ (\"~/Documents\"), or its absolute \
         path, with no . or .. in it",
        link_format::clean(path)
    );
    let own = match absolute {
        true => {
            parts
                .windows(2)
                .any(|w| w[0] == "Link" && matches!(w[1], "Agents" | "Safe" | "Teams" | "Archive"))
                || parts.contains(&".lnk")
        }
        false => matches!(parts.first(), Some(&"Link") | Some(&".lnk")),
    };
    ensure!(
        !own,
        "[files] {how} {:?}: Link's own folders hold agents' files and settings, which no \
         agent's grant reaches",
        link_format::clean(path)
    );
    Ok(())
}

impl AgentSandbox {
    /// The folders of your own it reads by name (`[files] read =
    /// ["~/Documents"]` or an absolute path), as written; your whole home
    /// (`"~"`) is [`AgentSandbox::reads_home`]'s.
    pub fn your_folders(&self) -> Vec<String> {
        self.spec
            .files
            .iter()
            .flat_map(|f| f.read.iter().flatten())
            .filter(|r| *r != "~" && of_yours(r))
            .cloned()
            .collect()
    }

    /// The folders of your own it writes by name (`[files] write =
    /// ["~/Downloads"]` or an absolute path), as written.
    pub fn your_written(&self) -> Vec<String> {
        self.spec
            .files
            .iter()
            .flat_map(|f| f.write.iter().flatten())
            .filter(|w| of_yours(w))
            .cloned()
            .collect()
    }

    /// The folders in those it only reads (`[files] keep`), as written.
    pub fn your_kept(&self) -> Vec<String> {
        let files = self.spec.files.iter();
        files
            .flat_map(|f| f.keep.iter().flatten())
            .cloned()
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_is_kept_only_in_one_of_yours_it_writes() {
        let read = |keep: &str| {
            AgentSandbox::parse(&format!(
                "schema = 1\n[files]\nwrite = [\".\", \"~/app\"]\nkeep = [\"{keep}\"]\n"
            ))
        };
        let kept = read("~/app/.venv/bin").unwrap();
        assert_eq!(kept.your_kept(), ["~/app/.venv/bin"]);
        for bad in ["~/app", "~/other", "work/bin", "~/app/../x", "~"] {
            assert!(read(bad).is_err(), "{bad}");
        }
    }
}
