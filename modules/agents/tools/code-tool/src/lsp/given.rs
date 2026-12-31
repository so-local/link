//! The files a language server is given: each opened, changed and closed as
//! it is on disk, and those under its root it's told changed.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use super::{Lsp, Seen, path_of, uri_of};

impl Lsp {
    /// The files it was given, by path.
    pub fn opened(&self) -> Vec<PathBuf> {
        let mut opened: Vec<PathBuf> = self
            .state()
            .opened
            .keys()
            .filter_map(|uri| path_of(uri))
            .collect();
        opened.sort();
        opened
    }

    /// Gives it file `path`, of `language`, as `text`, read from disk:
    /// opened the first time, changed and saved when it changed since. How
    /// many times its diagnostics were published before, to wait past;
    /// none when it was given this text already, so nothing new is to be
    /// published.
    pub fn sync(&self, path: &Path, language: &str, text: String) -> anyhow::Result<Option<u64>> {
        let uri = uri_of(path);
        let _syncing = self.syncing.lock().unwrap_or_else(|e| e.into_inner());
        let mut state = self.state();
        let before = state.published.get(&uri).copied().unwrap_or(0);
        let message = match state.opened.get(&uri) {
            Some((_, _, kept)) if *kept == text => return Ok(None),
            Some((version, _, _)) => {
                let version = version + 1;
                state
                    .opened
                    .insert(uri.clone(), (version, language.to_string(), text.clone()));
                Some(version)
            }
            None => {
                state
                    .opened
                    .insert(uri.clone(), (1, language.to_string(), text.clone()));
                None
            }
        };
        // Its state is the reader's too: none held while writing, only the
        // lock that keeps versions in order.
        drop(state);
        match message {
            None => self.give(
                "textDocument/didOpen",
                json!({"textDocument": {"uri": uri, "languageId": language, "version": 1, "text": text}}),
            )?,
            Some(version) => {
                self.give(
                    "textDocument/didChange",
                    json!({"textDocument": {"uri": uri, "version": version},
                        "contentChanges": [{"text": text}]}),
                )?;
                self.give("textDocument/didSave", json!({"textDocument": {"uri": uri}}))?;
            }
        }
        Ok(Some(before))
    }

    /// Tells it of the files under its root changed since last looked, as
    /// `scan` sees them now: created, changed and deleted
    /// (`workspace/didChangeWatchedFiles`). It's refused watching them
    /// itself, so a file it indexed but wasn't given is seen to change
    /// only so. The first look only takes them in, and a scan that had no
    /// time to see them all is left to the next call's.
    pub fn look(
        &self,
        scan: impl FnOnce() -> Option<HashMap<PathBuf, Seen>>,
    ) -> anyhow::Result<()> {
        let mut watched = self.watched.lock().unwrap_or_else(|e| e.into_inner());
        let Some(now) = scan() else {
            return Ok(());
        };
        let Some(before) = watched.replace(now.clone()) else {
            return Ok(());
        };
        // The kinds of change, as the protocol numbers them.
        const CREATED: u8 = 1;
        const CHANGED: u8 = 2;
        const DELETED: u8 = 3;
        let mut changes: Vec<(&PathBuf, u8)> = Vec::new();
        for (path, seen) in &now {
            match before.get(path) {
                None => changes.push((path, CREATED)),
                Some(was) if was != seen => changes.push((path, CHANGED)),
                Some(_) => {}
            }
        }
        changes.extend(
            before
                .keys()
                .filter(|path| !now.contains_key(*path))
                .map(|path| (path, DELETED)),
        );
        if changes.is_empty() {
            return Ok(());
        }
        changes.sort();
        let changes: Vec<Value> = changes
            .into_iter()
            .map(|(path, kind)| json!({"uri": uri_of(path), "type": kind}))
            .collect();
        self.give(
            "workspace/didChangeWatchedFiles",
            json!({"changes": changes}),
        )
    }

    /// Closes file `path`, gone from disk since it was given.
    pub fn close(&self, path: &Path) -> anyhow::Result<()> {
        let uri = uri_of(path);
        {
            // A file gone has no problems left to tell.
            let mut state = self.state();
            state.diagnostics.remove(&uri);
            if state.opened.remove(&uri).is_none() {
                return Ok(());
            }
        }
        self.give(
            "textDocument/didClose",
            json!({"textDocument": {"uri": uri}}),
        )
    }

    /// The language `path` was given as, if it was.
    pub fn language_of(&self, path: &Path) -> Option<String> {
        self.state()
            .opened
            .get(&uri_of(path))
            .map(|(_, language, _)| language.clone())
    }

    /// Sends notification `method` of a file already taken as given. Where
    /// it isn't sent, the server is stopped, since it would answer from a
    /// file it never got: the next call starts another.
    fn give(&self, method: &str, params: Value) -> anyhow::Result<()> {
        let given = self.notify(method, params);
        if let Err(err) = &given {
            {
                let mut state = self.state();
                if state.ended.is_none() {
                    state.ended = Some(format!("{err:#}"));
                }
            }
            self.shared.changed.notify_all();
            self.stop();
        }
        given
    }
}
