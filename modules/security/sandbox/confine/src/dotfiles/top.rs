//! What a person's tools run from the top of a folder, by its name there.

use std::path::Path;

use super::{Entry, Kind, below_the_top, entry, hook_managers, names, one, push};
use crate::git_settings::is_repository;

/// What runs outside from the top of `folder`, whatever git's settings
/// say.
pub(super) fn at_the_top(folder: &Path) -> Vec<Entry> {
    let mut entries: Vec<Entry> = names()
        .iter()
        .map(|name| entry(folder, Path::new(name), Kind::Folder))
        .collect();
    itself(&mut entries, folder);
    for name in hook_managers() {
        let next = entry(folder, Path::new(name), Kind::File);
        // Through a link above it, only where it leads to one.
        if next.exists && (next.kind != Kind::Link || folder.join(name).symlink_metadata().is_ok())
        {
            let mut found = Vec::new();
            below_the_top(
                &mut found,
                folder,
                Path::new(name),
                Kind::File,
                &one(folder),
            );
            for next in found {
                push(
                    &mut entries,
                    Entry {
                        managed: true,
                        ..next
                    },
                );
            }
        }
    }
    lefthooks(&mut entries, folder);
    entries
}

/// What makes `folder` a repository itself, which git looks for where its
/// top has no `.git` that is one. With no HEAD it's none, and an empty
/// folder in its place keeps it so. With one, what git reads and runs from
/// it is kept, and the rest stays the sandbox's to write.
fn itself(entries: &mut Vec<Entry>, folder: &Path) {
    let names = &link_sandbox_contract::dot_files::get().repository;
    let git = folder.join(".git");
    if git.is_file() || is_repository(&git) {
        return;
    }
    let head = entry(folder, Path::new(&names.head), Kind::Folder);
    if matches!(head.kind, Kind::Folder | Kind::Unseen) {
        // A folder there is written in as before.
        let pin = head.exists && head.kind == Kind::Folder;
        return entries.push(Entry { pin, ..head });
    }
    // As a link it's read, and never leads to a program.
    if head.kind == Kind::File {
        entries.push(head);
    }
    let files = names.files.iter().chain([&names.commondir]);
    let made = files
        .map(|name| (name, Kind::File))
        .chain(names.folders.iter().map(|name| (name, Kind::Folder)))
        .map(|(name, kind)| entry(folder, Path::new(name), kind));
    let there = names
        .where_there
        .iter()
        .map(|name| entry(folder, Path::new(name), Kind::Folder))
        .filter(|entry| entry.exists);
    entries.extend(made.chain(there));
}

/// What else lefthook reads, where its settings are there: it takes the
/// first name of them that's there, and its second settings, read over
/// them, the same way. Where none of the second is there, the name it looks
/// for first is held empty, so it reads no other meanwhile. Where you keep
/// yours by another name, an empty one would turn it off. Every other name
/// that isn't there, its folders of scripts among them, is swept when the
/// run ends: lefthook would read it before yours, or with the empty one gone.
fn lefthooks(entries: &mut Vec<Entry>, folder: &Path) {
    let names = &link_sandbox_contract::dot_files::get().local_settings;
    let is = |rel: &Path, stem: &str| {
        let found = rel.file_stem().unwrap_or_default().to_string_lossy();
        found.trim_start_matches('.') == stem
    };
    let there = |stem: &str| {
        entries
            .iter()
            .any(|entry| entry.managed && entry.kind != Kind::Folder && is(&entry.rel, stem))
    };
    if !there(&names.main) {
        return;
    }
    let first = Path::new(&names.local);
    let stem = first.with_extension("");
    let stem = stem.to_string_lossy();
    let yours = there(&stem);
    for name in hook_managers().iter().map(Path::new) {
        if !is(name, &names.main) && !is(name, &stem) {
            continue;
        }
        let kind = match name.extension() {
            Some(_) => Kind::File,
            None => Kind::Folder,
        };
        let next = entry(folder, name, kind);
        if !next.exists && next.kind != Kind::Link {
            entries.push(Entry {
                managed: true,
                swept: yours || name != first,
                ..next
            });
        }
    }
}
