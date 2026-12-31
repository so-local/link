//! Files of a harness's home, which the agent in it writes: read without
//! waiting (a pipe or a device is refused, never waited on), whole or not
//! at all, and never more than `home_files.toml` says. A command that runs
//! outside the agent's sandbox takes no link the agent made there either.

use std::ffi::OsStr;
use std::io::{Error, ErrorKind, Result};
use std::path::{Component, Path, PathBuf};

use link_files::nofollow::{Dir, Kind};
use link_format::{Report, WithinExt, sentence};

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Limits {
    file_max: u64,
}

static LIMITS: std::sync::LazyLock<Limits> = std::sync::LazyLock::new(|| {
    toml::from_str(include_str!("home_files.toml")).expect("home_files.toml reads")
});

/// The file at `path`, whole: none when there's none. A link at `path`
/// itself is refused; the folders above it are the caller's to trust.
pub fn read(path: &Path) -> Result<Option<Vec<u8>>> {
    read_at_most(path, LIMITS.file_max)
}

/// [`read`], of a file of at most `max` bytes.
pub fn read_at_most(path: &Path, max: u64) -> Result<Option<Vec<u8>>> {
    let (folder, name) = parts(path)?;
    let folder = match folder.as_os_str().is_empty() {
        true => Path::new("."),
        false => folder,
    };
    found(Dir::open(folder).and_then(|folder| folder.read(name, max)))
}

/// The file at `path`, open to read from where the caller seeks, as
/// [`read`] opens one: for a log only its end is wanted of.
pub fn open(path: &Path) -> Result<Option<std::fs::File>> {
    let (folder, name) = parts(path)?;
    let Some(folder) = found(Dir::open(folder))? else {
        return Ok(None);
    };
    let Some(file) = found(folder.open_entry(name))? else {
        return Ok(None);
    };
    match file.metadata()?.is_file() {
        true => Ok(Some(file)),
        false => Err(Error::new(ErrorKind::InvalidData, "it isn't a file")),
    }
}

/// [`read`], a link followed first: for a file its owner may keep
/// elsewhere (a dotfiles folder), read where only they decide what's
/// linked. None when nothing is at `path`; a link to nothing is an error.
pub fn read_through(path: &Path) -> Result<Option<Vec<u8>>> {
    if found(path.symlink_metadata())?.is_none() {
        return Ok(None);
    }
    read(&path.canonicalize()?)
}

/// The folder `relative` in home `home`, to work in from outside the
/// agent's sandbox: none when there's none. A link anywhere below `home`
/// is refused, so what's done there is done in the home.
pub fn folder(home: &Path, relative: &Path) -> Result<Option<Dir>> {
    let Some(mut dir) = found(Dir::open(home))? else {
        return Ok(None);
    };
    for part in relative.components() {
        dir = match found(dir.folder(normal(part, relative)?))? {
            Some(dir) => dir,
            None => return Ok(None),
        };
    }
    Ok(Some(dir))
}

/// The folder `name` in home `home`, made when it's missing: a link there
/// is refused.
pub fn made_folder(home: &Path, name: &str) -> Result<Dir> {
    std::fs::create_dir_all(home)?;
    found(Dir::open(home).and_then(|home| home.create_folder(name.as_ref(), 0o700)))?
        .ok_or_else(|| Error::from(ErrorKind::NotFound))
}

/// The folder `name` in `dir`: none when there's none, or a link or a
/// file is there. For a walk that works only on what the home holds.
pub fn own_folder(dir: &Dir, name: &OsStr) -> Result<Option<Dir>> {
    match dir.folder(name) {
        Err(err) if elsewhere(&err) => Ok(None),
        dir => found(dir),
    }
}

/// The folder `names` lead to from `home`, each by [`own_folder`].
pub fn own_folders(home: &Path, names: &[&str]) -> Result<Option<Dir>> {
    let mut dir = found(Dir::open(home))?;
    for name in names {
        dir = match dir {
            Some(dir) => own_folder(&dir, name.as_ref())?,
            None => None,
        };
    }
    Ok(dir)
}

