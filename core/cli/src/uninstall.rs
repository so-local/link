//! `lnk uninstall`: lnk and its modules always go; what they kept (your
//! agents, your files, your keys) goes only when you pick it, one part at a
//! time, since some of it can't be made again.

use std::{
    path::{Path, PathBuf},
    process::Stdio,
};

use link_format::{
    Command, Count, Done, Exit, Foreign, List, Name, Node, Note, Out, Path as Shown, Product,
    Prose, Question, Report, Section, Sentence, Tail, Tree, Value, WithinExt, cmd, phrase, prose,
    sentence,
};

use crate::{failed, registry::MODULES};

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
/// that doesn't answer it: it keeps nothing and runs nothing the core
/// knows of.
fn ask_module(program: &Path) -> Option<Keeper> {
    let output = link_secretive::process::command(program)
        .args(["uninstall", "--parts", "--json"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()
        .filter(|o| o.status.success())?;
    let kept = serde_json::from_slice(&output.stdout).ok()?;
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
        match parts.iter_mut().find(|p| p.name == part.name) {
            Some(merged) => {
                merged.paths.extend(paths);
                merged.keys.extend(part.keys.iter().cloned());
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
            }),
        }
    }
    parts.retain(|p| p.name != "rest" && p.name != "all");
    parts.push(Part {
        name: "rest".into(),
        about: "everything else of Link's: settings and files no module \
                claims, and what a removed module kept"
            .into(),
        paths: Vec::new(),
        keys: Vec::new(),
        first: Vec::new(),
    });
    parts
}

/// What in `dir` no path of `claimed` holds or is in, however deep: a
/// folder holding a claim is looked into, never taken whole. A link is
/// never followed.
fn unclaimed(dir: &Path, claimed: &[&PathBuf], rest: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        if claimed.iter().any(|c| path.starts_with(c)) {
            continue;
        }
        let holds_claim = claimed.iter().any(|c| c.starts_with(&path));
        let is_dir = entry.file_type().is_ok_and(|t| t.is_dir());
        match holds_claim && is_dir {
            true => unclaimed(&path, claimed, rest),
            false => rest.push(path),
        }
    }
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
            let claimed: Vec<&PathBuf> = self.parts.iter().flat_map(|p| &p.paths).collect();
            let mut rest = Vec::new();
            for root in [&self.settings, &self.files] {
                unclaimed(root, &claimed, &mut rest);
            }
            return rest;
        }
        self.parts[part]
            .paths
            .iter()
            .filter(|p| p.symlink_metadata().is_ok())
            .filter(|p| really_inside(p, &[&self.settings, &self.files]))
            .cloned()
            .collect()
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
        !self.paths(part).is_empty() || !self.keys(part).is_empty()
    }
}

/// The parts Link's modules keep, by name: one whose module is gone is
/// passed over, any other word refused.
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

