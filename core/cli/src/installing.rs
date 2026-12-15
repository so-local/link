//! `lnk up` and `lnk module add` and `remove`: which modules go with and
//! need which, choosing them, installing and removing them.

use link_format::{Exit, Note, Question, Refuser};

use super::*;
use crate::offers::it_or_them;

mod why;
use why::reasons;

/// Required and recommended module edges come from their owning declarations.
#[cfg(test)]
fn needs_when(module: &str) -> Vec<&'static str> {
    registry::declared_modules(module)
}

pub(super) fn goes_with(module: &str) -> &'static [(&'static str, &'static str)] {
    registry::recommends(module)
}

/// `modules`, a use's, with what goes with each, without repeats: what
/// `lnk up` takes.
pub(super) fn with_goes_with<'a>(modules: &[&'a str]) -> Vec<&'a str> {
    // Recommendations are offered separately; they never select themselves.
    modules.to_vec()
}

/// `names`, each a module Link knows, with what they need (and what that
/// needs), each before the module needing it, without repeats.
fn with_needs<'a>(names: &[&'a str]) -> anyhow::Result<Vec<&'a str>> {
    link_component::required_programs(&registry::REGISTRY, names)
}

/// The names of `USES`, as a list value: "agents, models and ...".
pub(super) fn uses() -> Value {
    Value::List(
        USES.iter()
            .map(|(name, ..)| Value::from(Name::new("use", *name)))
            .collect(),
    )
}

/// Which of `USES` `words` name: numbers from the list, or names.
fn picks(words: &[&str]) -> Result<Vec<usize>, Report> {
    let mut picked = Vec::new();
    for word in words
        .iter()
        .flat_map(|w| w.split([' ', ',']))
        .filter(|w| !w.is_empty())
    {
        let index = match word.parse::<usize>() {
            Ok(n) if (1..=USES.len()).contains(&n) => n - 1,
            _ => USES
                .iter()
                .position(|(name, ..)| *name == word || name.trim_end_matches('s') == word)
                .ok_or_else(|| {
                    Report::error(sentence!(
                        "{} isn't one of the choices.",
                        format::Foreign::new(word)
                    ))
                    .why(prose!("The choices are {}.", uses()))
                    .next(cmd!("lnk up <use>"), phrase!("set one of them up"))
                    .exit(Exit::Usage)
                })?,
        };
        if !picked.contains(&index) {
            picked.push(index);
        }
    }
    Ok(picked)
}

/// The menu of `USES`, one a row, numbered.
fn menu() -> Table {
    let mut menu = Table::new(
        ["#", "Use", "About", "State"],
        sentence!("There are no uses."),
    )
    .right(0);
    for (i, (name, about, modules, _)) in USES.iter().enumerate() {
        let installed = modules
            .iter()
            .all(|p| link_core::installed_module(p).is_some());
        menu.row([
            Value::from(i + 1),
            Value::from(Name::new("use", *name)),
            Value::from(about.to_string()),
            Value::from(match installed {
                true => crate::Installed::Yes,
                false => crate::Installed::No,
            }),
        ]);
    }
    menu
}

