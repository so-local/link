//! An agent a cloud account hosts, its folders pushed and pulled: `lnk
//! storage push` and `pull` for it ([`link_storage_contract::HOME`]), as
//! storage's file actions called on the account through its adapter's
//! `agent-call`, each a typed call the account's own API takes as the
//! customer. The account keeps three folders of the agent, its Home, its
//! instructions and its skills ([`Spec::collections`]); here they're laid
//! out as an agent's folder on a machine is (`~/Link/Agents/<name>/`:
//! `home/`, `agent/instructions/`, `agent/skills/`), and every path is
//! relative to it.
//!
//! The account's folders hold text files alone: a file here that isn't
//! text is refused by name before anything is sent. What moves is only
//! what differs: a file the same both sides is counted, never sent.

use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::io::{ErrorKind, Read as _};
use std::path::Path;
use std::sync::LazyLock;

use anyhow::{bail, ensure};
use link_agent_contract::folder::Folder;
use link_agent_place::{self as cloud, Account};
use link_files::nofollow::{Dir, Kind, step_down};
use link_files::pattern::matches;
use link_format::WithinExt;
use link_store_contract::storage::Collection;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::home::How;
pub use link_storage_contract::Moved;

/// The actions a push and a pull are made of, and the folders they reach
/// (`hosted_files.toml`).
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Spec {
    show: String,
    list: String,
    read: String,
    write: String,
    /// The folders the account keeps of the agent, by collection.
    collections: Vec<Collection>,
}

static SPEC: LazyLock<Spec> = LazyLock::new(|| {
    toml::from_str(include_str!("hosted_files.toml")).expect("checked hosted_files.toml")
});

/// One of the agent's folders on the account: its ID, `folder:<id>`, and
/// where it is in the agent's folder here, relative and `/`-separated.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Kept {
    id: String,
    here: String,
}

/// A file of one of the agent's folders on the account, as it lists it:
/// with the SHA-256 of its bytes, hex, from an account that gives it.
#[derive(Clone, Debug, Deserialize)]
struct Listed {
    path: String,
    size: u64,
    revision: String,
    #[serde(default)]
    sha256: Option<String>,
}

impl Listed {
    /// Whether `bytes` are what this file holds there, by its hash where
    /// the listing gives one, else by `read`, its text there, with no
    /// read for a size that differs.
    fn holds(
        &self,
        bytes: &[u8],
        read: impl FnOnce() -> anyhow::Result<String>,
    ) -> anyhow::Result<bool> {
        if self.size != bytes.len() as u64 {
            return Ok(false);
        }
        match &self.sha256 {
            Some(hash) => Ok(*hash == link_digest::sha256(bytes)),
            None => Ok(read()?.as_bytes() == bytes),
        }
    }
}

/// A text file read on the account: its text, the rest of the answer
/// left.
#[derive(Deserialize)]
struct Text {
    text: String,
}

/// Agent `id`, `name`, on the cloud account `account`, its folder here
/// `root` (`~/Link/Agents/<name>`).
pub struct Hosted<'a> {
    pub account: &'a str,
    pub id: &'a str,
    pub name: &'a str,
    pub root: &'a Path,
}

