//! Folders of Link's own that an earlier release made group-writable, under
//! a umask such as 0002: tightened before the trust check would refuse
//! them. Nothing about that check changes. Only this user's are changed,
//! only where the group is theirs alone, and never through a link.

use std::ffi::{OsStr, OsString};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use anyhow::Context;

use crate::nofollow::{Dir, Kind};

/// A folder or file of Link's that others can write, which Link won't
/// tighten and trust: someone else may have written what's in it.
#[derive(Debug)]
pub struct Shared {
    pub path: PathBuf,
}

impl std::fmt::Display for Shared {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{} can be written by others than you",
            self.path.display()
        )
    }
}

impl std::error::Error for Shared {}

/// Whether `path`, below `safe`, holds what agents made and nothing of
/// Link's reads: what was set aside of them (`sandboxes/set-aside`,
/// `agents/<agent>/set-aside`), its modes kept for when it's put back.
fn agents_own(safe: &Path, path: &Path) -> bool {
    let Ok(below) = path.strip_prefix(safe) else {
        return false;
    };
    let mut parts = below.iter().map(OsStr::to_str);
    let first = parts.next().flatten();
    if first == Some("agents") {
        parts.next();
    }
    matches!(first, Some("agents" | "sandboxes"))
        && parts.next().flatten() == Some("set-aside")
        && parts.next().is_none()
}

/// Tightens Link's control folders below `hidden` (`~/.lnk`): itself,
/// `safe/`, `data/measures/`, and the `.lnk` of each of `homes`, the
/// harness homes of the agent being started, with the folders on the way
/// there. Another agent's are left, so what it wrote stops only itself.
pub fn own(hidden: &Path, homes: &[PathBuf]) -> anyhow::Result<()> {
    // SAFETY: geteuid can't fail.
    let me = unsafe { libc::geteuid() };
    walk(hidden, homes, me, &mut private_group)
}

fn walk(
    hidden: &Path,
    homes: &[PathBuf],
    me: u32,
    private: &mut dyn FnMut(u32) -> anyhow::Result<bool>,
) -> anyhow::Result<()> {
    let Some(top) = found(Dir::open_unlinked(hidden))? else {
        return Ok(());
    };
    let mut walk = Walk { me, private };
    walk.one(&top, hidden)?;
    walk.under(&top, hidden, "safe", Some(&hidden.join("safe")))?;
    if let Some((data, data_at)) = walk.step(&top, hidden, "data")? {
        walk.under(&data, &data_at, "measures", None)?;
    }
    for home in homes {
        let Ok(below) = home.strip_prefix(hidden) else {
            continue;
        };
        let (mut dir, mut at) = (top.try_clone()?, hidden.to_path_buf());
        let mut there = true;
        for name in below {
            let Some(name) = name.to_str() else {
                there = false;
                break;
            };
            let Some(next) = walk.step(&dir, &at, name)? else {
                there = false;
                break;
            };
            (dir, at) = next;
        }
        if there {
            walk.under(&dir, &at, ".lnk", None)?;
        }
    }
    Ok(())
}

/// What's there, or nothing: not there, a link or a file where a folder
/// would be, or one closed even to its owner, each left alone. What Link
/// can't open it can't read by trust either.
fn found(opened: std::io::Result<Dir>) -> std::io::Result<Option<Dir>> {
    match opened {
        Ok(dir) => Ok(Some(dir)),
        Err(why)
            if why.kind() == std::io::ErrorKind::NotFound
                || why.kind() == std::io::ErrorKind::PermissionDenied
                || why.kind() == std::io::ErrorKind::NotADirectory
                || crate::nofollow::is_link(&why) =>
        {
            Ok(None)
        }
        Err(why) => Err(why),
    }
}

struct Walk<'a> {
    me: u32,
    private: &'a mut dyn FnMut(u32) -> anyhow::Result<bool>,
}

