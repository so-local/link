//! `lnk uninstall`: lnk and its modules always go; what they kept (your
//! agents, your files, your keys) goes only when you pick it, one part at a
//! time, since some of it can't be made again.

mod holds;
use std::{
    path::{Path, PathBuf},
    process::Stdio,
};

use link_format::{
    Command, Count, Done, Exit, Foreign, List, Name, Node, Note, Out, Path as Shown, Product,
    Prose, Question, Report, Section, Sentence, Tree, Value, WithinExt, cmd, phrase, prose,
    sentence,
};

mod folders;
mod held;
mod together;
use folders::leave_no_folders;
use held::{
    deleting, keeps, left_behind, module_failed, outlasted, outlasts, outside, parted,
    program_name, stays, tell, undeleted, unfinished,
};
use together::{keep_unsaid, keep_used, used_by};

use crate::{changing::Changing, failed, registry::MODULES};

/// Something Link keeps, which `lnk uninstall` removes only when asked:
/// a part as the modules keeping it say (`lnk-<module> uninstall --parts
/// --json`), those of one name merged, or `rest`, what none claims.
struct Part {
    name: String,
    /// What removing it loses, for the question.
    about: String,
    paths: Vec<PathBuf>,
    /// Keychain accounts: exact, or a prefix ending in `/`.
    keys: Vec<String>,
    /// How to keep a copy first.
    first: Vec<String>,
    /// Where each credential it holds is, maybe outside Link's folders
    /// (the secrets keeper's store), where only its module deletes it.
    held: Vec<String>,
    /// Something that isn't Link's works in it: kept unless told not to.
    in_use: bool,
}

impl Part {
    fn owns_key(&self, account: &str) -> bool {
        self.keys.iter().any(|k| match k.strip_suffix('/') {
            Some(prefix) => account.starts_with(&format!("{prefix}/")),
            None => account == k,
        })
    }
}

/// An installed module that answers `uninstall`, and what it keeps.
struct Keeper {
    program: PathBuf,
    kept: link_core::uninstall::Kept,
}

/// What `program` keeps (`uninstall --parts --json`); none for a module
/// that doesn't answer it. What it can't list, it says itself. With `stays`,
/// what stays the person's elsewhere too.
fn ask_module(program: &Path, stays: bool) -> Option<Keeper> {
    let output = link_secretive::process::command(program)
        .args(["uninstall", "--parts", "--json"])
        .args(stays.then_some("--stays"))
        .stdin(Stdio::null())
        .output();
    let output =
        link_format::answered_aloud(&format!("ask {} what it keeps", program.display()), output)?;
    let kept = match serde_json::from_slice(&output.stdout) {
        Ok(kept) => kept,
        Err(why) => {
            link_format::aside_failed(&format!("read what {} keeps", program.display()), &why);
            return None;
        }
    };
    Some(Keeper {
        program: program.to_path_buf(),
        kept,
    })
}

/// Whether Link's module `module` answers `uninstall`, as its
/// `module.toml` declares with `[removal]`: only those are asked, so
/// listing what Link keeps starts none that keeps nothing. One naming no
/// part is asked too: its uninstall stops what it runs.
pub(crate) fn answers_uninstall(module: &str) -> bool {
    crate::registry::REGISTRY
        .get(module)
        .is_some_and(|declared| declared.removal.is_some())
}

/// Whether `path` is inside one of `roots`, not one of them, as written:
/// absolute, and without a `..` (which `starts_with` doesn't
/// resolve, so `~/.lnk/../../x` would pass).
fn written_inside(path: &Path, roots: &[&Path]) -> bool {
    use std::path::Component;
    path.components()
        .all(|c| matches!(c, Component::RootDir | Component::Normal(_)))
        && roots.iter().any(|r| path.starts_with(r) && path != *r)
}

/// Whether `path` is inside one of `roots` on disk: its folder, links
/// followed, is in one of theirs, so a link in the middle of the path
/// can't send a removal elsewhere. `path` itself is never followed.
fn really_inside(path: &Path, roots: &[&Path]) -> bool {
    let Some(parent) = path.parent().and_then(|p| p.canonicalize().ok()) else {
        return false;
    };
    roots
        .iter()
        .filter_map(|r| r.canonicalize().ok())
        .any(|r| parent.starts_with(r))
}