/// `lnk up`: each word a use (`agents`), and with none, in a terminal,
/// the choice of uses, which `lnk module add` never offers: it needs a
/// name.
pub(super) async fn up(out: &mut Out, names: &[String]) -> Result<Done, Report> {
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let chosen = if !names.is_empty() {
        resolve(&names)?
    } else if everything_installed()? {
        (0..USES.len()).collect()
    } else if out.can_ask() {
        out.now(Section::new(phrase!("Set Up Local Link")).with(menu()));
        let numbers: Vec<String> = (1..=USES.len()).map(|n| n.to_string()).collect();
        let answer = out.ask(
            Question::text(sentence!("Pick any ({}).", numbers.join(", "))).default("defaults"),
        )?;
        match answer.trim() {
            "defaults" => registry::default_choices(),
            answer => picks(&[answer])?,
        }
    } else {
        return Err(Report::error(sentence!(
            "There's no terminal to ask in, so say what to set up."
        ))
        .why(prose!(
            "Name one or more uses after lnk up: the uses are {}.",
            uses()
        ))
        .next(cmd!("lnk up <use>"), phrase!("set one of the uses up"))
        .next(cmd!("lnk module list"), phrase!("see the modules"))
        .exit(Exit::Usage));
    };
    let wanted: Vec<(&str, Option<usize>)> = chosen
        .iter()
        .flat_map(|i| USES[*i].2.iter().map(|m| (*m, Some(*i))))
        .collect();
    let roots: Vec<&str> = wanted.iter().map(|(m, _)| *m).collect();
    let mut done = match missing(&with_goes_with(&roots))?.is_empty() {
        true => Done::success(sentence!(
            "Everything for {} is installed.",
            Value::List(
                chosen
                    .iter()
                    .map(|i| Value::from(Name::new("use", USES[*i].0)))
                    .collect()
            )
        )),
        false => {
            let done = install(out, &wanted).await?;
            absorb(out, done);
            Done::shown()
        }
    };
    for i in &chosen {
        let (next, why) = USES[*i].3;
        done = done.next(
            lnk_command(next.trim_start_matches("lnk ").split_whitespace()),
            link_format::Phrase::from(why),
        );
    }
    Ok(done)
}

/// `lnk module add`: each word a module Link knows (`slack`), and each
/// `--url` a module from outside Link.
pub(super) async fn add_modules(
    out: &mut Out,
    names: &[String],
    urls: &[String],
    options: &outside::AddOptions,
) -> Result<Done, Report> {
    let mut modules = Vec::new();
    for word in names
        .iter()
        .flat_map(|w| w.split([' ', ',']))
        .filter(|w| !w.is_empty())
    {
        if registry::REGISTRY.contains_key(word) {
            if !modules.contains(&word) {
                modules.push(word);
            }
        } else if outside::is_url(word) {
            return Err(Report::error(sentence!(
                "{} is a module from outside Link: give it as --url.",
                format::Foreign::new(word)
            ))
            .next(
                cmd!("lnk module add --url <url>"),
                phrase!("add it by its URL"),
            )
            .exit(Exit::Usage));
        } else {
            return Err(Report::error(sentence!(
                "{} isn't a module Link knows.",
                format::Foreign::new(word)
            ))
            .next(cmd!("lnk module list"), phrase!("see the modules"))
            .exit(Exit::Usage));
        }
    }
    if let Some(url) = urls.iter().find(|u| !outside::is_url(u)) {
        return Err(Report::error(sentence!(
            "{} isn't a GitHub URL.",
            format::Foreign::new(url)
        ))
        .next(
            cmd!("lnk module add <module>"),
            phrase!("add a module of Link's by name"),
        )
        .exit(Exit::Usage));
    }
    if !modules.is_empty() {
        let named: Vec<(&str, Option<usize>)> = with_goes_with(&modules)
            .into_iter()
            .map(|m| (m, None))
            .collect();
        let done = install(out, &named).await?;
        absorb(out, done);
    }
    if !urls.is_empty() {
        let (_, dir) = install_dir()?;
        for url in urls {
            let (_, done) = outside::add(out, url, options, &dir).await?;
            absorb(out, done);
        }
    }
    Ok(Done::shown())
}

/// The uses `names` name: a use's name (`agents`), else its singular
/// (`box`) or its number.
fn resolve(names: &[&str]) -> Result<Vec<usize>, Report> {
    let mut chosen = Vec::new();
    for word in names
        .iter()
        .flat_map(|w| w.split([' ', ',']))
        .filter(|w| !w.is_empty())
    {
        if let Some(i) = USES.iter().position(|(name, ..)| *name == word) {
            chosen.push(i);
        } else {
            let i = picks(&[word]).map_err(|_| {
                Report::error(sentence!("{} isn't a use.", format::Foreign::new(word)))
                    .why(prose!("The uses are {}.", uses()))
                    .next(cmd!("lnk module add <module>"), phrase!("add a module"))
                    .exit(Exit::Usage)
            })?;
            chosen.extend(i);
        }
    }
    chosen.dedup();
    Ok(chosen)
}

