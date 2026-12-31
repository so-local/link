//! Team moves compose ordinary agent streams; every member is paused
//! before any switch is sent and the team is activated only when whole.
mod unfinished;

pub(crate) use unfinished::{finishing, holds, recover_member, saved, switching, unfinished};

use anyhow::ensure;
use link_agent::{
    cli, hosted, moved,
    settings::{self, Settings},
};
use link_agent_contract::moving;
use link_agent_contract::moving::Phase;
use link_agent_place as cloud;
use link_agent_place::Account;
use link_agent_place::Request;
use link_agent_place::teams::Action;
use link_agent_place::teams::Movement;
use link_format::WithinExt;
use link_format::{Done, Out, Report, Sentence};
use link_secretive::Duplicate;
use std::{
    io::{Read, Seek, Write},
    path::Path,
};

use crate::moving::journal::Step;
use unfinished::Finish;

/// Where a team moves: a cloud account that hosts teams, or here.
fn to(args: &cli::TeamMoveArgs) -> anyhow::Result<String> {
    let slots = cli::slots(&args.on, &args.cloud, &args.zone, args.here, &args.place);
    match slots.target()? {
        Some(link_workplace::Target::Here) => Ok("here".into()),
        Some(link_workplace::Target::Cloud { cloud, zone: None }) => Ok(cloud),
        _ => {
            anyhow::bail!("a team moves to --cloud <cloud>, --on <box>, or --here")
        }
    }
}

pub(super) fn run(out: &mut Out, args: cli::TeamMoveArgs) -> Result<Done, Report> {
    let slots = cli::slots(&args.on, &args.cloud, &args.zone, args.here, &args.place);
    let target = slots.target().map_err(anyhow::Error::from)?;
    // A move of the team that ended without a word, to or from a box,
    // finished or taken back first, whichever way it was going.
    if crate::moving::teams::recover_named(out, &args.team, crate::moving::journal::Ending::Move)? {
        let team = link_format::Name::new("team", &args.team);
        return Err(crate::moving::teams::ended_now(&team, target.as_ref()));
    }
    if let Some(said) = unfinished::recover_named(out, &args.team, target.as_ref())? {
        return Ok(Done::success(Sentence::adopt(&said)));
    }
    // A team on one of your boxes comes back from it; one kept here goes
    // to a box where the cloud named hosts no teams.
    if let Some((id, away)) = link_agent::box_teams::named(&args.team)? {
        return match target {
            Some(link_workplace::Target::Here) => {
                crate::moving::teams::back(out, &id, away, args.no_start)
            }
            _ => Err(Report::error(link_format::sentence!(
                "{} is on {}: bring it back before moving it elsewhere.",
                link_format::Name::new("team", &away.name),
                link_format::Name::new("box", &away.box_name)
            ))
            .exit(link_format::Exit::Usage)
            .next(
                link_format::cmd!(
                    "lnk agent team move {} --here",
                    link_format::Name::new("team", &away.name)
                ),
                "bring it back",
            )),
        };
    }
    if let Some(to @ (link_workplace::Target::On(_) | link_workplace::Target::Cloud { .. })) =
        &target
        && !args.team.contains('@')
        && settings::team_path(&args.team).exists()
        && !hosts_teams(to)
    {
        return crate::moving::teams::to_box(out, &args.team, to, args.no_start, args.yes);
    }
    let to = to(&args)?;
    if to == "here" {
        // A team kept here is here already: never asked of the clouds,
        // which hold none of that name.
        if !args.team.contains('@') && settings::team_path(&args.team).exists() {
            return Err(here_already(&args.team));
        }
        return Ok(Done::success(Sentence::adopt(&fetch_here(out, args)?)));
    }
    Ok(Done::success(Sentence::adopt(&send(out, args)?)))
}

