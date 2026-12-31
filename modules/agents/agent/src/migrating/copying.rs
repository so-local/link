//! An install's files copied into its agent's harness home: databases
//! with SQLite's online backup, each other file checked by its hash where
//! it lands, then every path in them naming where it was rewritten to
//! where it is.

use anyhow::anyhow;
use link_format::WithinExt;
use link_harness_contract::harness::traces::Identity;
use link_settings::folders::is_database;

use super::*;
use crate::databases;

/// Says database `path` was copied as it is, SQLite unable to read it.
fn say_as_it_is(path: &Path) {
    link_format::aside(link_format::Note(link_format::sentence!(
        "Copied {} as it is: SQLite can't read it, so paths in it name where they were.",
        link_format::Path::new(path)
    )));
}

/// What a copy does with what it meets, by the paths the plan names, through
/// a link or not.
#[derive(Default)]
pub(super) struct Rules<'a> {
    /// Left out, each with all in it.
    pub leaving: &'a [PathBuf],
    /// A running harness's logs, copied and not checked: each grows as it's
    /// copied.
    pub logs: &'a [PathBuf],
    /// Where else the plan writes in the copy.
    pub landing: &'a [PathBuf],
}

impl Rules<'_> {
    /// The folder that `from`, named `named` and copied to `to`, a link, is
    /// copied as: one holding what's left out, or a place the plan writes to
    /// after, which through a link would be the original's.
    fn entered(&self, from: &Path, named: &Path, to: &Path) -> anyhow::Result<Option<PathBuf>> {
        let holds =
            |paths: &[PathBuf], at: &Path| paths.iter().any(|p| p != at && p.starts_with(at));
        if !holds(self.leaving, named) && !holds(self.landing, to) {
            return Ok(None);
        }
        let real = present(std::fs::canonicalize(from))
            .within(format!("following {}, a link", from.display()))?;
        Ok(real.filter(|real| real.is_dir()))
    }
}

/// Copies `from` to `to`, a file or a folder with all in it but what's in
/// `leaving`, links as links, then checks each file where it landed: a
/// database read whole, every other file by its hash. A copy there
/// already is replaced. `from` itself a link, as a home kept in a
/// dotfiles folder is, is copied through: its folder, never the link. Each
/// copy of a database SQLite can't read, which is as the original is, for
/// [`rewrite`] to leave so.
pub fn copy_checked(from: &Path, to: &Path, leaving: &[PathBuf]) -> anyhow::Result<Vec<PathBuf>> {
    let rules = Rules {
        leaving,
        ..Rules::default()
    };
    copy_live(from, to, &rules)
}

/// [`copy_checked`], by `rules`.
pub(super) fn copy_live(from: &Path, to: &Path, rules: &Rules) -> anyhow::Result<Vec<PathBuf>> {
    let meta = from.symlink_metadata();
    ensure!(meta.is_ok(), "{} isn't there anymore", from.display());
    // With no link on the way to it either: a database past one isn't told.
    let real = std::fs::canonicalize(from).within(format!("following {}", from.display()))?;
    remove(to)?;
    if let Some(parent) = to.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut as_is = Vec::new();
    copy(&real, from, to, rules, &mut as_is)?;
    check(&real, from, to, rules)?;
    Ok(as_is)
}

/// The first link between `home` and `to` in it, which what's written to `to`
/// would go through, out of the copy.
pub(super) fn link_on_the_way(home: &Path, to: &Path) -> Option<PathBuf> {
    let way = to.ancestors().skip(1);
    way.take_while(|at| at.starts_with(home) && *at != home)
        .filter(|at| at.is_symlink())
        .last()
        .map(Path::to_path_buf)
}

/// In the copy at `to` of the owner's own install `from`, each link to a
/// file kept outside it (a settings file in a dotfiles folder) replaced by
/// that file, copied once: the agent's sandbox reaches nothing out there,
/// and what's written to the copy never lands in the original. A link in
/// the copy to another file of it, to a folder, or to nothing stays. What
/// [`copy_checked`] says of them.
pub fn bring_linked_files(from: &Path, to: &Path) -> anyhow::Result<Vec<PathBuf>> {
    let mut as_is = Vec::new();
    let root =
        std::fs::canonicalize(from).within(format!("following {}, a link", from.display()))?;
    let mut left = vec![PathBuf::new()];
    while let Some(inside) = left.pop() {
        let at = to.join(&inside);
        let reading = || format!("reading {}", at.display());
        let Some(meta) = present(at.symlink_metadata()).within(reading())? else {
            continue;
        };
        if meta.is_dir() {
            for entry in std::fs::read_dir(&at).within(reading())? {
                left.push(inside.join(entry.within(reading())?.file_name()));
            }
            continue;
        }
        if !meta.file_type().is_symlink() {
            continue;
        }
        let original = from.join(&inside);
        let Some(real) = present(std::fs::canonicalize(&original))
            .within(format!("following {}, a link", original.display()))?
        else {
            continue;
        };
        if real.is_file() && !real.starts_with(&root) {
            as_is.extend(copy_checked(&real, &at, &[])?);
        }
    }
    Ok(as_is)
}