/// Where lnk and its modules live: `lnk`'s own folder.
pub(super) fn install_dir() -> Result<(PathBuf, PathBuf), Report> {
    let exe = std::env::current_exe().within("finding the lnk binary")?;
    let exe = exe.canonicalize().unwrap_or(exe);
    if exe.components().any(|c| c.as_os_str() == "Cellar") {
        return Err(Report::refusal(
            Refuser::Policy("homebrew".into()),
            sentence!(
                "{} was installed with Homebrew, so brew changes it.",
                Product::new("lnk")
            ),
        )
        .next(
            cmd!("brew list lnk"),
            phrase!("see what Homebrew installed"),
        ));
    }
    let dir = exe.parent().within("finding lnk's folder")?.to_path_buf();
    Ok((exe, dir))
}

/// The options of `lnk module add`, which are for a module from outside
/// Link only.
pub(super) fn add_options(
    urls: &[String],
    yes: bool,
    signer: Option<String>,
) -> Result<outside::AddOptions, Report> {
    let options = outside::AddOptions { yes, signer };
    let urls = urls.len();
    if urls == 0 && (options.yes || options.signer.is_some()) {
        return Err(Report::error(sentence!(
            "The flags --yes and --signer are for a module from outside Link."
        ))
        .next(
            cmd!("lnk module add --url <url> --yes"),
            phrase!("add one, trusting its key"),
        )
        .exit(Exit::Usage));
    }
    if options.signer.is_some() && urls != 1 {
        return Err(Report::error(sentence!(
            "The flag --signer goes with one module from outside Link."
        ))
        .next(
            cmd!("lnk module add --url <url> --signer <key>"),
            phrase!("add one with its key"),
        )
        .exit(Exit::Usage));
    }
    Ok(options)
}

/// `names` and what they need, each a module Link knows, that aren't
/// installed in `lnk`'s own folder as this `lnk`'s release: what `lnk
/// module add` installs. A program of the same name elsewhere on the PATH,
/// such as a build from source, isn't installed
/// ([`link_core::installed_module`]), and one of another release, as
/// installing a newer `lnk` over an older install leaves, is installed
/// again. A `lnk` built from source compares sources, not versions.
pub(super) fn missing<'a>(names: &[&'a str]) -> anyhow::Result<Vec<&'a str>> {
    let current = link_version::version();
    let released = link_core::CHECKOUT.is_none();
    Ok(stale(
        with_needs(names)?,
        link_core::installed_module,
        |path| released.then(|| version_of(path).ok()),
        &current,
    ))
}

/// Of `modules`, each not `installed`, or installed as a release other
/// than `current`, as `version` says of its program: one whose version
/// can't be read is installed again. `version` answers `None` only where
/// versions aren't compared (a build from source).
fn stale<'a>(
    modules: Vec<&'a str>,
    installed: impl Fn(&str) -> Option<std::path::PathBuf>,
    version: impl Fn(&Path) -> Option<Option<link_version::Version>>,
    current: &link_version::Version,
) -> Vec<&'a str> {
    modules
        .into_iter()
        .filter(|module| match installed(module) {
            None => true,
            Some(path) => match version(&path) {
                None => false,
                Some(found) => found.as_ref() != Some(current),
            },
        })
        .collect()
}

/// Whether every module of every use is installed, as this `lnk`'s
/// release: then `lnk up` has nothing to ask.
fn everything_installed() -> Result<bool, Report> {
    let all: Vec<&str> = USES
        .iter()
        .flat_map(|(_, _, ids, _)| ids.iter().copied())
        .collect();
    Ok(missing(&all)?.is_empty())
}

/// `lnk module add`: the modules not installed yet, and what they need,
/// from this lnk's own (signed) release, into lnk's folder; a `lnk` built
/// from source installs them from its checkout, as `lnk up --source` does.
pub(super) async fn add(out: &mut Out, names: &[&str]) -> Result<Done, Report> {
    let named: Vec<(&str, Option<usize>)> = names.iter().map(|m| (*m, None)).collect();
    install(out, &named).await
}