/// `lnk agent team move <team> --here` of team `team`, kept here: a
/// usage refusal, with the moves that take it elsewhere.
fn here_already(team: &str) -> Report {
    let shown = link_format::Name::new("team", team);
    Report::error(link_format::sentence!("Team {} is here already.", &shown))
        .exit(link_format::Exit::Usage)
        .next(
            link_format::cmd!("lnk agent team move {} --on <box>", &shown),
            "move it to one of your boxes",
        )
}

/// Whether `to` is a cloud account that hosts teams, as its adapter
/// answers: a box, or an account that hosts none, takes the whole team
/// onto one of your boxes instead.
fn hosts_teams(to: &link_workplace::Target) -> bool {
    match to {
        link_workplace::Target::Cloud { cloud, .. } => {
            cloud::account(cloud).is_some_and(|account| hosted::runs_agents(&account))
        }
        _ => false,
    }
}

/// The team moved to a cloud account that hosts teams: what to say.
fn send(out: &mut Out, args: cli::TeamMoveArgs) -> anyhow::Result<String> {
    let team = settings::team(&args.team)?;
    ensure!(
        team.members.values().all(|m| m.owner.is_none()),
        "remove outside members before moving a team to a machine"
    );
    let account =
        cloud::account(&to(&args)?).within("name a cloud account that hosts teams, or --here")?;
    let agents: Vec<Settings> = team
        .members
        .values()
        .map(|member| {
            let name = settings::names()?
                .into_iter()
                .find(|n| settings::key_of(n) == member.id)
                .within("every team member must be on this machine")?;
            let settings = Settings::load(&name)?;
            let grants = link_agent::sandbox_file::of(&name).spec.teams;
            for other in settings::teams_of(&member.id)? {
                let reaches = grants
                    .get(&other.name)
                    .is_some_and(|grant| !grant.write.is_empty() || !grant.read.is_empty());
                ensure!(
                    other.id == team.id || other.shared.is_none() || !reaches,
                    "{} also shares team {}: move that team together",
                    settings.name,
                    other.name
                );
            }
            Ok(settings)
        })
        .collect::<anyhow::Result<_>>()?;
    // One move of the team, and of each member, at a time.
    let _team = crate::lossy(crate::moving::teams::team_lock(&team.id, &team.name))?;
    let _members = crate::moving::teams::lock_all(
        agents
            .iter()
            .map(|agent| (agent.agent_id().unwrap_or_default(), &*agent.name)),
    )?;
    for agent in &agents {
        crate::lossy(crate::migrate::before_move(out, &agent.name))?;
    }
    let file = std::fs::read_to_string(settings::team_path(&args.team))?;
    // Each member with its settings files, so the cloud decides whether
    // it runs every member before any copy starts.
    let hosted_agents = agents
        .iter()
        .map(|a| {
            Ok(link_agent_place::teams::TeamMemberIn {
                id: a.agent_id().map(str::to_string).unwrap_or_default(),
                name: a.name.clone(),
                settings: settings_files(&a.name)?,
            })
        })
        .collect::<anyhow::Result<_>>()?;
    let group = super::remote::call(
        &account,
        Action::BeginIn(link_agent_place::teams::TeamActionBeginIn {
            file: file.clone(),
            agents: hosted_agents,
            size: 0,
        }),
    )?
    .movement
    .within("the cloud named no team move")?;
    let mut have = moving::Have::new();
    let moved = format!("Moved team {} to {}.", team.name, account.name);
    let mut finish = Finish {
        account: account.name.clone(),
        group: group.clone(),
        incoming: true,
        no_start: false,
        step: Step::Paused,
    };
    // Whether the move is noted here, as it is before any member pauses.
    let mut noted = false;
    let done = (|| {
        check(&group)?;
        ensure!(group.file == file, "the cloud returned another team's file");
        let mut attachments_left = 0;
        for phase in [Phase::Copy, Phase::Switch] {
            if phase == Phase::Switch {
                ensure!(
                    std::fs::read_to_string(settings::team_path(&args.team))? == file,
                    "the team changed during its move: try again"
                );
                finish.save()?;
                noted = true;
                for agent in &agents {
                    crate::moving::sending::pause(out, agent)?;
                }
            }
            let mut archive = moving::temporary_file()?;
            let current = team
                .shared
                .as_ref()
                .map(|shared| moving::have_of(shared, "files/shared"))
                .transpose()?
                .unwrap_or_default();
            let removed: Vec<_> = have
                .keys()
                .filter(|p| p.starts_with("files/shared/") && !current.contains_key(*p))
                .cloned()
                .collect();
            let manifest = serde_json::json!({"format":moving::PROTOCOL.current,"phase":phase,"move":group.id,"team":file,"removed":removed});
            let mut tar = tar::Builder::new(&mut archive);
            moving::append_manifest(&mut tar, &serde_json::to_vec(&manifest)?)?;
            for member in &group.members {
                let agent = agents
                    .iter()
                    .find(|a| a.agent_id() == Some(&member.id))
                    .within("the cloud changed the team's members")?;
                let mut stream = moving::temporary_file()?;
                let mut sending = agent.duplicate();
                if phase == Phase::Switch {
                    let without = if member.manages_models() {
                        moved::models::keep(agent)?;
                        sending.model = None;
                        sending.fallback = None;
                        vec![
                            link_agent_identity::own::OwnSecret::Model.to_use()?,
                            link_agent_identity::own::OwnSecret::Fallback.to_use()?,
                        ]
                    } else {
                        moved::models::release(&member.id)?;
                        Vec::new()
                    };
                    link_secret_contract::copied_without(
                        agent.service_id()?,
                        link_secret_contract::Place::of_account(&account.name, None),
                        without,
                    )?;
                }
                crate::moving::sending::send_to(
                    stream.try_clone()?,
                    &sending,
                    phase,
                    Some(member.movement.clone()),
                    have.iter()
                        .filter_map(|(path, hash)| {
                            path.strip_prefix(&format!("files/members/{}/", member.id))
                                .map(|p| (p.to_string(), hash.clone()))
                        })
                        .collect(),
                    if phase == Phase::Switch {
                        Some(member.seal_to.as_ref().within("the hosting account supplied no per-move receiver for this team member")?)
                    } else {
                        None
                    },
                    // A hosting account takes the harness's state at the switch.
                    false,
                )?;
                stream.rewind()?;
                parts(&mut tar, &member.id, &mut stream)?;
            }
            if let Some(shared) = &team.shared {
                moving::append_folder(
                    &mut tar,
                    shared,
                    "files/shared",
                    &have,
                    None,
                    &link_files::layout::Hidden::TransferScratch.path(),
                )?;
            }
            moving::append_end(&mut tar)?;
            tar.finish()?;
            drop(tar);
            archive.rewind()?;
            let mut child = cloud::spawn(
                &account.kind,
                "agent-receive",
                &request(&account, &group, phase),
            )?;
            std::io::copy(
                &mut archive,
                child.stdin.as_mut().within("no stream input")?,
            )?;
            drop(child.stdin.take());
            let output = child.wait_with_output()?;
            ensure!(
                output.status.success(),
                "the cloud refused the team's {}",
                phase.name()
            );
            let reply: cloud::Reply = serde_json::from_slice(&output.stdout)?;
            if !reply.have.is_empty() {
                have = reply.have.clone();
            }
            if phase == Phase::Switch {
                ensure!(
                    reply.answers == Some(true),
                    "the cloud didn't confirm the team's switch"
                );
                attachments_left = reply.attachments_left.unwrap_or(0);
                finish.step = Step::Switched;
                finish.save()?;
            }
        }
        // Every member answers there: each copy here goes.
        finish.settle(out)?;
        crate::moving::said::attachments_left(
            out,
            attachments_left,
            &link_format::Name::new("team", &args.team),
            crate::moving::said::messages_alone(&crate::moving::hosted_place(&account.name)),
        );
        for agent in &agents {
            crate::moving::said::connections_left(
                out,
                &agent.name,
                &crate::moving::hosted_place(&account.name),
                agent.connections.keys(),
            );
        }
        Ok(moved.clone())
    })();
    if done.is_err() && !noted {
        // Nothing paused here, so why it failed is what's said first.
        if let Err(err) = hosted::undo(&account, &group.id) {
            out.block(
                Report::warning(link_format::sentence!(
                    "The cloud didn't say the move is over. Every member answers here."
                ))
                .why(Sentence::adopt(&format!("{err:#}"))),
            );
        }
    } else if done.is_err() && finish.step == Step::Paused {
        // Resumed only once the cloud says it has no active copy; taken
        // there, its answer lost, it's finished as one that was heard.
        match finish.settle(out) {
            Ok(true) => return Ok(moved),
            Ok(false) => {}
            Err(err) if finish.step == Step::Switched => return Err(err),
            Err(err) => finish.held(out, &team.name, err),
        }
    }
    done
}