impl Hosted<'_> {
    /// The connected account.
    fn connected(&self) -> anyhow::Result<Account> {
        cloud::account(self.account).ok_or_else(|| {
            link_format::refused(anyhow::anyhow!(
                "no cloud account named {:?} here: lnk cloud list lists yours",
                self.account
            ))
        })
    }

    /// `action` with `args` on the account, on `resource`: what it
    /// answered, or why not, by name.
    fn call(
        &self,
        account: &Account,
        action: &str,
        args: Value,
        resource: &str,
    ) -> anyhow::Result<Value> {
        let call = crate::hosted::call_of(account, action, args, Some(resource.to_string()))?;
        let sent = cloud::send_blocking(account, &call, |_| Ok(()))?;
        match crate::hosted::output(self.account, sent) {
            Err(err) if err.is::<crate::hosted::Unsent>() => bail!(
                "{} doesn't take {action}: {err}",
                link_format::clean(self.account)
            ),
            answered => answered,
        }
    }

    /// The agent's folders on the account, each by its ID, as
    /// `agent.agent.show` answers them.
    fn folders(&self, account: &Account) -> anyhow::Result<Vec<Kept>> {
        let agent = crate::settings::ids::written(self.id);
        let shown = self.call(account, &SPEC.show, json!({"agent": agent}), &agent)?;
        let layout = Folder::new(Path::new(""), Path::new(""), None);
        SPEC.collections
            .iter()
            .map(|collection| {
                let id = shown[collection.name()].as_str().within(format!(
                    "{} names no {} folder of {}",
                    link_format::clean(self.account),
                    collection.name(),
                    self.name
                ))?;
                ensure!(
                    id.strip_prefix("folder:")
                        .is_some_and(|id| link_machine::machine::check_id(id).is_ok()),
                    "{} named a folder that isn't one",
                    link_format::clean(self.account)
                );
                let here = layout.of(*collection).to_string_lossy().into_owned();
                Ok(Kept {
                    id: id.to_string(),
                    here,
                })
            })
            .collect()
    }

    /// Each file of `folder` on the account, by its path in the folder.
    fn listed(&self, account: &Account, folder: &Kept) -> anyhow::Result<BTreeMap<String, Listed>> {
        let answered = self.call(
            account,
            &SPEC.list,
            json!({"folder": folder.id}),
            &folder.id,
        )?;
        let listed: Vec<Listed> = serde_json::from_value(answered).within(format!(
            "what {} listed of {}",
            link_format::clean(self.account),
            folder.here
        ))?;
        listed
            .into_iter()
            .map(|file| {
                check_path(&file.path)?;
                Ok((file.path.clone(), file))
            })
            .collect()
    }

    /// File `path`'s text in `folder` on the account.
    fn read(&self, account: &Account, folder: &Kept, path: &str) -> anyhow::Result<String> {
        let args = json!({"folder": folder.id, "path": path});
        let read: Text =
            serde_json::from_value(self.call(account, &SPEC.read, args, &folder.id)?).within(
                format!("what {} read of {path}", link_format::clean(self.account)),
            )?;
        Ok(read.text)
    }
}

/// Pushes `paths` of `hosted`'s folder here (relative to it, `""` for all
/// of it) to its folders on the account: each file that isn't the same
/// there is written, at the revision listed, so one that changed there
/// since is refused, never overwritten. One there that differs is written
/// only where `how` replaces it, else kept and named.
pub fn push(hosted: &Hosted, paths: &[String], how: How) -> anyhow::Result<Moved> {
    ensure!(
        hosted.root.is_dir(),
        "{} isn't there: put what {}'s folders get in it, then push",
        hosted.root.display(),
        hosted.name
    );
    let account = hosted.connected()?;
    let folders = hosted.folders(&account)?;
    let chosen = chosen(&folders, paths)?;
    // Every file read first: one that isn't text refuses the push
    // before anything is sent.
    let mut going: Vec<(&Kept, String, String)> = Vec::new();
    for (folder, under) in &chosen {
        for (path, bytes) in read_under(hosted.root, &folder.here, under)? {
            let text = String::from_utf8(bytes).map_err(|_| {
                anyhow::anyhow!(
                    "{}/{path} isn't text: {} keeps text files alone",
                    folder.here,
                    link_format::clean(hosted.account)
                )
            })?;
            going.push((folder, path, text));
        }
    }
    let mut lists: BTreeMap<&str, BTreeMap<String, Listed>> = BTreeMap::new();
    let mut moved = Moved::default();
    for (folder, path, text) in going {
        if !lists.contains_key(folder.id.as_str()) {
            lists.insert(&folder.id, hosted.listed(&account, folder)?);
        }
        let there = lists[folder.id.as_str()].get(&path);
        if let Some(there) = there
            && there.holds(text.as_bytes(), || hosted.read(&account, folder, &path))?
        {
            moved.same += 1;
            continue;
        }
        let shown = format!("{}/{path}", folder.here);
        if there.is_some() && !how.replace {
            moved.differ.push(shown);
            continue;
        }
        if how.dry_run {
            moved.sent.push(shown);
            continue;
        }
        let mut args = json!({"folder": folder.id, "path": path, "text": text});
        if let Some(there) = there {
            args["revision"] = there.revision.clone().into();
        }
        hosted
            .call(&account, &SPEC.write, args, &folder.id)
            .within(format!("writing {shown}"))?;
        moved.sent.push(shown);
    }
    Ok(moved)
}

