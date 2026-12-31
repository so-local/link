//! `lnk agent migrate --to <harness>`: an agent under Link written out as
//! the harness's own install, outside Link. Where it lands is the
//! harness's own home when there's none, else a new profile or agent
//! folder beside the others; an install already there is never merged
//! into or overwritten. The agent's harness home under Link mirrors the
//! home folder, so its copy of the native home is at the same relative
//! path there.

use super::*;
use crate::migrated::Record;
use link_harness_contract::harness::traces::Identity;

/// Where an agent's harness home lands outside Link: the install's home,
/// the profile or agent named in it when it holds several, and each
/// copy, from the agent's harness home to the home folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Destination {
    /// The home the harness reads, in the home folder.
    pub home: Relative,
    /// The profile or agent it is in that home, when the home was there.
    pub profile: Option<String>,
    /// Each copy: in the agent's harness home, then in the home folder.
    pub copies: Vec<(Relative, Relative)>,
}

/// Why an agent can't be written out there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The harness declares no home of its own.
    NoHome,
    /// Something is at a place it would write, in the home folder.
    Taken(Relative),
    /// The harness keeps one agent, and its home is there.
    OneAgent(Relative),
}

/// Where agent `agent` lands as an install of the harness with `traces`,
/// in home folder `home`: beside an install, by its name, or `<agent>-link`
/// where that's one of the harness's own, `reserved`.
pub fn destination(
    traces: &[Trace],
    reserved: &[String],
    home: &Path,
    uid: &str,
    agent: &str,
) -> Result<Destination, Refusal> {
    let agent = &match reserved.iter().any(|name| name == agent) {
        true => format!("{agent}-link"),
        false => agent.to_string(),
    };
    let relative = |path: PathBuf| Relative::within(home, &path);
    let there = |at: &Relative| at.under(home).symlink_metadata().is_ok();
    let own = traces
        .iter()
        .find(|t| t.kind == Kind::Home)
        .and_then(|t| relative(t.at(home, uid)))
        .ok_or(Refusal::NoHome)?;
    if !there(&own) {
        return Ok(Destination {
            home: own.clone(),
            profile: None,
            copies: vec![(own.clone(), own)],
        });
    }
    if let Some(profile) = traces.iter().find(|t| t.kind == Kind::Profile) {
        let at = relative(profile.of(home, uid, Some(agent))).ok_or(Refusal::NoHome)?;
        if there(&at) {
            return Err(Refusal::Taken(at));
        }
        return Ok(Destination {
            home: at.clone(),
            profile: Some(agent.to_string()),
            copies: vec![(own, at)],
        });
    }
    let parts: Vec<&Trace> = traces.iter().filter(|t| t.kind == Kind::Agent).collect();
    if parts.is_empty() {
        return Err(Refusal::OneAgent(own));
    }
    let mut copies = Vec::new();
    for part in parts {
        let from = relative(part.of(home, uid, None)).ok_or(Refusal::NoHome)?;
        let to = relative(part.of(home, uid, Some(agent))).ok_or(Refusal::NoHome)?;
        if to == from || there(&to) {
            return Err(Refusal::Taken(to));
        }
        copies.push((from, to));
    }
    Ok(Destination {
        home: own,
        profile: Some(agent.to_string()),
        copies,
    })
}

impl Destination {
    /// Each copy as paths: from harness home `harness_home` to home
    /// folder `home`, the deepest first, so every path in the copies
    /// names where it lands.
    pub fn moves(&self, harness_home: &Path, home: &Path) -> Vec<(PathBuf, PathBuf)> {
        let mut moves: Vec<(PathBuf, PathBuf)> = self
            .copies
            .iter()
            .map(|(from, to)| (from.under(harness_home), to.under(home)))
            .collect();
        moves.sort_by_key(|(from, _)| std::cmp::Reverse(from.components().count()));
        moves
    }
}

