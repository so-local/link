//! Which file a waiting `execve` starts, found as its caller's kernel
//! finds it (Linux), for the exec watch ([`super::execs`]).
//!
//! The path is walked a part at a time, each held open: a link's words are
//! followed as the caller reads them, so `/proc/self` is the caller's own
//! wherever a link leads through it (`/dev/stdin` does), and one of
//! `/proc`'s that names a file and no path (`fd/7`, `cwd`) is followed to
//! that file. What's judged is the file the walk ends at, never its path
//! looked up again. `openat2` would do part of this in one call, but the
//! sandbox's own filter, which the watch is under too, refuses it.

use std::fs::File;
use std::io::{Error, Read, Result};
use std::os::fd::{AsRawFd, FromRawFd};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{FileExt, MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

use super::execs::Started;

/// The most links followed in one path, as the kernel's own limit.
const LINKS: usize = 40;

/// How many interpreters deep a script is followed: the kernel starts
/// none deeper.
const INTERPRETERS: usize = 6;

/// The inode of `/proc` itself.
const PROC_ROOT: u64 = 1;

/// What a file is, by its first bytes.
#[derive(Debug, PartialEq)]
pub enum Kind {
    /// A script, and the interpreter it names.
    Script(Vec<u8>),
    /// Anything else, a compiled program among them.
    Other,
}

/// A file a call starts, and what it is.
#[derive(Debug)]
pub struct Found {
    pub started: Started,
    pub kind: Kind,
}

/// The thread whose call waits.
#[derive(Clone, Copy)]
pub struct Caller(pub u32);

impl Caller {
    /// The file `path` names from folder `dirfd`, and the interpreters it
    /// starts with, each one's own after it, as the kernel follows them. An
    /// error is what the kernel would answer the call with.
    pub fn starts(self, dirfd: i32, path: &[u8]) -> Result<Vec<Found>> {
        let mut chain = vec![self.found(dirfd, path)?];
        while let Some(Kind::Script(interpreter)) = chain.last().map(|found| &found.kind) {
            if chain.len() > INTERPRETERS {
                return Err(Error::from_raw_os_error(libc::ELOOP));
            }
            let next = self.found(libc::AT_FDCWD, interpreter)?;
            chain.push(next);
        }
        Ok(chain)
    }

    /// The regular file `path` names from folder `dirfd`.
    fn found(self, dirfd: i32, path: &[u8]) -> Result<Found> {
        let opened = self.walk(dirfd, path)?;
        let meta = opened.metadata()?;
        if !meta.is_file() {
            return Err(Error::from_raw_os_error(libc::EACCES));
        }
        let held = held(&opened);
        let mut file = std::fs::read_link(&held)?;
        // The kernel's mark of a file with no name left.
        if meta.nlink() == 0
            && let Some(name) = file.as_os_str().as_bytes().strip_suffix(b" (deleted)")
        {
            file = PathBuf::from(std::ffi::OsStr::from_bytes(name));
        }
        let given = Path::new(std::ffi::OsStr::from_bytes(path));
        let given = match given.is_absolute() {
            true => given.to_path_buf(),
            false => std::fs::read_link(self.folder(dirfd))?.join(given),
        };
        Ok(Found {
            started: Started {
                given: crate::lexical(&given),
                file,
            },
            kind: kind(&held)?,
        })
    }

    /// Where `/proc` holds the folder a relative path starts from.
    fn folder(self, dirfd: i32) -> String {
        match dirfd {
            libc::AT_FDCWD => format!("/proc/{}/cwd", self.0),
            fd => format!("/proc/{}/fd/{fd}", self.0),
        }
    }

    /// The process `/proc/self` is to this thread.
    fn process(self) -> Result<u32> {
        let status = std::fs::read_to_string(format!("/proc/{}/status", self.0))?;
        status
            .lines()
            .find_map(|line| line.strip_prefix("Tgid:")?.trim().parse().ok())
            .ok_or_else(|| Error::from_raw_os_error(libc::ESRCH))
    }

    /// What `path` names from folder `dirfd`, held open without a right to
    /// read it.
    fn walk(self, dirfd: i32, path: &[u8]) -> Result<File> {
        if path.is_empty() {
            return Err(Error::from_raw_os_error(libc::ENOENT));
        }
        let root = || at(libc::AT_FDCWD, b"/", 0);
        let mut here = match path[0] {
            b'/' => root()?,
            _ => at(libc::AT_FDCWD, self.folder(dirfd).as_bytes(), 0)?,
        };
        // The parts still to walk, the next one last.
        let mut left = parts(path);
        let mut links = 0;
        while let Some(part) = left.pop() {
            let next = at(here.as_raw_fd(), &part, libc::O_NOFOLLOW)?;
            if !next.metadata()?.file_type().is_symlink() {
                here = next;
                continue;
            }
            links += 1;
            if links > LINKS {
                return Err(Error::from_raw_os_error(libc::ELOOP));
            }
            let words = match (on_proc(&next)?, here.metadata()?.ino() == PROC_ROOT) {
                (false, _) => words(&next)?,
                (true, true) if part == b"self" => self.process()?.to_string().into_bytes(),
                (true, true) if part == b"thread-self" => {
                    format!("{}/task/{}", self.process()?, self.0).into_bytes()
                }
                (true, true) => words(&next)?,
                // One that leads to a file, whatever its words say.
                (true, false) => {
                    here = at(here.as_raw_fd(), &part, 0)?;
                    continue;
                }
            };
            if words.first() == Some(&b'/') {
                here = root()?;
            }
            left.extend(parts(&words));
        }
        Ok(here)
    }
}

/// The parts of `path`, the first one last.
fn parts(path: &[u8]) -> Vec<Vec<u8>> {
    let parts = path.split(|&b| b == b'/').rev();
    let parts = parts.filter(|part| !part.is_empty() && part != b".");
    parts.map(<[u8]>::to_vec).collect()
}

/// `name` in folder `folder`, held with no right to read it (`O_PATH`),
/// so opening it never waits and does nothing.
fn at(folder: i32, name: &[u8], flags: i32) -> Result<File> {
    let name = std::ffi::CString::new(name).map_err(|_| Error::from_raw_os_error(libc::EINVAL))?;
    // SAFETY: a NUL-terminated name and flags; it returns a descriptor.
    let fd = unsafe {
        libc::openat(
            folder,
            name.as_ptr(),
            libc::O_PATH | libc::O_CLOEXEC | flags,
        )
    };
    if fd < 0 {
        return Err(Error::last_os_error());
    }
    // SAFETY: the kernel just gave it, and nothing else owns it.
    Ok(unsafe { File::from_raw_fd(fd) })
}

/// This process's own name for what it holds as `opened`.
fn held(opened: &File) -> PathBuf {
    format!("/proc/self/fd/{}", opened.as_raw_fd()).into()
}

/// Whether `opened` is one of `/proc`'s own.
fn on_proc(opened: &File) -> Result<bool> {
    // SAFETY: a zeroed struct the call fills.
    let mut stat: libc::statfs = unsafe { std::mem::zeroed() };
    // SAFETY: a descriptor held open, and the struct above.
    if unsafe { libc::fstatfs(opened.as_raw_fd(), &mut stat) } != 0 {
        return Err(Error::last_os_error());
    }
    Ok(stat.f_type as i64 == libc::PROC_SUPER_MAGIC)
}

/// The words of the link held as `link`.
fn words(link: &File) -> Result<Vec<u8>> {
    let mut words = vec![0u8; libc::PATH_MAX as usize];
    // SAFETY: an empty name reads the link held; at most `words` is filled.
    let n = unsafe {
        libc::readlinkat(
            link.as_raw_fd(),
            c"".as_ptr(),
            words.as_mut_ptr().cast(),
            words.len(),
        )
    };
    match usize::try_from(n) {
        Ok(0) => Err(Error::from_raw_os_error(libc::ENOENT)),
        Ok(n) => {
            words.truncate(n);
            Ok(words)
        }
        Err(_) => Err(Error::last_os_error()),
    }
}

/// What the regular file at `held` is. One this may not read is no script
/// it knows of.
fn kind(held: &Path) -> Result<Kind> {
    // Never waiting, whatever was put in its place.
    let opened = File::options()
        .read(true)
        .custom_flags(libc::O_NONBLOCK)
        .open(held);
    let opened = match opened {
        Err(err) if err.kind() == std::io::ErrorKind::PermissionDenied => return Ok(Kind::Other),
        opened => opened?,
    };
    let mut head = Vec::new();
    opened
        .take(crate::programs::HEAD as u64)
        .read_to_end(&mut head)?;
    Ok(match crate::programs::interpreter_named(&head) {
        Some(interpreter) => Kind::Script(interpreter.to_vec()),
        None => Kind::Other,
    })
}

/// The path thread `pid` holds at `at` in its memory. None where its
/// memory can't be read at all ([`hides`]).
pub fn read_path(pid: u32, at: u64) -> Option<Result<Vec<u8>>> {
    let memory = match File::open(format!("/proc/{pid}/mem")) {
        Err(err) if hides(&err) => return None,
        Err(err) => return Some(Err(err)),
        Ok(memory) => memory,
    };
    let most = libc::PATH_MAX as usize;
    Some(match read_from(&memory, at, most) {
        None => Err(Error::from_raw_os_error(libc::EFAULT)),
        Some(text) if text.len() >= most => Err(Error::from_raw_os_error(libc::ENAMETOOLONG)),
        Some(text) => Ok(text),
    })
}

/// Whether `err`, opening a caller's memory, says that it hides it or is
/// gone, and not that this process couldn't (it's out of descriptors, say).
fn hides(err: &Error) -> bool {
    matches!(
        err.raw_os_error(),
        Some(libc::EACCES | libc::EPERM | libc::ENOENT | libc::ESRCH)
    )
}

/// The text at `at` in `memory` (a program's `/proc/<pid>/mem`), up to
/// its NUL, or its first `most` bytes when it goes on.
pub fn read_from(memory: &File, at: u64, most: usize) -> Option<Vec<u8>> {
    let mut text = Vec::new();
    let mut chunk = [0u8; 256];
    while text.len() < most {
        let want = chunk.len().min(most - text.len());
        let n = memory
            .read_at(&mut chunk[..want], at + text.len() as u64)
            .ok()?; // no memory there
        if n == 0 {
            return None;
        }
        if let Some(end) = chunk[..n].iter().position(|&b| b == 0) {
            text.extend_from_slice(&chunk[..end]);
            return Some(text);
        }
        text.extend_from_slice(&chunk[..n]);
    }
    Some(text)
}

/// `path` as this process's own call would start it: for tests.
#[cfg(test)]
pub fn starts(path: &Path) -> Result<Vec<Found>> {
    Caller(std::process::id()).starts(libc::AT_FDCWD, path.as_os_str().as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;
    use link_test_kit::temp::TempDir;

    fn files(path: &Path) -> Vec<PathBuf> {
        let chain = starts(path).unwrap();
        chain.into_iter().map(|found| found.started.file).collect()
    }

    #[test]
    fn a_scripts_interpreters_run_too() {
        let dir = TempDir::new("caller-chain");
        let sh =
            link_files::find_program("sh", &std::ffi::OsString::from("/usr/bin:/bin")).unwrap();
        let script = dir.join("run.sh");
        std::fs::write(&script, format!("#!{} -e\necho hi\n", sh.display())).unwrap();
        let inner = dir.join("inner");
        std::fs::write(&inner, format!("#! {}\n", script.display())).unwrap();
        let real = |path: &Path| path.canonicalize().unwrap();
        assert_eq!(files(&inner), [real(&inner), real(&script), real(&sh)]);
        assert_eq!(files(&sh), [real(&sh)]);
        // One that's its own interpreter: no end to follow.
        let own = dir.join("own");
        std::fs::write(&own, format!("#!{}\n", own.display())).unwrap();
        assert_eq!(starts(&own).unwrap_err().raw_os_error(), Some(libc::ELOOP));
    }

    #[test]
    fn a_path_leads_where_the_kernel_takes_it() {
        use std::os::unix::fs::symlink;
        let dir = TempDir::new("caller-paths");
        std::fs::create_dir_all(dir.join("real/sub")).unwrap();
        let tool = dir.join("real/tool");
        std::fs::write(&tool, "").unwrap();
        let real = [tool.canonicalize().unwrap()];
        // A link, then `..`: from where the link leads.
        symlink(dir.join("real/sub"), dir.join("link")).unwrap();
        assert_eq!(files(&dir.join("link/../tool")), real);
        symlink("real/./tool", dir.join("short")).unwrap();
        assert_eq!(files(&dir.join("short")), real);
        // By a descriptor, also through a link of one's own.
        let open = File::open(&tool).unwrap();
        symlink(
            format!("/proc/self/fd/{}", open.as_raw_fd()),
            dir.join("fd"),
        )
        .unwrap();
        assert_eq!(files(&dir.join("fd")), real);
        let error = |path: PathBuf| starts(&path).unwrap_err().raw_os_error();
        assert_eq!(error(dir.join("link/../nothing")), Some(libc::ENOENT));
        assert_eq!(error(tool.join("under")), Some(libc::ENOTDIR));
        assert_eq!(error(dir.join("real")), Some(libc::EACCES));
        symlink("round", dir.join("round")).unwrap();
        assert_eq!(error(dir.join("round")), Some(libc::ELOOP));
    }

    /// A failure of the watch's own is an error, never a caller let on.
    #[test]
    fn only_a_caller_that_hides_or_is_gone_is_unknown() {
        assert!(read_path(u32::MAX, 0).is_none());
        let nowhere = read_path(std::process::id(), 0).unwrap();
        assert_eq!(nowhere.unwrap_err().raw_os_error(), Some(libc::EFAULT));
        for own in [libc::EMFILE, libc::ENFILE, libc::ENOMEM] {
            assert!(!hides(&Error::from_raw_os_error(own)), "{own}");
        }
    }

    #[test]
    fn a_fifo_in_a_files_place_holds_nothing_up() {
        let dir = TempDir::new("caller-fifo");
        let fifo = dir.join("fifo");
        let path = std::ffi::CString::new(fifo.display().to_string()).unwrap();
        // SAFETY: a NUL-terminated path.
        assert_eq!(unsafe { libc::mkfifo(path.as_ptr(), 0o600) }, 0);
        // Answered with no writer ever there.
        assert_eq!(
            starts(&fifo).unwrap_err().raw_os_error(),
            Some(libc::EACCES)
        );
    }
}