/// In the copy at `to` (a file or a folder), each path in a folder of
/// `pairs` names the same path in its second folder: every text file
/// rewritten as text, every database through SQL, its `identities` left as
/// they are, and every link whose target was copied leading to the copy.
/// A file of `as_is` stays as it was copied. How many files, links and
/// values changed.
pub fn rewrite(
    to: &Path,
    pairs: &[(PathBuf, PathBuf)],
    identities: &[Identity],
    as_is: &[PathBuf],
) -> anyhow::Result<usize> {
    let mut changed = 0;
    let texts: Vec<(String, String)> = pairs
        .iter()
        .map(|(was, now)| (was.display().to_string(), now.display().to_string()))
        .collect();
    let mut left = vec![to.to_path_buf()];
    let portable = link_files::state::path(to, link_files::state::Area::Context);
    while let Some(at) = left.pop() {
        // Portable originals and sourced revisions remain immutable evidence.
        // Only the native runtime's derived paths are relocated.
        if at.starts_with(&portable) || as_is.contains(&at) {
            continue;
        }
        let Ok(meta) = at.symlink_metadata() else {
            continue;
        };
        if meta.is_dir() {
            for entry in std::fs::read_dir(&at)?.flatten() {
                left.push(entry.path());
            }
        } else if meta.file_type().is_symlink() {
            changed += usize::from(relink(&at, pairs)?);
        } else if meta.is_file() && is_main_database(&at) {
            changed += databases::rewrite(&at, &texts, identities)?;
        } else if meta.is_file() {
            for (was, now) in pairs {
                changed += usize::from(link_settings::folders::rewrite_paths(&at, was, now)?);
            }
        }
    }
    Ok(changed)
}

/// The link at `at` made to lead to the copy of what it names in full,
/// where that's in a folder of `pairs`: whether it was. One to what the
/// copy left out leads to the original still.
fn relink(at: &Path, pairs: &[(PathBuf, PathBuf)]) -> anyhow::Result<bool> {
    use std::path::Component::ParentDir;
    let target = std::fs::read_link(at).within(format!("reading {}", at.display()))?;
    let there = |path: &Path| path.symlink_metadata().is_ok();
    for (was, now) in pairs {
        // The folder as it's named, or where it really is, itself a link:
        // gone, it's no link.
        let real = was.canonicalize().unwrap_or_else(|_| was.clone());
        let within = target.strip_prefix(was).or(target.strip_prefix(&real));
        let Ok(rest) = within else { continue };
        let copy = match rest.as_os_str().is_empty() {
            true => now.clone(),
            false => now.join(rest),
        };
        let left_out = there(now) && !there(&copy) && there(&target);
        if left_out || rest.components().any(|part| part == ParentDir) {
            return Ok(false);
        }
        let writing = || format!("writing {}", at.display());
        std::fs::remove_file(at).within(writing())?;
        std::os::unix::fs::symlink(copy, at).within(writing())?;
        return Ok(true);
    }
    Ok(false)
}

/// Whether `path` is a database itself, not its log or journal: it's
/// copied by SQLite, which carries those in it.
pub(super) fn is_main_database(path: &Path) -> bool {
    use std::io::Read;
    let mut head = [0u8; 16];
    std::fs::File::open(path)
        .and_then(|mut f| f.read_exact(&mut head))
        .is_ok_and(|()| &head == b"SQLite format 3\0")
}

