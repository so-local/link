//! What a move says. The programs it runs for its steps (a box's package
//! installs, an agent's start where it went, its copy's removal where it
//! was) say nothing while the move's own progress counts the steps, and
//! show their last lines only when they fail. Once the move is done, its
//! result says where the agent or the team is now: the box and its cloud,
//! the cloud that hosts it, or this computer.

use std::process::{Command, ExitStatus, Stdio};

use anyhow::anyhow;
use link_format::{Done, Fields, Foreign, Name, Note, Sentence, cmd, prose, sentence};

/// The most lines a quiet program's failure shows of what it said.
const TAIL_LINES: usize = 20;

/// The marks a line of a report or a result opens with, in each of the
/// `symbols` settings: never a note.
const MARKS: [char; 8] = ['✓', '✅', '!', '⚠', '✗', '❌', '⛔', '…'];

/// A warning's mark in each of the `symbols` settings.
const WARNING_MARKS: [&str; 3] = ["⚠️", "!", "warning:"];

/// What one of Link's own programs, run for a step of a move, said: kept,
/// never shown, unless it fails.
pub(crate) struct Kept {
    pub(crate) status: ExitStatus,
    said: String,
}

impl Kept {
    /// `command` run to its end with nothing to read, what it writes kept.
    pub(crate) fn of(command: &mut Command) -> std::io::Result<Self> {
        let output = command.stdin(Stdio::null()).output()?;
        let mut said = String::from_utf8_lossy(&output.stdout).into_owned();
        said.push_str(&String::from_utf8_lossy(&output.stderr));
        Ok(Kept {
            status: output.status,
            said,
        })
    }

    /// `headline` over the program's last lines, which its report shows
    /// as its tail. A program that left its own report hands it up as it
    /// fails ([`link_format::child_failed`]), which takes their place.
    pub(crate) fn under(&self, headline: String) -> anyhow::Error {
        let lines: Vec<String> = self
            .said
            .lines()
            .map(link_format::clean)
            .filter(|line| !line.trim().is_empty())
            .collect();
        match &lines[lines.len().saturating_sub(TAIL_LINES)..] {
            [] => anyhow!(headline),
            last => anyhow::Error::msg(format!("{}\n", last.join("\n"))).context(headline),
        }
    }

    /// The notes it said on stderr, each line its own, without its
    /// result: what `lnk agent left` keeps of an agent where it was.
    pub(crate) fn notes(&self) -> impl Iterator<Item = Note> + '_ {
        self.said
            .lines()
            .map(|line| link_format::clean(line).trim().to_string())
            .filter(|line| !line.is_empty() && line.ends_with('.') && !line.starts_with(MARKS))
            .map(|line| Note(Sentence::adopt(&line)))
    }
}

/// The warnings a program said, each its headline without its mark,
/// as the move says them again, once ([`warn_once`]).
pub(crate) fn warnings(said: &Kept) -> Vec<String> {
    said.said
        .lines()
        .map(|line| link_format::clean(line).trim().to_string())
        .filter_map(|line| {
            WARNING_MARKS
                .iter()
                .find_map(|mark| line.strip_prefix(mark))
                .map(|rest| rest.trim().to_string())
        })
        .filter(|line| !line.is_empty())
        .collect()
}

/// Each of `warnings` said once, however many members said it.
pub(crate) fn warn_once(out: &mut link_format::Out, warnings: &[String]) {
    let mut said = std::collections::BTreeSet::new();
    for warning in warnings {
        if said.insert(warning) {
            out.block(link_format::Report::warning(Sentence::adopt(warning)));
        }
    }
}

/// Says that `count` images and documents sent in `whose` chats stayed
/// behind, as `why` tells it; nothing where none did.
pub(crate) fn attachments_left(
    out: &mut link_format::Out,
    count: u64,
    whose: &Name,
    why: link_format::Prose,
) {
    if count == 0 {
        return;
    }
    out.block(
        link_format::Report::warning(sentence!(
            "{} sent in {}'s chats stayed behind.",
            link_format::Count::new(count, "image or document", "images and documents"),
            whose
        ))
        .why(why),
    );
}

/// What agent `name` was connected to here, `connections`, which it isn't
/// at the cloud account it moved to: an account that hosts agents answers
/// their channels itself, each connected there. Nothing where it had none.
pub(crate) fn connections_left<'a>(
    out: &mut link_format::Out,
    name: &str,
    place: &str,
    connections: impl IntoIterator<Item = &'a String>,
) {
    let agent = Name::new("agent", name);
    for connection in connections {
        out.block(
            link_format::Report::warning(sentence!(
                "{} doesn't answer on {} there yet.",
                &agent,
                Foreign::new(connection)
            ))
            .why(prose!(
                "{} connects its own agents, so a move leaves the connection here behind.",
                Foreign::new(place)
            ))
            .next(
                cmd!(
                    "lnk agent connect {} --agent {}",
                    Foreign::new(connection),
                    &agent
                ),
                "connect it there",
            ),
        );
    }
}

