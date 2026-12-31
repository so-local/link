//! The second names of a file that's covered: a cover is over one name, and
//! what a program linked it as in the moment before would outlast the run.
//!
//! Each is looked for on a thread of its own, so what's replaced meanwhile is
//! covered as soon as ever.

use std::ffi::OsStr;
use std::fs::File;
use std::io::{ErrorKind, PipeReader, PipeWriter, Read, Write};
use std::os::fd::{AsRawFd, OwnedFd, RawFd};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::thread::JoinHandle;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use super::Covered;
use crate::constants::{NAMES_LAST, NAMES_LOOKS, NAMES_WITHIN};

/// What a look for a file's second names found.
#[derive(Debug, PartialEq)]
pub(super) enum Named {
    /// One that was there before: what's hidden is open by it.
    Before(String),
    /// One made since, or that couldn't be told: why the program is stopped.
    Since(String),
}

/// A file covered again, which a program may have opened in the moment before,
/// and name by that for as long as it runs.
struct Held {
    at: PathBuf,
    /// The outermost folder a program may give it a name in.
    root: PathBuf,
    file: File,
    /// When it last changed, as of the last look for its names.
    looked: Option<(i64, i64)>,
    looking: Option<JoinHandle<()>>,
}

/// The files held, and what the looks for second names find.
pub(super) struct Names {
    /// When the run started: a name in a folder unchanged since was there.
    since: SystemTime,
    held: Vec<Held>,
    /// Has a byte for each thing found, to be waited on.
    woken: PipeReader,
    wakes: PipeWriter,
    found: mpsc::Receiver<Named>,
    finds: mpsc::Sender<Named>,
}

/// One look's end of [`Names`].
struct Finds {
    wakes: PipeWriter,
    finds: mpsc::Sender<Named>,
}

impl Finds {
    fn find(&mut self, named: Named) {
        // The helper is ending where nobody takes it.
        if self.finds.send(named).is_ok() {
            link_format::Reported::reported(self.wakes.write_all(b"."), "write to a stream");
        }
    }
}

impl Names {
    pub(super) fn new(since: SystemTime) -> std::io::Result<Self> {
        let (woken, wakes) = std::io::pipe()?;
        let (finds, found) = mpsc::channel();
        Ok(Self {
            since,
            held: Vec::new(),
            woken,
            wakes,
            found,
            finds,
        })
    }

    /// Readable once something is found.
    pub(super) fn waited(&self) -> RawFd {
        self.woken.as_raw_fd()
    }

    /// The next thing found, once [`Self::waited`] is readable.
    pub(super) fn next(&mut self) -> anyhow::Result<Named> {
        self.woken.read_exact(&mut [0])?;
        Ok(self.found.recv()?)
    }

    /// Looks for a second name of `is`, which `one` hides since the start, in
    /// what the sandbox sees.
    pub(super) fn known(&self, one: &Covered, is: (u64, u64)) -> std::io::Result<()> {
        let (at, shown) = (one.at.clone(), one.shown.clone());
        self.look(move |finds| {
            // Said where it's found: nothing is decided by it.
            if let Ok(Some(other)) = search(&shown, &at, is, None, Instant::now() + NAMES_WITHIN) {
                finds.find(Named::Before(format!(
                    "{} has a second name that isn't hidden, {}, so a program here can open it",
                    at.display(),
                    other.display()
                )));
            }
        })?;
        Ok(())
    }

    /// Holds `there`, just covered at `one`, where a program may name it.
    pub(super) fn hold(&mut self, one: &Covered, there: &OwnedFd) -> anyhow::Result<()> {
        let Some(root) = one.linked.clone() else {
            return Ok(());
        };
        let file = File::from(there.try_clone()?);
        if file.metadata()?.is_file() {
            self.held.push(Held {
                at: one.at.clone(),
                root,
                file,
                looked: None,
                looking: None,
            });
        }
        Ok(())
    }