/// [`add`], each module of `wanted` with the use it was chosen for, if
/// any: what's installed is said first, a row each with why.
async fn install(out: &mut Out, wanted: &[(&str, Option<usize>)]) -> Result<Done, Report> {
    let names: Vec<&str> = wanted.iter().map(|(m, _)| *m).collect();
    let names = names.as_slice();
    let wanted_now = missing(names)?;
    if wanted_now.is_empty() {
        return Ok(Done::success(match names {
            [one] => sentence!("The {} module is installed.", module_name(one)),
            _ => sentence!("The modules {} are installed.", modules_value(names)),
        }));
    }
    out.now(
        Section::new(phrase!("Installing {} Modules", wanted_now.len()))
            .with(reasons(wanted, &wanted_now).within("reading why each module is installed")?),
    );
    let wanted = wanted_now;
    if let Some(checkout) = link_core::CHECKOUT {
        return source::install(out, &from_checkout(&checkout.root(), &wanted)?);
    }
    let (_, dir) = install_dir()?;
    let version = link_version::version();
    let base = release::base(&release::Source::here()?, Some(&version))?;
    let release = match Release::open(&base, &release::trusted_signers()).await {
        Ok(release) => release,
        Err(err) => {
            return Err(failed(
                sentence!(
                    "Nothing was installed: there is no signed lnk {} release to install {} from.",
                    Version::new(version.to_string()),
                    modules_value(&wanted)
                ),
                err,
            )
            .next(
                cmd!("lnk module list"),
                phrase!("see which modules are installed"),
            ));
        }
    };
    let work = dir.join(format!("lnk-install-{}", std::process::id()));
    std::fs::create_dir_all(&work).within("making a folder to install in")?;
    let result = async {
        // Any signed release could sit under this tag (someone with the
        // releases repo can move it), so check it is this lnk's version:
        // its signed VERSION file, and each program's own `--version`.
        release::check_installable(release.version().await?, Some(&version), None)?;
        let mut steps = format::Steps::new(wanted.len());
        for module in &wanted {
            out.step(
                &mut steps,
                phrase!("Installing the {} module", module_name(module)),
            );
            let asset = release::program_asset(module)?;
            let archive = release.get(&asset).await?;
            release::unpack(&archive, &asset, &work)?;
            let name = format!("lnk-{module}");
            let found =
                version_of(&work.join(&name)).within(format!("checking lnk-{module}'s version"))?;
            ensure!(
                found == version,
                "the release under v{version} has lnk-{module} {found}; not installing it"
            );
            release::put(&work.join(&name), &dir.join(&name))?;
        }
        anyhow::Ok(())
    }
    .await;
    let _ = std::fs::remove_dir_all(&work);
    result.map_err(|err| {
        failed(sentence!("Installing modules failed."), err).next(
            cmd!("lnk module list"),
            phrase!("see which modules are installed"),
        )
    })?;
    Ok(Done::success(match wanted.as_slice() {
        [one] => sentence!(
            "Installed the {} module, signature and checksum verified.",
            module_name(one)
        ),
        _ => sentence!(
            "Installed {} modules, signature and checksum verified.",
            Value::from(wanted.len())
        ),
    })
    .changed(phrase!("Installed in"), Shown::new(&dir))
    .next(cmd!("lnk module list"), phrase!("see the modules")))
}

/// The `lnk up --source` that installs `wanted` from `checkout`, the one
/// this `lnk` was built from; if it's gone (moved or deleted), the
/// command, with where it was, for one run from where it is now.
fn from_checkout(checkout: &Path, wanted: &[&str]) -> Result<cli::CoreUpArgs, Report> {
    let module: Vec<String> = wanted.iter().map(|p| p.to_string()).collect();
    if !checkout.join("Cargo.toml").is_file() {
        return Err(Report::error(sentence!(
            "Nothing was installed: this lnk is built from source, and its checkout isn't at {} any more.",
            Shown::new(checkout)
        ))
        .next(
            cmd!(
                "lnk up --source {} --module {}",
                checkout.display().to_string(),
                module.join(",")
            ),
            phrase!("install {} from the checkout, wherever it is now", it_or_them(wanted.len())),
        )
        .exit(Exit::NotInstalled));
    }
    Ok(cli::CoreUpArgs {
        source: vec![checkout.to_path_buf()],
        module,
        ..cli::CoreUpArgs::default()
    })
}

