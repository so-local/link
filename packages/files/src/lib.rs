//! Files Link keeps on this machine: its folder, and reading and writing
//! them so no other user can swap, read or change what's in them.

pub mod fs;
pub mod layout;
pub mod maintenance;
pub mod moving;
pub mod nofollow;
pub mod reading;
pub mod refusal;
pub use refusal::{Refused, refused};
#[cfg(unix)]
pub mod run_folders;
pub mod saved;
pub mod schema;
pub mod settings;
pub mod state;
mod system_dirs;
#[cfg(unix)]
pub mod tighten;
pub mod upgrade;

use std::path::PathBuf;

/// 32 random hex characters, for tokens and secrets Link makes (a
/// harness's local API key, a pairing code, a proxy's tag).
pub fn random_token() -> std::io::Result<String> {
    use std::io::Read;
    let mut bytes = [0u8; 16];
    std::fs::File::open("/dev/urandom")?.read_exact(&mut bytes)?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

/// The user's home folder. Without an absolute `HOME` this is `.`: code
/// that deletes or trusts what's there uses [`try_home_dir`] instead.
pub fn home_dir() -> PathBuf {
    try_home_dir().unwrap_or_else(|_| PathBuf::from("."))
}

/// `HOME`, through no links, or an error when it is unset, empty or
/// relative. A home that is a link (`/tmp/me` to elsewhere) isn't there
/// inside a sandbox, which binds where it leads and has a `/tmp` of its
/// own, so every path under it is the one it leads to.
pub fn try_home_dir() -> anyhow::Result<PathBuf> {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .filter(|home| home.is_absolute())
        .map(|home| home.canonicalize().unwrap_or(home))
        .ok_or_else(|| anyhow::anyhow!("HOME is not set to an absolute path"))
}

/// `~/.lnk`: this machine's folder. With no absolute `HOME`, this is a
/// relative `./.lnk`: code that deletes or trusts the folder uses
/// [`try_installation_dir`] instead.
pub fn installation_dir() -> PathBuf {
    try_installation_dir().unwrap_or_else(|_| PathBuf::from(&layout::LAYOUT.roots.hidden))
}

/// [`installation_dir`], or an error when it can't be an absolute path (no
/// `HOME`). [`INSTALLATION_DIR_VAR`], when absolute, puts it elsewhere for one
/// process and what it runs: a sandbox's session whose own settings
/// can't be in a folder it writes.
pub fn try_installation_dir() -> anyhow::Result<PathBuf> {
    match std::env::var_os(INSTALLATION_DIR_VAR)
        .map(PathBuf::from)
        .filter(|dir| dir.is_absolute())
    {
        Some(dir) => Ok(dir),
        None => Ok(try_home_dir()?.join(&layout::LAYOUT.roots.hidden)),
    }
}

/// The human-facing folder, found through the machine's bootstrap locator.
pub fn try_link_dir() -> anyhow::Result<PathBuf> {
    layout::link_in(&try_home_dir()?, &try_installation_dir()?)
}

/// The variable that puts the installation folder elsewhere ([`try_installation_dir`]).
pub const INSTALLATION_DIR_VAR: &str = "LNK_INSTALLATION_DIR";

/// Creates the folder `path` readable only by this user (0700 on Unix),
/// with any missing private parents (also 0700). Shared system roots
/// retain their catalogue mode and cannot themselves be made private.
/// If it already exists with
/// permissions for others, they are taken away. A folder, or a link to
/// one, that another user owns is refused: in a shared folder such as
/// `/tmp` they could have made it first, to swap what's put in it.
pub fn create_private_dir(path: &std::path::Path) -> std::io::Result<()> {
    if system_dirs::shared(path) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "a private system directory belongs below its shared root",
        ));
    }
    create_dirs_private(path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        // Checked, and its permissions set, on one handle: a folder
        // swapped in after the check is never the one changed.
        let dir = nofollow::Dir::open(path)?;
        let meta = dir.metadata()?;
        check_own(path, &meta)?;
        if meta.permissions().mode() & 0o077 != 0 {
            dir.set_mode(0o700)?;
        }
    }
    Ok(())
}