/// The parts `keepers` keep, merged by name in the order they come, then
/// `rest`. A path outside Link's two folders is left out: `rest` is only
/// ever what's in them.
fn parts_of(keepers: &[Keeper], roots: &[&Path]) -> Vec<Part> {
    let mut parts: Vec<Part> = Vec::new();
    for part in keepers.iter().flat_map(|k| &k.kept.parts) {
        let paths = part
            .paths
            .iter()
            .filter(|p| written_inside(p, roots))
            .cloned();
        let held = part.credentials.iter().map(|held| held.kept.clone());
        match parts.iter_mut().find(|p| p.name == part.name) {
            Some(merged) => {
                merged.paths.extend(paths);
                merged.keys.extend(part.keys.iter().cloned());
                merged.held.extend(held);
                merged.in_use |= part.in_use;
                merged
                    .first
                    .extend(Some(part.first.clone()).filter(|f| !f.is_empty()));
            }
            None => parts.push(Part {
                name: part.name.clone(),
                about: part.about.clone(),
                paths: paths.collect(),
                keys: part.keys.clone(),
                first: Some(part.first.clone())
                    .into_iter()
                    .filter(|f| !f.is_empty())
                    .collect(),
                held: held.collect(),
                in_use: part.in_use,
            }),
        }
    }
    parts.retain(|p| p.name != "rest" && p.name != "all");
    parts.push(Part {
        name: "rest".into(),
        about: "everything else of Link's: settings and files no module \
                claims, and what a module removed, or not answering, kept"
            .into(),
        paths: Vec::new(),
        keys: Vec::new(),
        first: Vec::new(),
        held: Vec::new(),
        in_use: false,
    });
    parts
}

/// Where Link keeps things, and what of each part is there.
struct Kept {
    parts: Vec<Part>,
    settings: PathBuf,
    files: PathBuf,
    /// Link's runtime folder, its sockets and locks: none where it can't
    /// be told.
    runtime: Option<PathBuf>,
    /// Link's Keychain items, or why they couldn't be listed.
    keys: Result<Vec<String>, String>,
}

impl Kept {
    fn rest(&self) -> usize {
        self.parts.len() - 1
    }

    /// The paths of `part` that exist, each inside Link's folders on disk.
    fn paths(&self, part: usize) -> Vec<PathBuf> {
        if part == self.rest() {
            return self.unclaimed().0;
        }
        self.parts[part]
            .paths
            .iter()
            .filter(|p| p.symlink_metadata().is_ok())
            .filter(|p| really_inside(p, &[&self.settings, &self.files]))
            .cloned()
            .collect()
    }

    /// What no part claims in Link's two folders, `rest`'s paths, and the
    /// folders holding a claimed path, walked into rather than taken: a
    /// folder holding a part's path (`~/.lnk/safe` holding the agents')
    /// is never `rest`'s whole, yet what else it holds (`~/.lnk/safe/link`)
    /// is. A link is never walked into.
    fn unclaimed(&self) -> (Vec<PathBuf>, Vec<PathBuf>) {
        let claimed: Vec<&PathBuf> = self.parts.iter().flat_map(|p| &p.paths).collect();
        let (mut rest, mut holders) = (Vec::new(), Vec::new());
        let mut todo = vec![self.settings.clone(), self.files.clone()];
        while let Some(folder) = todo.pop() {
            for entry in std::fs::read_dir(&folder).into_iter().flatten().flatten() {
                let path = entry.path();
                if claimed.iter().any(|c| path.starts_with(c)) {
                    continue;
                }
                let holds = claimed.iter().any(|c| c.starts_with(&path));
                let folder = entry.file_type().is_ok_and(|t| t.is_dir());
                match (holds, folder) {
                    (true, true) => {
                        holders.push(path.clone());
                        todo.push(path);
                    }
                    (true, false) => {}
                    (false, _) => rest.push(path),
                }
            }
        }
        (rest, holders)
    }

    /// The Keychain accounts of `part`.
    fn keys(&self, part: usize) -> Vec<String> {
        let Ok(keys) = &self.keys else {
            return Vec::new();
        };
        let rest = self.rest();
        let owner = |account: &str| self.parts[..rest].iter().position(|p| p.owns_key(account));
        keys.iter()
            .filter(|k| owner(k).unwrap_or(rest) == part)
            .cloned()
            .collect()
    }

    fn exists(&self, part: usize) -> bool {
        !self.paths(part).is_empty()
            || !self.keys(part).is_empty()
            || !self.parts[part].held.is_empty()
    }
}

/// The parts Link's modules keep, by name: any other word is refused.
fn known_parts() -> std::collections::BTreeSet<&'static str> {
    std::iter::once("rest")
        .chain(
            crate::registry::REGISTRY
                .values()
                .filter_map(|d| d.removal.as_ref())
                .flat_map(|r| r.parts.iter().map(String::as_str)),
        )
        .collect()
}

