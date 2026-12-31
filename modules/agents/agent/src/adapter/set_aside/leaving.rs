//! What of an agent's harness stays with it under Link as the agent is
//! written out as the harness's own install, which runs with no sandbox of
//! Link's: what the harness would run or trust by itself. It's out of the
//! way while the home is copied, and back once the move ends or is given up,
//! so the agent under Link is kept as it was.
//!
//! In the agent's files folder, where the install outside may work too, it
//! stays set aside once the move ends.

use super::*;

/// What a move out leaves, each by its path in its folder.
#[derive(Default)]
pub struct Stays {
    /// In the harness's home.
    pub home: Vec<String>,
    /// In the agent's files folder.
    pub files: Vec<String>,
    /// Whether what's in the home goes back once the move ends: an agent
    /// with no sandbox would run it.
    pub back: bool,
}

/// What agent `agent` would leave as it's written out as harness `harness`'s
/// own, but `leave`, which is Link's (paths from `~/`). Nothing is changed.
pub fn stays(agent: &settings::Settings, harness: &str, leave: &[String]) -> anyhow::Result<Stays> {
    let record = load(&agent.name)?;
    let (home, files) = (agent.box_of(harness), agent.folder().home);
    // It ran in no sandbox: what's there is its person's, and what would
    // still go is only what can't be known unchanged.
    let known = |folder: &Path, found: &Found| {
        !record.ran && (!agent.sandbox || finding::digest(folder, &found.path).is_some())
    };
    let said = |folder: &Path, found: Vec<Found>| -> Vec<String> {
        let goes = found.iter().filter(|found| !known(folder, found));
        goes.map(|found| line(&aside(Path::new(""), found)))
            .collect()
    };
    let declared = declared(harness)?;
    let mut ours = Vec::new();
    if !record.ran || record.home_waits(harness) || agent.sandbox {
        let logins = match Adapter::find(harness) {
            Ok(adapter) => logins_of(&adapter, agent)?,
            Err(_) => Vec::new(), // Run by name alone: it speaks none.
        };
        let undeclared = declared.undeclared(&home, &logins)?;
        ours = record.changed(harness, &home, undeclared)?;
        ours.retain(|found| !leave.iter().any(|link| found.path.starts_with(link)));
    }
    let mut theirs = Vec::new();
    if !record.ran || record.files_wait(harness, &files)? || agent.sandbox {
        theirs = declared.named(&files)?;
        if agent.files() != agent.home() {
            theirs = record.changed(harness, &files, theirs)?;
        }
    }
    Ok(Stays {
        home: said(&home, ours),
        files: said(&files, theirs),
        back: agent.sandbox,
    })
}

/// Where what harness `harness` of agent `agent` leaves is meanwhile.
fn meanwhile(agent: &str, harness: &str) -> PathBuf {
    let all = settings::config_of(agent).join(constants::SET_ASIDE_FOLDER);
    all.join(format!("{harness}{}", constants::SET_ASIDE_LEAVING))
}

/// The first of `all`, and how many more there are.
pub fn some(all: &[String]) -> String {
    let shown = constants::SET_ASIDE_SHOWN;
    let mut said = all[..all.len().min(shown)].join(", ");
    if all.len() > shown {
        said.push_str(&format!(", and {} more", all.len() - shown));
    }
    said
}

/// The two folders in it.
const HOME: &str = "home";
const FILES: &str = "files";

/// Puts what folder `from` holds back in `root`, where there is any.
fn back(from: &Path, root: &Path) -> anyhow::Result<()> {
    if !from
        .try_exists()
        .within(format!("reading {}", from.display()))?
    {
        return Ok(());
    }
    link_files::create_private_dir(root)?;
    finding::put_back(from, root)?;
    std::fs::remove_dir(from).within(format!("removing {}", from.display()))
}

impl Boxed {
    /// Takes out of its home, and out of the agent's files, what doesn't go
    /// with it as the home is written out as the harness's own, and says so.
    /// The agent is stopped first. One with no sandbox under Link either has
    /// it set aside for good, as its next start would.
    pub fn leave_behind(&self) -> anyhow::Result<()> {
        if !self.sandbox {
            return self.set_aside_for_good();
        }
        let _alone = stopped(&self.agent)?;
        let kept = meanwhile(&self.agent, &self.name);
        // An earlier try's: all of it is found again, with what's there since.
        back(&kept.join(HOME), &self.dir)?;
        back(&kept.join(FILES), &self.folder.home)?;
        let mut record = load(&self.agent)?;
        let files = &self.folder.home;
        let declared = declared(&self.name)?;
        let named = declared.named(files)?;
        let theirs = self.answered_for(&record, &named)?;
        let undeclared = declared.undeclared(&self.dir, &self.logins()?)?;
        let ours = record.changed(&self.name, &self.dir, undeclared)?;
        let mut went = Vec::new();
        take(&self.dir, &ours, &kept.join(HOME), &mut went)
            .and_then(|()| take(files, &theirs, &kept.join(FILES), &mut went))
            .within(format!(
                "nothing of {} is written out until what it leaves is out of the way",
                self.name
            ))?;
        if self.chosen {
            self.know_stays(&mut record, named, &theirs)?;
            save(&self.agent, &record)?;
        }
        if !went.is_empty() {
            let went: Vec<String> = ours
                .iter()
                .chain(&theirs)
                .map(|found| line(&aside(Path::new(""), found)))
                .collect();
            link_format::aside(Note(Sentence::adopt(&format!(
                "Left out of what's written: {}.",
                some(&went)
            ))));
        }
        // The folder its programs' temporary files go in went too.
        super::super::boxing::make_home(&self.dir)
    }
}