impl Walk<'_> {
    /// Tightens the open `dir`, or a file opened as one, at `path`.
    fn one(&mut self, dir: &Dir, path: &Path) -> anyhow::Result<()> {
        use std::os::unix::fs::MetadataExt;
        let meta = dir
            .metadata()
            .with_context(|| format!("looking at {}", path.display()))?;
        let mode = meta.permissions().mode() & 0o7777;
        // Another's is the trust check's to refuse.
        if meta.uid() != self.me || mode & 0o022 == 0 || mode & 0o1000 != 0 {
            return Ok(());
        }
        if mode & 0o002 != 0 || !(self.private)(meta.gid())? {
            return Err(Shared {
                path: path.to_path_buf(),
            }
            .into());
        }
        dir.set_mode(mode & !0o022)
            .with_context(|| format!("tightening {}", path.display()))
    }

    /// The folder `name` in `dir`, tightened.
    fn step(&mut self, dir: &Dir, at: &Path, name: &str) -> anyhow::Result<Option<(Dir, PathBuf)>> {
        let path = at.join(name);
        let opened = found(dir.folder(OsStr::new(name)))
            .with_context(|| format!("opening {}", path.display()))?;
        let Some(next) = opened else { return Ok(None) };
        self.one(&next, &path)?;
        Ok(Some((next, path)))
    }

    /// The folder `name` in `dir` and all in it, tightened, but what's the
    /// agents' own where it's in `safe` ([`agents_own`]). It
    /// holds one handle a level down, however many folders are in each.
    fn under(
        &mut self,
        dir: &Dir,
        at: &Path,
        name: &str,
        safe: Option<&Path>,
    ) -> anyhow::Result<()> {
        let Some((top, top_at)) = self.step(dir, at, name)? else {
            return Ok(());
        };
        let below = self.within(&top, &top_at, safe)?;
        let mut levels = vec![(top, top_at, below)];
        while let Some((dir, at, left)) = levels.last_mut() {
            let Some(name) = left.pop() else {
                levels.pop();
                continue;
            };
            let path = at.join(&name);
            let opened =
                found(dir.folder(&name)).with_context(|| format!("opening {}", path.display()))?;
            let Some(next) = opened else { continue };
            self.one(&next, &path)?;
            let below = self.within(&next, &path, safe)?;
            levels.push((next, path, below));
        }
        Ok(())
    }

    /// Tightens the files in `dir`, and names the folders in it.
    fn within(
        &mut self,
        dir: &Dir,
        at: &Path,
        safe: Option<&Path>,
    ) -> anyhow::Result<Vec<OsString>> {
        let listed = match dir.readable().and_then(|dir| dir.names()) {
            Ok(names) => names,
            Err(why) if why.kind() == std::io::ErrorKind::PermissionDenied => Vec::new(),
            Err(why) => return Err(why).context(format!("listing {}", at.display())),
        };
        let mut folders = Vec::new();
        for name in listed {
            let path = at.join(&name);
            if safe.is_some_and(|safe| agents_own(safe, &path)) {
                continue;
            }
            let stat = match dir.stat(&name) {
                Ok(stat) => stat,
                // Gone since it was listed, or closed to its owner.
                Err(why)
                    if matches!(
                        why.kind(),
                        std::io::ErrorKind::NotFound | std::io::ErrorKind::PermissionDenied
                    ) =>
                {
                    continue;
                }
                Err(why) => return Err(why).context(format!("looking at {}", path.display())),
            };
            match stat.kind {
                Kind::Folder => folders.push(name),
                Kind::File if stat.mode & 0o022 != 0 => {
                    use std::os::unix::fs::MetadataExt;
                    let opened = found(dir.open_entry(&name).map(Dir::from))
                        .with_context(|| format!("opening {}", path.display()))?;
                    let Some(file) = opened else { continue };
                    // One with another name elsewhere isn't only Link's.
                    if file.metadata()?.nlink() == 1 {
                        self.one(&file, &path)?;
                    }
                }
                _ => {}
            }
        }
        Ok(folders)
    }
}

