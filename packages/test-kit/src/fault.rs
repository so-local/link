//! Deterministic faults in owned fixtures. Cases assert recovery separately.

use std::io;
use std::path::{Component, Path, PathBuf};

use crate::TempDir;

/// Which side of an operation loses its answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Moment {
    /// Refuse the operation before it changes anything.
    Before,
    /// Complete the operation, then lose its successful reply.
    After,
}

/// One boundary failure, followed by ordinary operation on subsequent calls.
/// The caller selects the boundary in its own protocol, without a clock or RNG.
#[derive(Debug)]
pub struct Once {
    moment: Moment,
    injected: bool,
}

impl Once {
    pub fn new(moment: Moment) -> Self {
        Self {
            moment,
            injected: false,
        }
    }

    /// An after fault consumes the first successful result. An operation that
    /// fails itself leaves that fault armed, rather than claiming an injection.
    pub fn run<T, E>(
        &mut self,
        operation: impl FnOnce() -> Result<T, E>,
        failure: impl FnOnce() -> E,
    ) -> Result<T, E> {
        if self.injected {
            return operation();
        }
        if self.moment == Moment::After {
            operation()?;
        }
        self.injected = true;
        Err(failure())
    }

    pub fn injected(&self) -> bool {
        self.injected
    }

    /// A case must prove it reached its fault, as well as its recovery oracle.
    pub fn assert_injected(&self) {
        assert!(
            self.injected,
            "the {:?} fault was never injected",
            self.moment
        );
    }
}

/// File damage inside a temporary folder owned by this test.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileFault {
    Remove,
    Truncate { bytes: u64 },
}

/// Observed file damage, without retaining the file's potentially secret bytes.
#[derive(Debug, PartialEq, Eq)]
pub struct FileEffect {
    pub path: PathBuf,
    pub before: u64,
    /// None means the file is absent.
    pub after: Option<u64>,
}

impl FileFault {
    /// Damage one existing regular file. Absolute paths, traversal, symlinks,
    /// multiply linked files and truncation that removes no bytes are refused.
    /// Fixtures must not concurrently replace ancestors during the injection.
    /// There is no automatic restore that could mask the product's recovery.
    pub fn apply(self, root: &TempDir, relative: impl AsRef<Path>) -> io::Result<FileEffect> {
        let relative = relative.as_ref();
        let invalid = || {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                "fault needs an owned regular file",
            )
        };
        if relative.as_os_str().is_empty()
            || relative
                .components()
                .any(|part| !matches!(part, Component::Normal(_)))
        {
            return Err(invalid());
        }
        let mut path = root.path().to_path_buf();
        for component in relative.components() {
            path.push(component.as_os_str());
            if std::fs::symlink_metadata(&path)?.file_type().is_symlink() {
                return Err(invalid());
            }
        }
        let metadata = std::fs::symlink_metadata(&path)?;
        if !metadata.is_file() {
            return Err(invalid());
        }
        #[cfg(unix)]
        if std::os::unix::fs::MetadataExt::nlink(&metadata) != 1 {
            return Err(invalid());
        }
        let before = metadata.len();
        let after = match self {
            Self::Remove => {
                std::fs::remove_file(&path)?;
                match std::fs::symlink_metadata(&path) {
                    Err(error) if error.kind() == io::ErrorKind::NotFound => None,
                    Err(error) => return Err(error),
                    Ok(_) => return Err(io::Error::other("removed fault file still exists")),
                }
            }
            Self::Truncate { bytes } => {
                if bytes >= before {
                    return Err(invalid());
                }
                let file = std::fs::OpenOptions::new().write(true).open(&path)?;
                file.set_len(bytes)?;
                file.sync_all()?;
                let actual = file.metadata()?.len();
                if actual != bytes {
                    return Err(io::Error::other(
                        "fault file did not reach its truncated size",
                    ));
                }
                Some(actual)
            }
        };
        Ok(FileEffect {
            path,
            before,
            after,
        })
    }
}

/// Two names in one folder's reach that keep changing places, each time in
/// one step, from [`Swapping::start`] until it's dropped: a file or a folder
/// and the link another program puts where it was. A test does its work again
/// and again meanwhile, so the swap falls between any two of its steps.
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub struct Swapping {
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
    thread: Option<std::thread::JoinHandle<io::Result<()>>>,
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
impl Swapping {
    /// Swaps what's at `one` and at `other`, both there.
    pub fn start(one: &Path, other: &Path) -> Self {
        let (one, other) = (path_of(one), path_of(other));
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let stopping = stop.clone();
        let thread = std::thread::spawn(move || {
            // Twice a turn, so each ends at the name it began at.
            while !stopping.load(std::sync::atomic::Ordering::Relaxed) {
                exchange(&one, &other)?;
                std::thread::yield_now();
                exchange(&one, &other)?;
                std::thread::yield_now();
            }
            Ok(())
        });
        Self {
            stop,
            thread: Some(thread),
        }
    }
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
impl Drop for Swapping {
    fn drop(&mut self) {
        self.stop.store(true, std::sync::atomic::Ordering::Relaxed);
        let ended = self.thread.take().map(std::thread::JoinHandle::join);
        // A swap that failed tested nothing.
        if !std::thread::panicking() {
            ended
                .expect("joined once")
                .expect("the swapping thread ends")
                .expect("both names stay there");
        }
    }
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn path_of(path: &Path) -> std::ffi::CString {
    use std::os::unix::ffi::OsStrExt;
    std::ffi::CString::new(path.as_os_str().as_bytes()).expect("a path holds no NUL")
}

#[cfg(target_os = "linux")]
fn exchange(one: &std::ffi::CStr, other: &std::ffi::CStr) -> io::Result<()> {
    let here = libc::AT_FDCWD;
    // SAFETY: two C strings, which outlive the call.
    let done = unsafe {
        libc::syscall(
            libc::SYS_renameat2,
            here,
            one.as_ptr(),
            here,
            other.as_ptr(),
            libc::RENAME_EXCHANGE,
        )
    };
    match done {
        0 => Ok(()),
        _ => Err(io::Error::last_os_error()),
    }
}

#[cfg(target_os = "macos")]
fn exchange(one: &std::ffi::CStr, other: &std::ffi::CStr) -> io::Result<()> {
    // SAFETY: two C strings, which outlive the call.
    match unsafe { libc::renamex_np(one.as_ptr(), other.as_ptr(), libc::RENAME_SWAP) } {
        0 => Ok(()),
        _ => Err(io::Error::last_os_error()),
    }
}

#[cfg(test)]
mod tests;