/// The file `name` in `dir`, whole: none when there's none, or a link or a
/// folder is there.
pub fn read_own(dir: &Dir, name: &OsStr) -> Result<Option<Vec<u8>>> {
    match holds_file(dir, name)? {
        true => found(dir.read(name, LIMITS.file_max)),
        false => Ok(None),
    }
}

/// Whether `name` in `dir` is a file of its own: never a link.
pub fn holds_file(dir: &Dir, name: &OsStr) -> Result<bool> {
    Ok(found(dir.kind(name))? == Some(Kind::File))
}

/// The file at `path` in home `home`, as [`folder`] reaches it.
pub fn read_in(home: &Path, path: &Path) -> Result<Option<Vec<u8>>> {
    let (above, name) = parts(in_home(home, path)?)?;
    match folder(home, above)? {
        Some(folder) => found(folder.read(name, LIMITS.file_max)),
        None => Ok(None),
    }
}

/// [`read_in`], as text.
pub fn read_text_in(home: &Path, path: &Path) -> Result<Option<String>> {
    read_in(home, path)?.map(text).transpose()
}

/// `path` from its home `home`: an error when it isn't in it.
fn in_home<'a>(home: &Path, path: &'a Path) -> Result<&'a Path> {
    path.strip_prefix(home)
        .map_err(|_| Error::new(ErrorKind::InvalidInput, "it isn't in its home"))
}

/// `part` of `relative` as a name, never `..` or a root.
fn normal<'a>(part: Component<'a>, relative: &Path) -> Result<&'a OsStr> {
    match part {
        Component::Normal(name) => Ok(name),
        _ => Err(Error::new(
            ErrorKind::InvalidInput,
            format!("{} leaves its home", relative.display()),
        )),
    }
}

/// `contents` written whole to `path` in home `home`, readable only by
/// this user, its folder made (0700) when it's missing: reached as
/// [`folder`] reaches one, so it lands in the home or nowhere. A link at
/// `path` itself is replaced, never written through.
pub fn write_in(home: &Path, path: &Path, contents: &[u8]) -> Result<()> {
    let refused = |err: Error| match elsewhere(&err) {
        true => elsewhere_in_home(),
        false => err,
    };
    let relative = in_home(home, path)?;
    let (above, name) = parts(relative)?;
    std::fs::create_dir_all(home)?;
    let mut dir = Dir::open(home)?;
    for part in above.components() {
        dir = dir
            .create_folder(normal(part, relative)?, 0o700)
            .map_err(refused)?;
    }
    dir.write_whole(name, contents, 0o600).map_err(refused)
}

/// The file at `path` in home `home` gone, reached as [`folder`] reaches
/// it: one already gone is no failure.
pub fn remove_in(home: &Path, path: &Path) -> Result<()> {
    let (above, name) = parts(in_home(home, path)?)?;
    match folder(home, above)? {
        Some(folder) => found(folder.remove_file(name)).map(|_| ()),
        None => Ok(()),
    }
}

/// A file Link reads, changes and writes back, by whose home it's in.
#[derive(Clone, Debug)]
pub struct Kept {
    home: Option<PathBuf>,
    path: PathBuf,
}

impl Kept {
    /// `path` in `home`, a home Link made for an agent, which the agent
    /// writes: read and written in that home alone ([`read_in`],
    /// [`write_in`]).
    pub fn in_home(home: &Path, path: impl Into<PathBuf>) -> Self {
        Self {
            home: Some(home.to_path_buf()),
            path: path.into(),
        }
    }

    /// `path` in a person's own install, which they may keep behind a link
    /// (a dotfiles folder): a link is followed.
    pub fn theirs(path: impl Into<PathBuf>) -> Self {
        Self {
            home: None,
            path: path.into(),
        }
    }

