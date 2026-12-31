//! A hosted agent's folders, and a hosted team's, on the cloud account
//! that hosts them: `lnk storage push` and `pull` for them, which ask
//! this module ([`link_storage_contract::HOME`]). An agent's go through
//! storage's file actions on the account ([`crate::hosted_files`]). A
//! team's folder goes through the account's adapter (`agent-receive`
//! and `agent-send` with phase `files`, `link_agent_place`), as a stream
//! of the move's format (`link_agent_contract::moving`), each file with
//! its hash: never rclone, and never a key here. Only what the other end
//! doesn't hold the same is sent.

use link_format::WithinExt;
use std::collections::BTreeSet;
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};

use anyhow::{anyhow, bail, ensure};
use link_agent_contract::moving;
use link_agent_contract::moving::Have;
use link_agent_contract::moving::Phase;
use link_agent_place::{self as cloud, Reply, Request};
use link_secretive::Duplicate;

use link_files::moving::move_file;
use link_files::nofollow::{Dir, Kind, step_down};
use link_files::pattern::matches;

/// A hosted team's folder, and the folder here it's pushed from and
/// pulled to.
#[derive(Debug, Clone, PartialEq)]
pub struct Folder {
    /// The cloud account that hosts it.
    pub account: String,
    /// The team's ID.
    pub id: String,
    pub name: String,
    pub root: PathBuf,
}

pub use link_storage_contract::Moved;
use link_storage_contract::{Home, Way};

/// The request for team `folder`'s folder on `account`, phase `files`.
fn request(account: &cloud::Account, folder: &Folder) -> anyhow::Result<Request> {
    link_machine::machine::check_id(&folder.id)?;
    Ok(Request {
        account: account.duplicate(),
        team: Some(cloud::teams::Action::Folder(
            cloud::teams::TeamActionFolder {
                team: folder.id.clone(),
            },
        )),
        phase: Some(Phase::Files),
        ..Default::default()
    })
}

/// The cloud account `name`, with its sign-in (`lnk cloud env`).
fn account(name: &str) -> anyhow::Result<cloud::Account> {
    cloud::account(name).ok_or_else(|| {
        link_format::refused(anyhow!(
            "no cloud account named {name:?} here: lnk cloud list lists yours"
        ))
    })
}

/// How a hosted folder is pushed or pulled ([`Home`]).
#[derive(Debug, Clone, Copy)]
pub struct How {
    /// Replace files at the other end that differ, which else are kept.
    pub replace: bool,
    /// Say what would go, and change nothing at either end.
    pub dry_run: bool,
}

/// Where a large file is copied aside to be hashed, and a pull is
/// unpacked before it's put in place.
fn spool() -> PathBuf {
    link_files::layout::Hidden::StoreScratch.path()
}

/// `lnk storage`'s [`link_storage_contract::HOME`]: `home`'s folder pushed
/// or pulled, and what moved. Its owner is an agent's ID (its folders) or
/// a hosted team's group's (its folder), as this module answers
/// [`link_storage_contract::FOLDERS`].
pub fn run(home: &Home) -> anyhow::Result<Moved> {
    let owned = &home.owned;
    link_machine::machine::check_name(&owned.name)?;
    let account = owned
        .account
        .as_deref()
        .ok_or_else(|| anyhow::anyhow!("{} is kept on no cloud account", owned.owner))?;
    link_machine::machine::check_shape(account)?;
    ensure!(
        owned.root.is_absolute(),
        "its folder here is an absolute path"
    );
    let how = How {
        replace: home.replace,
        dry_run: home.dry_run,
    };
    let patterns: Vec<String> = home
        .paths
        .iter()
        .filter(|p| !p.is_empty())
        .cloned()
        .collect();
    match owned.owner.kind().as_str() {
        // An agent's folders: through storage's file actions on the
        // account.
        crate::owners::AGENT => {
            let hosted = crate::hosted_files::Hosted {
                account,
                id: owned.owner.id(),
                name: &owned.name,
                root: &owned.root,
            };
            match home.way {
                Way::Push => crate::hosted_files::push(&hosted, &home.paths, how),
                Way::Pull => crate::hosted_files::pull(&hosted, &patterns, how, &spool()),
            }
        }
        crate::owners::GROUP => {
            let folder = Folder {
                account: account.to_string(),
                id: owned.owner.id().to_string(),
                name: owned.name.clone(),
                root: owned.root.clone(),
            };
            match home.way {
                Way::Push => push(&folder, &home.paths, how),
                Way::Pull => pull(&folder, &patterns, how),
            }
        }
        _ => bail!("{} isn't an owner this module keeps", owned.owner),
    }
}