/// The parts of Link's modules but `answered` that left something in
/// Link's folders, `link` and `hidden`, or in `keys`: no one says which of
/// it is theirs, so it's in `rest`. A module may own its layout owner's
/// folder, and in any owner's the one of its name, as a harness does in
/// `~/.lnk/data/harnesses`.
fn unsaid(
    answered: &[&str],
    keys: &[String],
    link: &Path,
    hidden: &Path,
) -> std::collections::BTreeSet<&'static str> {
    use link_files::layout::{owner_folder, owners, part_root};
    let folders: Vec<(&str, PathBuf)> = owners()
        .iter()
        .flat_map(|(word, owner)| owner.parts.iter().map(move |part| (word, owner, *part)))
        .filter_map(|(word, owner, part)| {
            let folder = owner_folder(word, part).ok()?; // only a part it isn't in
            Some((
                owner.module.as_str(),
                part_root(part, link, hidden).join(folder),
            ))
        })
        .collect();
    let there = |path: &Path| path.symlink_metadata().is_ok();
    let left = |module: &str| {
        let key = format!("{module}/");
        keys.iter().any(|k| k.starts_with(&key))
            || folders.iter().any(|(owner, folder)| {
                (*owner == module && there(folder)) || there(&folder.join(module))
            })
    };
    crate::registry::REGISTRY
        .iter()
        .filter(|(module, _)| !answered.contains(&module.as_str()) && left(module))
        .filter_map(|(_, declared)| declared.removal.as_ref())
        .flat_map(|removal| removal.parts.iter().map(String::as_str))
        .collect()
}

/// The parts `words` name to keep (`agents`, `drive`, ...), comma- or
/// space-separated, of `parts`, and those no module here keeps, by name.
fn named(parts: &[Part], words: &[String]) -> Result<(Vec<usize>, Vec<String>), Report> {
    let mut chosen = Vec::new();
    let mut absent: Vec<String> = Vec::new();
    for word in words.iter().flat_map(|w| w.split([',', ' '])) {
        let word = word.trim();
        if word.is_empty() {
            continue;
        }
        let found = parts.iter().position(|p| p.name == word).or_else(|| {
            word.parse::<usize>()
                .ok()
                .filter(|n| (1..=parts.len()).contains(n))
                .map(|n| n - 1)
        });
        // A word that's no part at all, a typo: refused before anything
        // goes, rather than uninstall and delete what was meant to stay.
        if found.is_none() && !known_parts().contains(word) {
            let names = part_names(parts.iter().map(|p| p.name.as_str()));
            return Err(
                Report::error(sentence!("There is no part {}.", Foreign::new(word)))
                    .why(prose!("The parts are {}.", Value::List(names)))
                    .next(
                        cmd!("lnk uninstall --keep <part>"),
                        phrase!("keep one of them"),
                    )
                    .exit(Exit::Usage),
            );
        }
        match found {
            Some(i) if !chosen.contains(&i) => chosen.push(i),
            None if !absent.iter().any(|part| part == word) => absent.push(word.to_string()),
            _ => {}
        }
    }
    Ok((chosen, absent))
}

/// Parts, as an answer names them.
fn part_names<'a>(names: impl IntoIterator<Item = &'a str>) -> Vec<Value> {
    names
        .into_iter()
        .map(|name| Name::new("part", name).into())
        .collect()
}

/// The modules in lnk's folder `dir`: `lnk-<name>`, Link's and any other.
/// Only Link's own (in `MODULES`) are run before the user says yes.
fn modules_in(dir: &Path) -> Vec<String> {
    let mut modules: Vec<String> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().is_file())
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().to_string();
            let name = name
                .strip_suffix(std::env::consts::EXE_SUFFIX)
                .unwrap_or(&name);
            name.strip_prefix("lnk-").map(str::to_string)
        })
        .filter(|p| {
            !p.is_empty()
                && p.bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        })
        .collect();
    // Link's own in `MODULES`' order (the harness, which stops the agents,
    // first), then any other.
    modules.sort_by_key(|p| {
        (
            MODULES
                .iter()
                .position(|(known, _)| known == p)
                .unwrap_or(usize::MAX),
            p.clone(),
        )
    });
    modules
}

/// `lnk uninstall --parts --json`: what each of Link's installed modules
/// keeps, by part, as each says (`lnk-<module> uninstall --parts
/// --json`), one after another, unmerged. Only Link's own are asked, as
/// `lnk uninstall` asks them before its question: any other `lnk-*` is
/// someone else's program. Read by callers that need the installed data inventory.
pub fn parts() -> anyhow::Result<link_core::uninstall::Kept> {
    let exe = link_secretive::process::program().within("finding the lnk binary")?;
    let exe = exe.canonicalize().unwrap_or(exe);
    let dir = exe.parent().within("finding lnk's folder")?;
    Ok(parts_in(dir))
}