/// Pulls what `patterns` match (relative to `hosted`'s folder here; none:
/// all of it) of its folders on the account into its folder here: each
/// file that isn't the same here is fetched aside, then put in place,
/// never through a link. One here that differs is replaced only where
/// `how` says, else kept and named, and a dry run fetches nothing.
pub fn pull(hosted: &Hosted, patterns: &[String], how: How, spool: &Path) -> anyhow::Result<Moved> {
    let account = hosted.connected()?;
    let folders = hosted.folders(&account)?;
    let aside = spool.join("pulling").join(hosted.id);
    link_files::create_private_dir(spool)?;
    link_format::aside_unless_missing(&aside, std::fs::remove_dir_all(&aside));
    let fetched = (|| -> anyhow::Result<Moved> {
        let mut moved = Moved::default();
        for folder in &folders {
            for (path, listed) in hosted.listed(&account, folder)? {
                let shown = format!("{}/{path}", folder.here);
                if !(patterns.is_empty() || patterns.iter().any(|m| matches(m, &shown))) {
                    continue;
                }
                // The same here, by the listing's hash, or by its text
                // there, read once.
                let mut read = None;
                let mut differs = false;
                if let Some(here) = read_here(hosted.root, &shown)? {
                    let same = listed.holds(&here, || {
                        let text = hosted.read(&account, folder, &path)?;
                        read = Some(text.clone());
                        Ok(text)
                    })?;
                    if same {
                        moved.same += 1;
                        continue;
                    }
                    differs = true;
                }
                if differs && !how.replace {
                    moved.differ.push(shown);
                    continue;
                }
                if how.dry_run {
                    moved.sent.push(shown);
                    continue;
                }
                let text = match read {
                    Some(text) => text,
                    None => hosted.read(&account, folder, &path)?,
                };
                let at = aside.join(&shown);
                std::fs::create_dir_all(at.parent().within("a file's folder")?)?;
                std::fs::write(&at, text)?;
            }
        }
        Ok(moved)
    })();
    let placed = fetched.and_then(|mut moved| {
        // Written here since it was looked at, a file is kept too.
        let placed = crate::home::place(&aside, hosted.root, &[], how)?;
        moved.sent.extend(placed.sent);
        moved.differ.extend(placed.differ);
        Ok(moved)
    });
    link_format::aside_unless_missing(&aside, std::fs::remove_dir_all(&aside));
    placed
}

/// Each of `folders` that `paths` reach, with the paths under it (`""`:
/// all of it); a path in none of them refused by name.
fn chosen<'a>(
    folders: &'a [Kept],
    paths: &[String],
) -> anyhow::Result<Vec<(&'a Kept, Vec<String>)>> {
    let mut chosen: Vec<(&Kept, Vec<String>)> = Vec::new();
    let all = paths.is_empty() || paths.iter().any(|p| p.is_empty() || p == ".");
    for folder in folders {
        let under: Vec<String> = match all {
            true => vec![String::new()],
            false => paths
                .iter()
                .filter_map(|p| {
                    let p = p.trim_end_matches('/');
                    match p.strip_prefix(folder.here.as_str()) {
                        Some("") => Some(String::new()),
                        Some(rest) => rest.strip_prefix('/').map(str::to_string),
                        None => None,
                    }
                })
                .collect(),
        };
        if !under.is_empty() {
            chosen.push((folder, under));
        }
    }
    if !all {
        for path in paths {
            let path = path.trim_end_matches('/');
            let reached = folders.iter().any(|f| matches(&f.here, path));
            ensure!(
                reached,
                "{path} is in none of the folders the account keeps: {}",
                folders
                    .iter()
                    .map(|f| format!("{}/", f.here))
                    .collect::<Vec<_>>()
                    .join(", ")
            );
        }
    }
    Ok(chosen)
}

/// Every file under `paths` of folder `here` in `root` (`""`: all of it),
/// relative to it and `/`-separated, with its bytes, sorted; a link left
/// out, never followed. A folder that isn't there holds nothing. The agent
/// may write there meanwhile, so each is opened from the folder holding
/// it, and a link on the way to a path is an error.
fn read_under(
    root: &Path,
    here: &str,
    paths: &[String],
) -> anyhow::Result<BTreeMap<String, Vec<u8>>> {
    let mut found = BTreeMap::new();
    for path in paths {
        let missing = || format!("{} isn't there", root.join(here).join(path).display());
        let path = Path::new(path);
        let Some(name) = path.file_name() else {
            match step_down(root, Path::new(here), None) {
                Ok(dir) => read_all(&dir, path, &mut found)?,
                Err(err) if err.kind() == ErrorKind::NotFound => {}
                Err(err) => return Err(err.into()),
            }
            continue;
        };
        let within = path.parent().unwrap_or(Path::new(""));
        let dir = match step_down(root, &Path::new(here).join(within), None) {
            Err(err) if err.kind() == ErrorKind::NotFound => bail!(missing()),
            opened => opened?,
        };
        match dir.kind(name) {
            Ok(kind) => read_one(&dir, name, kind, path, &mut found)?,
            Err(err) if err.kind() == ErrorKind::NotFound => bail!(missing()),
            Err(err) => return Err(err).within(format!("reading {}", path.display())),
        }
    }
    Ok(found)
}