/// `lnk module remove`: the modules named and what needs them (the
/// reverse of [`needs`]: it can't run without them), each told first
/// (`lnk-<module> uninstall`) so its services stop; what they keep stays.
pub(super) fn remove(out: &mut Out, names: &[&str]) -> Result<Done, Report> {
    let (ours, others): (Vec<&str>, Vec<&str>) = names
        .iter()
        .partition(|n| MODULES.iter().any(|(p, _)| p == *n));
    let (_, dir) = install_dir()?;
    let mut pinned = match others.is_empty() {
        true => outside::Pinned::default(),
        false => outside::Pinned::load()?,
    };
    // Any other: one added from outside Link, or one in lnk's folder.
    for name in &others {
        let valid = name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
        let there = pinned.modules.contains_key(*name) || dir.join(format!("lnk-{name}")).is_file();
        if !there && let Some(retired) = retired(name) {
            return Err(retired);
        }
        if !valid || !there {
            with_needs(&[name])?; // says which there are
        }
    }
    let mut removed: Vec<&str> = Vec::new();
    for name in &others {
        let path = dir.join(format!("lnk-{name}"));
        if path.is_file() {
            let kept = stop_outside(&path).map_err(|err| stopping(name, err))?.kept;
            crate::running_programs::end(&path);
            std::fs::remove_file(&path).within(format!("removing {}", path.display()))?;
            removed.push(name);
            if !kept.is_empty() {
                out.block(Note(sentence!(
                    "Its {} stay: adding it again uses them, {} deletes them.",
                    Value::List(kept.iter().map(|k| Value::from(k.as_str())).collect()),
                    cmd!("lnk uninstall")
                )));
            }
        }
        if pinned.modules.remove(*name).is_some() {
            pinned.save()?;
            out.block(Note(sentence!(
                "{} no longer trusts {}'s key.",
                Product::new("lnk"),
                module_name(name)
            )));
        }
    }
    if !ours.is_empty() {
        for module in with_dependents(&ours) {
            let path = dir.join(format!("lnk-{module}"));
            match (path.is_file(), link_core::find_module(module)) {
                (true, _) => {
                    // A module that can't stop keeps its program, else its
                    // services would run on with nothing left to stop them.
                    // One that declares no removal keeps and runs nothing.
                    let kept = match crate::uninstall::answers_uninstall(module) {
                        true => {
                            stop_module(&path)
                                .map_err(|err| stopping(module, err))?
                                .kept
                        }
                        false => Vec::new(),
                    };
                    crate::running_programs::end(&path);
                    std::fs::remove_file(&path).within(format!("removing {}", path.display()))?;
                    removed.push(module);
                    if !kept.is_empty() {
                        out.block(Note(sentence!(
                            "Its {} stay: {} uses them again, {} deletes them.",
                            Value::List(kept.iter().map(|k| Value::from(k.as_str())).collect()),
                            module_add(&[module]),
                            cmd!("lnk uninstall")
                        )));
                    }
                }
                (false, Some(elsewhere)) => out.block(Note(sentence!(
                    "The {} module at {} isn't in lnk's folder; remove it yourself.",
                    module_name(module),
                    Shown::new(elsewhere)
                ))),
                (false, None) => {}
            }
        }
    }
    Ok(match removed.as_slice() {
        [] => {
            out.block(Note(sentence!(
                "Nothing was removed: none of those modules is installed here."
            )));
            Done::shown().next(cmd!("lnk module list"), phrase!("see which are installed"))
        }
        [one] => Done::success(sentence!("Removed the {} module.", module_name(one))),
        more => Done::success(sentence!("Removed the modules {}.", modules_value(more))),
    })
}