/// The harness agent `journal.agent` leaves as, configured in its home as
/// a start would: who the agent is in the harness's own files, and its
/// skills where the harness reads them. Nothing for a harness that keeps
/// no identity of its own.
pub(super) fn configure(journal: &Journal) -> anyhow::Result<()> {
    let adapter = crate::adapter::Adapter::find(&journal.harness)?;
    let agent = Settings::load(&journal.agent)?;
    let boxed = crate::adapter::Boxed::new(&agent, &journal.harness)?;
    // What's written out runs with no sandbox of Link's.
    boxed.leave_behind()?;
    if !adapter.contract()?.identity {
        return Ok(());
    }
    // Its programs write its files: one never started here (a migrated
    // agent) has none installed yet, so they're installed first, as a
    // start would. The move out has said yes to what it installs.
    adapter
        .install(&boxed, &adapter.needs(&agent)?, true)
        .map_err(|report| {
            use link_format::render;
            anyhow::anyhow!(render::report(&report, None, &render::Ctx::plain()))
        })?;
    let mut handed = agent.for_harness(&crate::settings::Rules::new())?;
    handed.leaving = true;
    if let Some(who) = &handed.identity {
        crate::identity::copy_skills(&boxed.folder.agent, &boxed.dir, &who.skills)?;
    }
    adapter
        .configure(&boxed, &handed)
        .within("writing who the agent is into its harness's home")
}

/// Stops agent `agent`, so nothing of it runs while it's copied. One
/// stopped already is as good, and one that can't be stopped is an error,
/// with what the stop said.
pub fn stop(agent: &str) -> anyhow::Result<()> {
    let stopped = link_core::lnk()
        .args(["agent", "-a", agent, "stop"])
        .output()
        .within("running lnk agent stop")?;
    ensure!(
        stopped.status.success() && !crate::service::running_anywhere(agent),
        "{agent} couldn't be stopped under Link ({}), and two of it never run at once: {}",
        stopped.status,
        link_format::said(&stopped.stderr)
    );
    Ok(())
}

/// Notes in `journal`, whose move out just failed, what each folder it
/// wrote in home folder `home` holds, for [`make_way`]: the steps after
/// may have written there too.
pub fn note_left(journal: &mut Journal, home: &Path) -> anyhow::Result<()> {
    for entry in &mut journal.entries {
        if let (Step::Write { to, .. }, true) = (&entry.step, entry.done) {
            entry.left = Some(held(&to.under(home))?);
        }
    }
    journal.save()
}

/// Leaves nothing at `to`, in home folder `home`, for a move out to write
/// or to clear: what an earlier try of `journal`'s left goes, and anything
/// else, as when someone has worked there since, is put aside, and said.
pub fn make_way(journal: &Journal, to: &Relative, home: &Path) -> anyhow::Result<()> {
    let at = to.under(home);
    match at.symlink_metadata() {
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        meta => meta.within(format!("reading {}", at.display()))?,
    };
    if let Some(left) = journal.left(to)
        && *left == held(&at)?
    {
        return remove(&at);
    }
    // By its harness alone: its record is named after it and its agent.
    let kept = crate::moved::aside_for(&journal.harness)?;
    // Recorded before it's there, so `--clean` names it however this ends.
    Record::aside(journal, &kept, home)?
        .save()
        .within("recording what's put aside")?;
    link_files::moving::move_whole(&at, &kept).within(format!("putting {} aside", at.display()))?;
    link_format::aside(link_format::Note(link_format::sentence!(
        "{} may hold more than Link wrote there, so it's kept in {} {}. The agent's model key may be in it.",
        link_format::Path::new(&at),
        link_format::Path::new(&kept),
        link_format::Value::from(crate::moved::kept_for())
    )));
    Ok(())
}

/// Turns off the harness's own service that a try of `journal`'s move out
/// turned on, in home folder `home`, so nothing runs from what's cleared
/// or written again, nor beside the agent under Link. Whether there was
/// one. A home the move only added an agent to runs its own service, for
/// the others in it: that one stays.
pub fn turn_off(journal: &Journal, home: &Path) -> anyhow::Result<bool> {
    let native = journal.entries.iter().find_map(|entry| match &entry.step {
        Step::Native { home, profile } => Some((home, profile.as_deref())),
        _ => None,
    });
    let Some((at, profile)) = native.filter(|(at, _)| journal.wrote(at)) else {
        return Ok(false);
    };
    let adapter = crate::adapter::Adapter::find(&journal.harness)?;
    let check = adapter.native_check(&at.under(home), profile)?;
    let Some(service) = check.service.map(PathBuf::from) else {
        return Ok(false);
    };
    if service.symlink_metadata().is_err() {
        return Ok(false);
    }
    link_service::unload_other(&service_label(&service));
    remove(&service).within(format!("removing {}", service.display()))?;
    Ok(true)
}

