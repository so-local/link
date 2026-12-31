//! What was put where something is covered, or taken from there, while a
//! sandbox ran. A program can do either in the moment before a path is covered
//! again. Nothing tells its file from yours: both are of one user, made in one
//! folder. So each such path is named, whoever changed it.

use std::collections::BTreeSet;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use super::{Covered, Gets};

/// The paths covered again since the run started.
#[derive(Default)]
pub(super) struct Replaced(BTreeSet<PathBuf>);

impl Replaced {
    /// Notes that `one` was covered again: what there is to say of it, the
    /// first time.
    pub(super) fn note(&mut self, one: &Covered) -> Option<String> {
        // One held in place only: what matters in it is covered itself.
        if one.gets == Gets::Pinned || !self.0.insert(one.at.clone()) {
            return None;
        }
        Some(format!(
            "{} was replaced while this sandbox ran. A program can put its own file there in the \
             moment you save yours, so look at what's in it before you use it",
            one.at.display()
        ))
    }

    /// What there is to say of `covered` as the run ends.
    pub(super) fn last(&self, covered: &[Covered]) -> Vec<String> {
        let gone = |at: &Path| {
            let there = at.symlink_metadata();
            there.is_err_and(|err| err.kind() == ErrorKind::NotFound)
        };
        let (taken, put): (Vec<_>, Vec<_>) = covered
            .iter()
            .filter(|one| self.0.contains(&one.at) || one.holds)
            .map(|one| one.at.as_path())
            .partition(|at| gone(at));
        let put: Vec<_> = put.into_iter().filter(|at| self.0.contains(*at)).collect();
        let listed = |paths: &[&Path]| {
            let paths = paths.iter().map(|at| at.display().to_string());
            paths.collect::<Vec<_>>().join(", ")
        };
        let mut last = Vec::new();
        if !put.is_empty() {
            last.push(format!(
                "Before you use what's at these, look at what's in it. Each was replaced while \
                 this sandbox ran, by you or by its program: {}",
                listed(&put)
            ));
        }
        if !taken.is_empty() {
            last.push(format!(
                "These are gone, removed or renamed while this sandbox ran. If you didn't do that, \
                 look for each under another name, which a later run could open: {}",
                listed(&taken)
            ));
        }
        last
    }
}