fn parts_in(dir: &Path) -> link_core::uninstall::Kept {
    let program = |p: &str| dir.join(format!("lnk-{p}{}", std::env::consts::EXE_SUFFIX));
    let parts = modules_in(dir)
        .iter()
        .filter(|p| MODULES.iter().any(|(known, _)| known == p))
        .filter(|p| answers_uninstall(p))
        .filter_map(|p| ask_module(&program(p), false))
        .flat_map(|keeper| keeper.kept.parts)
        .collect();
    link_core::uninstall::Kept {
        parts,
        ..Default::default()
    }
}

/// `lnk uninstall`: each module stops its services and deletes what of it
/// isn't kept, then whatever else of Link's isn't kept goes, then the
/// programs. Nothing stays that the person didn't name to keep.
pub fn uninstall(out: &mut Out, yes: bool, keep: &[String]) -> Result<Done, Report> {
    // Without HOME the machine and Link folders would be relative ones,
    // and whatever `./.lnk` or `./Link` is here would be deleted.
    let home = |err: anyhow::Error| {
        failed(
            sentence!(
                "Nothing was removed: HOME isn't set, so Link can't tell where its files are."
            ),
            err,
        )
    };
    let settings = link_files::try_installation_dir().map_err(home)?;
    // Without the map, one moved elsewhere would be left there unsaid.
    let files = link_settings::try_link_dir().map_err(|err| {
        crate::locations::unread_or(err, |err| {
            failed(
                sentence!("Nothing was removed: Link can't tell where your Link folder is."),
                err,
            )
        })
    })?;
    let exe = link_secretive::process::program().within("finding the lnk binary")?;
    let exe = exe.canonicalize().unwrap_or(exe);
    let dir = exe.parent().within("finding lnk's folder")?.to_path_buf();
    let changing = Changing::begin(cmd!("lnk uninstall"))?;
    let modules = modules_in(&dir);
    let cargo = dir.ends_with(".cargo/bin");
    let brew = exe.components().any(|c| c.as_os_str() == "Cellar");
    let program = |p: &str| dir.join(format!("lnk-{p}{}", std::env::consts::EXE_SUFFIX));
    // Only Link's own are asked what they keep before the question: any
    // other `lnk-*` here is someone else's program, run only once the
    // user has seen its name and said yes.
    let (ours, others): (Vec<&String>, Vec<&String>) = modules
        .iter()
        .partition(|p| MODULES.iter().any(|(known, _)| known == p));
    let mut answered: Vec<&str> = Vec::new();
    let keepers: Vec<Keeper> = ours
        .iter()
        .filter(|p| answers_uninstall(p))
        .map(|p| match ask_module(&program(p), true) {
            Some(keeper) => {
                answered.push(p);
                keeper
            }
            // One that can't say what it keeps is still told to stop.
            None => Keeper {
                program: program(p),
                kept: link_core::uninstall::Kept::default(),
            },
        })
        .collect();
    let kept = Kept {
        parts: parts_of(&keepers, &[&settings, &files]),
        settings,
        files,
        runtime: link_files::layout::Root::Runtime.try_path().ok(),
        keys: link_keychain::accounts().map_err(|err| format!("{err:#}")),
    };
    // Keys that couldn't be listed are never deleted.
    let unsaid = unsaid(
        &answered,
        kept.keys.as_deref().unwrap_or_default(),
        &kept.files,
        &kept.settings,
    );
    let (mut keeping, mut absent) = named(&kept.parts, keep)?;
    // One header, one list: what stops, and what goes from where.
    let mut intro = notices(&keepers, |kept| &kept.stops)
        .unwrap_or_else(|| List::new(sentence!("Nothing else stops.")));
    intro = intro.item(if brew {
        prose!("Homebrew removes lnk once Link's services stop.")
    } else if cargo {
        prose!(
            "{} and its {} go from {}, and {} finishes what cargo installed.",
            Product::new("lnk"),
            Count::new(ours.len() as u64, "module", "modules"),
            Shown::new(&dir),
            cmd!("cargo uninstall")
        )
    } else {
        prose!(
            "{} and its {} go from {}.",
            Product::new("lnk"),
            Count::new(ours.len() as u64, "module", "modules"),
            Shown::new(&dir)
        )
    });
    if !brew && !others.is_empty() {
        intro = intro.item(prose!(
            "{} aren't Link's, and each is told to uninstall first.",
            Value::List(
                others
                    .iter()
                    .map(|p| Value::from(Product::new(format!("lnk-{p}"))))
                    .collect()
            )
        ));
    }
    let intro = Section::new(phrase!("Uninstall Local Link")).with(intro);
    out.now(intro);
    // What's here to delete.
    let here: Vec<usize> = (0..kept.parts.len()).filter(|&i| kept.exists(i)).collect();
    if keeping.is_empty() && !yes && out.can_ask() && !here.is_empty() {
        // Everything goes unless kept: a heading over the questions, each
        // part's question saying what it holds.
        out.now(Section::new(phrase!("Choose What to Keep")));
        for &i in &here {
            let part = &kept.parts[i];
            // What's kept may be in `rest`, so it's kept with it, unasked:
            // a no couldn't be done.
            let undivided = |&i: &usize| unsaid.contains(kept.parts[i].name.as_str());
            let used = |&i: &usize| {
                !kept.parts[i].in_use && used_by(&kept.parts[i].name).any(|used| used == part.name)
            };
            // Empty folders are nothing to lose: deleted unasked, but for a
            // part kept unless you say, which is always asked about.
            if !kept.holds(i) && !part.in_use
                || i == kept.rest() && keeping.iter().any(undivided)
                || keeping.iter().any(used)
            {
                continue;
            }
            let mut about = capitalized(&part.about);
            if i == kept.rest() && !unsaid.is_empty() {
                let parts: Vec<&str> = unsaid.iter().copied().collect();
                about.push_str(&format!(
                    ". Some of these may be in it, as not every module that \
                     keeps them is installed and answers: {}",
                    parts.join(", ")
                ));
            }
            let keep = out.ask(
                Question::confirm(
                    sentence!("Keep {}?", Name::new("part", part.name.as_str())),
                    part.in_use,
                )
                .why(Prose::from(Sentence::adopt(&about))),
            )?;
            if keep {
                keeping.push(i);
            }
        }
    } else {
        // Never asked about, what something else works in stays.
        for &i in here.iter().filter(|&&i| kept.parts[i].in_use) {
            if !keeping.contains(&i) {
                keeping.push(i);
            }
            out.block(
                Report::warning(sentence!(
                    "{} is kept.",
                    Name::new("part", kept.parts[i].name.as_str())
                ))
                .why(Prose::from(Sentence::adopt(&capitalized(
                    &kept.parts[i].about,
                )))),
            );
        }
    }
    keep_used(out, &kept.parts, &here, &unsaid, &mut absent, &mut keeping);
    // What finishes this uninstall, should a module hold it up: what's kept
    // by name, as a number may be another part's then.
    let again: Vec<String> = ["lnk", "uninstall"]
        .into_iter()
        .chain(yes.then_some("--yes"))
        .chain(
            keeping
                .iter()
                .map(|&i| kept.parts[i].name.as_str())
                .chain(absent.iter().map(String::as_str))
                .flat_map(|name| ["--keep", name]),
        )
        .map(str::to_string)
        .collect();
    keep_unsaid(out, &kept.parts, &unsaid, &absent, &mut keeping);
    let mut chosen: Vec<usize> = here
        .iter()
        .copied()
        .filter(|i| !keeping.contains(i))
        .collect();
    // Nothing kept: Link's folders and runtime folder go whole, with
    // whatever was written since the parts were listed, and so does what
    // reinstalling needs of root's (a box's worker launcher), which an
    // uninstall keeping any of your data keeps.
    let all = keeping.is_empty();

    // What goes for good, each part with its paths, `rest`'s too (whatever
    // else is in ~/Link and ~/.lnk): named, so nothing goes unseen.
    if chosen.is_empty() {
        out.now(Note(sentence!(
            "Only the programs go: you kept every part, and reinstalling lnk picks them up."
        )));
    } else {
        let mut tree = Tree::new(sentence!("Nothing is deleted."));
        for &i in &chosen {
            let part = &kept.parts[i];
            let mut node = Node::new([Value::from(Name::new("part", part.name.as_str()))]);
            let paths = kept.paths(i);
            // One with nothing in Link's folders is shown where it is.
            if paths.is_empty() {
                let held: std::collections::BTreeSet<&String> = part.held.iter().collect();
                for at in held {
                    node = node.child(Node::new([Value::from(Foreign::new(at))]));
                }
            }
            for path in paths {
                node = node.child(Node::new([Value::from(Shown::new(path))]));
            }
            tree = tree.root(node);
        }
        out.now(Section::new(phrase!("Deleted for Good")).with(tree));
        let firsts = chosen.iter().flat_map(|&i| &kept.parts[i].first).fold(
            List::new(sentence!("Nothing to do first.")),
            |list, first| list.item(Prose::from(Sentence::adopt(first))),
        );
        if !firsts.items.is_empty() {
            out.now(Section::new(phrase!("Before You Go")).with(firsts));
        }
    }
    let kept_parts: Vec<Value> = here
        .iter()
        .filter(|i| !chosen.contains(i))
        .map(|&i| Value::from(Name::new("part", kept.parts[i].name.as_str())))
        .collect();
    if !kept_parts.is_empty() {
        out.now(Note(sentence!("Kept: {}.", Value::List(kept_parts))));
    }
    let among = |of: &[usize], name: &str| of.iter().any(|&i| kept.parts[i].name == name);
    let stays_by_name =
        |name: &str| among(&keeping, name) || absent.iter().any(|part| part == name);
    let keep = |needed: &str| {
        let kept = again.iter().filter(|word| *word != "--yes").cloned();
        kept.chain(["--keep".into(), needed.into()]).collect()
    };
    for part in parted(&keepers, stays_by_name, |name| among(&chosen, name), keep) {
        out.now(part);
    }
    if let Some(root) = crate::root_programs::kept(all) {
        out.now(root);
    }
    if !out.ask(Question::confirm(sentence!("Uninstall?"), false).yes(yes))? {
        out.block(Note(sentence!("Nothing was removed.")));
        return Ok(Done::shown());
    }

    // Each module, while it's still here, stops its services, since its
    // program is going: all before anything is deleted, so one that can't is
    // found while what it needs is there. Another's `lnk-*` is only told to stop.
    let foreign: Vec<Keeper> = if brew {
        Vec::new()
    } else {
        others
            .iter()
            .filter_map(|p| ask_module(&program(p), false))
            .collect()
    };
    let stop = ["uninstall".to_string()];
    for keeper in &foreign {
        if let Err(said) = tell(&keeper.program, &stop) {
            let module = Product::new(program_name(&keeper.program));
            out.block(
                module_failed(&keeper.program, &stop, &said)
                    .why(prose!("{} isn't Link's, so the uninstall doesn't wait for it: what it runs may still be there.", module)),
            );
        }
    }
    let mut held: Vec<&Keeper> = Vec::new();
    for keeper in &keepers {
        if let Err(said) = tell(&keeper.program, &stop) {
            out.block(stays(&keeper.program, &said));
            held.push(keeper);
        } else if let Some(why) = held::unsaid(keeper, stays_by_name, |name| among(&chosen, name)) {
            out.block(why);
            held.push(keeper);
        }
    }
    // One of Link's that can't stop, or can't delete a part, stays until it
    // can, for nothing else removes what it runs or knows why: its parts, those
    // it needs, `rest`, and every program, since one from outside may be needed.
    let spare = |chosen: &mut Vec<usize>, held: &[&Keeper]| {
        if !held.is_empty() {
            chosen.retain(|&i| i != kept.rest() && !keeps(held, &kept.parts[i].name));
        }
    };
    spare(&mut chosen, &held);
    // Then what of each was picked goes, a harness with everything of it
    // outside its home, and a part another needs after that one.
    let mut left: Vec<String> = Vec::new();
    let mut stayed: Vec<(PathBuf, String)> = Vec::new();
    for keeper in deleting(&keepers) {
        let args = told(&keeper.kept.parts, &kept, &chosen);
        let stays = held.iter().any(|one| std::ptr::eq(*one, keeper));
        if stays || args.len() <= 1 {
            continue;
        }
        match tell(&keeper.program, &args) {
            // A module that deleted its parts but still kept something it
            // couldn't take back here says so on success: kept for What
            // Stays rather than dropped with its success.
            Ok(said) if !said.trim().is_empty() => {
                stayed.push((keeper.program.clone(), said));
            }
            Ok(_) => {}
            Err(said) => {
                if let Some(names) = outside(&keeper.kept.parts, &args) {
                    out.block(outlasts(&keeper.program, &names, &said));
                    chosen.retain(|&i| !names.contains(&kept.parts[i].name));
                    left.extend(names);
                    continue;
                }
                out.block(undeleted(&keeper.program, &args, &said));
                held.push(keeper);
                spare(&mut chosen, &held);
            }
        }
    }
    let all = all && held.is_empty();
    // Root's copies of module programs, while their modules are still
    // here to remove them: the keeper goes once your secrets went.
    let root_left = match held.is_empty() {
        true => crate::root_programs::leave(out, &exe, yes, all)?,
        false => Vec::new(),
    };
    delete_chosen(out, &kept, &chosen, all);
    changing.sweep();

    let going: Vec<&String> = ours.into_iter().chain(others).collect();
    let mut done = Done::shown();
    if !held.is_empty() {
        // Every program stays, whoever installed it.
    } else if cargo {
        // Cargo's own names for what it installed; what it doesn't track
        // (copied in by hand) goes here and now.
        let programs: Vec<String> = std::iter::once("lnk".to_string())
            .chain(going.iter().map(|p| format!("lnk-{p}")))
            .collect();
        let listed = link_secretive::process::command("cargo")
            .args(["install", "--list"])
            .stdin(Stdio::null())
            .output();
        let listed = link_format::answered("list what cargo installed", listed)
            .map(|o| String::from_utf8_lossy(&o.stdout).to_string())
            .unwrap_or_default();
        let (crates, untracked) = cargo_crates(&listed, &programs);
        for program in &untracked {
            remove(out, &dir.join(program));
        }
        // Cargo installed the rest, so cargo removes it: a person asked
        // to uninstall, and has nothing left to type.
        let uninstall: Vec<String> = ["uninstall".to_string()]
            .into_iter()
            .chain(crates.clone())
            .collect();
        let removed = crates.is_empty()
            || link_secretive::process::command("cargo")
                .args(&uninstall)
                .stdin(Stdio::null())
                .output()
                .map_err(|err| err.to_string())
                .and_then(|o| match o.status.success() {
                    true => Ok(()),
                    false => Err(String::from_utf8_lossy(&o.stderr).to_string()),
                })
                .map_err(|said| out.block(module_failed(Path::new("cargo"), &uninstall, &said)))
                .is_ok();
        done = match removed {
            true => Done::success(sentence!("{} is uninstalled.", Product::new("lnk"))),
            false => done.next(
                Command::typed(std::iter::once("cargo".to_string()).chain(uninstall)),
                phrase!("finish removing lnk"),
            ),
        };
    } else if brew {
        out.block(Note(sentence!(
            "{} was installed with Homebrew.",
            Product::new("lnk")
        )));
        done = done.next(cmd!("brew uninstall lnk"), phrase!("finish removing lnk"));
    } else {
        for module in &going {
            remove(out, &program(module));
        }
        remove(out, &exe);
        done = Done::success(sentence!("{} is uninstalled.", Product::new("lnk")));
    }
    // The labels' copy beside them.
    if let Some(copy) = link_untrusted::copy_beside(&exe).filter(|copy| copy.exists()) {
        remove(out, &copy);
    }
    if held.is_empty() {
        leave_no_folders(out);
    }
    // Last, once the programs are gone: whatever lnk or a module wrote
    // since (a log, an update note) goes with the folders.
    if all {
        wipe_roots(out, &kept);
    }
    let listed = notices(&keepers, |kept| &kept.stays);
    if listed.is_some() || !stayed.is_empty() {
        let mut section = Section::new(phrase!("What Stays"));
        if let Some(list) = listed {
            section = section.with(list);
        }
        for (program, said) in &stayed {
            section = section.with(left_behind(program, said));
        }
        out.now(section);
    }
    if !held.is_empty() {
        return Err(unfinished(&held, again));
    }
    let done = root_left.into_iter().fold(done, |done, command| {
        done.next(command, phrase!("remove what root keeps of Link's"))
    });
    if !left.is_empty() {
        let mut report = outlasted(&left);
        report.next = done.next;
        return Err(report);
    }
    Ok(done)
}