/// Pushes `paths` of hosted team `folder` (relative to its folder here,
/// `""` for all of it) to its folder on the account that hosts it: the
/// adapter first says what the folder holds, then only what's new goes,
/// and what's changed where `how` replaces it. On a dry run the stream it
/// then waits for holds no file.
pub fn push(folder: &Folder, paths: &[String], how: How) -> anyhow::Result<Moved> {
    let account = account(&folder.account)?;
    ensure!(
        folder.root.is_dir(),
        "{} isn't there: put what {}'s folder gets in it, then push",
        folder.root.display(),
        folder.name
    );
    let mut child = cloud::spawn(&account.kind, "agent-receive", &request(&account, folder)?)?;
    let pushed = (|| -> anyhow::Result<Moved> {
        let mut output = std::io::BufReader::new(child.stdout.take().within("no output")?);
        let mut line = String::new();
        std::io::Read::take(&mut output, moving::MAX_HAVE).read_line(&mut line)?;
        let first: Reply = serde_json::from_str(&line).within(format!(
            "reading what lnk-{} agent-receive said the folder holds",
            account.kind
        ))?;
        let have = first.have;
        moving::check_have(&have)?;
        let input = child.stdin.take().within("no input")?;
        let moved = write_files(input, folder, paths, &have, how)?;
        let mut last = String::new();
        output.read_line(&mut last)?;
        Ok(moved)
    })();
    let status = child.wait()?;
    let moved = pushed?;
    if !status.success() {
        return Err(link_format::child_failed(
            status,
            anyhow::anyhow!("lnk-{} agent-receive failed (above)", account.kind),
        ));
    }
    Ok(moved)
}

/// The stream of `paths` of `folder`, phase `files`, to `out`, but what
/// `have` holds the same, or at all where `how` doesn't replace it.
fn write_files(
    out: impl Write,
    folder: &Folder,
    paths: &[String],
    have: &Have,
    how: How,
) -> anyhow::Result<Moved> {
    let manifest = serde_json::json!({
        "format": moving::PROTOCOL.current,
        "phase": Phase::Files,
        "move": moving::new_move_id()?,
        "version": env!("CARGO_PKG_VERSION"),
        "agent": link_agent_team::files_owner(&folder.id),
    });
    let only: Vec<PathBuf> = paths
        .iter()
        .filter(|p| !p.is_empty())
        .map(PathBuf::from)
        .collect();
    let only = (!only.is_empty() && paths.iter().all(|p| !p.is_empty())).then_some(only);
    let mut tar = tar::Builder::new(std::io::BufWriter::new(out));
    tar.follow_symlinks(false);
    moving::append_manifest(&mut tar, &serde_json::to_vec(&manifest)?)?;
    let chosen = |rel: &Path, within: bool| {
        only.as_deref().is_none_or(|only| {
            only.iter()
                .any(|o| rel.starts_with(o) || within && o.starts_with(rel))
        })
    };
    let held = |rel: &Path| have.get(&Path::new("files").join(rel).to_string_lossy().into_owned());
    let folders: BTreeSet<&Path> = have
        .keys()
        .flat_map(|path| Path::new(path).ancestors().skip(1))
        .collect();
    // Whether a file's place there is taken: by one of its name, by one
    // where a folder it's in goes, or by a folder of its name.
    let taken = |rel: &Path| {
        rel.ancestors().any(|at| held(at).is_some())
            || folders.contains(Path::new("files").join(rel).as_path())
    };
    // By its name there alone, so one written here meanwhile stays kept.
    // A folder both have is looked into.
    let wanted = |rel: &Path| {
        let at = folder.root.join(rel).symlink_metadata();
        let into = held(rel).is_none() && at.is_ok_and(|at| at.is_dir());
        chosen(rel, true) && (how.replace || !taken(rel) || into)
    };
    let went = match how.dry_run {
        true => Default::default(),
        false => BTreeSet::from_iter(moving::append_wanted(
            &mut tar,
            &folder.root,
            "files",
            have,
            &wanted,
            &spool(),
        )?),
    };
    moving::append_end(&mut tar)?;
    tar.into_inner()?.flush()?;
    let mut moved = Moved::default();
    for (path, hash) in moving::have_of(&folder.root, "files")? {
        let shown = strip(&path);
        if !chosen(Path::new(&shown), false) {
            continue;
        }
        match have.get(&path) {
            Some(there) if *there == hash => moved.same += 1,
            _ if !how.replace && taken(Path::new(&shown)) => moved.differ.push(shown),
            _ if how.dry_run || went.contains(&path) => moved.sent.push(shown),
            // Written here since it was read: named, so it's sent again.
            _ => moved.differ.push(shown),
        }
    }
    Ok(moved)
}