fn parts<W: Write>(
    tar: &mut tar::Builder<W>,
    id: &str,
    file: &mut std::fs::File,
) -> anyhow::Result<()> {
    let mut chunk = 0;
    while file.stream_position()? < file.metadata()?.len() {
        let len = (file.metadata()?.len() - file.stream_position()?).min(64 << 20);
        let mut header = tar::Header::new_gnu();
        header.set_mode(0o600);
        moving::append_file(
            tar,
            &mut header,
            Path::new(&format!("files/members/{id}/{chunk:08}.part")),
            (&mut *file).take(len),
            len,
            &Default::default(),
            &link_files::layout::Hidden::TransferScratch.path(),
        )?;
        chunk += 1;
    }
    Ok(())
}
fn request(account: &Account, group: &Movement, phase: Phase) -> Request {
    Request {
        account: account.duplicate(),
        r#move: Some(group.id.clone()),
        phase: Some(phase),
        ..Default::default()
    }
}
fn check(group: &Movement) -> anyhow::Result<()> {
    moving::check_move_id(&group.id)?;
    let team = link_agent_spec::parse_team(&group.file)?;
    ensure!(
        group.members.len() == team.members.len() && !group.members.is_empty(),
        "the cloud omitted team members"
    );
    let mut ids = std::collections::BTreeSet::new();
    let mut movements = std::collections::BTreeSet::from([group.id.as_str()]);
    for member in &group.members {
        ensure!(
            ids.insert(&member.id) && movements.insert(&member.movement),
            "the cloud repeated a team member or move"
        );
        moving::check_move_id(&member.movement)?;
        link_machine::machine::check_name(&member.name)?;
        ensure!(
            team.members
                .values()
                .any(|m| m.id == member.id && m.owner.is_none()),
            "the cloud changed team members"
        );
    }
    Ok(())
}