/// The harnesses of agent `agent` whose homes have something out of the way,
/// each with the folder it's in.
fn left(agent: &str) -> anyhow::Result<Vec<(String, PathBuf)>> {
    let all = settings::config_of(agent).join(constants::SET_ASIDE_FOLDER);
    let mut left = Vec::new();
    for name in homes_in(&all)? {
        if let Some(harness) = name.strip_suffix(constants::SET_ASIDE_LEAVING) {
            left.push((harness.to_string(), all.join(&name)));
        }
    }
    Ok(left)
}

/// Puts all that agent `agent` was to leave back, as a move out of Link is
/// given up, or before the agent runs under Link again. Whether there was any.
pub fn take_back(agent: &str) -> anyhow::Result<bool> {
    let left = left(agent)?;
    for (harness, kept) in &left {
        let settings = settings::Settings::load_without_keys(agent)?;
        back(&kept.join(HOME), &settings.box_of(harness))?;
        back(&kept.join(FILES), &settings.folder().home)?;
        std::fs::remove_dir(kept).within(format!("removing {}", kept.display()))?;
    }
    Ok(!left.is_empty())
}

/// Ends agent `agent`'s move out as harness `harness`'s own: its home has
/// all it had again, and what was in its files folder is set aside.
pub fn over(agent: &str, harness: &str) -> anyhow::Result<()> {
    let kept = meanwhile(agent, harness);
    if !kept
        .try_exists()
        .within(format!("reading {}", kept.display()))?
    {
        return Ok(());
    }
    let settings = settings::Settings::load_without_keys(agent)?;
    back(&kept.join(HOME), &settings.box_of(harness))?;
    let (files, taken) = (settings.folder().home, kept.join(FILES));
    if !taken
        .try_exists()
        .within(format!("reading {}", taken.display()))?
    {
        return std::fs::remove_dir(&kept).within(format!("removing {}", kept.display()));
    }
    let folder = fresh_folder(agent, harness)?;
    // By the same names there as in the folder it was in.
    let went: Vec<Aside> = declared(harness)?
        .named(&taken)?
        .iter()
        .map(|found| Aside {
            kept: Some(folder.join(FILES).join(&found.path)),
            ..aside(&files, found)
        })
        .collect();
    let path = kept.join(constants::SET_ASIDE_NOTE);
    link_files::write_private(&path, note(&went).as_bytes())
        .within(format!("writing {}", path.display()))?;
    std::fs::rename(&kept, &folder).within(format!("moving {}", kept.display()))?;
    say(harness, &folder, &went);
    Ok(())
}

/// Agent `agent`'s folder of all that was set aside of it, where it holds any.
pub fn all_aside(agent: &str) -> anyhow::Result<Option<PathBuf>> {
    let all = settings::config_of(agent).join(constants::SET_ASIDE_FOLDER);
    Ok((!homes_in(&all)?.is_empty()).then_some(all))
}

/// Moves all that was set aside of agent `agent` to `to`, as the agent goes
/// from here with its folders: what it was to leave as harness `harness`'s
/// own too. Each part's note says where its things are from then on.
pub fn hand_over(agent: &str, harness: &str, to: &Path) -> anyhow::Result<()> {
    let kept = meanwhile(agent, harness);
    if kept
        .try_exists()
        .within(format!("reading {}", kept.display()))?
    {
        let settings = settings::Settings::load_without_keys(agent)?;
        let folder = fresh_folder(agent, harness)?;
        let declared = declared(harness)?;
        let (home, files) = (kept.join(HOME), kept.join(FILES));
        let ours = declared.undeclared(&home, &[])?;
        let theirs = declared.named(&files)?;
        let at = |part: &str, from: &Path, found: &Found| Aside {
            kept: Some(folder.join(part).join(&found.path)),
            ..aside(from, found)
        };
        let (from_home, from_files) = (settings.box_of(harness), settings.folder().home);
        let went: Vec<Aside> = (ours.iter().map(|found| at(HOME, &from_home, found)))
            .chain(theirs.iter().map(|found| at(FILES, &from_files, found)))
            .collect();
        let path = kept.join(constants::SET_ASIDE_NOTE);
        link_files::write_private(&path, note(&went).as_bytes())
            .within(format!("writing {}", path.display()))?;
        std::fs::rename(&kept, &folder).within(format!("moving {}", kept.display()))?;
    }
    let Some(all) = all_aside(agent)? else {
        return Ok(());
    };
    let (was, now) = (all.display().to_string(), to.display().to_string());
    link_files::moving::move_whole(&all, to).within(format!("moving {}", all.display()))?;
    for part in homes_in(to)? {
        let path = to.join(part).join(constants::SET_ASIDE_NOTE);
        let text = match std::fs::read_to_string(&path) {
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => continue,
            text => text.within(format!("reading {}", path.display()))?,
        };
        link_files::write_private(&path, text.replace(&was, &now).as_bytes())
            .within(format!("writing {}", path.display()))?;
    }
    Ok(())
}