/// `files/a/b` as `a/b`.
fn strip(path: &str) -> String {
    path.strip_prefix("files/").unwrap_or(path).to_string()
}

/// Pulls hosted team `folder`'s folder from the account that hosts it into
/// its folder here, what `patterns` match (none: all of it): the adapter
/// sends what differs from what's here, unpacked aside, checked, then put
/// in place as `how` says.
pub fn pull(folder: &Folder, patterns: &[String], how: How) -> anyhow::Result<Moved> {
    let account = account(&folder.account)?;
    let here = moving::have_of(&folder.root, "files")?;
    let mut request = request(&account, folder)?;
    request.have = here.clone();
    let mut child = cloud::spawn(&account.kind, "agent-send", &request)?;
    drop(child.stdin.take());
    let aside = spool().join("pulling").join(&folder.id);
    link_files::create_private_dir(&spool())?;
    link_format::aside_unless_missing(&aside, std::fs::remove_dir_all(&aside));
    let output = child.stdout.take().within("no output")?;
    let unpacked = moving::unpack(output, |manifest, head| {
        ensure!(
            head.phase == Phase::Files,
            "not a stream of the folder's files"
        );
        ensure!(
            manifest["agent"] == link_agent_team::files_owner(&folder.id),
            "the stream is another agent's"
        );
        Ok(aside.clone())
    });
    let status = child.wait()?;
    let placed = unpacked.and_then(|_| {
        if !status.success() {
            return Err(link_format::child_failed(
                status,
                anyhow::anyhow!("lnk-{} agent-send failed (above)", account.kind),
            ));
        }
        place(&aside.join("files"), &folder.root, patterns, how)
    });
    link_format::aside_unless_missing(&aside, std::fs::remove_dir_all(&aside));
    let mut moved = placed?;
    moved.same = here
        .keys()
        .map(|p| strip(p))
        .filter(|p| patterns.is_empty() || patterns.iter().any(|m| matches(m, p)))
        .filter(|p| !moved.sent.contains(p) && !moved.differ.contains(p))
        .count();
    Ok(moved)
}

/// Moves each file in `from` that `patterns` match (none: every one)
/// into the same place in `to`, its folders made. What's there already is
/// replaced where `how` says, else kept and named; a dry run moves
/// nothing. A link that came is left out; one on the way in `to` is
/// refused, never followed.
pub(crate) fn place(
    from: &Path,
    to: &Path,
    patterns: &[String],
    how: How,
) -> anyhow::Result<Moved> {
    let mut placed = Moved::default();
    if !from.is_dir() {
        return Ok(placed);
    }
    if !how.dry_run {
        std::fs::create_dir_all(to)?;
    }
    let from = Dir::open(from)?;
    walk(&from, Path::new(""), to, patterns, how, &mut placed)?;
    placed.sent.sort();
    placed.differ.sort();
    Ok(placed)
}