/// Each file in the open folder `dir`, at `within`, into `found`.
fn read_all(dir: &Dir, within: &Path, found: &mut BTreeMap<String, Vec<u8>>) -> anyhow::Result<()> {
    for name in dir.names()? {
        read_one(dir, &name, dir.kind(&name)?, &within.join(&name), found)?;
    }
    Ok(())
}

/// `name` in `dir`, a `kind`, at `path`: a file, or each one in a folder,
/// into `found`.
fn read_one(
    dir: &Dir,
    name: &OsStr,
    kind: Kind,
    path: &Path,
    found: &mut BTreeMap<String, Vec<u8>>,
) -> anyhow::Result<()> {
    let reading = || format!("reading {}", path.display());
    match kind {
        Kind::Folder => read_all(&dir.folder(name).within(reading())?, path, found),
        Kind::File => {
            let bytes = whole(dir, name).within(reading())?;
            found.insert(path.to_string_lossy().into_owned(), bytes);
            Ok(())
        }
        Kind::Link | Kind::Other => Ok(()),
    }
}

/// The bytes of the file `name` in `dir`, never through a link.
fn whole(dir: &Dir, name: &OsStr) -> std::io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    dir.open_file(name, libc::O_RDONLY, 0)?
        .read_to_end(&mut bytes)?;
    Ok(bytes)
}

/// The bytes of the file at `path` in `root`: none where no file is.
fn read_here(root: &Path, path: &str) -> anyhow::Result<Option<Vec<u8>>> {
    let path = Path::new(path);
    let within = path.parent().unwrap_or(Path::new(""));
    let name = path.file_name().within("a file has a name")?;
    let dir = match step_down(root, within, None) {
        Err(err) if err.kind() == ErrorKind::NotFound => return Ok(None),
        opened => opened?,
    };
    match dir.kind(name) {
        Ok(Kind::File) => {}
        Err(err) if err.kind() != ErrorKind::NotFound => return Err(err.into()),
        _ => return Ok(None),
    }
    let bytes = whole(&dir, name).within(format!("reading {}", root.join(path).display()))?;
    Ok(Some(bytes))
}