/// Refuses folder `path` unless it's this user's, itself and not through
/// a link to another's.
#[cfg(unix)]
pub fn check_own_dir(path: &std::path::Path) -> std::io::Result<()> {
    check_own(path, &std::fs::metadata(path)?)
}

/// Refuses `path`, what it reaches read as `meta`, unless both it and
/// what it reaches are this user's.
#[cfg(unix)]
fn check_own(path: &std::path::Path, meta: &std::fs::Metadata) -> std::io::Result<()> {
    use std::os::unix::fs::MetadataExt;
    // SAFETY: geteuid can't fail.
    let me = unsafe { libc::geteuid() };
    let link = std::fs::symlink_metadata(path)?;
    if link.uid() != me || meta.uid() != me {
        return Err(std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            format!("{} belongs to another user; not using it", path.display()),
        ));
    }
    Ok(())
}

/// Holds the lock file `path` until the returned file is dropped: the
/// next to ask waits. Its folder is made private ([`create_private_dir`],
/// another user's refused), and the file is opened in place, never
/// replaced and never through a link, readable by this user alone (0600),
/// so every holder locks the same file. Anything but a file there, a pipe
/// among them, is refused, never waited on.
pub fn lock_file(path: &std::path::Path) -> anyhow::Result<std::fs::File> {
    use anyhow::Context;
    let file = open_lock(path)?;
    fs::lock(&file).with_context(|| format!("locking {}", path.display()))?;
    Ok(file)
}

/// [`lock_file`]'s file, opened and not yet locked.
fn open_lock(path: &std::path::Path) -> anyhow::Result<std::fs::File> {
    use anyhow::Context;
    let folder = match path.parent().filter(|dir| !dir.as_os_str().is_empty()) {
        Some(dir) => {
            create_private_dir(dir).with_context(|| format!("making {}", dir.display()))?;
            dir
        }
        None => std::path::Path::new("."),
    };
    let folder = nofollow::Dir::open_passing(folder)
        .with_context(|| format!("opening {}", folder.display()))?;
    lock_in(&folder, path)
}

/// The lock file at `path`, opened in `folder`, a handle on its folder,
/// and not yet locked.
fn lock_in(folder: &nofollow::Dir, path: &std::path::Path) -> anyhow::Result<std::fs::File> {
    use anyhow::Context;
    let name = path
        .file_name()
        .with_context(|| format!("{} names no file", path.display()))?;
    folder
        .open_file(name, libc::O_WRONLY | libc::O_CREAT, 0o600)
        .with_context(|| format!("opening {}", path.display()))
}

/// Holds the lock of the file `file` until the returned file is dropped:
/// the next to ask for it waits. The lock is [`lock_path`]'s.
pub fn lock_of(file: &std::path::Path) -> anyhow::Result<std::fs::File> {
    lock_file(&lock_path(file)?)
}

/// [`lock_of`], but none, without waiting, while another holds it.
pub fn try_lock_of(file: &std::path::Path) -> anyhow::Result<Option<std::fs::File>> {
    use anyhow::Context;
    let path = lock_path(file)?;
    let lock = open_lock(&path)?;
    let held = fs::try_lock(&lock).with_context(|| format!("locking {}", path.display()))?;
    Ok(held.then_some(lock))
}

/// The lock of the file `file` shared until the returned file is dropped:
/// with any other that shares it, and waiting for one that holds it alone
/// ([`fs::try_lock`] on the returned file).
pub fn share_lock_of(file: &std::path::Path) -> anyhow::Result<std::fs::File> {
    use anyhow::Context;
    let path = lock_path(file)?;
    let lock = open_lock(&path)?;
    lock.lock_shared()
        .with_context(|| format!("sharing the lock {}", path.display()))?;
    Ok(lock)
}

/// [`try_lock_of`], shared: held beside any other that shares it, and with
/// none that holds it alone.
pub fn try_share_lock_of(file: &std::path::Path) -> anyhow::Result<Option<std::fs::File>> {
    let held = open_lock(&lock_path(file)?)?;
    match held.try_lock_shared() {
        Ok(()) => Ok(Some(held)),
        Err(std::fs::TryLockError::WouldBlock) => Ok(None),
        Err(std::fs::TryLockError::Error(err)) => Err(err.into()),
    }
}