    /// Looks for the second names of each file held that has one, and has
    /// changed since the last look. A file with no name left can't be given
    /// one, and is let go. An error where Linux lets this user start no more
    /// threads: the file is looked at again next time.
    pub(super) fn look_again(&mut self) -> std::io::Result<()> {
        let mut failed = Ok(());
        let mut held = Vec::new();
        for mut one in std::mem::take(&mut self.held) {
            let is = one.file.metadata()?;
            let changed = Some((is.ctime(), is.ctime_nsec()));
            let looking = one.looking.as_ref().is_some_and(|look| !look.is_finished());
            if is.nlink() > 1 && !looking && one.looked != changed {
                match self.made(&one) {
                    Ok(look) => (one.looked, one.looking) = (changed, Some(look)),
                    Err(err) => failed = Err(err),
                }
            }
            if is.nlink() > 0 {
                held.push(one);
            }
        }
        self.held = held;
        failed
    }

    /// What the looks still find once the sandbox has ended, which can name
    /// nothing any more.
    pub(super) fn last(&mut self) -> anyhow::Result<Vec<Named>> {
        let mut last = Vec::new();
        for mut one in std::mem::take(&mut self.held) {
            if let Some(look) = one.looking.take() {
                let ended = look.join();
                anyhow::ensure!(ended.is_ok(), "a look for a file's second name failed");
            }
            let is = one.file.metadata()?;
            if is.nlink() > 1 && one.looked != Some((is.ctime(), is.ctime_nsec())) {
                last.extend(made(&one.at, &one.root, &one.file, self.since));
            }
        }
        last.extend(self.found.try_iter());
        Ok(last)
    }

    /// Looks on a thread for a name `held` was given since the run started.
    fn made(&self, held: &Held) -> std::io::Result<JoinHandle<()>> {
        let (at, root) = (held.at.clone(), held.root.clone());
        let (file, since) = (held.file.try_clone()?, self.since);
        self.look(move |finds| {
            // An editor's own goes by itself, once it has saved.
            #[expect(
                clippy::disallowed_methods,
                reason = "gives an editor the time to remove its own, which nothing tells of"
            )]
            std::thread::sleep(NAMES_LAST);
            if let Some(named) = made(&at, &root, &file, since) {
                finds.find(named);
            }
        })
    }

    fn look(
        &self,
        look: impl FnOnce(&mut Finds) + Send + 'static,
    ) -> std::io::Result<JoinHandle<()>> {
        let mut finds = Finds {
            wakes: self.wakes.try_clone()?,
            finds: self.finds.clone(),
        };
        std::thread::Builder::new().spawn(move || look(&mut finds))
    }
}

/// What there is to say of `file`, covered at `at`: a name it was given since
/// `since` in `root`, or that it couldn't be told.
fn made(at: &Path, root: &Path, file: &File, since: SystemTime) -> Option<Named> {
    let why = match settled(file, root, at, since) {
        Ok(None) => return None,
        Ok(Some(other)) => format!(
            "{} was given a second name while a program could open it, and nothing covers \
                     that one. Look at what it's for, and remove it if it isn't yours ({})",
            at.display(),
            typed("rm", [other.as_os_str()])
        ),
        Err(err) => format!(
            "{} has a second name, which couldn't be looked for ({err}). Find it, and \
                     remove it if it isn't yours ({})",
            at.display(),
            typed(
                "find",
                [root.as_os_str(), "-samefile".as_ref(), at.as_os_str()]
            )
        ),
    };
    Some(Named::Since(why))
}

/// `program` with `words` as a person types it in Bash or Zsh. A byte that
/// doesn't show is written by its number: a name with one left out would be
/// another file's.
fn typed<'a>(program: &str, words: impl IntoIterator<Item = &'a OsStr>) -> String {
    let word = |word: &OsStr| -> String {
        let plain = |c: char| c.is_alphanumeric() || "-_./:=@,+".contains(c);
        if let Some(word) = word.to_str().filter(|word| word.chars().all(plain)) {
            return word.to_string();
        }
        let shown = |byte: &u8| match char::from(*byte) {
            c if c.is_ascii() && (plain(c) || c == ' ') => c.to_string(),
            _ => format!("\\{byte:03o}"),
        };
        let bytes: String = word.as_bytes().iter().map(shown).collect();
        format!("$'{bytes}'")
    };
    let words = words.into_iter().map(word);
    std::iter::once(program.to_string())
        .chain(words)
        .collect::<Vec<_>>()
        .join(" ")
}