/// An error unless `path`, as an account listed it, is relative and stays
/// in its folder: it's joined to a folder here.
fn check_path(path: &str) -> anyhow::Result<()> {
    let plain = !path.is_empty()
        && !path.starts_with('/')
        && path
            .split('/')
            .all(|part| !part.is_empty() && part != "." && part != "..")
        && !path.chars().any(char::is_control);
    ensure!(plain, "the account listed a path that isn't one: {path:?}");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kept() -> Vec<Kept> {
        ["home", "agent/instructions", "agent/skills"]
            .iter()
            .enumerate()
            .map(|(i, here)| Kept {
                id: format!("folder:a1b2c3d4e5f{i}"),
                here: here.to_string(),
            })
            .collect()
    }

    /// The folders are laid out as an agent's folder on a machine is,
    /// named by the collection `agent.agent.show` names each by.
    #[test]
    fn the_folders_are_an_agents_folder_layout() {
        let layout = Folder::new(Path::new(""), Path::new(""), None);
        let here: Vec<String> = SPEC
            .collections
            .iter()
            .map(|c| layout.of(*c).to_string_lossy().into_owned())
            .collect();
        assert_eq!(here, ["home", "agent/instructions", "agent/skills"]);
    }

    /// A path chooses the folder it's in, and the paths under it; nothing
    /// named, every folder; a path in none of them, refused by name.
    #[test]
    fn a_path_chooses_its_folder() {
        let folders = kept();
        let chose = |paths: &[&str]| {
            let paths: Vec<String> = paths.iter().map(|p| p.to_string()).collect();
            chosen(&folders, &paths).map(|c| {
                c.into_iter()
                    .map(|(f, under)| (f.here.clone(), under))
                    .collect::<Vec<_>>()
            })
        };
        assert_eq!(chose(&[]).unwrap().len(), 3);
        assert_eq!(
            chose(&["home/notes.txt", "agent/skills/"]).unwrap(),
            [
                ("home".to_string(), vec!["notes.txt".to_string()]),
                ("agent/skills".to_string(), vec![String::new()]),
            ]
        );
        let refused = chose(&["agent/memory/x"]).unwrap_err().to_string();
        assert!(refused.contains("agent/memory/x"), "{refused}");
        assert!(chose(&["homework"]).is_err());
    }

    #[test]
    fn a_listed_path_stays_in_its_folder() {
        assert!(check_path("a/b.md").is_ok());
        for bad in ["", "/etc/passwd", "a/../../b", "./a", "a//b", "a\nb"] {
            assert!(check_path(bad).is_err(), "{bad:?}");
        }
    }

    /// Files under a folder, a link left out, a path that isn't there
    /// refused.
    #[test]
    fn files_under_a_folder_leave_links_out() {
        let dir = link_test_kit::TempDir::new("hosted-files-under");
        std::fs::create_dir_all(dir.join("a/b")).unwrap();
        std::fs::write(dir.join("a/b/c.md"), "c").unwrap();
        std::fs::write(dir.join("d.md"), "d").unwrap();
        std::os::unix::fs::symlink(dir.join("d.md"), dir.join("a/link")).unwrap();
        let under = |path: &str| {
            let read = read_under(&dir, "", &[path.to_string()]);
            read.map(|found| found.into_keys().collect::<Vec<_>>())
        };
        assert_eq!(under("").unwrap(), ["a/b/c.md", "d.md"]);
        assert_eq!(under("a").unwrap(), ["a/b/c.md"]);
        assert_eq!(under("a/b/c.md").unwrap(), ["a/b/c.md"]);
        assert!(under("a/link").unwrap().is_empty());
        assert!(under("gone").is_err() && under("a/../d.md").is_err());
    }

    /// A file reached through a link on the way to it, one of the agent's
    /// own folders or one in it, is never read.
    #[test]
    fn a_push_reads_nothing_through_a_folder_that_is_a_link() {
        let dir = link_test_kit::TempDir::new("hosted-push-link");
        let (root, outside) = (dir.join("root"), dir.join("outside"));
        std::fs::create_dir_all(outside.join("skills")).unwrap();
        std::fs::write(outside.join("skills/secret"), "OUTSIDE").unwrap();
        std::fs::create_dir_all(root.join("home")).unwrap();
        std::os::unix::fs::symlink(&outside, root.join("home/out")).unwrap();
        std::os::unix::fs::symlink(&outside, root.join("agent")).unwrap();
        for path in ["out/skills", "out/skills/secret"] {
            assert!(read_under(&root, "home", &[path.into()]).is_err(), "{path}");
        }
        assert!(read_under(&root, "agent/skills", &[String::new()]).is_err());
        // Nor compared with what the account holds, as a pull does.
        assert!(read_here(&root, "home/out/skills/secret").is_err());
        assert_eq!(read_here(&root, "home/out").unwrap(), None);
        assert_eq!(read_here(&root, "home/gone/a.md").unwrap(), None);
    }

    /// Nor one swapped for a link, or in a folder that was, as it's read.
    #[test]
    fn a_push_never_reads_a_file_swapped_in() {
        for (at, names) in [("home/notes", ""), ("home/notes/a.md", "a.md")] {
            let dir = link_test_kit::TempDir::new("hosted-push-swapped");
            let (root, outside) = (dir.join("root"), dir.join("outside"));
            std::fs::create_dir_all(root.join("home/notes")).unwrap();
            std::fs::write(root.join("home/notes/a.md"), "mine").unwrap();
            std::fs::create_dir_all(&outside).unwrap();
            std::fs::write(outside.join("a.md"), "OUTSIDE").unwrap();
            let link = dir.join("link");
            std::os::unix::fs::symlink(outside.join(names), &link).unwrap();
            let _swapping = link_test_kit::fault::Swapping::start(&root.join(at), &link);
            for _ in 0..3000 {
                // Refused for the link, or read as the folder's own.
                if let Ok(read) = read_under(&root, "home", &[String::new()]) {
                    assert!(read.iter().all(|(_, bytes)| bytes == b"mine"), "{read:?}");
                }
            }
        }
    }
}