/// `from`, which the plan names `named`, copied to `to` by `rules`: each
/// database SQLite can't read, copied as it is, added to `as_is`.
fn copy(
    from: &Path,
    named: &Path,
    to: &Path,
    rules: &Rules,
    as_is: &mut Vec<PathBuf>,
) -> anyhow::Result<()> {
    if rules.leaving.iter().any(|l| l == named) {
        return Ok(());
    }
    let reading = || format!("reading {}", from.display());
    // Gone since its folder was listed, as a running harness's passing
    // files are: there's nothing of it to copy.
    let Some(meta) = present(from.symlink_metadata()).within(reading())? else {
        return Ok(());
    };
    if meta.file_type().is_symlink() {
        if let Some(real) = rules.entered(from, named, to)? {
            return copy(&real, named, to, rules, as_is);
        }
        let Some(target) = present(std::fs::read_link(from)).within(reading())? else {
            return Ok(());
        };
        std::os::unix::fs::symlink(target, to).within(format!("writing {}", to.display()))?;
    } else if meta.is_dir() {
        let Some(entries) = present(std::fs::read_dir(from)).within(reading())? else {
            return Ok(());
        };
        // There already where a running harness made it as this copied.
        if let Err(err) = std::fs::create_dir(to)
            && !(err.kind() == std::io::ErrorKind::AlreadyExists
                && to.symlink_metadata().is_ok_and(|m| m.is_dir()))
        {
            return Err(err).within(format!("making {}", to.display()));
        }
        for entry in entries {
            let entry = entry.within(reading())?;
            let name = entry.file_name();
            copy(
                &entry.path(),
                &named.join(&name),
                &to.join(&name),
                rules,
                as_is,
            )?;
        }
        // After its contents, so a folder the original keeps read-only can
        // still be filled.
        std::fs::set_permissions(to, meta.permissions())
            .within(format!("writing {}", to.display()))?;
    } else if meta.is_file() && is_main_database(from) {
        if !databases::copy(from, to).within(format!("copying {}", from.display()))? {
            say_as_it_is(from);
            as_is.push(to.to_path_buf());
        }
        std::fs::set_permissions(to, meta.permissions())
            .within(format!("writing {}", to.display()))?;
    } else if meta.is_file() && !is_database(from) {
        present(std::fs::copy(from, to)).within(format!("copying {}", from.display()))?;
    }
    // A database's log is in its copy; sockets and pipes are a running
    // harness's: not copied.
    Ok(())
}

/// `result`, nothing when what it read was gone.
pub(super) fn present<T>(result: std::io::Result<T>) -> std::io::Result<Option<T>> {
    match result {
        Ok(value) => Ok(Some(value)),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(err) => Err(err),
    }
}

/// Each file copied to `to` checked against its original at `from`. One
/// gone from the original since, or made there after the copy read its
/// folder, is as a change after the copy: not the copy's to check.
fn check(from: &Path, named: &Path, to: &Path, rules: &Rules) -> anyhow::Result<()> {
    if (rules.leaving.iter().chain(rules.logs)).any(|l| l == named) {
        return Ok(());
    }
    let reading = || format!("reading {}", from.display());
    let Some(meta) = present(from.symlink_metadata()).within(reading())? else {
        return Ok(());
    };
    if to.symlink_metadata().is_err() {
        return Ok(());
    }
    if meta.file_type().is_symlink() {
        return match rules.entered(from, named, to)? {
            Some(real) => check(&real, named, to, rules),
            None => Ok(()),
        };
    }
    if meta.is_dir() {
        let Some(entries) = present(std::fs::read_dir(from)).within(reading())? else {
            return Ok(());
        };
        for entry in entries {
            let entry = entry.within(reading())?;
            let name = entry.file_name();
            check(&entry.path(), &named.join(&name), &to.join(&name), rules)?;
        }
    } else if meta.is_file() && !is_database(from) {
        // A database was checked as it was copied.
        let hash = |p: &Path| -> anyhow::Result<Option<String>> {
            let Some(file) =
                present(std::fs::File::open(p)).within(format!("reading {}", p.display()))?
            else {
                return Ok(None);
            };
            Ok(Some(
                link_digest::sha256_of(file).within(format!("reading {}", p.display()))?,
            ))
        };
        let (Some(was), Some(now)) = (hash(from)?, hash(to)?) else {
            return Ok(());
        };
        if was != now {
            return Err(link_format::refused(anyhow!(
                "{} changed as it was copied: run lnk agent migrate again",
                from.display()
            )));
        }
    }
    Ok(())
}

