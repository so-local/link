//! What a listing passed over: too deep, or there and not readable.

use super::DEEPEST;

use crate::folder;

/// What a listing passed over, each by its path from the folder served:
/// nothing is known of what's there. Only the first few of each are named.
#[derive(Debug, Default, PartialEq)]
pub struct Passed {
    /// The first folders nested deeper than a walk goes ([`DEEPEST`]), and
    /// how many are.
    pub(super) deep: (Vec<String>, usize),
    /// The first there but not read, with why.
    pub(crate) named: Vec<(String, String)>,
    /// All of those, up to [`crate::limits::Limits::passed_max`].
    unread: std::collections::HashSet<String>,
    /// Whether there are more: then nothing not listed is known to be gone.
    more: bool,
}

/// How many of what a listing passed over are named.
pub(crate) const NAMED: usize = 5;

/// `path`, its middle left out when it's long: what a call's answer names.
pub(crate) fn short(path: &str) -> String {
    let most = crate::limits::limits().notice_path_characters;
    let length = path.chars().count();
    if length <= most {
        return path.to_string();
    }
    let part = |from: usize, many: usize| path.chars().skip(from).take(many).collect::<String>();
    let end = most / 2;
    format!("{}...{}", part(0, most - end), part(length - end, end))
}

impl Passed {
    /// Whether `path`, or a folder it's in, couldn't be read: not listed,
    /// and not gone either.
    pub(crate) fn unread(&self, path: &str) -> bool {
        let folders = path.match_indices('/').map(|(at, _)| &path[..at]);
        self.more
            || (!self.unread.is_empty() && folders.chain([path]).any(|at| self.unread.contains(at)))
    }

    /// Whether everything there was read.
    pub(crate) fn whole(&self) -> bool {
        self.unread.is_empty()
    }

    /// `path` is there, and can't be read: `why`.
    pub(super) fn pass(&mut self, path: &str, why: &std::io::Error) {
        if self.unread.len() >= crate::limits::limits().passed_max {
            self.more = true;
        } else if self.unread.insert(path.to_string()) && self.named.len() < NAMED {
            self.named.push((path.to_string(), why.to_string()));
        }
    }

    /// What opening or listing the folder at `path` gave: none for one
    /// that isn't there, or was swapped for a link; none for one that
    /// can't be read, which is noted.
    pub(super) fn reach<T>(&mut self, path: &str, reached: std::io::Result<T>) -> Option<T> {
        match reached {
            Ok(reached) => Some(reached),
            Err(err) if folder::refused(&err) => None,
            Err(err) => {
                self.pass(path, &err);
                None
            }
        }
    }

    /// What memory says of them: the first few of each, and how many more.
    pub(crate) fn notices(&self) -> Vec<String> {
        let (deep, all) = &self.deep;
        let deeper = |at: String| {
            format!("{at} is nested deeper than {DEEPEST} folders: nothing in it is indexed")
        };
        let mut said: Vec<String> = deep.iter().map(|at| deeper(short(at))).collect();
        said.extend(more(*all, deep.len()).map(deeper));
        said.extend(
            self.named
                .iter()
                .map(|(at, why)| unread_said(&short(at), &format!(" ({why})"))),
        );
        let others = more(self.unread.len(), self.named.len());
        said.extend(others.map(|others| {
            let least = if self.more { "at least " } else { "" };
            unread_said(&format!("{least}{others}"), "")
        }));
        said
    }
}

/// How many more than the `named` there are of `all`, in words.
pub(crate) fn more(all: usize, named: usize) -> Option<String> {
    match all.saturating_sub(named) {
        0 => None,
        1 => Some("1 more".into()),
        others => Some(format!("each of {others} more")),
    }
}

fn unread_said(at: &str, why: &str) -> String {
    format!("{at} can't be read{why}: what was indexed in it is found as it was")
}
