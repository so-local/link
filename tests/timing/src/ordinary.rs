//! Running a check as an ordinary user where the person is root.
//!
//! Root writes anywhere, reads what a guarded process keeps closed and
//! passes every owner check, so a test can pass as root and fail for
//! everyone else. A cloud session is often root. There `lnk-check` starts
//! itself again as the machine's first ordinary account, over the same
//! checkout and toolchain: in a mount namespace of the check's own, each
//! folder it needs is mounted over itself with its owner shown as that
//! account. Nothing on disk changes owner, and what the check writes
//! stays its owner's. `/tmp` is a fresh folder in the workspace's target
//! folder, since what root left in `/tmp` refuses anyone else.

use crate::checks::program;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// The first and last ids `useradd` gives a person's account.
const PEOPLE: std::ops::Range<u32> = 1000..60000;

/// The check's `/tmp`, from the workspace's root.
const TMP: &str = "target/check/tmp";

/// An ordinary account of this machine.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Account {
    pub name: String,
    pub uid: u32,
    pub gid: u32,
    pub home: PathBuf,
}

impl Account {
    /// The first person's account in `/etc/passwd`'s text whose home
    /// `is_home` finds.
    pub fn first(passwd: &str, is_home: impl Fn(&Path) -> bool) -> Option<Account> {
        let mut people: Vec<Account> = passwd
            .lines()
            .filter_map(|line| {
                let fields: Vec<&str> = line.split(':').collect();
                let [name, _, uid, gid, _, home, _] = fields[..] else {
                    return None;
                };
                let account = Account {
                    name: name.to_string(),
                    uid: uid.parse().ok()?,
                    gid: gid.parse().ok()?,
                    home: PathBuf::from(home),
                };
                (PEOPLE.contains(&account.uid) && is_home(&account.home)).then_some(account)
            })
            .collect();
        people.sort_by_key(|account| account.uid);
        people.into_iter().next()
    }
}

/// The folders to show as the account's, for it to reach every one of
/// `needed`: each itself, or the highest folder above it that `closed`
/// says nobody but its owner may pass. One inside another is left out.
pub fn shown(needed: &[PathBuf], closed: impl Fn(&Path) -> bool) -> Vec<PathBuf> {
    let mut tops: Vec<PathBuf> = needed
        .iter()
        .map(|path| {
            path.ancestors()
                .filter(|above| closed(above))
                .last()
                .unwrap_or(path)
                .to_path_buf()
        })
        .collect();
    tops.sort();
    let mut kept: Vec<PathBuf> = Vec::new();
    for top in tops {
        if !kept.iter().any(|above| top.starts_with(above)) {
            kept.push(top);
        }
    }
    kept
}