/// Why `place`, a cloud account's, left an attachment behind.
pub(crate) fn messages_alone(place: &str) -> link_format::Prose {
    prose!("{} keeps their messages alone.", Foreign::new(place))
}

/// Where a moved agent or team is now.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Now {
    /// This computer.
    Here,
    /// One of your boxes, and the cloud it's in, when its cloud says.
    Box { name: String, cloud: Option<String> },
    /// A cloud account that hosts it, and its machine there, if said.
    Hosted {
        account: String,
        machine: Option<String>,
    },
}

impl Now {
    /// Box `name`, its cloud as `lnk box list` names it now.
    pub(crate) fn on_box(name: &str) -> Self {
        let cloud = super::machines::boxes(false)
            .ok()
            .and_then(|listed| listed.into_iter().find(|b| b.name == name))
            .map(|b| b.account)
            .filter(|account| !account.is_empty());
        Now::Box {
            name: name.to_string(),
            cloud,
        }
    }

    /// Its rows: where, as a person names it in a command.
    pub(crate) fn fields(&self, fields: Fields) -> Fields {
        match self {
            Now::Here => fields.row("Machine", "this computer"),
            Now::Box { name, cloud } => {
                let fields = fields.row("Box", Name::new("box", name));
                match cloud {
                    Some(cloud) => fields.row("Cloud", Name::new("cloud", cloud)),
                    None => fields,
                }
            }
            Now::Hosted { account, machine } => {
                let fields = fields.row("Cloud", Name::new("cloud", account));
                match machine {
                    Some(machine) => fields.row("Machine", Foreign::new(machine)),
                    None => fields,
                }
            }
        }
    }
}

/// The agents of team `team`, whose file's text is `file`: `agents` are
/// its members' agents, one a member as its members map lists them, put
/// in the team's order, its lead first, as every command shows them
/// ([`link_agent::team_members`]).
pub(crate) fn in_team_order(
    file: &str,
    team: &link_agent_spec::Team,
    agents: &[String],
) -> anyhow::Result<Vec<String>> {
    let labels: Vec<&String> = team.members.keys().collect();
    let order =
        link_agent::team_members::in_order(file, team.lead.as_deref(), team.members.keys())?;
    Ok(order
        .iter()
        .filter_map(|label| labels.iter().position(|l| *l == label))
        .filter_map(|at| agents.get(at).cloned())
        .collect())
}

/// What a team's move ends on once every member answers where it went
/// (`now`): one line, where it is and who, its `members` in the team's
/// order ([`in_team_order`]), and the Nexts that talk to it there and
/// move it again. `from_box`: coming back here, the box it was on.
pub(crate) fn team_moved(
    team: &str,
    now: &Now,
    members: &[String],
    from_box: Option<&str>,
) -> (Fields, Done) {
    let shown = Name::new("team", team);
    let fields = now
        .fields(Fields::new())
        .row("Members", link_agent::team_members::value(members));
    let done = match (now, from_box) {
        (Now::Box { name, .. }, _) => Done::success(sentence!(
            "Moved team {} to box {}, every member answering there.",
            &shown,
            Name::new("box", name)
        ))
        .next(
            cmd!("lnk agent chat send --team {} --message <message>", &shown),
            "talk to the team there",
        )
        .next(
            cmd!("lnk agent team move {} --here", &shown),
            "bring it back",
        ),
        (_, Some(box_name)) => Done::success(sentence!(
            "Moved team {} back to this computer, every member answering here.",
            &shown
        ))
        .next(
            cmd!("lnk agent chat send --team {} --message <message>", &shown),
            "talk to the team here",
        )
        .next(
            cmd!(
                "lnk agent team move {} --on {}",
                &shown,
                Name::new("box", box_name)
            ),
            "move it to the box again",
        ),
        _ => Done::success(sentence!("Moved team {}.", &shown)),
    };
    (fields, done)
}

/// What a team's move says once of its members' files left on this
/// computer: how long they stay, as this computer keeps them.
pub(crate) fn kept_here() -> Note {
    Note(match link_agent::moved::keep_days() {
        Some(days) => sentence!(
            "Each member's files stay on this computer for {} days.",
            days
        ),
        None => sentence!("Each member's files stay on this computer until you delete them."),
    })
}