/// [`lock_of`], saying `say` first when another holds it, so this waits.
pub fn lock_of_saying(
    file: &std::path::Path,
    say: impl FnOnce() + Send,
) -> anyhow::Result<std::fs::File> {
    use anyhow::Context;
    let path = lock_path(file)?;
    let lock = open_lock(&path)?;
    lock_saying(&lock, std::time::Duration::ZERO, say)
        .with_context(|| format!("locking {}", path.display()))?;
    Ok(lock)
}

/// Holds the lock of folder `folder`, which a sandbox may write, until the
/// returned file is dropped: the next to ask for it waits. It's in the
/// runtime folder's `locks`, which no sandbox reaches, so what runs in one
/// can't hold it: never on the folder itself, or beside it. A wait longer
/// than `unsaid` is said once, by `say`.
pub fn lock_of_folder(
    folder: &std::path::Path,
    unsaid: std::time::Duration,
    say: impl FnOnce() + Send,
) -> anyhow::Result<std::fs::File> {
    use anyhow::Context;
    // Its own links resolved too, so every spelling of it finds one lock.
    let real =
        std::fs::canonicalize(folder).with_context(|| format!("finding {}", folder.display()))?;
    let path = in_runtime(&layout::Root::Runtime.try_path()?, &real);
    let file = open_lock(&path)?;
    lock_saying(&file, unsaid, say).with_context(|| format!("locking {}", path.display()))?;
    Ok(file)
}

/// [`fs::lock`] of `file`, a wait longer than `unsaid` said by `say`.
fn lock_saying(
    file: &std::fs::File,
    unsaid: std::time::Duration,
    say: impl FnOnce() + Send,
) -> std::io::Result<()> {
    use std::sync::mpsc::{RecvTimeoutError, channel};
    if fs::try_lock(file)? {
        return Ok(());
    }
    std::thread::scope(|scope| {
        let (waiting, over) = channel::<()>();
        scope.spawn(move || {
            if over.recv_timeout(unsaid) == Err(RecvTimeoutError::Timeout) {
                say();
            }
        });
        let locked = fs::lock(file);
        drop(waiting);
        locked
    })
}

/// Where the lock of the file `file` is. A file in a safe ([`in_a_safe`])
/// is control, and a lock steers nothing, so none is kept in a safe: its
/// lock is in the runtime folder's `locks`, named by the digest of the
/// file's real path and then its name, so every spelling of it finds one
/// lock. Any other file is data, which a sandbox may be granted, and no
/// sandbox reaches the runtime folder: its lock is `<its name>.lock`
/// beside it, where its writer already writes. Asking makes nothing: a
/// folder not made yet is named as it's spelled, made absolute.
pub fn lock_path(file: &std::path::Path) -> anyhow::Result<PathBuf> {
    let real = real_path(file)?;
    match in_a_safe(&real) {
        true => Ok(in_runtime(&layout::Root::Runtime.try_path()?, &real)),
        false => Ok(beside(&real)),
    }
}

/// [`lock_path`] in the runtime folder `runtime`: a test's, to hold the
/// lock its child, given that runtime folder, asks for.
pub fn lock_path_in(runtime: &std::path::Path, file: &std::path::Path) -> anyhow::Result<PathBuf> {
    let real = real_path(file)?;
    match in_a_safe(&real) {
        true => Ok(in_runtime(runtime, &real)),
        false => Ok(beside(&real)),
    }
}

/// Whether the file at the real path `real` is in a safe, by its path
/// alone, so a test and the child it gives another home agree. The
/// outermost `.lnk` in it decides: in its `safe` is control, and in its
/// `data` is data, a safe of an installation kept there (a harness's own
/// home) among it, since a run may be granted it. With no `.lnk`, a
/// `Safe` directly in a `Link`, or the Link folder's `Safe` where the map
/// puts it elsewhere, is control. A system safe
/// ([`layout::system_safes`]) always is.
pub fn in_a_safe(real: &std::path::Path) -> bool {
    let (roots, b) = (&layout::LAYOUT.roots, &layout::LAYOUT.boundaries);
    if layout::system_safes()
        .iter()
        .any(|safe| real.starts_with(safe))
    {
        return true;
    }
    let names: Vec<&std::ffi::OsStr> = real
        .components()
        .filter_map(|part| match part {
            std::path::Component::Normal(name) => Some(name),
            _ => None,
        })
        .collect();
    if let Some(at) = names.iter().position(|name| *name == roots.hidden.as_str()) {
        return names
            .get(at + 1)
            .is_some_and(|next| *next == b.hidden_safe.as_str());
    }
    names
        .windows(2)
        .any(|pair| pair[0] == roots.home.as_str() && pair[1] == b.home_safe.as_str())
        || try_link_dir().is_ok_and(|link| real.starts_with(link.join(&b.home_safe)))
}