/// This process's own check, started again as an ordinary account.
pub struct Ordinary {
    account: Account,
    root: PathBuf,
    shown: Vec<PathBuf>,
    toolchain: [(&'static str, PathBuf); 2],
}

impl Ordinary {
    /// How to run a check of the workspace at `root` as an ordinary
    /// account: `None` when this process already is one, and why not
    /// where this machine can't.
    pub fn here(root: &Path) -> Result<Option<Ordinary>, String> {
        let is_root = std::fs::metadata("/proc/self")
            .map(|this| this.uid() == 0)
            .unwrap_or(false);
        if !is_root {
            return Ok(None);
        }
        let passwd = std::fs::read_to_string("/etc/passwd")
            .map_err(|error| format!("/etc/passwd can't be read: {error}"))?;
        let account = Account::first(&passwd, Path::is_dir).ok_or(
            "this machine has no ordinary account: `useradd --create-home runner` makes one",
        )?;
        let home = std::env::var_os("HOME").map_or_else(|| "/root".into(), PathBuf::from);
        let folder = |variable: &str, name: &str| {
            std::env::var_os(variable).map_or_else(|| home.join(name), PathBuf::from)
        };
        let toolchain = [
            ("CARGO_HOME", folder("CARGO_HOME", ".cargo")),
            ("RUSTUP_HOME", folder("RUSTUP_HOME", ".rustup")),
        ];
        let mut needed = checkout(root)?;
        needed.extend(toolchain.iter().map(|(_, path)| path.clone()));
        needed.retain(|path| path.is_dir());
        let closed = |path: &Path| {
            std::fs::metadata(path).is_ok_and(|folder| folder.permissions().mode() & 0o001 == 0)
        };
        let ordinary = Ordinary {
            account,
            root: root.to_path_buf(),
            shown: shown(&needed, closed),
            toolchain,
        };
        ordinary.make_tmp()?;
        let tried = ordinary
            .command(&["true".into()])?
            .stdin(Stdio::null())
            .output()
            .map_err(|error| format!("unshare can't start: {error}"))?;
        if !tried.status.success() {
            return Err(String::from_utf8_lossy(&tried.stderr).trim().to_string());
        }
        Ok(Some(ordinary))
    }

    /// The account's name.
    pub fn name(&self) -> &str {
        &self.account.name
    }

    /// Runs `words` as the account and answers how they exited.
    fn run(&self, words: &[String]) -> Result<i32, String> {
        let ended = self
            .command(words)?
            .status()
            .map_err(|error| format!("unshare can't start: {error}"))?;
        self.remove_tmp()?;
        Ok(ended.code().unwrap_or(101))
    }

    /// `words` in a mount namespace of their own, which [`enter`] fills.
    fn command(&self, words: &[String]) -> Result<Command, String> {
        let this = this()?;
        let mut command = program("unshare");
        command
            .args(["--mount", "--propagation", "private", "--"])
            .arg(this)
            .arg("enter")
            .args(["--name", &self.account.name])
            .args(["--uid", &self.account.uid.to_string()])
            .args(["--gid", &self.account.gid.to_string()])
            .arg("--tmp")
            .arg(self.root.join(TMP));
        for path in &self.shown {
            command.arg("--shown").arg(path);
        }
        command.arg("--").args(words);
        for (variable, path) in &self.toolchain {
            command.env(variable, path);
        }
        command
            .env("HOME", &self.account.home)
            .env("USER", &self.account.name)
            .env("LOGNAME", &self.account.name)
            .env_remove("TMPDIR");
        Ok(command)
    }

    /// This process's own command again, as the account.
    #[expect(
        clippy::disallowed_methods,
        reason = "the words are passed on as they came, and `link_spec::entry` reads them there"
    )]
    pub fn again(&self) -> Result<i32, String> {
        let words: Vec<String> = std::iter::once(this()?.into_os_string())
            .chain(std::env::args_os().skip(1))
            .map(|word| {
                word.into_string()
                    .map_err(|word| format!("{} isn't text", word.display()))
            })
            .collect::<Result<_, _>>()?;
        self.run(&words)
    }

    fn make_tmp(&self) -> Result<(), String> {
        self.remove_tmp()?;
        let tmp = self.root.join(TMP);
        std::fs::create_dir_all(&tmp)
            .and_then(|()| std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o1777)))
            .map_err(|error| format!("{} can't be made: {error}", tmp.display()))
    }

    fn remove_tmp(&self) -> Result<(), String> {
        let tmp = self.root.join(TMP);
        match std::fs::remove_dir_all(&tmp) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                Err(format!("{} can't be removed: {error}", tmp.display()))
            }
            _ => Ok(()),
        }
    }
}

/// This program's own file.
#[expect(
    clippy::disallowed_methods,
    reason = "Cargo built it for this run, and nothing upgrades it meanwhile"
)]
fn this() -> Result<PathBuf, String> {
    std::env::current_exe().map_err(|error| format!("this program can't be found: {error}"))
}

/// The checkout holding `root`, and the repository a worktree is of.
fn checkout(root: &Path) -> Result<Vec<PathBuf>, String> {
    let said = program("git")
        .args(["rev-parse", "--path-format=absolute"])
        .args(["--show-toplevel", "--git-common-dir"])
        .current_dir(root)
        .output()
        .map_err(|error| format!("git can't start: {error}"))?;
    if !said.status.success() {
        return Err(String::from_utf8_lossy(&said.stderr).trim().to_string());
    }
    Ok(String::from_utf8_lossy(&said.stdout)
        .lines()
        .map(PathBuf::from)
        .collect())
}