fn fetch_here(out: &mut Out, args: cli::TeamMoveArgs) -> anyhow::Result<String> {
    let (account, listed) = super::remote::find_moving(&args.team)?;
    ensure!(
        !settings::team_path(&listed.name).exists(),
        "a team of this name is here already"
    );
    let _team = crate::lossy(crate::moving::teams::team_lock(&listed.id, &listed.name))?;
    let group = super::remote::call(
        &account,
        Action::BeginOut(link_agent_place::teams::TeamActionBeginOut {
            team: listed.id.clone(),
        }),
    )?
    .movement
    .within("the cloud named no move")?;
    let root = link_files::layout::Hidden::TeamMoving
        .path()
        .join(&group.id);
    let recipient = link_secretive::Recipient::new();
    let mut have = moving::Have::new();
    let mut finish = Finish {
        account: account.name.clone(),
        group: group.clone(),
        incoming: false,
        no_start: args.no_start,
        step: Step::Paused,
    };
    // Whether the move is noted here, as it is before the account pauses
    // the team.
    let mut noted = false;
    let mut _members = None;
    let result = (|| {
        check(&group)?;
        let team = link_agent_spec::parse_team(&group.file)?;
        ensure!(
            team.id == listed.id && team.name == listed.name,
            "the cloud answered with another team than the one asked for"
        );
        for member in &group.members {
            ensure!(
                !Settings::path_of(&member.name).exists(),
                "agent {} is here already",
                member.name
            );
        }
        _members = Some(crate::moving::teams::lock_all(
            group.members.iter().map(|m| (&*m.id, &*m.name)),
        )?);
        let _copying = unfinished::copying(&group.id)?;
        for phase in [Phase::Copy, Phase::Switch] {
            let mut req = request(&account, &group, phase);
            req.seal_to = Some(recipient.seal_to().clone());
            req.have = have.clone();
            if phase == Phase::Switch {
                finish.save()?;
                noted = true;
            }
            let mut child = cloud::spawn(&account.kind, "agent-send", &req)?;
            drop(child.stdin.take());
            link_format::aside_unless_missing(
                AsRef::<std::path::Path>::as_ref(&root.join("files/members")),
                std::fs::remove_dir_all(root.join("files/members")),
            );
            moving::unpack(
                child.stdout.take().within("no stream from cloud")?,
                |manifest, head| {
                    ensure!(
                        head.move_id == group.id
                            && head.phase == phase
                            && manifest["team"] == group.file,
                        "another team's stream"
                    );
                    for removed in &head.removed {
                        ensure!(
                            removed.starts_with("files/shared/"),
                            "a team removes only shared files"
                        );
                        moving::remove_under(&root, removed)?;
                    }
                    Ok(root.clone())
                },
            )?;
            ensure!(child.wait()?.success(), "the team's stream stopped");
            if phase == Phase::Copy {
                for member in &group.members {
                    let file = member_stream(&root, &member.id)?;
                    let copied = link_agent::transfer::receive(file, None, |manifest| {
                        ensure!(
                            manifest.agent.id() == member.id && manifest.agent.name == member.name,
                            "a member stream names another agent"
                        );
                        Ok(())
                    })?;
                    let link_agent::transfer::Received::Copied { have: copied, .. } = copied else {
                        anyhow::bail!("the member's copy was another phase")
                    };
                    for (path, hash) in copied {
                        have.insert(format!("files/members/{}/{path}", member.id), hash);
                    }
                }
                let shared = root.join("files/shared");
                if shared.exists() {
                    have.extend(moving::have_of(&shared, "files/shared")?);
                }
                continue;
            }
            // The team here first, its shared folder in place: each member
            // arriving derives its grant of the folder from the team's file.
            // Asked again, as the copy took a while.
            ensure!(
                !settings::team_path(&team.name).exists(),
                "a team of this name is here already"
            );
            let names = group
                .members
                .iter()
                .map(|member| (member.id.clone(), member.name.clone()))
                .collect();
            let known = link_agent::transfer::Known::load(&team.id)?.and_then(|known| known.team);
            let (settled, notes) =
                link_agent::transfer::settle_team(&group.file, known.as_deref(), &names)?;
            for note in notes {
                out.block(link_format::Note(link_format::Sentence::adopt(&note)));
            }
            let mut table: toml::Table = toml::from_str(&settled)?;
            // Its ID taken in its ledger here, refused once retired.
            settings::ids::TEAMS.arrive(&team.name, &team.id)?;
            // A folder left under its name is an earlier team's.
            super::put_aside(&team.name)?;
            let shared = settings::team_dir(&team.name).join("shared");
            if team.shared.is_some() {
                link_files::create_private_dir(&settings::team_dir(&team.name))?;
                let source = root.join("files/shared");
                if source.exists() {
                    super::aside::place(&source, &shared)?;
                } else {
                    std::fs::create_dir_all(&shared)?;
                }
                table.insert(
                    "files".into(),
                    toml::Value::Table(toml::Table::from_iter([(
                        "shared".into(),
                        toml::Value::String(shared.display().to_string()),
                    )])),
                );
            }
            // In the order its file in the cloud gave, the lead first.
            super::write_team_listed(
                &team.name,
                &table,
                &link_agent_spec::listed_members(&group.file)?,
            )?;
            // Each member's stream is validated by the ordinary receiver;
            // none starts while another is still being prepared.
            for member in &group.members {
                let file = member_stream(&root, &member.id)?;
                let (agent, _) = crate::moving::receiving::receive_team(
                    out, file, &recipient, args.yes, member,
                )?
                .within("no switched member")?;
                ensure!(
                    agent.agent_id() == Some(&member.id) && agent.name == member.name,
                    "a member stream names another agent"
                );
            }
            finish.step = Step::Switched;
            finish.save()?;
            finish.settle(out)?;
        }
        Ok(format!("Moved team {} here.", listed.name))
    })();
    if result.is_err() && !noted {
        // The team never paused there, and nothing of it came here.
        link_format::aside_unless_missing(&root, std::fs::remove_dir_all(&root));
        // Said beside why the move failed, never in its place.
        if let Err(err) = hosted::undo(&account, &group.id) {
            out.block(
                Report::warning(link_format::sentence!(
                    "The cloud didn't say the move is over. The team answers there."
                ))
                .why(Sentence::adopt(&format!("{err:#}"))),
            );
        }
    } else if result.is_err() && finish.step == Step::Paused {
        // What came here goes only once the cloud says it has the team.
        if let Err(err) = finish.settle(out) {
            finish.held(out, &listed.name, err);
        }
    }
    result
}