/// A name `file` was given since `since` in `root`, beside `at`. None once a
/// whole look found none while its names stayed as they were, since a program
/// may move one from where it's looked for next: Linux marks the file then.
fn settled(
    file: &File,
    root: &Path,
    at: &Path,
    since: SystemTime,
) -> std::io::Result<Option<PathBuf>> {
    let until = Instant::now() + NAMES_WITHIN;
    for _ in 0..NAMES_LOOKS {
        let is = file.metadata()?;
        if is.nlink() < 2 {
            return Ok(None);
        }
        let found = search(root, at, (is.dev(), is.ino()), Some(since), until)?;
        let now = file.metadata()?;
        if found.is_some() || (now.ctime(), now.ctime_nsec()) == (is.ctime(), is.ctime_nsec()) {
            return Ok(found);
        }
    }
    Err(std::io::Error::other("it changes all the while"))
}

/// A name but `at` of the file `is` (its disk and number) in `root`, through no
/// link and on that disk alone. Of `since`, only one in a folder that changed after:
/// a name is made or moved into no other. An error where a folder can't be
/// read, or there's too much to look at.
fn search(
    root: &Path,
    at: &Path,
    is: (u64, u64),
    since: Option<SystemTime>,
    until: Instant,
) -> std::io::Result<Option<PathBuf>> {
    let gone = |err: &std::io::Error| err.kind() == ErrorKind::NotFound;
    let mut folders = vec![root.to_path_buf()];
    while let Some(folder) = folders.pop() {
        let entries = match std::fs::read_dir(&folder) {
            Err(err) if gone(&err) => continue,
            // Another user's that a program can't enter: it named nothing there.
            Err(err) if err.kind() == ErrorKind::PermissionDenied && closed(&folder)? => continue,
            entries => entries?,
        };
        for entry in entries {
            if Instant::now() >= until {
                return Err(std::io::Error::other("there's too much to look at"));
            }
            let entry = entry?;
            let there = match entry.metadata() {
                Err(err) if gone(&err) => continue,
                there => there?,
            };
            if there.dev() != is.0 {
                continue;
            }
            if there.is_dir() {
                folders.push(entry.path());
            } else if there.ino() == is.1
                && entry.path() != at
                && since.is_none_or(|since| changed(&folder, since))
            {
                return Ok(Some(entry.path()));
            }
        }
    }
    Ok(None)
}

/// Whether `folder` is another user's that this one can't enter, nor open to
/// itself, as a program could one of its own.
fn closed(folder: &Path) -> std::io::Result<bool> {
    let path = std::ffi::CString::new(folder.as_os_str().as_bytes())?;
    // SAFETY: takes no arguments and can't fail.
    if folder.symlink_metadata()?.uid() == unsafe { libc::getuid() } {
        return Ok(false);
    }
    // SAFETY: a NUL-ended path.
    match super::checked(unsafe { libc::access(path.as_ptr(), libc::X_OK) }.into()) {
        Err(err) if err.kind() == ErrorKind::PermissionDenied => Ok(true),
        entered => entered.map(|_| false),
    }
}