    /// Where it is.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// What it holds: none when there's none.
    pub fn read(&self) -> Result<Option<Vec<u8>>> {
        match &self.home {
            Some(home) => read_in(home, &self.path),
            None => read_through(&self.path),
        }
    }

    /// Its settings, as [`settings`] reads them.
    pub fn settings<T, E: Into<anyhow::Error>>(
        &self,
        parse: impl FnOnce(&str) -> std::result::Result<T, E>,
    ) -> anyhow::Result<Option<T>> {
        parsed(&self.path, self.read(), parse)
    }

    /// `contents` in it, whole, readable only by this user.
    pub fn write(&self, contents: &[u8]) -> Result<()> {
        match &self.home {
            Some(home) => write_in(home, &self.path, contents),
            None => link_files::write_private(&self.path, contents),
        }
    }
}

/// The text of settings file `path`, for a version it names: none, said,
/// when it can't be read.
pub fn version_text(path: &Path) -> Option<String> {
    match read_through(path).and_then(|bytes| bytes.map(text).transpose()) {
        Ok(text) => text,
        Err(err) => {
            link_format::Reported::reported(
                Err::<(), _>(err),
                &format!("read the version in {}", path.display()),
            );
            None
        }
    }
}

/// Settings file `path` as `parse` reads its text: none when there's none
/// or it's blank. One that can't be read is an error naming it and what
/// to do, so a caller never writes it anew over what its owner had.
pub fn settings<T, E: Into<anyhow::Error>>(
    path: &Path,
    parse: impl FnOnce(&str) -> std::result::Result<T, E>,
) -> anyhow::Result<Option<T>> {
    parsed(path, read_through(path), parse)
}

/// [`settings`], of what reading `path` gave.
fn parsed<T, E: Into<anyhow::Error>>(
    path: &Path,
    read: Result<Option<Vec<u8>>>,
    parse: impl FnOnce(&str) -> std::result::Result<T, E>,
) -> anyhow::Result<Option<T>> {
    let left = || {
        format!(
            "{} can't be read, so it's left as it was: repair it or move it aside, then try again",
            path.display()
        )
    };
    let Some(bytes) = read.within(left())? else {
        return Ok(None);
    };
    let text = String::from_utf8(bytes).within(left())?;
    if text.trim().is_empty() {
        return Ok(None);
    }
    parse(&text).within(left()).map(Some)
}

/// Settings file `path` of agent home `home`, which is leaving Link, renamed
/// beside itself, whole, where `parse` can't read it, and said: the harness
/// couldn't run by it either. It replaces nothing (`<name>.unread`, then `-2`
/// and on). A link there is left for whoever reads it next.
pub fn set_aside_unread<T, E: std::fmt::Display>(
    home: &Path,
    path: &Path,
    parse: impl FnOnce(&str) -> std::result::Result<T, E>,
) -> anyhow::Result<()> {
    if path.is_symlink() {
        return Ok(());
    }
    let read = read_in(home, path).within(format!("reading {}", path.display()))?;
    let why = match read.map(String::from_utf8) {
        None => return Ok(()),
        Some(Err(err)) => err.to_string(),
        Some(Ok(text)) if text.trim().is_empty() => return Ok(()),
        Some(Ok(text)) => match parse(&text) {
            Ok(_) => return Ok(()),
            Err(err) => format!("{err:#}"),
        },
    };
    let moving = || format!("setting {} aside", path.display());
    let (above, name) = parts(path).within(moving())?;
    let inside = above.strip_prefix(home).within(moving())?;
    let folder = folder(home, inside)
        .and_then(|folder| folder.ok_or_else(|| ErrorKind::NotFound.into()))
        .within(moving())?;
    let mut tries = 1;
    let aside = loop {
        let mut aside = name.to_owned();
        aside.push(".unread");
        if tries > 1 {
            aside.push(format!("-{tries}"));
        }
        match folder.rename_new_to(name, &folder, &aside) {
            Err(err) if err.kind() == ErrorKind::AlreadyExists => tries += 1,
            renamed => {
                renamed.within(moving())?;
                break aside;
            }
        }
    };
    // Named within the agent's home: the same path from `~` is, to a person,
    // the install of their own.
    let shown = path.strip_prefix(home).within(moving())?;
    link_format::aside(link_format::Note(sentence!(
        "Set {} in the agent's home aside, whole, as {} ({}).",
        link_format::Foreign::new(&shown.display().to_string()),
        link_format::Foreign::new(&aside.to_string_lossy()),
        link_format::Foreign::new(&why)
    )));
    Ok(())
}