fn member_stream(root: &Path, id: &str) -> anyhow::Result<std::fs::File> {
    let folder = root.join("files/members").join(id);
    let mut chunks = std::fs::read_dir(&folder)?
        .map(|e| e.map(|e| e.path()))
        .collect::<Result<Vec<_>, _>>()?;
    chunks.sort();
    let mut file = moving::temporary_file()?;
    for (n, path) in chunks.into_iter().enumerate() {
        ensure!(
            path.file_name().and_then(|p| p.to_str()) == Some(format!("{n:08}.part").as_str()),
            "member chunks are ordered"
        );
        std::io::copy(
            &mut moving::open_under(root, path.strip_prefix(root)?)?,
            &mut file,
        )?;
    }
    file.rewind()?;
    Ok(file)
}

/// The settings files agent `name`'s Safe holds of those that decide
/// whether a cloud runs it (`settings.toml`, `agent.toml`,
/// `sandbox.toml`), each by name, as text.
fn settings_files(name: &str) -> anyhow::Result<std::collections::BTreeMap<String, String>> {
    let folder = settings::configuration_of(name);
    let mut files = std::collections::BTreeMap::new();
    for file in ["settings.toml", settings::SETTINGS_FILE, "sandbox.toml"] {
        let path = folder.join(file);
        match std::fs::read_to_string(&path) {
            Ok(text) => {
                files.insert(file.to_string(), text);
            }
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
            Err(err) => return Err(err).within(format!("reading {}", path.display())),
        }
    }
    Ok(files)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A team here already, moved here, is a usage refusal that says so
    /// and ends on a Next its command declares.
    #[test]
    fn a_team_here_already_is_a_usage_refusal() {
        let report = here_already("company");
        assert_eq!(report.headline.to_string(), "Team company is here already.");
        assert_eq!(report.exit, link_format::Exit::Usage);
        let actions: toml::Value = crate::navigation::navigation();
        let fail: Vec<String> = actions["agent team move"]["fail"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap().to_owned())
            .collect();
        let typed = link_format::cmd!("lnk agent team move company --here");
        let nexts: Vec<String> = report.next.0.iter().map(|n| n.command.text()).collect();
        assert_eq!(nexts, ["lnk agent team move company --on <box>"]);
        for next in &report.next.0 {
            assert!(link_format::nexts::declares(&fail, &next.command, &typed));
        }
    }
}
