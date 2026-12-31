//! The folders a sandboxed stage's inputs are copied to, and the
//! specifications that open them, and a run's own copy of its environment's
//! files: removed with their stage or run, when this is stopped, and at a
//! later run when one was killed.

use super::*;

/// The folders this made and hasn't removed.
static MADE: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

fn made() -> std::sync::MutexGuard<'static, Vec<PathBuf>> {
    MADE.lock().unwrap_or_else(|e| e.into_inner())
}

/// Where they are: in Link's data, since no specification opens a shared
/// `/tmp`.
fn root() -> PathBuf {
    link_files::layout::Hidden::EnvLogs
        .path()
        .with_file_name("inputs")
}

/// The specification of the stage whose inputs are in `folder`: in Link's
/// settings, which no sandbox writes.
fn spec_of(folder: &Path) -> PathBuf {
    let name = folder.file_name().unwrap_or_default().to_string_lossy();
    processes::runs_dir().join(format!("inputs-{name}.toml"))
}

/// A new folder for a stage's inputs, its lock, which says it's in use
/// while it's held, and where its specification goes. What a run that was
/// killed left is removed first.
pub(super) fn new() -> anyhow::Result<(std::fs::File, PathBuf, PathBuf)> {
    let root = root();
    link_files::create_private_dir(&root).within("making a folder for the stage's inputs")?;
    link_files::create_private_dir(&processes::runs_dir())?;
    // Held while one is made, so none is taken for a killed run's before
    // its own lock is.
    let _all = held::hold(&root).within(format!("locking {}", root.display()))?;
    held::sweep(&root, Duration::ZERO, |_| true, removed);
    let folder = root.join(random_hex(8)?);
    link_files::create_private_dir(&folder).within("making a folder for the stage's inputs")?;
    let held = held::hold(&folder).within(format!("locking {}", folder.display()))?;
    let spec = spec_of(&folder);
    made().push(folder.clone());
    Ok((held, folder, spec))
}

/// A run's own copy of its environment's files ([`run_dir`]), locked while
/// it's in use and removed once it isn't.
pub(super) struct Own {
    pub(super) folder: PathBuf,
    _held: std::fs::File,
}

impl Drop for Own {
    fn drop(&mut self) {
        remove(&self.folder);
    }
}

/// How long a copy no run has in use is left: made before its run starts,
/// it may be waiting for that.
const UNUSED: Duration = Duration::from_secs(24 * 60 * 60);

/// The run `id`'s copy, in use from now on. One left by a run that was
/// killed is removed first.
pub(super) fn own(id: &str) -> anyhow::Result<Own> {
    check_run(id)?;
    let folder = run_dir(id);
    let what = || format!("opening the run's files, {}", folder.display());
    std::fs::read_dir(&folder).within(what())?;
    let held = held::hold(&folder).within(what())?;
    made().push(folder.clone());
    let own = Own {
        folder,
        _held: held,
    };
    let all = own.folder.parent().within("the runs' folder")?;
    held::sweep(all, UNUSED, |left| left != own.folder, removed);
    Ok(own)
}

/// `folder`, and its specification, removed.
pub(super) fn remove(folder: &Path) {
    made().retain(|made| made != folder);
    removed(folder);
}

/// Every one this made, removed.
pub(super) fn remove_all() {
    for folder in std::mem::take(&mut *made()) {
        removed(&folder);
    }
}

fn removed(folder: &Path) {
    let spec = spec_of(folder);
    link_format::aside_unless_missing(&spec, std::fs::remove_file(&spec));
    held::remove(folder);
}