/// What a check started again runs first, as root in its own mount
/// namespace: shows each folder as the account's, then becomes it.
#[derive(Debug, clap::Args)]
pub struct Enter {
    #[arg(long)]
    name: String,
    #[arg(long)]
    uid: u32,
    #[arg(long)]
    gid: u32,
    /// The folder that stands at `/tmp`.
    #[arg(long)]
    tmp: PathBuf,
    /// A folder shown as the account's.
    #[arg(long)]
    shown: Vec<PathBuf>,
    /// What to run as the account.
    #[arg(last = true, required = true)]
    words: Vec<String>,
}

/// Does what [`Enter`] says. Returns only when it can't.
pub fn enter(enter: &Enter) -> Result<std::convert::Infallible, String> {
    let namespace = |of: &str| {
        std::fs::read_link(format!("/proc/{of}/ns/mnt"))
            .map_err(|error| format!("a mount namespace can't be read: {error}"))
    };
    if namespace("self")? == namespace(&std::os::unix::process::parent_id().to_string())? {
        return Err("lnk-check starts this itself, and mounts nothing outside its own run".into());
    }
    for path in &enter.shown {
        let owner = std::fs::metadata(path)
            .map_err(|error| format!("{} can't be read: {error}", path.display()))?;
        if owner.uid() == enter.uid {
            continue;
        }
        let map = format!(
            "X-mount.idmap=u:{}:{}:1 g:{}:{}:1",
            owner.uid(),
            enter.uid,
            owner.gid(),
            enter.gid
        );
        mount(&["--bind", "-o", &map], path, path)?;
    }
    // A checkout or toolchain in `/tmp` itself keeps the real one.
    if !enter.shown.iter().any(|path| path.starts_with("/tmp")) {
        mount(&["--bind"], &enter.tmp, Path::new("/tmp"))?;
    }
    // The folder it was started in, by its path, is the one now mounted
    // there.
    let here = std::env::current_dir().map_err(|error| format!("no current folder: {error}"))?;
    let failed = program("setpriv")
        .args(["--reuid", &enter.uid.to_string()])
        .args(["--regid", &enter.gid.to_string()])
        .args(["--init-groups", "--"])
        .args(&enter.words)
        .current_dir(here)
        .exec();
    Err(format!("{} can't be run as: {failed}", enter.name))
}

fn mount(how: &[&str], from: &Path, to: &Path) -> Result<(), String> {
    let said = program("mount")
        .args(how)
        .args([from, to])
        .output()
        .map_err(|error| format!("mount can't start: {error}"))?;
    if said.status.success() {
        return Ok(());
    }
    Err(String::from_utf8_lossy(&said.stderr).trim().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    const PASSWD: &str = "root:x:0:0:root:/root:/bin/bash\n\
        daemon:x:1:1::/usr/sbin:/usr/sbin/nologin\n\
        later:x:1002:1002::/home/later:/bin/bash\n\
        gone:x:1000:1000::/home/gone:/bin/bash\n\
        first:x:1001:1001::/home/first:/bin/bash\n\
        nobody:x:65534:65534::/nonexistent:/usr/sbin/nologin\n";

    #[test]
    fn the_first_person_with_a_home_runs_the_check() {
        let found = Account::first(PASSWD, |home| home != Path::new("/home/gone")).unwrap();
        assert_eq!((found.name.as_str(), found.uid), ("first", 1001));
        assert_eq!(found.home, Path::new("/home/first"));
        assert_eq!(Account::first(PASSWD, |_| false), None);
        assert_eq!(
            Account::first("root:x:0:0::/root:/bin/sh\nbroken\n", |_| true),
            None
        );
    }

    /// Root's home is closed to everyone else, so it is shown whole, and
    /// a folder inside one already shown isn't mounted again.
    #[test]
    fn a_folder_nobody_else_may_pass_is_shown_from_its_top() {
        let paths = |given: &[&str]| given.iter().map(PathBuf::from).collect::<Vec<_>>();
        let needed = paths(&[
            "/work/link",
            "/work/link/.git",
            "/root/.cargo",
            "/root/.rustup",
        ]);
        assert_eq!(
            shown(&needed, |path| path == Path::new("/root")),
            paths(&["/root", "/work/link"])
        );
        assert_eq!(
            shown(&needed, |_| false),
            paths(&["/root/.cargo", "/root/.rustup", "/work/link"])
        );
    }
}