/// Removes `path`, a folder with all in it or a file, never following a
/// link; nothing if it isn't there.
pub(super) fn remove(path: &Path) -> anyhow::Result<()> {
    match path.symlink_metadata() {
        Ok(meta) if meta.is_dir() => std::fs::remove_dir_all(path)?,
        Ok(_) => std::fs::remove_file(path)?,
        Err(_) => {}
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn copy(from: &Path, to: &Path) -> anyhow::Result<()> {
        super::copy(from, from, to, &Rules::default(), &mut Vec::new())
    }

    fn check(from: &Path, to: &Path, logs: &[PathBuf]) -> anyhow::Result<()> {
        let rules = Rules {
            logs,
            ..Rules::default()
        };
        super::check(from, from, to, &rules)
    }

    /// A file a running harness listed in its folder and removed before
    /// the copy read it, as its passing files are, is left out, and its
    /// check passes: a migration never stops on it (`migrate-hermes`).
    #[test]
    fn a_file_gone_between_its_listing_and_its_copy_is_left_out() {
        let home = link_test_kit::TempDir::new("vanished");
        let (from, to) = (home.join("was/gone.tmp"), home.join("copy/gone.tmp"));
        std::fs::create_dir_all(to.parent().unwrap()).unwrap();
        copy(&from, &to).unwrap();
        assert!(to.symlink_metadata().is_err());
        check(&from, &to, &[]).unwrap();
        // Gone from the original after its copy: nothing to check it by.
        std::fs::write(&to, "copied").unwrap();
        check(&from, &to, &[]).unwrap();
    }

    /// A folder reached through a link, as one agent's of a home kept in
    /// dotfiles is, has its databases copied by SQLite, their logs in them.
    #[test]
    fn a_database_past_a_link_is_copied_with_its_log_in_it() {
        let home = link_test_kit::TempDir::new("past-a-link");
        std::fs::create_dir_all(home.join("dotfiles/agents/garden")).unwrap();
        std::os::unix::fs::symlink(home.join("dotfiles"), home.join("was")).unwrap();
        let from = home.join("was/agents/garden");
        let live = rusqlite::Connection::open(from.join("agent.sqlite")).unwrap();
        live.execute_batch(
            "PRAGMA journal_mode = WAL; CREATE TABLE notes (said TEXT); \
             INSERT INTO notes VALUES ('water the figs');",
        )
        .unwrap();
        let to = home.join("copy");
        copy_checked(&from, &to, &[]).unwrap();
        assert!(!to.join("agent.sqlite-wal").exists());
        let copied = rusqlite::Connection::open(to.join("agent.sqlite")).unwrap();
        let said: String = copied
            .query_row("SELECT said FROM notes", [], |row| row.get(0))
            .unwrap();
        assert_eq!(said, "water the figs");
    }

    /// A log its harness is still writing is copied and not checked.
    #[test]
    fn a_log_being_written_is_no_change() {
        let home = link_test_kit::TempDir::new("live-logs");
        let (from, to) = (home.join("was"), home.join("copy"));
        std::fs::create_dir_all(from.join("logs")).unwrap();
        std::fs::write(from.join("logs/agent.log"), "one").unwrap();
        copy(&from, &to).unwrap();
        std::fs::write(from.join("logs/agent.log"), "one two").unwrap();
        assert!(check(&from, &to, &[]).is_err());
        let rules = Rules {
            logs: &[from.join("logs")],
            ..Rules::default()
        };
        copy_live(&from, &to, &rules).unwrap();
        check(&from, &to, &[from.join("logs")]).unwrap();
        assert!(to.join("logs/agent.log").is_file());
        // A folder the harness made mid-copy is copied into.
        copy(&from, &to).unwrap();
    }

    /// A linked folder of agents is a folder of the copy's own, less the
    /// agent left out, however the link is written: nothing the plan writes
    /// after lands in the original. Any other linked folder stays a link.
    #[test]
    fn a_linked_folder_the_plan_writes_in_is_the_copys_own() {
        for full in [true, false] {
            let home = link_test_kit::TempDir::new("linked-agents");
            let (from, to) = (home.join("was"), home.join("copy"));
            std::fs::create_dir_all(&from).unwrap();
            for name in ["agents/main", "agents/ops", "notes"] {
                let at = home.join("dotfiles").join(name);
                std::fs::create_dir_all(&at).unwrap();
                std::fs::write(at.join("whose.md"), name).unwrap();
            }
            for name in ["agents", "notes"] {
                let real = home.join("dotfiles").join(name);
                let target = match full {
                    true => real,
                    false => Path::new("../dotfiles").join(name),
                };
                std::os::unix::fs::symlink(target, from.join(name)).unwrap();
            }
            let rules = Rules {
                leaving: &[from.join("agents/ops")],
                landing: &[to.join("agents/main")],
                ..Rules::default()
            };
            copy_live(&from, &to, &rules).unwrap();
            assert!(!to.join("agents").is_symlink() && to.join("notes").is_symlink());
            assert!(to.join("agents/main/whose.md").is_file());
            assert!(!to.join("agents/ops").exists());
            assert_eq!(link_on_the_way(&to, &to.join("agents/main")), None);
            let notes = to.join("notes");
            assert_eq!(link_on_the_way(&to, &notes), None);
            assert_eq!(link_on_the_way(&to, &notes.join("a/b")), Some(notes));
        }
    }

    /// What the copy can't read is named, never a bare error.
    #[test]
    fn a_failure_to_read_names_the_file() {
        let home = link_test_kit::TempDir::new("named");
        let from = home.join("was");
        std::fs::write(&from, "a file, not a folder").unwrap();
        let err = copy(&from.join("inside"), &home.join("copy")).unwrap_err();
        assert!(format!("{err:#}").contains("was/inside"), "{err:#}");
    }
}
