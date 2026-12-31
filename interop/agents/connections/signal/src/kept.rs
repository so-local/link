//! What `signal-cli` keeps of the messages it receives: it downloads each
//! one's files into its account's `attachments/` before it hands the
//! message over, whoever sent it. Each file a message names is deleted
//! once the message is answered, or let go ([`Kept`]), and what
//! an earlier run left before `signal-cli` starts ([`Attachments::clear`]).

use std::collections::HashMap;
use std::ffi::OsStr;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use anyhow::Context;
use link_connection_contract as connection;
use link_files::nofollow::{Dir, Kind};
use serde_json::Value;

/// What follows a file's name in the name of its preview, which
/// `signal-cli` keeps beside it and never names.
const PREVIEW: &str = ".preview";

/// The files `signal-cli` keeps for the account in `state`.
pub struct Attachments {
    state: PathBuf,
    /// How many messages the bridge holds name each file: a message sent
    /// on names the same one.
    named: Mutex<HashMap<String, usize>>,
    /// Whether a message let go of leaves its files.
    stay: AtomicBool,
}

/// The files one message names, deleted as it's dropped, but for those
/// another message still names.
pub struct Kept {
    of: Arc<Attachments>,
    names: Vec<String>,
}

impl Attachments {
    pub fn new(state: PathBuf) -> Arc<Self> {
        Arc::new(Self {
            state,
            named: Mutex::default(),
            stay: AtomicBool::new(false),
        })
    }

    /// From now on a message let go of leaves its files, as the bridge
    /// stops: the next one clears those no message it reads back names
    /// ([`Attachments::clear`]).
    pub fn stay(&self) {
        self.stay.store(true, Ordering::Relaxed);
    }

    fn named(&self) -> MutexGuard<'_, HashMap<String, usize>> {
        self.named.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The folder they're in, no link followed below the connection's own;
    /// none before `signal-cli` made it.
    fn folder(&self) -> std::io::Result<Option<Dir>> {
        let folder = crate::native::data_in(&self.state).join("attachments");
        let below = folder.strip_prefix(&self.state).unwrap_or(&folder);
        let opened = below
            .iter()
            .try_fold(Dir::open(&self.state)?, |dir, name| dir.folder(name));
        match opened {
            Ok(dir) => Ok(Some(dir)),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(err) => Err(err),
        }
    }

    /// The files the message `received` (a `receive`'s params) names,
    /// wherever it names them: its attachments, what it quotes, its links'
    /// pictures.
    pub fn of(self: &Arc<Self>, received: &Value) -> Kept {
        let mut names = Vec::new();
        named_in(received, &mut names);
        names.sort_unstable();
        names.dedup();
        let mut named = self.named();
        for name in &names {
            *named.entry(name.clone()).or_default() += 1;
        }
        Kept {
            of: self.clone(),
            names,
        }
    }

    /// Writes the file `name` into `into`.
    pub fn read(
        &self,
        name: &str,
        mut into: connection::Download,
    ) -> anyhow::Result<connection::Download> {
        use std::io::Read;
        let folder = self.folder()?.context("signal-cli keeps no attachments")?;
        let file = folder
            .open_entry(OsStr::new(name))
            .context("opening what signal-cli kept")?;
        anyhow::ensure!(file.metadata()?.is_file(), "signal-cli kept no file of it");
        let mut file = file;
        let mut piece = vec![0; 64 << 10];
        loop {
            match file.read(&mut piece)? {
                0 => return Ok(into),
                read => into.write(&piece[..read])?,
            }
        }
    }

    /// Deletes every file no message held names: what an earlier run
    /// left. Only while `signal-cli` isn't running, which may be writing
    /// one it has yet to name.
    pub fn clear(&self) -> anyhow::Result<()> {
        let Some(folder) = self.folder()? else {
            return Ok(());
        };
        let named = self.named();
        for name in folder.names()? {
            let held = name.to_str().is_some_and(|name| {
                named.contains_key(name)
                    || name
                        .strip_suffix(PREVIEW)
                        .is_some_and(|of| named.contains_key(of))
            });
            if !held && folder.kind(&name)? == Kind::File {
                folder.remove_file(&name)?;
            }
        }
        Ok(())
    }
}

impl Drop for Kept {
    fn drop(&mut self) {
        let mut named = self.of.named();
        let mut last = |name: &&String| match named.get_mut(*name) {
            Some(count) if *count > 1 => {
                *count -= 1;
                false
            }
            _ => named.remove(*name).is_some(),
        };
        let gone: Vec<&String> = self.names.iter().filter(|name| last(name)).collect();
        if gone.is_empty() || self.of.stay.load(Ordering::Relaxed) {
            return;
        }
        let deleted = self.of.folder().and_then(|folder| {
            let Some(folder) = folder else {
                return Ok(());
            };
            for name in gone {
                delete(&folder, name)?;
                delete(&folder, &format!("{name}{PREVIEW}"))?;
            }
            Ok(())
        });
        link_format::Reported::reported(deleted, "delete what signal-cli kept of a message");
    }
}

/// Deletes the file `name` in `folder`, if it's there: never a link.
fn delete(folder: &Dir, name: &str) -> std::io::Result<()> {
    let name = OsStr::new(name);
    match folder.kind(name) {
        Ok(Kind::File) => folder.remove_file(name),
        Ok(_) => Ok(()),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(err) => Err(err),
    }
}