/// What one agent's move ends on: where it is now, and the Next that
/// moves it again.
pub(crate) fn agent_moved(name: &str, now: &Now, place: &str) -> (Fields, Done) {
    let agent = Name::new("agent", name);
    let fields = now.fields(Fields::new().row("Agent", &agent));
    let done = Done::success(sentence!("{} runs on {} now.", &agent, Foreign::new(place))).next(
        match now {
            Now::Here => cmd!("lnk agent move --on <box> --agent {}", &agent),
            _ => cmd!("lnk agent move here --agent {}", &agent),
        },
        "move it again",
    );
    (fields, done)
}

/// The bytes of the files under `path`, never following a link: each
/// name read from its folder's handle, and no deeper than
/// [`link_files::nofollow::DEEPEST`].
pub(crate) fn folder_size(path: &std::path::Path) -> u64 {
    use link_files::nofollow::{DEEPEST, Dir, Kind};
    fn under(dir: &Dir, depth: usize) -> u64 {
        dir.names()
            .unwrap_or_default()
            .iter()
            .map(|name| match dir.stat(name) {
                Ok(stat) if stat.kind == Kind::File => stat.size,
                Ok(stat) if stat.kind == Kind::Folder && depth < DEEPEST => dir
                    .folder(name)
                    .map_or(0, |inside| under(&inside, depth + 1)),
                _ => 0,
            })
            .sum()
    }
    match std::fs::symlink_metadata(path) {
        Ok(meta) if meta.is_file() => meta.len(),
        Ok(meta) if meta.is_dir() => Dir::open_unlinked(path).map_or(0, |dir| under(&dir, 1)),
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `sh -c script`, as a test starts a program.
    fn sh(home: &std::path::Path, script: &str) -> Command {
        let mut command = link_test_kit::env::command("sh", home);
        command.args(["-c", script]);
        command
    }

    fn rows(fields: &Fields) -> Vec<(String, String)> {
        fields
            .rows
            .iter()
            .map(|row| {
                let value = sentence!("{}.", row.value.clone()).to_string();
                (
                    row.label.to_string(),
                    value.trim_end_matches('.').to_string(),
                )
            })
            .collect()
    }

    fn nexts(done: &Done) -> Vec<String> {
        done.next.0.iter().map(|n| n.command.text()).collect()
    }

    /// Every Next is one its command declares in `actions.toml`.
    fn declared(action: &str, typed: &link_format::Command, done: &Done) {
        let actions: toml::Value = crate::navigation::navigation();
        let declared: Vec<String> = actions[action]["next"]
            .as_array()
            .unwrap()
            .iter()
            .map(|value| value.as_str().unwrap().to_owned())
            .collect();
        for next in &done.next.0 {
            assert!(
                link_format::nexts::declares(&declared, &next.command, typed),
                "undeclared: {}",
                next.command.text()
            );
        }
    }

    /// A team moved to a box says once where it is, its box and its
    /// cloud, every member, and talks to it there and brings it back,
    /// as the Google Cloud chain's grade asked: never a block a member.
    #[test]
    fn a_team_on_its_box_says_where_and_leads_back() {
        let members: Vec<String> = ["ceo", "cfo", "cmo"].map(String::from).to_vec();
        let now = Now::Box {
            name: "test-company".into(),
            cloud: Some("gcp".into()),
        };
        let (fields, done) = team_moved("company", &now, &members, None);
        assert_eq!(
            rows(&fields),
            [
                ("Box".into(), "test-company".into()),
                ("Cloud".into(), "gcp".into()),
                ("Members".into(), "ceo, cfo, and cmo".into()),
            ]
        );
        let success = done.success.as_ref().unwrap();
        assert_eq!(
            success.done.to_string(),
            "Moved team company to box test-company, every member answering there."
        );
        assert_eq!(
            nexts(&done),
            [
                "lnk agent chat send --team company --message <message>",
                "lnk agent team move company --here"
            ]
        );
        declared(
            "agent team move",
            &cmd!("lnk agent team move company --on test-company"),
            &done,
        );
    }

    /// A moved team's members read as its file orders them, its lead
    /// first, never as its members' map sorts them: the user met `main,
    /// cfo and cmo` where `ceo` leads as agent `main`.
    #[test]
    fn a_moved_teams_members_are_in_the_teams_order() {
        let file = r#"schema = 1
name = "company"
id = "t0a1b2c3d4e5"
lead = "cmo"

[member.cfo]
id = "a0a1b2c3d4e6"

[member.ceo]
id = "a0a1b2c3d4e5"

[member.cmo]
id = "a0a1b2c3d4e7"
"#;
        let team = link_agent_spec::parse_team(file).unwrap();
        // One agent a member, as the members' map lists them: ceo, cfo,
        // cmo.
        let agents: Vec<String> = ["main", "cfo", "cmo"].map(String::from).to_vec();
        let shown = in_team_order(file, &team, &agents).unwrap();
        assert_eq!(shown, ["cmo", "cfo", "main"]);
        let (fields, _) = team_moved("company", &Now::Here, &shown, Some("test-company"));
        assert_eq!(
            rows(&fields)[1],
            ("Members".into(), "cmo, cfo, and main".into())
        );
    }

    /// Back here, the team ends on a Next too: talk to it here, or move
    /// it to the box it came from again.
    #[test]
    fn a_team_back_here_ends_on_a_next() {
        let members: Vec<String> = ["ceo", "cfo"].map(String::from).to_vec();
        let (fields, done) = team_moved("company", &Now::Here, &members, Some("test-company"));
        assert_eq!(
            rows(&fields),
            [
                ("Machine".into(), "this computer".into()),
                ("Members".into(), "ceo and cfo".into()),
            ]
        );
        assert_eq!(
            done.success.as_ref().unwrap().done.to_string(),
            "Moved team company back to this computer, every member answering here."
        );
        assert_eq!(
            nexts(&done),
            [
                "lnk agent chat send --team company --message <message>",
                "lnk agent team move company --on test-company"
            ]
        );
        declared(
            "agent team move",
            &cmd!("lnk agent team move company --here"),
            &done,
        );
    }

    /// One agent moved to a box says the box and its cloud, never "this
    /// computer", the box's own word for itself.
    #[test]
    fn an_agent_on_a_box_names_the_box() {
        let now = Now::Box {
            name: "work".into(),
            cloud: Some("gcp".into()),
        };
        let (fields, done) = agent_moved("cdo", &now, "your box work");
        assert_eq!(
            rows(&fields),
            [
                ("Agent".into(), "cdo".into()),
                ("Box".into(), "work".into()),
                ("Cloud".into(), "gcp".into()),
            ]
        );
        assert_eq!(nexts(&done), ["lnk agent move here --agent cdo"]);
        declared(
            "agent move",
            &cmd!("lnk agent move --on work --agent cdo"),
            &done,
        );
    }

    /// A quiet program's failure shows its last lines under the move's
    /// own headline; one that said nothing, the headline alone.
    #[test]
    fn a_quiet_failure_shows_its_last_lines() {
        let home = link_test_kit::TempDir::new("said");
        let failed = Kept::of(&mut sh(
            &home,
            "for n in $(seq 1 30); do echo \"Get:$n apt\"; done; echo 'E: no room' >&2; exit 1",
        ))
        .unwrap();
        assert!(!failed.status.success());
        let report = link_format::Report::from(failed.under("box b1 isn't ready".into()));
        assert_eq!(report.headline.to_string(), "box b1 isn't ready.");
        let tail: Vec<&str> = report
            .tail
            .as_ref()
            .unwrap()
            .lines
            .iter()
            .map(|l| l.as_str())
            .collect();
        assert_eq!(tail.len(), TAIL_LINES);
        assert_eq!(tail.last(), Some(&"E: no room"));
        assert!(!tail.contains(&"Get:1 apt"), "{tail:?}");
        let silent = Kept::of(&mut sh(&home, "exit 3")).unwrap();
        let report = link_format::Report::from(silent.under("it failed".into()));
        assert!(report.tail.is_none() && report.why.is_none());
    }

    /// A warning the start there said is said again once, its mark
    /// dropped, so it never reads "! !".
    #[test]
    fn a_warning_said_there_is_kept_once() {
        let home = link_test_kit::TempDir::new("said");
        let said = Kept::of(&mut sh(
            &home,
            "echo '✓ ceo is running.'; echo '! Your agent stops when you log out.' >&2",
        ))
        .unwrap();
        assert_eq!(warnings(&said), ["Your agent stops when you log out."]);
    }

    /// `lnk agent left`'s notes, without its result line.
    #[test]
    fn what_left_says_is_kept_as_notes() {
        let home = link_test_kit::TempDir::new("said");
        let left = Kept::of(&mut sh(&home, "echo '✓ Deleted cdo'\"'\"'s settings.'; echo '  Its files stay in ~/x for 30 days.' >&2"))
        .unwrap();
        let notes: Vec<String> = left.notes().map(|n| n.0.to_string()).collect();
        assert_eq!(notes, ["Its files stay in ~/x for 30 days."]);
    }
}