/// `about` with its first letter a capital, as a question's why opens.
fn capitalized(about: &str) -> String {
    let mut chars = about.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(chars).collect()
    })
}

/// What `uninstall` tells a module of `parts`: each of its parts in
/// `chosen`, the parts the person was shown and didn't keep, to delete,
/// as `--delete <part>`. A part never shown is never deleted.
fn told(parts: &[link_core::uninstall::Part], kept: &Kept, chosen: &[usize]) -> Vec<String> {
    let picked = |name: &str| chosen.iter().any(|&i| kept.parts[i].name == name);
    let mut args = vec!["uninstall".to_string()];
    for part in parts {
        if picked(&part.name) && !args.contains(&part.name) {
            args.extend(["--delete".to_string(), part.name.clone()]);
        }
    }
    args
}

/// What the modules didn't take: what's left of each chosen part, and
/// `rest`, which no module claims. With `all`, the two folders and the
/// runtime folder go whole, so nothing a module or lnk wrote since
/// (settings, secrets, logs, an update note, a socket) is left; nothing
/// of Link's writes after this.
fn delete_chosen(out: &mut Out, kept: &Kept, chosen: &[usize], all: bool) {
    for &i in chosen {
        for path in kept.paths(i) {
            remove(out, &path);
        }
        for account in kept.keys(i) {
            if let Err(err) = link_keychain::delete(&account) {
                out.block(
                    Report::warning(sentence!(
                        "Couldn't remove the Keychain item {}.",
                        Product::new(format!("link:{account}"))
                    ))
                    .why(Prose::from(Sentence::adopt(&format!("{err:#}"))))
                    .cause(err),
                );
            }
        }
        out.block(Note(sentence!(
            "Deleted {}.",
            Name::new("part", kept.parts[i].name.as_str())
        )));
    }
    if let Err(err) = &kept.keys
        && !chosen.is_empty()
    {
        out.block(
            Report::warning(sentence!(
                "Couldn't list Link's Keychain items, so they stay."
            ))
            .why(Prose::from(Sentence::adopt(&format!(
                "{err}. Keychain Access shows them as link:…"
            )))),
        );
    }
    if all {
        wipe_roots(out, kept);
    }
    // Folders left empty go too: those that held a part's paths, deepest
    // first, and ~/Link/Archive once its parts went.
    let mut holders = kept.unclaimed().1;
    holders.sort_by_key(|folder| std::cmp::Reverse(folder.components().count()));
    for folder in &holders {
        // One something else is in, or gone already, is as it should be.
        if let Err(why) = std::fs::remove_dir(folder)
            && !matches!(
                why.kind(),
                std::io::ErrorKind::NotFound | std::io::ErrorKind::DirectoryNotEmpty
            )
        {
            link_format::aside_failed(&format!("remove {}", folder.display()), &why);
        }
    }
    let archive = link_files::layout::Home::Archive.at(&kept.files);
    for root in [&archive, &kept.settings, &kept.files] {
        // Left where something else is in it, and gone already, are as they should be.
        if let Err(why) = std::fs::remove_dir(root)
            && !matches!(
                why.kind(),
                std::io::ErrorKind::NotFound | std::io::ErrorKind::DirectoryNotEmpty
            )
        {
            link_format::aside_failed(&format!("remove {}", root.display()), &why);
        }
    }
}