/// The refusal of a module's name the release renamed or removed, where
/// nothing of it is left in lnk's folder: what history says of it. One an
/// upgrade couldn't stop is still there, and `remove` takes it.
fn retired(name: &str) -> Option<Report> {
    let history = &link_cli::history::HISTORY;
    if let Some(renamed) = history.renamed.iter().find(|r| r.module == name) {
        let now = history.name(name).unwrap_or(&renamed.now);
        return Some(
            Report::error(format::Sentence::adopt(&link_format::clean(
                &renamed.message(now),
            )))
            .exit(Exit::Usage)
            .next(
                lnk_command(["module", "remove", now]),
                phrase!("by its name today"),
            ),
        );
    }
    let removed = history.removed.iter().find(|r| r.module == name)?;
    Some(
        Report::error(format::Sentence::adopt(&link_format::clean(
            &removed.message(),
        )))
        .exit(Exit::Usage),
    )
}

/// A module that couldn't stop what it runs, so it stays.
fn stopping(module: &str, err: anyhow::Error) -> Report {
    failed(
        sentence!(
            "The {} module couldn't stop what it runs, so it stays.",
            module_name(module)
        ),
        err,
    )
    .next(cmd!("lnk module list"), phrase!("see what is installed"))
}

/// `names` with every module needing one of them, the modules needing
/// them first, without repeats.
fn with_dependents<'a>(names: &[&'a str]) -> Vec<&'a str> {
    let mut all: Vec<&'a str> = Vec::new();
    for name in names {
        for (module, _) in MODULES.iter() {
            let needed = with_needs(&[module]).unwrap_or_default();
            if *module != *name && needed.contains(name) && !all.contains(module) {
                all.push(module);
            }
        }
    }
    for name in names {
        if !all.contains(name) {
            all.push(name);
        }
    }
    all
}

/// What a module told it's going ([`stop_module`]) said: the names of
/// the parts it keeps that are there, and what stopping it stopped, for
/// the user, as the module says it, empty when it says nothing.
pub(super) struct Stopped {
    pub kept: Vec<String>,
    pub stops: String,
}

/// What module `program` keeps (`uninstall --parts --json`), none when it
/// doesn't answer.
fn parts(program: &std::path::Path) -> Option<link_core::uninstall::Kept> {
    link_secretive::process::ours(program)
        .args(["uninstall", "--parts", "--json"])
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| serde_json::from_slice::<link_core::uninstall::Kept>(&o.stdout).ok())
}

/// What runs module `program` now (`uninstall --parts --json`'s
/// `running`), none when it doesn't answer.
pub(super) fn running(program: &std::path::Path) -> Vec<link_core::uninstall::Running> {
    parts(program).map(|kept| kept.running).unwrap_or_default()
}

/// Tells module `program` it's going (`uninstall`: it stops its
/// services): a module that answers `uninstall`, as one declaring its
/// removal does. One that can't list its parts can't stop, so it's an
/// error, as is one that answers but fails to stop, with what it said.
pub(super) fn stop_module(program: &std::path::Path) -> anyhow::Result<Stopped> {
    let kept = parts(program).with_context(|| {
        format!(
            "{} didn't list what it keeps (uninstall --parts), so it can't be told to stop",
            program.display()
        )
    })?;
    stop(program, kept)
}

/// [`stop_module`] for a module from outside Link, which may not answer
/// `uninstall`: one that doesn't keeps nothing and runs nothing the core
/// knows of.
pub(super) fn stop_outside(program: &std::path::Path) -> anyhow::Result<Stopped> {
    match parts(program) {
        Some(kept) => stop(program, kept),
        None => Ok(Stopped {
            kept: Vec::new(),
            stops: String::new(),
        }),
    }
}

fn stop(program: &std::path::Path, kept: link_core::uninstall::Kept) -> anyhow::Result<Stopped> {
    let output = link_core::answers::Said::shipped()
        .output(
            link_secretive::process::ours(program)
                .arg("uninstall")
                .stdin(std::process::Stdio::null()),
        )
        .within(format!("running {}", program.display()))?;
    if !output.status.success() {
        bail!(
            "{} uninstall failed: {}",
            program.display(),
            link_format::clean(String::from_utf8_lossy(&output.stderr).trim())
        );
    }
    Ok(Stopped {
        kept: kept
            .parts
            .into_iter()
            .filter(|p| p.paths.iter().any(|p| p.symlink_metadata().is_ok()))
            .map(|p| link_format::clean(&p.name))
            .collect(),
        stops: link_format::clean(&kept.stops),
    })
}

#[cfg(test)]
mod tests;