/// The parts `words` name to keep (`agents`, `drive`, ...), comma- or
/// space-separated, of `parts`.
fn named(out: &mut Out, parts: &[Part], words: &[String]) -> Result<Vec<usize>, Report> {
    let mut chosen = Vec::new();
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
        let names: Vec<Value> = parts
            .iter()
            .map(|p| Value::from(Name::new("part", p.name.as_str())))
            .collect();
        // A word that's no part at all, a typo: refused before anything
        // goes, rather than uninstall and delete what was meant to stay.
        if found.is_none() && !known_parts().contains(word) {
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
        // One of Link's parts no installed module keeps (its module's
        // gone, what it kept then in `rest`): nothing by that name to keep.
        let Some(i) = found else {
            out.block(
                Report::warning(sentence!(
                    "No installed module keeps {}, so nothing is kept by that name.",
                    Foreign::new(word)
                ))
                .why(prose!("The parts are {}.", Value::List(names))),
            );
            continue;
        };
        if !chosen.contains(&i) {
            chosen.push(i);
        }
    }
    Ok(chosen)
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
    let exe = std::env::current_exe().within("finding the lnk binary")?;
    let exe = exe.canonicalize().unwrap_or(exe);
    let dir = exe.parent().within("finding lnk's folder")?;
    let program = |p: &str| dir.join(format!("lnk-{p}{}", std::env::consts::EXE_SUFFIX));
    let parts = modules_in(dir)
        .iter()
        .filter(|p| MODULES.iter().any(|(known, _)| known == p))
        .filter(|p| answers_uninstall(p))
        .filter_map(|p| ask_module(&program(p)))
        .flat_map(|keeper| keeper.kept.parts)
        .collect();
    Ok(link_core::uninstall::Kept {
        parts,
        ..Default::default()
    })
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
    let files = link_settings::try_link_dir().map_err(home)?;
    let exe = std::env::current_exe().within("finding the lnk binary")?;
    let exe = exe.canonicalize().unwrap_or(exe);
    let dir = exe.parent().within("finding lnk's folder")?.to_path_buf();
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
    let keepers: Vec<Keeper> = ours
        .iter()
        .filter(|p| answers_uninstall(p))
        .filter_map(|p| ask_module(&program(p)))
        .collect();
    let kept = Kept {
        parts: parts_of(&keepers, &[&settings, &files]),
        settings,
        files,
        runtime: link_files::layout::Root::Runtime.try_path().ok(),
        keys: link_keychain::accounts().map_err(|err| format!("{err:#}")),
    };
    let mut keeping = named(out, &kept.parts, keep)?;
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
            let keep = out.ask(
                Question::confirm(
                    sentence!("Keep {}?", Name::new("part", part.name.as_str())),
                    false,
                )
                .why(Prose::from(Sentence::adopt(&capitalized(&part.about)))),
            )?;
            if keep {
                keeping.push(i);
            }
        }
    }
    let chosen: Vec<usize> = here
        .iter()
        .copied()
        .filter(|i| !keeping.contains(i))
        .collect();
    // Nothing kept: Link's folders go whole, with whatever was written
    // since the parts were listed.
    let all = keeping.is_empty();

    // What goes for good, each part with its paths, `rest`'s too
    // (whatever else is in ~/Link and ~/.lnk, which may be the user's
    // own): named, so nothing goes unseen. One heading, one tree.
    if chosen.is_empty() {
        out.now(Note(sentence!(
            "Only the programs go: you kept every part, and reinstalling lnk picks them up."
        )));
    } else {
        let mut tree = Tree::new(sentence!("Nothing is deleted."));
        for &i in &chosen {
            let part = &kept.parts[i];
            let mut node = Node::new([Value::from(Name::new("part", part.name.as_str()))]);
            for path in kept.paths(i) {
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
    if !out.ask(Question::confirm(sentence!("Uninstall?"), false).yes(yes))? {
        out.block(Note(sentence!("Nothing was removed.")));
        return Ok(Done::shown());
    }

    // Each module, while it's still here: its services stop, since its
    // program is going, and what of it was picked goes (a harness with
    // everything of it outside its home). Another's `lnk-*` that answers
    // is only told to stop: none of its parts were offered.
    let foreign: Vec<Keeper> = if brew {
        Vec::new()
    } else {
        others
            .iter()
            .filter_map(|p| ask_module(&program(p)))
            .collect()
    };
    for (keeper, ours) in keepers
        .iter()
        .map(|k| (k, true))
        .chain(foreign.iter().map(|k| (k, false)))
    {
        let args = told(&keeper.kept.parts, &kept, &chosen, ours);
        let output = link_secretive::process::command(&keeper.program)
            .args(&args)
            .stdin(Stdio::null())
            .output();
        let failed = match output {
            Ok(output) if output.status.success() => None,
            Ok(output) => Some(String::from_utf8_lossy(&output.stderr).to_string()),
            Err(err) => Some(err.to_string()),
        };
        if let Some(said) = failed {
            out.block(module_failed(&keeper.program, &args, &said));
        }
    }
    // Root's copies of module programs, while their modules are still
    // here to remove them: the keeper goes once your secrets went.
    let root_left = crate::root_programs::leave(out, &exe, yes)?;
    delete_chosen(out, &kept, &chosen, all);

    let mut done = Done::shown();
    if cargo {
        // Cargo's own names for what it installed; what it doesn't track
        // (copied in by hand) goes here and now.
        let programs: Vec<String> = std::iter::once("lnk".to_string())
            .chain(modules.iter().map(|p| format!("lnk-{p}")))
            .collect();
        let listed = link_secretive::process::command("cargo")
            .args(["install", "--list"])
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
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
        for module in &modules {
            remove(out, &program(module));
        }
        remove(out, &exe);
        done = Done::success(sentence!("{} is uninstalled.", Product::new("lnk")));
    }
    // Last, once the programs are gone: whatever lnk or a module wrote
    // since (a log, an update note) goes with the folders.
    if all {
        wipe_roots(out, &kept);
    }
    if let Some(stays) = notices(&keepers, |kept| &kept.stays) {
        out.now(Section::new(phrase!("What Stays")).with(stays));
    }
    Ok(root_left.into_iter().fold(done, |done, command| {
        done.next(command, phrase!("remove root's copy and its service"))
    }))
}

/// `about` with its first letter a capital, as a question's why opens.
fn capitalized(about: &str) -> String {
    let mut chars = about.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(chars).collect()
    })
}