/// Removes Link's two folders whole, and its runtime folder (sockets and
/// locks): with no part kept, no file of Link's stays.
fn wipe_roots(out: &mut Out, kept: &Kept) {
    for root in [&kept.settings, &kept.files]
        .into_iter()
        .chain(kept.runtime.as_ref())
    {
        remove(out, root);
    }
}

/// Each distinct module notice once, in discovery order, as a list.
fn notices(
    keepers: &[Keeper],
    notice: impl Fn(&link_core::uninstall::Kept) -> &str,
) -> Option<List> {
    let mut seen = std::collections::BTreeSet::new();
    let mut list = List::new(sentence!("No additional effects."));
    for keeper in keepers {
        let line = link_format::clean(notice(&keeper.kept));
        let line = line.trim();
        if !line.is_empty() && seen.insert(line.to_owned()) {
            list = list.item(Prose::from(Sentence::adopt(line)));
        }
    }
    (!list.items.is_empty()).then_some(list)
}

/// Removes `path`, a warning when it can't be.
fn remove(out: &mut Out, path: &Path) {
    if let Err(err) = link_core::uninstall::remove(path) {
        out.block(
            Report::warning(sentence!("Couldn't remove {}.", Shown::new(path)))
                .why(Prose::from(Sentence::adopt(&format!("{err}"))))
                .cause(anyhow::anyhow!("{err}")),
        );
    }
}

/// Of `programs`, the crates `cargo install --list` (`listed`) installed
/// them from, and the programs it doesn't track.
fn cargo_crates(listed: &str, programs: &[String]) -> (Vec<String>, Vec<String>) {
    let mut crates = Vec::new();
    let mut tracked = Vec::new();
    let mut current: Option<&str> = None;
    for line in listed.lines() {
        if line.starts_with(char::is_whitespace) {
            let program = line.trim();
            if let Some(name) = current
                && programs.iter().any(|p| p == program)
            {
                tracked.push(program.to_string());
                if !crates.iter().any(|c| c == name) {
                    crates.push(name.to_string());
                }
            }
        } else {
            current = line.split_whitespace().next();
        }
    }
    let untracked = programs
        .iter()
        .filter(|p| !tracked.contains(p))
        .cloned()
        .collect();
    (crates, untracked)
}

#[cfg(test)]
mod tests;