/// What `path` holds, all of it, as one hash: each name in it, and each
/// file's bytes and link's target.
fn held(path: &Path) -> anyhow::Result<String> {
    let mut all = std::collections::BTreeMap::new();
    let mut left = vec![path.to_path_buf()];
    while let Some(at) = left.pop() {
        let reading = || format!("reading {}", at.display());
        let kind = at.symlink_metadata().within(reading())?.file_type();
        let holds = if kind.is_dir() {
            for entry in std::fs::read_dir(&at).within(reading())? {
                left.push(entry.within(reading())?.path());
            }
            "folder".to_string()
        } else if kind.is_file() {
            let file = std::fs::File::open(&at).within(reading())?;
            link_digest::sha256_of(file).within(reading())?
        } else if kind.is_symlink() {
            format!("{:?}", std::fs::read_link(&at).within(reading())?)
        } else {
            "other".to_string()
        };
        all.insert(at, holds);
    }
    Ok(link_digest::sha256(format!("{all:?}").as_bytes()))
}

/// Copies `from`, in harness home `harness_home`, to `to`, in home folder
/// `home`, leaving out what of the home is Link's own (`leave`, relative
/// to the harness home), then rewrites every path in it that named the
/// harness home to the home folder, through each of `moves`, but in `identities`. The agent is
/// stopped: nothing may write there meanwhile.
pub fn write(
    from: &Relative,
    to: &Relative,
    harness_home: &Path,
    home: &Path,
    leave: &[String],
    identities: &[Identity],
    moves: &[(PathBuf, PathBuf)],
) -> anyhow::Result<()> {
    let leaving: Vec<PathBuf> = leave.iter().map(|l| harness_home.join(l)).collect();
    let target = to.under(home);
    // The agent wrote its harness home: a link at `from`, or on the way
    // there, is refused, never followed as an install coming in is.
    link_files::nofollow::step_down(harness_home, Path::new(from.as_str()), None)?;
    let as_is = copy_checked(&from.under(harness_home), &target, &leaving)?;
    rewrite(&target, moves, identities, &as_is)?;
    unmark(&target)
}