/// The real path of the file `file`: its folder's, links resolved, and
/// its name; a folder not made yet as it's spelled, made absolute.
fn real_path(file: &std::path::Path) -> anyhow::Result<PathBuf> {
    use anyhow::Context;
    let name = file
        .file_name()
        .with_context(|| format!("{} names no file", file.display()))?;
    let folder = file
        .parent()
        .filter(|dir| !dir.as_os_str().is_empty())
        .unwrap_or(std::path::Path::new("."));
    let real = match std::fs::canonicalize(folder) {
        Ok(real) => real,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => std::path::absolute(folder)?,
        Err(err) => return Err(err).with_context(|| format!("finding {}", folder.display())),
    };
    Ok(real.join(name))
}

/// A control file's lock, in the runtime folder `runtime`.
fn in_runtime(runtime: &std::path::Path, real: &std::path::Path) -> PathBuf {
    let digest = link_digest::sha256(real.as_os_str().as_encoded_bytes());
    let mut lock = std::ffi::OsString::from(format!("{}-", &digest[..layout::LAYOUT.locks.digest]));
    lock.push(real.file_name().unwrap_or_default());
    lock.push(".lock");
    layout::Runtime::Locks.at(runtime).join(lock)
}

/// A data file's lock, beside it.
fn beside(real: &std::path::Path) -> PathBuf {
    let mut name = real.file_name().unwrap_or_default().to_os_string();
    name.push(".lock");
    real.with_file_name(name)
}

/// A new folder in the system's temporary folder, `lnk-<name>-` and a
/// random suffix, that only this user can use (0700), made here and now
/// (as `mkdtemp`): never one another user made first.
pub fn private_temp_dir(name: &str) -> std::io::Result<PathBuf> {
    loop {
        let dir = std::env::temp_dir().join(format!("lnk-{name}-{}", random_token()?));
        let mut builder = std::fs::DirBuilder::new();
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
        match builder.create(&dir) {
            Ok(()) => return Ok(dir),
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(err) => return Err(err),
        }
    }
}

/// `create_dir_all`, where the folders it creates are 0700 on Unix.
fn create_dirs_private(path: &std::path::Path) -> std::io::Result<()> {
    system_dirs::prepare(path)?;
    #[cfg(unix)]
    layout::guard_runtime(path)?;
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(path)
}

/// Writes `contents` to `path` readable only by this user (it may hold a
/// secret), atomically, creating the folder (0700) if it is missing. An
/// existing installation folder ([`installation_dir`], `~/.lnk`) is made private too.
/// Two writes at once each leave the file whole, the last one's; a
/// caller that reads, changes and writes it back holds a lock of its own.
/// Success follows syncing the staged file, renaming and syncing its parent.
pub fn write_private(path: &std::path::Path, contents: &[u8]) -> std::io::Result<()> {
    if let Some(dir) = path.parent().filter(|dir| !dir.as_os_str().is_empty()) {
        if let Ok(hidden) = try_installation_dir()
            && dir.starts_with(&hidden)
        {
            create_private_dir(&hidden)?;
        }
        create_dirs_private(dir)?;
    }
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| std::path::Path::new("."));
    let name = path
        .file_name()
        .ok_or_else(|| std::io::Error::from(std::io::ErrorKind::InvalidInput))?;
    nofollow::Dir::open(parent)?.write_whole(name, contents, 0o600)
}