/// Whether a name was made in `folder`, or taken away, after `since`: true
/// where it can't be told.
fn changed(folder: &Path, since: SystemTime) -> bool {
    let since = since.duration_since(UNIX_EPOCH).unwrap_or_default();
    folder.metadata().is_err()
        || folder.metadata().is_ok_and(|is| {
            (is.ctime(), is.ctime_nsec())
                >= (since.as_secs() as i64, i64::from(since.subsec_nanos()))
        })
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    /// A second name is found wherever it is, and told from one that was there
    /// before by its folder; what can't be looked through is an error.
    #[test]
    fn a_second_name_is_told_from_one_that_was_there() {
        let temp = link_test_kit::TempDir::new("covers-names");
        let at = |path: &str| temp.join(path);
        std::fs::create_dir_all(at("a/b/c")).unwrap();
        std::fs::write(at("a/held"), "").unwrap();
        std::os::unix::fs::symlink("held", at("a/link")).unwrap();
        let is = at("a/held").metadata().unwrap();
        let is = (is.dev(), is.ino());
        let until = Instant::now() + NAMES_WITHIN;
        let (there, held) = (at("a/b"), at("a/held"));
        assert_eq!(search(&temp, &held, is, None, until).unwrap(), None);
        assert_eq!(search(&there, &held, is, None, until).unwrap(), None);
        std::fs::hard_link(at("a/held"), at("a/b/c/other")).unwrap();
        let other = Some(at("a/b/c/other"));
        assert_eq!(search(&there, &held, is, None, until).unwrap(), other);
        let after = SystemTime::now() + Duration::from_secs(60);
        assert_eq!(search(&there, &held, is, Some(after), until).unwrap(), None);
        let before = SystemTime::now() - Duration::from_secs(60);
        assert_eq!(
            search(&there, &held, is, Some(before), until).unwrap(),
            other
        );
        assert!(search(&at("a/held"), &there, is, None, until).is_err());
        assert_eq!(search(&at("gone"), &held, is, None, until).unwrap(), None);
    }

    /// The command that removes a second name removes that file, whatever bytes
    /// are in its name.
    #[test]
    fn a_second_names_command_reaches_the_file() {
        let temp = link_test_kit::TempDir::new("covers-typed");
        let bytes: Vec<u8> = (1..=255).filter(|byte| *byte != b'/').collect();
        let held = temp.join("held");
        std::fs::write(&held, "").unwrap();
        let file = File::open(&held).unwrap();
        let names = [
            &bytes[..127],
            &bytes[127..],
            b"plain",
            b"two  words",
            b"caf\xc3\xa9",
        ];
        for name in names {
            let other = temp.join(OsStr::from_bytes(name));
            std::fs::hard_link(&held, &other).unwrap();
            let Some(Named::Since(why)) = made(&held, &temp, &file, UNIX_EPOCH) else {
                panic!("no second name");
            };
            // As it's shown, without what a terminal would act on.
            let said = link_format::Sentence::adopt(&why);
            let [link_format::Span::Text(said)] = said.spans() else {
                panic!("{said:?}");
            };
            let (_, command) = said.split_once("yours (").unwrap();
            let (command, _) = command.rsplit_once(')').unwrap();
            let mut typed = link_test_kit::env::command("bash", &temp);
            assert!(typed.args(["-c", command]).status().unwrap().success());
            assert!(!other.exists() && held.exists(), "{command}");
        }
    }

    /// A folder of another user's that this one can't enter is passed over: no
    /// program of theirs named anything there. One of their own isn't.
    #[test]
    fn a_folder_closed_to_the_user_holds_no_name_of_a_program() {
        use std::os::unix::fs::PermissionsExt;
        let until = Instant::now() + NAMES_WITHIN;
        let init = Path::new("/proc/1/fd");
        let nowhere = Path::new("/held");
        assert_eq!(search(init, nowhere, (0, 0), None, until).unwrap(), None);
        if link_test_kit::gate::root() {
            return;
        }
        assert!(closed(init).unwrap());
        let temp = link_test_kit::TempDir::new("covers-closed");
        let shut = std::fs::Permissions::from_mode(0o0);
        std::fs::set_permissions(&*temp, shut).unwrap();
        let own = search(&temp, nowhere, (0, 0), None, until);
        std::fs::set_permissions(&*temp, std::fs::Permissions::from_mode(0o700)).unwrap();
        assert!(own.is_err());
    }
}