/// Each file under `root` holding Link's block of who the agent is, its
/// block's lines gone and what it held kept as the file's own
/// ([`identity::unmarked`]): outside Link, nothing writes it again.
fn unmark(root: &Path) -> anyhow::Result<()> {
    use link_harness_contract::harness::identity;
    let mut left = vec![root.to_path_buf()];
    while let Some(at) = left.pop() {
        let Ok(meta) = at.symlink_metadata() else {
            continue;
        };
        if meta.is_dir() {
            for entry in std::fs::read_dir(&at)?.flatten() {
                left.push(entry.path());
            }
            continue;
        }
        if !meta.is_file() || meta.len() > identity::TEXT_MAX as u64 {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&at) else {
            continue;
        };
        if text.contains(identity::BEGIN) {
            link_files::write_private(&at, identity::unmarked(&text).as_bytes())
                .within(format!("writing {}", at.display()))?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rel(p: &str) -> Relative {
        Relative::new(p).unwrap()
    }

    fn hermes() -> Vec<Trace> {
        vec![
            Trace::new(Kind::Home, "~/.otter"),
            Trace::new(Kind::Secrets, "~/.otter/.env"),
            Trace::new(Kind::Profile, "~/.otter/profiles/{agent}"),
        ]
    }

    fn claw() -> Vec<Trace> {
        vec![
            Trace::new(Kind::Home, "~/.otter"),
            Trace::new(Kind::Agent, "~/.otter/agents/{agent}"),
            Trace::new(Kind::Agent, "~/.otter/workspace{-agent}"),
        ]
    }

    #[test]
    fn with_no_install_the_whole_home_lands_as_its_own() {
        let home = link_test_kit::TempDir::new("out-fresh");
        let dest = destination(&hermes(), &[], &home, "1", "work").unwrap();
        assert_eq!(dest.home, rel(".otter"));
        assert_eq!(dest.profile, None);
        assert_eq!(dest.copies, vec![(rel(".otter"), rel(".otter"))]);
    }

    #[test]
    fn beside_an_install_it_becomes_a_new_profile() {
        let home = link_test_kit::TempDir::new("out-profile");
        std::fs::create_dir_all(home.join(".otter")).unwrap();
        let dest = destination(&hermes(), &[], &home, "1", "work").unwrap();
        assert_eq!(dest.home, rel(".otter/profiles/work"));
        assert_eq!(dest.profile.as_deref(), Some("work"));
        assert_eq!(
            dest.copies,
            vec![(rel(".otter"), rel(".otter/profiles/work"))]
        );
        std::fs::create_dir_all(home.join(".otter/profiles/work")).unwrap();
        assert_eq!(
            destination(&hermes(), &[], &home, "1", "work"),
            Err(Refusal::Taken(rel(".otter/profiles/work")))
        );
    }

    /// A name the harness keeps for itself is one no profile can have.
    #[test]
    fn an_agent_with_a_reserved_name_lands_under_another() {
        let home = link_test_kit::TempDir::new("out-reserved");
        let reserved = ["work".to_string()];
        let dest = destination(&hermes(), &reserved, &home, "1", "work").unwrap();
        assert_eq!(dest.home, rel(".otter"));
        std::fs::create_dir_all(home.join(".otter")).unwrap();
        let dest = destination(&hermes(), &reserved, &home, "1", "work").unwrap();
        assert_eq!(dest.home, rel(".otter/profiles/work-link"));
        assert_eq!(dest.profile.as_deref(), Some("work-link"));
    }

    #[test]
    fn beside_shared_agents_it_takes_folders_of_its_own() {
        let home = link_test_kit::TempDir::new("out-claw");
        std::fs::create_dir_all(home.join(".otter/agents/main")).unwrap();
        let dest = destination(&claw(), &[], &home, "1", "work").unwrap();
        assert_eq!(dest.home, rel(".otter"));
        assert_eq!(
            dest.copies,
            vec![
                (rel(".otter/agents/main"), rel(".otter/agents/work")),
                (rel(".otter/workspace"), rel(".otter/workspace-work")),
            ]
        );
    }

    #[test]
    fn a_harness_of_one_agent_is_refused_beside_its_install() {
        let home = link_test_kit::TempDir::new("out-one");
        std::fs::create_dir_all(home.join(".otter")).unwrap();
        let one = vec![Trace::new(Kind::Home, "~/.otter")];
        assert_eq!(
            destination(&one, &[], &home, "1", "work"),
            Err(Refusal::OneAgent(rel(".otter")))
        );
    }

    #[test]
    fn a_copy_leaves_links_files_out_and_names_where_it_lands() {
        let root = link_test_kit::TempDir::new("out-write");
        let (boxed, home) = (root.join("box"), root.join("home"));
        std::fs::create_dir_all(boxed.join(".otter")).unwrap();
        std::fs::create_dir_all(&home).unwrap();
        let config = format!("cwd: {}/.otter/work\n", boxed.display());
        std::fs::write(boxed.join(".otter/config.yaml"), &config).unwrap();
        std::fs::write(boxed.join(".otter/link.env"), "ENDPOINT_KEY=x\n").unwrap();
        let dest = destination(&hermes(), &[], &home, "1", "work").unwrap();
        let moves = dest.moves(&boxed, &home);
        for (from, to) in &dest.copies {
            write(
                from,
                to,
                &boxed,
                &home,
                &[".otter/link.env".into()],
                &[],
                &moves,
            )
            .unwrap();
        }
        assert!(!home.join(".otter/link.env").exists());
        assert_eq!(
            std::fs::read_to_string(home.join(".otter/config.yaml")).unwrap(),
            format!("cwd: {}/.otter/work\n", home.display())
        );
    }

    /// A link the agent left at what's written out, or on the way there, is
    /// refused by its name, and what it leads to isn't copied. One inside
    /// what's written stays a link.
    #[test]
    fn a_link_left_at_what_is_written_out_is_refused() {
        for linked in [".otter", ".otter/work"] {
            let root = link_test_kit::TempDir::new("out-linked");
            let (boxed, home) = (root.join("box"), root.join("home"));
            let outside = root.join("outside");
            std::fs::create_dir_all(outside.join("work")).unwrap();
            std::fs::write(outside.join("private"), "PRIVATE").unwrap();
            std::fs::create_dir_all(boxed.join(linked).parent().unwrap()).unwrap();
            std::fs::create_dir_all(&home).unwrap();
            std::os::unix::fs::symlink(&outside, boxed.join(linked)).unwrap();
            let (from, to) = (rel(".otter/work"), rel(".otter/workspace-work"));
            let said = write(&from, &to, &boxed, &home, &[], &[], &[]).unwrap_err();
            let said = format!("{said:#}");
            assert!(said.contains(&format!("{linked} is a link")), "{said}");
            assert!(!to.under(&home).exists());
        }
    }
}