/// Each of `homes` (an agent's name and its home) whose file of variables
/// `file` names holds a value for `key`, with that file: what an adapter
/// lists of what it holds, from outside any sandbox. A file that can't be
/// read is said, and the next home is still read.
pub fn holding(
    homes: &[(String, PathBuf)],
    file: impl Fn(&Path) -> PathBuf,
    key: &str,
) -> Vec<(String, PathBuf)> {
    let mut holding = Vec::new();
    for (agent, home) in homes {
        let path = file(home);
        // Only whether it's there: its value stays where it's kept.
        match read_in(home, &path).and_then(|bytes| value_in(bytes, key)) {
            Ok(value) if value.as_deref().is_some_and(|v| !v.is_empty()) => {
                holding.push((agent.clone(), path));
            }
            Ok(_) => {}
            Err(err) => link_format::aside(
                Report::warning(sentence!(
                    "{} can't be read, so what it holds isn't listed.",
                    path.display().to_string()
                ))
                .why(sentence!(
                    "The system said: {}.",
                    link_format::Foreign::new(&err.to_string())
                )),
            ),
        }
    }
    holding
}

/// The value of `key` in `.env`-style file `bytes`, if set.
pub(super) fn value_in(bytes: Option<Vec<u8>>, key: &str) -> Result<Option<String>> {
    let Some(bytes) = bytes else {
        return Ok(None);
    };
    Ok(crate::env_file::entries(&text(bytes)?)
        .into_iter()
        .find(|entry| entry.name == key)
        .map(|entry| entry.value.to_string()))
}

pub fn text(bytes: Vec<u8>) -> Result<String> {
    String::from_utf8(bytes).map_err(|err| Error::new(ErrorKind::InvalidData, err.utf8_error()))
}

fn parts(path: &Path) -> Result<(&Path, &OsStr)> {
    let name = path
        .file_name()
        .ok_or_else(|| Error::new(ErrorKind::InvalidInput, "it names no file"))?;
    Ok((path.parent().unwrap_or(Path::new("")), name))
}

/// Whether `err` is a link, or a file, refused where a folder goes, or a
/// link where a file does.
pub(super) fn elsewhere(err: &Error) -> bool {
    link_files::nofollow::is_link(err) || err.kind() == ErrorKind::NotADirectory
}

/// `result`, none for what isn't there, and a refused link said as one.
fn found<T>(result: Result<T>) -> Result<Option<T>> {
    match result {
        Ok(value) => Ok(Some(value)),
        Err(err) if err.kind() == ErrorKind::NotFound => Ok(None),
        Err(err) if elsewhere(&err) => Err(elsewhere_in_home()),
        Err(err) => Err(err),
    }
}

