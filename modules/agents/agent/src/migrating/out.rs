//! `lnk agent migrate --to <harness>`: an agent under Link written out as
//! the harness's own install, outside Link. Where it lands is the
//! harness's own home when there's none, else a new profile or agent
//! folder beside the others; an install already there is never merged
//! into or overwritten. The agent's harness home under Link mirrors the
//! home folder, so its copy of the native home is at the same relative
//! path there.

use super::*;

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
/// in home folder `home`.
pub fn destination(
    traces: &[Trace],
    home: &Path,
    uid: &str,
    agent: &str,
) -> Result<Destination, Refusal> {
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

/// Copies `from`, in harness home `harness_home`, to `to`, in home folder
/// `home`, leaving out what of the home is Link's own (`leave`, relative
/// to the harness home), then rewrites every path in it that named the
/// harness home to the home folder, through each of `moves`.
pub fn write(
    from: &Relative,
    to: &Relative,
    harness_home: &Path,
    home: &Path,
    leave: &[String],
    moves: &[(PathBuf, PathBuf)],
) -> anyhow::Result<()> {
    let leaving: Vec<PathBuf> = leave.iter().map(|l| harness_home.join(l)).collect();
    let target = to.under(home);
    copy_checked(&from.under(harness_home), &target, &leaving)?;
    rewrite(&target, moves)?;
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
        let dest = destination(&hermes(), &home, "1", "work").unwrap();
        assert_eq!(dest.home, rel(".otter"));
        assert_eq!(dest.profile, None);
        assert_eq!(dest.copies, vec![(rel(".otter"), rel(".otter"))]);
    }

    #[test]
    fn beside_an_install_it_becomes_a_new_profile() {
        let home = link_test_kit::TempDir::new("out-profile");
        std::fs::create_dir_all(home.join(".otter")).unwrap();
        let dest = destination(&hermes(), &home, "1", "work").unwrap();
        assert_eq!(dest.home, rel(".otter/profiles/work"));
        assert_eq!(dest.profile.as_deref(), Some("work"));
        assert_eq!(
            dest.copies,
            vec![(rel(".otter"), rel(".otter/profiles/work"))]
        );
        std::fs::create_dir_all(home.join(".otter/profiles/work")).unwrap();
        assert_eq!(
            destination(&hermes(), &home, "1", "work"),
            Err(Refusal::Taken(rel(".otter/profiles/work")))
        );
    }

    #[test]
    fn beside_shared_agents_it_takes_folders_of_its_own() {
        let home = link_test_kit::TempDir::new("out-claw");
        std::fs::create_dir_all(home.join(".otter/agents/main")).unwrap();
        let dest = destination(&claw(), &home, "1", "work").unwrap();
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
            destination(&one, &home, "1", "work"),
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
        let dest = destination(&hermes(), &home, "1", "work").unwrap();
        let moves = dest.moves(&boxed, &home);
        for (from, to) in &dest.copies {
            write(from, to, &boxed, &home, &[".otter/link.env".into()], &moves).unwrap();
        }
        assert!(!home.join(".otter/link.env").exists());
        assert_eq!(
            std::fs::read_to_string(home.join(".otter/config.yaml")).unwrap(),
            format!("cwd: {}/.otter/work\n", home.display())
        );
    }
}