/// Writes `contents` to `path` as a program (mode 755), never open for
/// writing in this process. A program this process wrote itself could
/// fail to run ("Text file busy", ETXTBSY) while any child forked by
/// another thread in the meantime still held the write open, before its
/// own exec closed it; so a short-lived `install` writes it, from a copy
/// this process wrote and never runs.
pub fn write_program(path: &std::path::Path, contents: impl AsRef<[u8]>) -> std::io::Result<()> {
    let staged = path.with_file_name(layout::temporary_name());
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let written = std::io::Write::write_all(&mut options.open(&staged)?, contents.as_ref());
    if written.is_err() {
        return cleaned_up(written, std::fs::remove_file(&staged), &staged);
    }
    let installed = copy_program(&staged, path);
    cleaned_up(installed, std::fs::remove_file(&staged), &staged)
}

/// How a step that wrote the staged file `staged` went, with its removal
/// after: a failed removal is said, beside the step's own failure or as
/// the failure of a step that went well, since the copy left behind sits
/// beside the program. Nothing to remove is no failure.
fn cleaned_up(
    done: std::io::Result<()>,
    removed: std::io::Result<()>,
    staged: &std::path::Path,
) -> std::io::Result<()> {
    let also = match removed {
        Err(also) if also.kind() != std::io::ErrorKind::NotFound => also,
        _ => return done,
    };
    Err(match done {
        Err(err) => std::io::Error::new(
            err.kind(),
            format!(
                "{err}; and removing its staged file {} failed: {also}",
                staged.display()
            ),
        ),
        Ok(()) => std::io::Error::new(
            also.kind(),
            format!(
                "the program is in place, but removing its staged file {} failed: {also}",
                staged.display()
            ),
        ),
    })
}

/// Copies the program `from` to `to` (mode 755), never open for writing in
/// this process ([`write_program`]).
pub fn copy_program(from: &std::path::Path, to: &std::path::Path) -> std::io::Result<()> {
    let status = link_secretive::process::command("install")
        .args(["-m", "755"])
        .arg(from)
        .arg(to)
        .status()?;
    if !status.success() {
        return Err(std::io::Error::other(format!(
            "install {} {}: {status}",
            from.display(),
            to.display()
        )));
    }
    Ok(())
}

#[cfg(test)]
mod lock_tests {
    use super::*;

    /// One lock file, held by one at a time, never through a link.
    #[test]
    fn a_long_wait_for_a_lock_is_said() {
        let root = link_test_kit::TempDir::new("lock-saying");
        let path = root.join("x.lock");
        let held = super::lock_file(&path).unwrap();
        let (say, said) = std::sync::mpsc::channel();
        std::thread::scope(|scope| {
            scope.spawn(|| {
                let file = super::open_lock(&path).unwrap();
                super::lock_saying(&file, std::time::Duration::ZERO, move || {
                    say.send(()).unwrap()
                })
                .unwrap();
            });
            // Said while it waits: it's held until then.
            said.recv().unwrap();
            drop(held);
        });
        // One that needn't wait says nothing.
        let file = super::open_lock(&path).unwrap();
        super::lock_saying(&file, std::time::Duration::ZERO, || panic!("no wait")).unwrap();
    }