/// A link, or a file, refused where a home's own file or folder goes.
fn elsewhere_in_home() -> Error {
    Error::new(
        ErrorKind::InvalidData,
        "it's a link, or not a folder where one goes",
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    /// A pipe nobody writes, a link, a folder and a file past the limit
    /// are errors at once; nothing there is none.
    #[test]
    fn only_a_small_regular_file_is_read() {
        let dir = link_test_kit::TempDir::new("home-files");
        let at = dir.join("link.env");
        assert!(read(&at).unwrap().is_none());
        std::fs::write(&at, "A=1\n").unwrap();
        assert_eq!(read(&at).unwrap().unwrap(), b"A=1\n");
        let link = dir.join("linked.env");
        symlink(&at, &link).unwrap();
        assert!(read(&link).unwrap_err().to_string().contains("a link"));
        assert_eq!(read_through(&link).unwrap().unwrap(), b"A=1\n");
        let gone = dir.join("gone.env");
        symlink(dir.join("nothing"), &gone).unwrap();
        assert!(read_through(&gone).is_err());
        assert!(read(&dir).is_err());
        let large = dir.join("large.env");
        std::fs::File::create(&large)
            .unwrap()
            .set_len(LIMITS.file_max + 1)
            .unwrap();
        assert!(read(&large).is_err());
        let pipe = dir.join("pipe.env");
        let name = std::ffi::CString::new(pipe.as_os_str().as_encoded_bytes()).unwrap();
        // SAFETY: a valid C string.
        assert_eq!(unsafe { libc::mkfifo(name.as_ptr(), 0o600) }, 0);
        assert!(read(&pipe).is_err() && read_through(&pipe).is_err());
    }

    /// A folder is reached only through folders of the home.
    #[test]
    fn a_linked_folder_is_never_entered() {
        let dir = link_test_kit::TempDir::new("home-folders");
        let home = dir.join("home");
        std::fs::create_dir_all(home.join("a/b")).unwrap();
        std::fs::create_dir_all(dir.join("out/b")).unwrap();
        symlink(dir.join("out"), home.join("linked")).unwrap();
        assert!(folder(&home, Path::new("a/b")).unwrap().is_some());
        assert!(folder(&home, Path::new("a/c")).unwrap().is_none());
        assert!(folder(&home, Path::new("linked/b")).is_err());
        assert!(folder(&home, Path::new("../out")).is_err());
        assert!(read_in(&home, &dir.join("out/x")).is_err());
    }

    /// What can't be read is set aside whole, over nothing set aside before;
    /// what can, what's blank and a link stay as they are.
    #[test]
    fn only_unreadable_settings_are_set_aside() {
        let home = link_test_kit::TempDir::new("set-aside-unread");
        let folder = home.join(".otter");
        std::fs::create_dir(&folder).unwrap();
        let path = folder.join("settings.json");
        let aside = || {
            set_aside_unread(&home, &path, |text| {
                serde_json::from_str::<serde_json::Value>(text)
            })
        };
        let held = || std::fs::read_dir(&folder).unwrap().count();
        aside().unwrap();
        for fine in ["{}", " \n"] {
            std::fs::write(&path, fine).unwrap();
            aside().unwrap();
            assert_eq!(std::fs::read_to_string(&path).unwrap(), fine);
        }
        for (unread, name) in [
            (&b"{\"a\": \xff}"[..], "settings.json.unread"),
            (b"{broken", "settings.json.unread-2"),
        ] {
            std::fs::write(&path, unread).unwrap();
            aside().unwrap();
            assert!(!path.exists());
            assert_eq!(std::fs::read(folder.join(name)).unwrap(), unread);
        }
        assert_eq!(held(), 2);
        let elsewhere = home.join("elsewhere");
        std::fs::write(&elsewhere, "{broken").unwrap();
        std::os::unix::fs::symlink(&elsewhere, &path).unwrap();
        aside().unwrap();
        assert!(path.is_symlink() && elsewhere.is_file());
    }

    /// Settings that can't be read are an error naming the file, never none.
    #[test]
    fn unreadable_settings_are_never_blank_ones() {
        let dir = link_test_kit::TempDir::new("home-settings");
        let at = dir.join("settings.json");
        let read = || settings(&at, |text| serde_json::from_str::<serde_json::Value>(text));
        assert!(read().unwrap().is_none());
        std::fs::write(&at, " \n").unwrap();
        assert!(read().unwrap().is_none());
        for bad in [&b"{\"a\": \xff}"[..], b"{broken"] {
            std::fs::write(&at, bad).unwrap();
            let said = format!("{:#}", read().unwrap_err());
            assert!(said.contains(&at.display().to_string()), "{said}");
            assert!(said.contains("move it aside"), "{said}");
        }
    }
}