/// The files `value` names, added to `names`: each an object with the
/// `id` a file is kept under and its `contentType`.
fn named_in(value: &Value, names: &mut Vec<String>) {
    match value {
        Value::Object(fields) => {
            if let Some(name) = fields.get("id").and_then(Value::as_str)
                && fields.contains_key("contentType")
                && is_file(name)
            {
                names.push(name.to_string());
            }
            fields.values().for_each(|value| named_in(value, names));
        }
        Value::Array(values) => values.iter().for_each(|value| named_in(value, names)),
        _ => {}
    }
}

/// Whether `id` names a file in the folder itself, as `signal-cli` names
/// one: its ending is the sender's own, so it may hold a space.
pub fn is_file(id: &str) -> bool {
    !id.is_empty() && !id.starts_with('.') && !id.contains(['/', '\0'])
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    struct Folder {
        state: link_test_kit::TempDir,
        attachments: Arc<Attachments>,
    }

    impl Folder {
        fn new(files: &[&str]) -> Self {
            let state = link_test_kit::TempDir::new("signal-kept");
            let folder = Self {
                attachments: Attachments::new(state.to_path_buf()),
                state,
            };
            std::fs::create_dir_all(folder.at("")).unwrap();
            for file in files {
                std::fs::write(folder.at(file), file).unwrap();
            }
            folder
        }

        fn at(&self, name: &str) -> PathBuf {
            crate::native::data_in(&self.state)
                .join("attachments")
                .join(name)
        }

        fn left(&self) -> Vec<String> {
            let mut left: Vec<String> = std::fs::read_dir(self.at(""))
                .unwrap()
                .map(|entry| entry.unwrap().file_name().into_string().unwrap())
                .collect();
            left.sort();
            left
        }
    }

    fn file(id: &str) -> Value {
        json!({"contentType": "image/jpeg", "id": id})
    }

    /// Every place a message names a file, an edit's and another device's
    /// too; an id of anything else is none.
    #[test]
    fn a_messages_files_are_found_wherever_it_names_them() {
        let envelope = json!({"envelope": {
            "dataMessage": {"attachments": [file("a.jpg"), file("b c.my ext")],
                "quote": {"id": 7, "attachments": [{"contentType": "image/png",
                    "thumbnail": file("q.png")}]},
                "previews": [{"image": file("l.png")}],
                "contacts": [{"avatar": {"attachment": file("v.png")}}],
                "sticker": {"packId": "p", "id": "s"}},
            "editMessage": {"dataMessage": {"attachments": [file("e.jpg")]}},
            "syncMessage": {"sentMessage": {"attachments": [file("y.jpg")]}},
            "storyMessage": {"fileAttachment": file("t.jpg")}}});
        let mut names = Vec::new();
        named_in(&envelope, &mut names);
        names.sort();
        assert_eq!(
            names,
            [
                "a.jpg",
                "b c.my ext",
                "e.jpg",
                "l.png",
                "q.png",
                "t.jpg",
                "v.png",
                "y.jpg"
            ]
        );
    }

    /// A file is deleted once no message held names it, its preview with
    /// it; what no message named, and what a link points at, stays.
    #[test]
    fn a_file_goes_with_the_last_message_that_names_it() {
        let folder = Folder::new(&["a", "a.preview", "b", "other"]);
        let outside = folder.state.join("outside");
        std::fs::write(&outside, "x").unwrap();
        std::os::unix::fs::symlink(&outside, folder.at("link")).unwrap();
        std::fs::create_dir(folder.at("folder")).unwrap();
        let of = |ids: &[&str]| {
            let files: Vec<Value> = ids.iter().map(|id| file(id)).collect();
            folder.attachments.of(&json!(files))
        };
        let first = of(&[
            "a",
            "a",
            "b",
            "link",
            "folder",
            "missing",
            "../../outside",
            "..",
        ]);
        let second = of(&["a"]);
        drop(first);
        assert_eq!(folder.left(), ["a", "a.preview", "folder", "link", "other"]);
        let into = || connection::Download::memory(1);
        assert!(folder.attachments.read("a", into()).is_ok());
        assert!(folder.attachments.read("link", into()).is_err());
        drop(second);
        assert_eq!(folder.left(), ["folder", "link", "other"]);
        assert!(outside.exists());
    }

    /// Before `signal-cli` starts, what an earlier run left goes: every
    /// file but those a message still waiting names.
    #[test]
    fn what_an_earlier_run_left_is_cleared() {
        let folder = Folder::new(&["old", "old.preview", "held", "held.preview"]);
        std::fs::create_dir(folder.at("folder")).unwrap();
        let held = folder.attachments.of(&file("held"));
        folder.attachments.clear().unwrap();
        assert_eq!(folder.left(), ["folder", "held", "held.preview"]);
        drop(held);
        assert_eq!(folder.left(), ["folder"]);
    }

    /// Where the folder itself is a link, nothing behind it is touched.
    #[test]
    fn a_linked_folder_is_never_followed() {
        let folder = Folder::new(&[]);
        let elsewhere = folder.state.join("elsewhere");
        std::fs::create_dir(&elsewhere).unwrap();
        std::fs::write(elsewhere.join("a"), "x").unwrap();
        std::fs::remove_dir(folder.at("")).unwrap();
        std::os::unix::fs::symlink(
            &elsewhere,
            crate::native::data_in(&folder.state).join("attachments"),
        )
        .unwrap();
        assert!(folder.attachments.clear().is_err());
        drop(folder.attachments.of(&file("a")));
        assert!(elsewhere.join("a").exists());
        // No folder yet: nothing to clear.
        let fresh = link_test_kit::TempDir::new("signal-fresh");
        Attachments::new(fresh.to_path_buf()).clear().unwrap();
    }
}