/// A module that failed to uninstall: its command, by the program's
/// name, and what it said, line by line as it printed them.
fn module_failed(program: &Path, args: &[String], said: &str) -> Report {
    let name = program.file_name().map_or_else(
        || program.display().to_string(),
        |n| n.to_string_lossy().into_owned(),
    );
    let command = Command::typed(std::iter::once(name).chain(args.iter().cloned()));
    Report::warning(sentence!("{} failed, and the uninstall went on.", command))
        .tail(Tail::last(said, 12))
}

/// What `uninstall` tells a module of `parts`: each of its parts in
/// `chosen`, the parts the person was shown and didn't keep, to delete,
/// as `--delete <part>`. A part never shown is never deleted. A module
/// from outside Link (`ours` false) is only told to stop.
fn told(
    parts: &[link_core::uninstall::Part],
    kept: &Kept,
    chosen: &[usize],
    ours: bool,
) -> Vec<String> {
    let picked = |name: &str| chosen.iter().any(|&i| kept.parts[i].name == name);
    let mut args = vec!["uninstall".to_string()];
    for part in parts.iter().filter(|_| ours) {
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
    // Folders left empty go too: ~/Link/Archive once its parts went.
    let archive = link_files::layout::Home::Archive.at(&kept.files);
    for root in [&archive, &kept.settings, &kept.files] {
        let _ = std::fs::remove_dir(root);
    }
}

/// Removes Link's two folders whole, and its runtime folder (sockets and
/// locks): with `--all` no file of Link's stays.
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

#[cfg(test)]
#[test]
fn repeated_channel_notices_are_shown_once() {
    let keepers: Vec<_> = [
        "The bridge stops.",
        "The bridge stops.",
        "Other services stop.",
        "",
    ]
    .into_iter()
    .map(|stops| Keeper {
        program: PathBuf::new(),
        kept: link_core::uninstall::Kept {
            stops: stops.into(),
            ..Default::default()
        },
    })
    .collect();
    let list = notices(&keepers, |kept| &kept.stops).unwrap();
    assert_eq!(
        link_format::render::block(&list.into(), &link_format::render::Ctx::plain()),
        "- The bridge stops.\n- Other services stop.\n"
    );
    assert!(notices(&keepers, |kept| &kept.stays).is_none());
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