    #[test]
    fn a_lock_file_is_held_by_one_and_never_followed() {
        let dir = private_temp_dir("lock").unwrap();
        let path = dir.join("a").join("x.lock");
        let held = lock_file(&path).unwrap();
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert_eq!(
            std::fs::metadata(path.parent().unwrap())
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o700
        );
        // Another waits while it's held.
        let (tx, rx) = std::sync::mpsc::channel();
        let other = path.clone();
        let waiter = std::thread::spawn(move || {
            let _l = lock_file(&other).unwrap();
            tx.send(()).unwrap();
        });
        assert!(
            rx.recv_timeout(std::time::Duration::from_millis(200))
                .is_err()
        );
        drop(held);
        rx.recv_timeout(std::time::Duration::from_secs(10)).unwrap();
        waiter.join().unwrap();
        // A link in its place is refused.
        let link = dir.join("a").join("y.lock");
        std::os::unix::fs::symlink(dir.join("elsewhere"), &link).unwrap();
        assert!(lock_file(&link).is_err());
        assert!(!dir.join("elsewhere").exists());
        // So is a pipe, at once, whether or not another reads it.
        let pipe = dir.join("a").join("z.lock");
        let at = std::ffi::CString::new(pipe.as_os_str().as_encoded_bytes()).unwrap();
        // SAFETY: a NUL-terminated path.
        assert_eq!(unsafe { libc::mkfifo(at.as_ptr(), 0o600) }, 0);
        assert!(lock_file(&pipe).is_err());
        let _reader = nofollow::Dir::open(&dir.join("a"))
            .unwrap()
            .open_entry("z.lock".as_ref())
            .unwrap();
        assert!(lock_file(&pipe).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// A control file's lock is in the runtime folder, named by the file,
    /// never beside it, and two spellings of one file share it; a data
    /// file's is beside it, where a sandbox writing it reaches.
    #[test]
    fn a_control_files_lock_is_in_the_runtime_folder_and_a_data_files_beside_it() {
        let dir = private_temp_dir("lock-of").unwrap();
        let runtime = dir.join("runtime");
        let safe = dir.join(".lnk").join("safe").join("a");
        std::fs::create_dir_all(&safe).unwrap();
        let file = safe.join("kept.toml");
        let lock = lock_path_in(&runtime, &file).unwrap();
        assert!(
            lock.starts_with(layout::Runtime::Locks.at(&runtime)),
            "{}",
            lock.display()
        );
        assert!(lock.to_string_lossy().ends_with("-kept.toml.lock"));
        assert_eq!(
            lock_path_in(&runtime, &safe.join("../a/kept.toml")).unwrap(),
            lock
        );
        assert_ne!(
            lock_path_in(&runtime, &safe.join("other.toml")).unwrap(),
            lock
        );
        let home_safe = dir.join("Link").join("Safe").join("kept.toml");
        assert!(
            lock_path_in(&runtime, &home_safe)
                .unwrap()
                .starts_with(&runtime)
        );

        let data = dir.join("Link").join("Agents").join("main");
        std::fs::create_dir_all(&data).unwrap();
        let chat = data.join("chat.jsonl");
        assert_eq!(
            lock_path_in(&runtime, &chat).unwrap(),
            data.join("chat.jsonl.lock")
        );
        assert_eq!(lock_path(&chat).unwrap(), data.join("chat.jsonl.lock"));
        drop(lock_of(&chat).unwrap());
        assert!(data.join("chat.jsonl.lock").is_file());
        assert!(!runtime.exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

pub mod pattern;
pub mod relative;
pub use relative::Relative;

pub mod bubblewrap;
pub use bubblewrap::bubblewrap;

/// Program `name` on `path`, a PATH value: the first that is a file, in
/// its absolute folders only.
pub fn find_program(name: &str, path: &std::ffi::OsStr) -> Option<PathBuf> {
    path_dirs(path)
        .into_iter()
        .map(|dir| dir.join(name))
        .find(|p| p.is_file())
}

/// The other files named `name` on `path`, a PATH value, that only root can
/// change, each as it really is: what the first ([`find_program`]) may be a
/// script in front of, by the same name (a `/usr/local/bin/curl` that sets
/// `/usr/bin/curl` up). One that anyone else could put there is left out.
pub fn programs_behind(name: &str, path: &std::ffi::OsStr) -> Vec<PathBuf> {
    let named = path_dirs(path).into_iter().map(|dir| dir.join(name));
    let mut named = named.filter(|file| file.is_file());
    let first = named.next().and_then(|file| file.canonicalize().ok()); // gone since
    let mut behind = Vec::new();
    for file in named {
        // Gone since, or closed: it can't be run either.
        let Ok(real) = file.canonicalize() else {
            continue;
        };
        let known = Some(&real) == first.as_ref() || behind.contains(&real);
        if !known && roots_alone(&file) && roots_alone(&real) {
            behind.push(real);
        }
    }
    behind
}

/// Whether only root can change `file`, a link itself, or put another in its
/// place: false where that can't be told.
fn roots_alone(file: &std::path::Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    let roots = |at: &std::path::Path| {
        let is = at.symlink_metadata();
        // A link has no mode of its own.
        is.is_ok_and(|is| is.uid() == 0 && (is.is_symlink() || is.mode() & 0o022 == 0))
    };
    let folder = file.parent().and_then(|folder| folder.canonicalize().ok()); // gone since
    roots(file) && folder.is_some_and(|folder| folder.ancestors().all(roots))
}

/// The folders in a PATH value, without empty or relative entries: those
/// mean the current folder, where anyone could have put an `lnk-<module>`.
pub fn path_dirs(path: &std::ffi::OsStr) -> Vec<PathBuf> {
    std::env::split_paths(path)
        .filter(|dir| dir.is_absolute())
        .collect()
}

/// `path`, a PATH value, without its empty and relative entries, which
/// mean the current folder: `lnk` runs with this, so neither it nor a
/// module runs a `tar` or `id` from wherever the user happens to be.
pub fn absolute_path(path: &std::ffi::OsStr) -> std::ffi::OsString {
    std::env::join_paths(path_dirs(path)).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What a script first on `PATH` may run by its own name is only what root
    /// alone can change, and each file is named once.
    #[test]
    fn a_program_behind_another_is_roots_alone() {
        use std::os::unix::fs::PermissionsExt;
        let behind = |name: &str, path: &str| programs_behind(name, path.as_ref());
        let sh = std::path::Path::new("/bin/sh").canonicalize().unwrap();
        let temp = link_test_kit::TempDir::new("files-behind");
        let put = |folder: &str, mode: u32| {
            let folder = temp.join(folder);
            std::fs::create_dir_all(&folder).unwrap();
            link_test_kit::write_program(&folder.join("sh"), "#!/bin/sh\n").unwrap();
            std::fs::set_permissions(&folder, PermissionsExt::from_mode(mode)).unwrap();
            folder.display().to_string()
        };
        let (own, open) = (put("own", 0o755), put("open", 0o777));
        assert_eq!(behind("sh", "/bin"), [] as [PathBuf; 0]);
        assert_eq!(
            behind("sh", &format!("{own}:/bin:/usr/bin")),
            std::slice::from_ref(&sh)
        );
        assert_eq!(behind("sh", &format!("/bin:{open}")), [] as [PathBuf; 0]);
        // A user's own folder is one only where that user is root, and no
        // folder above is open to others.
        let path = temp.join("own/sh").canonicalize().unwrap();
        let mut expected = Vec::new();
        if roots_alone(&path) {
            expected.push(path);
        }
        assert!(link_test_kit::gate::root() || expected.is_empty());
        assert_eq!(behind("sh", &format!("/bin:{own}")), expected);
    }

    /// A staged copy left beside a program is said, whether the install
    /// went well or failed, and nothing to remove is no failure.
    #[test]
    fn a_staged_copy_left_behind_is_said() {
        let staged = std::path::Path::new("/bin/.lnk-staged");
        let denied = || Err(std::io::Error::from(std::io::ErrorKind::PermissionDenied));
        let gone = || Err(std::io::Error::from(std::io::ErrorKind::NotFound));
        let left = cleaned_up(Ok(()), denied(), staged).unwrap_err();
        assert!(
            left.to_string()
                .contains("removing its staged file /bin/.lnk-staged"),
            "{left}"
        );
        let both = cleaned_up(Err(std::io::Error::other("copy failed")), denied(), staged);
        let both = both.unwrap_err().to_string();
        assert!(both.starts_with("copy failed; and removing"), "{both}");
        assert!(cleaned_up(Ok(()), gone(), staged).is_ok());
        assert!(cleaned_up(Ok(()), Ok(()), staged).is_ok());
    }

    /// Two `lnk` commands saving one file at once (two concurrent commands
    /// pinning host keys): each write lands whole, and none fails.
    #[test]
    fn writes_of_one_file_at_once_all_land() {
        let dir = link_test_kit::TempDir::new("writes");
        let file = dir.join("known_hosts");
        std::thread::scope(|scope| {
            for writer in 0..8 {
                let file = &file;
                scope.spawn(move || {
                    for n in 0..50 {
                        let text = format!("writer {writer}, write {n}\n");
                        write_private(file, text.as_bytes()).unwrap();
                    }
                });
            }
        });
        let last = std::fs::read_to_string(&file).unwrap();
        assert!(
            last.starts_with("writer ") && last.ends_with('\n'),
            "{last:?}"
        );
        let left: Vec<_> = std::fs::read_dir(&dir).unwrap().flatten().collect();
        assert_eq!(left.len(), 1, "temporary files left: {left:?}");
    }

    /// A folder another user made first, in a shared folder such as
    /// `/tmp`, or a link they made to one: refused, never used.
    #[cfg(unix)]
    #[test]
    fn a_private_dir_another_user_owns_is_refused() {
        use std::os::unix::fs::PermissionsExt;
        let root = link_test_kit::TempDir::new("theirs");
        // SAFETY: geteuid can't fail.
        let theirs = match unsafe { libc::geteuid() } {
            // As root, a folder of nobody's; else one of root's.
            0 => {
                let dir = root.join("theirs");
                std::fs::create_dir(&dir).unwrap();
                std::os::unix::fs::chown(&dir, Some(65534), Some(65534)).unwrap();
                std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o777)).unwrap();
                dir
            }
            _ => PathBuf::from("/"),
        };
        let err = create_private_dir(&theirs).unwrap_err();
        assert_eq!(err.kind(), std::io::ErrorKind::PermissionDenied);
        let link = root.join("link");
        std::os::unix::fs::symlink(&theirs, &link).unwrap();
        assert!(create_private_dir(&link).is_err());
    }

    /// Each a new folder, 0700, never one already there.
    #[cfg(unix)]
    #[test]
    fn private_temp_dirs_are_new() {
        use std::os::unix::fs::PermissionsExt;
        let (a, b) = (
            private_temp_dir("t").unwrap(),
            private_temp_dir("t").unwrap(),
        );
        assert_ne!(a, b);
        for dir in [&a, &b] {
            let meta = std::fs::symlink_metadata(dir).unwrap();
            assert!(meta.is_dir());
            assert_eq!(meta.permissions().mode() & 0o777, 0o700);
            std::fs::remove_dir(dir).unwrap();
        }
    }

    #[cfg(unix)]
    #[test]
    fn private_dirs_are_0700() {
        use std::os::unix::fs::PermissionsExt;
        let mode = |p: &std::path::Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        let root = link_test_kit::TempDir::new("private");
        let dir = root.join("a/b");
        create_private_dir(&dir).unwrap();
        assert_eq!(mode(&dir), 0o700);
        assert_eq!(mode(&root.join("a")), 0o700);
        // An existing, looser one is tightened.
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
        create_private_dir(&dir).unwrap();
        assert_eq!(mode(&dir), 0o700);
        // write_private creates its missing folder private.
        write_private(&root.join("c/secret"), b"x").unwrap();
        assert_eq!(mode(&root.join("c")), 0o700);
        assert_eq!(mode(&root.join("c/secret")), 0o600);
    }

    /// A program written while other threads fork runs at once: never
    /// "Text file busy" from a child that inherited it open for writing.
    #[test]
    #[expect(clippy::disallowed_methods, reason = "moves onto the testing kit")]
    fn a_program_written_while_others_fork_runs_at_once() {
        use std::sync::atomic::{AtomicBool, Ordering};
        let dir = link_test_kit::TempDir::new("write-program");
        let stop = std::sync::Arc::new(AtomicBool::new(false));
        let forking: Vec<_> = (0..8)
            .map(|_| {
                let stop = stop.clone();
                std::thread::spawn(move || {
                    while !stop.load(Ordering::Relaxed) {
                        let _ = std::process::Command::new("true").status();
                    }
                })
            })
            .collect();
        let ran: Vec<std::io::Result<std::process::ExitStatus>> = (0..300)
            .map(|i| {
                let program = dir.join(format!("p{i}"));
                write_program(&program, "#!/bin/sh\nexit 0\n")?;
                std::process::Command::new(&program).status()
            })
            .collect();
        stop.store(true, Ordering::Relaxed);
        for thread in forking {
            thread.join().unwrap();
        }
        for (i, ran) in ran.into_iter().enumerate() {
            assert!(ran.as_ref().is_ok_and(|s| s.success()), "run {i}: {ran:?}");
        }
    }
}

#[cfg(test)]
link_test_kit::program!(system);