/// [`place`] for the open folder `from`, at `within` in what came. Each
/// folder in `to` is opened from the one holding it, and each file put
/// through its handle, since who the folder is may write there meanwhile.
fn walk(
    from: &Dir,
    within: &Path,
    to: &Path,
    patterns: &[String],
    how: How,
    placed: &mut Moved,
) -> anyhow::Result<()> {
    let mut into = None;
    for name in from.names()? {
        let rel = within.join(&name);
        match from.kind(&name)? {
            Kind::Folder => {
                walk(&from.folder(&name)?, &rel, to, patterns, how, placed)?;
                continue;
            }
            Kind::File => {}
            // Only files come: a link that came is never planted here.
            Kind::Link | Kind::Other => continue,
        }
        let shown = rel.to_string_lossy().into_owned();
        if !(patterns.is_empty() || patterns.iter().any(|m| matches(m, &shown))) {
            continue;
        }
        let target = to.join(&rel);
        let putting = || format!("putting {}", target.display());
        if how.dry_run {
            match target.symlink_metadata() {
                Ok(_) if !how.replace => placed.differ.push(shown),
                _ => placed.sent.push(shown),
            }
            continue;
        }
        let into = match &into {
            Some(into) => into,
            None => into.insert(step_down(to, within, Some(0o755)).within(putting())?),
        };
        if into.kind(&name).is_ok_and(|kind| kind == Kind::Folder) {
            bail!("{} is a folder, where {shown} goes", target.display());
        }
        match move_file(from, &name, into, &name, how.replace) {
            Err(err) if !how.replace && err.kind() == std::io::ErrorKind::AlreadyExists => {
                placed.differ.push(shown);
            }
            moved => {
                moved.within(putting())?;
                placed.sent.push(shown);
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use link_test_kit::TempDir;

    const REPLACE: How = How {
        replace: true,
        dry_run: false,
    };

    /// What `write_files` sends of a team's folder that holds `same`,
    /// `edited` and `new`, where the account holds the first two, one as it
    /// was: the files in the stream, and what it says moved.
    fn sent(paths: &[&str], how: How) -> (Vec<String>, Moved) {
        let dir = TempDir::new("hosted-sent");
        let folder = Folder {
            account: "host".into(),
            id: "r3s4e5a6r7c8".into(),
            name: "research".into(),
            root: dir.join("shared"),
        };
        std::fs::create_dir_all(folder.root.join("in")).unwrap();
        for name in ["same", "edited", "in/edited"] {
            std::fs::write(folder.root.join(name), "first").unwrap();
        }
        let have = moving::have_of(&folder.root, "files").unwrap();
        for name in ["edited", "in/edited", "in/new"] {
            std::fs::write(folder.root.join(name), "edited here").unwrap();
        }
        let paths: Vec<String> = paths.iter().map(|path| path.to_string()).collect();
        let mut stream = Vec::new();
        let moved = write_files(&mut stream, &folder, &paths, &have, how).unwrap();
        let to = dir.join("came");
        moving::unpack(stream.as_slice(), |_, _| Ok(to.clone())).unwrap();
        let came = moving::have_of(&to.join("files"), "files").unwrap();
        (came.keys().map(|path| strip(path)).collect(), moved)
    }

    /// A team's file that differs on its account goes only where it's
    /// replaced, else it's named, and a dry run's stream holds none.
    #[test]
    fn a_teams_file_that_differs_is_sent_only_to_replace() {
        let keep = How {
            replace: false,
            dry_run: false,
        };
        let (came, moved) = sent(&[""], keep);
        assert_eq!(came, ["in/new"]);
        assert_eq!((moved.sent, moved.same), (came, 1));
        assert_eq!(moved.differ, ["edited", "in/edited"]);
        let (came, moved) = sent(&["in"], keep);
        assert_eq!(came, ["in/new"]);
        assert_eq!((moved.same, moved.differ), (0, vec!["in/edited".into()]));
        let (came, moved) = sent(&[""], REPLACE);
        assert_eq!(came, ["edited", "in/edited", "in/new"]);
        assert_eq!((moved.sent, moved.differ), (came, vec![]));
        for (replace, would) in [(false, 1), (true, 3)] {
            let how = How {
                replace,
                dry_run: true,
            };
            let (came, moved) = sent(&[""], how);
            assert_eq!((came.len(), moved.sent.len()), (0, would));
        }
    }

    /// A file whose place is taken at the account, by a file where its
    /// folder goes or a folder where it goes, is named as one that differs,
    /// the same by a dry run: none is left out unsaid.
    #[test]
    fn a_teams_file_whose_place_is_taken_is_named() {
        let dir = TempDir::new("hosted-taken");
        let folder = Folder {
            account: "host".into(),
            id: "r3s4e5a6r7c8".into(),
            name: "research".into(),
            root: dir.join("shared"),
        };
        let there = dir.join("there");
        for (root, files) in [
            (&folder.root, ["file/deep/b", "folder", "new/c"]),
            (&there, ["file", "folder/a", "kept/d"]),
        ] {
            for file in files {
                std::fs::create_dir_all(root.join(file).parent().unwrap()).unwrap();
                std::fs::write(root.join(file), "text").unwrap();
            }
        }
        let have = moving::have_of(&there, "files").unwrap();
        for dry_run in [false, true] {
            let how = How {
                replace: false,
                dry_run,
            };
            let moved = write_files(Vec::new(), &folder, &[], &have, how).unwrap();
            assert_eq!(moved.differ, ["file/deep/b", "folder"], "{dry_run}");
            assert_eq!((moved.sent, moved.same), (vec!["new/c".into()], 0));
        }
    }

    /// What's here already is kept and named unless it's replaced, and a
    /// dry run puts nothing here, not even the folder.
    #[test]
    fn what_differs_here_is_kept_unless_its_replaced() {
        let dir = TempDir::new("hosted-kept");
        let (from, to) = (dir.join("from"), dir.join("to"));
        std::fs::create_dir_all(from.join("taxes")).unwrap();
        for name in ["taxes/2025.txt", "taxes/2026.txt"] {
            std::fs::write(from.join(name), "came").unwrap();
        }
        let [dry, keep] = [true, false].map(|dry_run| How {
            replace: false,
            dry_run,
        });
        assert_eq!(place(&from, &to, &[], dry).unwrap().sent.len(), 2);
        assert!(!to.exists());
        std::fs::create_dir_all(to.join("taxes")).unwrap();
        std::fs::write(to.join("taxes/2025.txt"), "here").unwrap();
        for how in [dry, keep] {
            let placed = place(&from, &to, &[], how).unwrap();
            assert_eq!(placed.sent, ["taxes/2026.txt"]);
            assert_eq!(placed.differ, ["taxes/2025.txt"]);
        }
        let here = |name: &str| std::fs::read_to_string(to.join(name)).unwrap();
        assert_eq!(here("taxes/2025.txt"), "here");
        assert_eq!(here("taxes/2026.txt"), "came");
        assert_eq!(place(&from, &to, &[], REPLACE).unwrap().sent.len(), 1);
        assert_eq!(here("taxes/2025.txt"), "came");
    }

    #[test]
    fn what_came_is_put_in_place_never_through_a_link() {
        let dir = TempDir::new("hosted-place");
        let (from, to, outside) = (dir.join("from"), dir.join("to"), dir.join("outside"));
        std::fs::create_dir_all(from.join("taxes")).unwrap();
        std::fs::create_dir_all(from.join("notes")).unwrap();
        std::fs::write(from.join("taxes/2025.txt"), "came").unwrap();
        std::fs::write(from.join("notes/a.md"), "came").unwrap();
        std::fs::create_dir_all(&to).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(to.join("kept.txt"), "here").unwrap();
        assert_eq!(
            place(&from, &to, &["taxes".to_string()], REPLACE)
                .unwrap()
                .sent,
            ["taxes/2025.txt"]
        );
        assert_eq!(
            std::fs::read_to_string(to.join("taxes/2025.txt")).unwrap(),
            "came"
        );
        assert!(!to.join("notes").exists());
        assert_eq!(
            std::fs::read_to_string(to.join("kept.txt")).unwrap(),
            "here"
        );
        // A link that came is left out, never planted.
        std::os::unix::fs::symlink(&outside, from.join("taxes/out")).unwrap();
        assert_eq!(
            place(&from, &to, &["taxes".to_string()], REPLACE)
                .unwrap()
                .sent,
            Vec::<String>::new()
        );
        assert!(!to.join("taxes/out").exists() && to.join("taxes/out").symlink_metadata().is_err());
        std::os::unix::fs::symlink(&outside, to.join("notes")).unwrap();
        assert!(place(&from, &to, &[], REPLACE).is_err());
        assert_eq!(std::fs::read_dir(&outside).unwrap().count(), 0);
    }

    /// The file, or a folder above it, swapped for a link while what came
    /// is put there, from this disk and from another: nothing is written
    /// where the link leads.
    #[test]
    fn what_came_never_follows_a_link_swapped_in() {
        const FILE: &str = "taxes/a/b/c/d/2025.txt";
        let dir = TempDir::new("hosted-place-swapped");
        let memory = TempDir::in_memory("hosted-place-memory");
        let elsewhere = link_test_kit::gate::two_disks(&dir, &memory).then(|| memory.join("from"));
        for from in std::iter::once(dir.join("from")).chain(elsewhere) {
            for swapped in ["taxes", FILE] {
                let dir = TempDir::new("hosted-place-swapped-to");
                let (to, outside) = (dir.join("to"), dir.join("outside"));
                for (root, text) in [(&from, "came"), (&to, "here"), (&outside, "OUTSIDE")] {
                    std::fs::create_dir_all(root.join(FILE).parent().unwrap()).unwrap();
                    std::fs::write(root.join(FILE), text).unwrap();
                }
                // Beside what it's swapped with, on one disk.
                let link = dir.join("link");
                std::os::unix::fs::symlink(outside.join(swapped), &link).unwrap();
                let swapping = link_test_kit::fault::Swapping::start(&to.join(swapped), &link);
                for _ in 0..2500 {
                    std::fs::write(from.join(FILE), "came").unwrap();
                    // Placed, or refused for the link: either is right.
                    match place(&from, &to, &[], REPLACE) {
                        Ok(placed) => assert_eq!(placed.sent, [FILE]),
                        Err(err) => assert!(format!("{err:#}").contains("taxes"), "{err:#}"),
                    }
                    let there = std::fs::read_to_string(outside.join(FILE)).unwrap();
                    assert_eq!(there, "OUTSIDE", "{swapped}");
                }
                drop(swapping);
            }
        }
    }
}