/// Whether only this user is in group `gid`: it is named for them, as
/// Ubuntu's and Debian's own groups are, lists no other member, and is no
/// other account's primary group.
fn private_group(gid: u32) -> anyhow::Result<bool> {
    use std::ffi::CStr;
    static ONE_AT_A_TIME: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _one = ONE_AT_A_TIME
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    // SAFETY: the calls below return the C library's own records, read
    // before the next call, one thread at a time.
    unsafe {
        let me = libc::getpwuid(libc::geteuid());
        if me.is_null() {
            return Ok(false);
        }
        let me = CStr::from_ptr((*me).pw_name).to_owned();
        let group = libc::getgrgid(gid);
        if group.is_null() || CStr::from_ptr((*group).gr_name) != me.as_c_str() {
            return Ok(false);
        }
        let mut member = (*group).gr_mem;
        while !(*member).is_null() {
            if CStr::from_ptr(*member) != me.as_c_str() {
                return Ok(false);
            }
            member = member.add(1);
        }
        libc::setpwent();
        let mut alone = true;
        loop {
            let user = libc::getpwent();
            if user.is_null() {
                break;
            }
            if (*user).pw_gid == gid && CStr::from_ptr((*user).pw_name) != me.as_c_str() {
                alone = false;
                break;
            }
        }
        libc::endpwent();
        Ok(alone)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mode(path: &Path) -> u32 {
        std::fs::metadata(path).unwrap().permissions().mode() & 0o777
    }

    fn set(path: &Path, mode: u32) {
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
    }

    /// A home as an earlier release left it, with a link out of it.
    fn made(name: &str) -> (link_test_kit::TempDir, PathBuf, PathBuf) {
        let root = link_test_kit::TempDir::new(name);
        let hidden = root.join(".lnk");
        let own = hidden.join("data/agents/a/harnesses/link/.lnk/data/measures");
        let outside = root.join("outside");
        std::fs::create_dir_all(&own).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(own.join("measures.jsonl"), "").unwrap();
        std::os::unix::fs::symlink(&outside, own.join("out")).unwrap();
        set(&outside, 0o775);
        set(&own, 0o775);
        set(&own.join("measures.jsonl"), 0o664);
        (root, hidden, outside)
    }

    fn homes(hidden: &Path) -> [PathBuf; 1] {
        [hidden.join("data/agents/a/harnesses/link")]
    }

    fn me() -> u32 {
        // SAFETY: geteuid can't fail.
        unsafe { libc::geteuid() }
    }

    /// What an agent leaves in its own harness's home stops no other.
    #[test]
    fn another_agents_folders_stop_nothing() {
        let (_root, hidden, _) = made("tighten-other");
        let theirs = hidden.join("data/agents/b/harnesses/link/.lnk");
        let (open, shut) = (theirs.join("open"), theirs.join("shut"));
        let own_shut = homes(&hidden)[0].join(".lnk/shut");
        for folder in [&open, &shut, &own_shut] {
            std::fs::create_dir_all(folder).unwrap();
        }
        set(&open, 0o777);
        set(&shut, 0o000);
        set(&own_shut, 0o000);
        walk(&hidden, &homes(&hidden), me(), &mut |_| Ok(true)).unwrap();
        assert_eq!(mode(&open), 0o777);
        for folder in [shut, own_shut] {
            set(&folder, 0o700);
        }
    }

    /// What Link set aside of an agent's keeps the modes it had, as uv's
    /// lock files, which anyone may write, and stops no agent: it's in a
    /// folder of the owner's alone, and nothing reads it by trust.
    #[test]
    fn what_was_set_aside_stops_nothing() {
        let (_root, hidden, _) = made("tighten-set-aside");
        let safe = hidden.join("safe");
        let aside = [
            safe.join("agents/b/set-aside/hermes-2026-01-02/home/uv"),
            safe.join("sandboxes/set-aside/1"),
        ];
        for folder in &aside {
            std::fs::create_dir_all(folder).unwrap();
            std::fs::write(folder.join(".lock"), "").unwrap();
            set(&folder.join(".lock"), 0o666);
        }
        walk(&hidden, &homes(&hidden), me(), &mut |_| Ok(true)).unwrap();
        for folder in &aside {
            assert_eq!(mode(&folder.join(".lock")), 0o666);
        }
        // An agent named so has its records looked at as any other's.
        let named = safe.join("agents/set-aside");
        std::fs::create_dir_all(&named).unwrap();
        set(&named, 0o777);
        walk(&hidden, &homes(&hidden), me(), &mut |_| Ok(true)).unwrap_err();
    }

    /// Run by the next test, under a low limit on open files.
    #[test]
    fn many_folders_are_tightened() {
        let (_root, hidden, _) = made("tighten-many");
        let inside = homes(&hidden)[0].join(".lnk/many");
        for n in 0..300 {
            let folder = inside.join(n.to_string());
            std::fs::create_dir_all(&folder).unwrap();
            set(&folder, 0o775);
        }
        walk(&hidden, &homes(&hidden), me(), &mut |_| Ok(true)).unwrap();
        assert_eq!(mode(&inside.join("299")), 0o755);
    }

    /// A Mac lets a program hold 256 files open, by default.
    #[test]
    fn many_folders_are_tightened_within_a_macs_limit_of_open_files() {
        let root = link_test_kit::TempDir::new("tighten-limit");
        let ran = link_test_kit::env::command("/bin/sh", &root)
            .args(["-c", "ulimit -n 256 && exec \"$0\" \"$@\""])
            .arg(link_secretive::process::program().unwrap())
            .args(["--exact", "tighten::tests::many_folders_are_tightened"])
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&ran.stdout);
        assert!(ran.status.success(), "{said}");
    }

    #[test]
    fn what_a_private_group_could_write_is_tightened_and_no_link_is_followed() {
        let (_root, hidden, outside) = made("tighten");
        // SAFETY: geteuid can't fail.
        let me = unsafe { libc::geteuid() };
        walk(&hidden, &homes(&hidden), me, &mut |_| Ok(true)).unwrap();
        let own = hidden.join("data/agents/a/harnesses/link/.lnk/data/measures");
        assert_eq!(mode(&own), 0o755);
        assert_eq!(mode(&own.join("measures.jsonl")), 0o644);
        assert_eq!(mode(&outside), 0o775);
    }

    #[test]
    fn what_a_shared_group_or_anyone_could_write_is_refused_and_left() {
        let (_root, hidden, _) = made("tighten-shared");
        // SAFETY: geteuid can't fail.
        let me = unsafe { libc::geteuid() };
        let own = hidden.join("data/agents/a/harnesses/link/.lnk/data/measures");
        let shared = walk(&hidden, &homes(&hidden), me, &mut |_| Ok(false)).unwrap_err();
        assert!(shared.downcast_ref::<Shared>().is_some(), "{shared:#}");
        assert_eq!(mode(&own), 0o775);
        set(&own, 0o777);
        walk(&hidden, &homes(&hidden), me, &mut |_| Ok(true)).unwrap_err();
        assert_eq!(mode(&own), 0o777);
        // Another's is left to the trust check.
        walk(&hidden, &homes(&hidden), me + 1, &mut |_| Ok(true)).unwrap();
        assert_eq!(mode(&own), 0o777);
    }
}
