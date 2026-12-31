//! A team's own stream in its move to or from a box: its file, its shared
//! folder and its memory, `lnk agent team state-send` on one machine piped
//! into `lnk agent team receive` on the other, and `lnk agent team left`
//! on the machine it left.

use std::io::Write;
use std::process::Stdio;

use anyhow::ensure;
use link_agent::settings;
use link_agent::transfer::{self, Have, Phase};
use link_agent::{box_teams, moved};
use link_agent_contract::moving;
use link_format::{Note, Out, Sentence, WithinExt};

use super::super::place;
use super::super::there::WholeTeam;

/// Where a team's shared folder is in its stream.
pub(super) const SHARED: &str = "files/shared";
/// Where a team's memory is in its stream.
pub(super) const MEMORY: &str = "files/memory";
/// What a team's stream may remove since its copy.
pub(super) const STREAMED: [&str; 2] = [SHARED, MEMORY];
/// The team's file as its stream last said it, in staging.
pub(super) const TEAM_FILE: &str = "team.toml";
/// Where an earlier folder of the team was put aside, in staging.
pub(super) const ASIDE: &str = "aside";

// The team's own stream: its file, its shared folder and its memory.

/// Team `team`'s file, folder and memory folder here.
pub(super) struct Kept {
    pub(super) team: link_agent_spec::Team,
    pub(super) file: String,
}

impl Kept {
    pub(super) fn of(name: &str) -> anyhow::Result<Self> {
        let team = settings::team(name)?;
        let file = std::fs::read_to_string(settings::team_path(name))?;
        Ok(Self { team, file })
    }

    pub(super) fn memory_dir(&self) -> std::path::PathBuf {
        settings::team_dir(&self.team.name).join("memory")
    }

    /// What its stream holds, as a [`Have`].
    pub(super) fn have(&self) -> anyhow::Result<Have> {
        let mut have = Have::new();
        if let Some(shared) = &self.team.shared {
            have.extend(moving::have_of(shared, SHARED)?);
        }
        have.extend(moving::have_of(&self.memory_dir(), MEMORY)?);
        Ok(have)
    }
}

/// `lnk agent team state-send`: phase `phase` of team `name`'s stream on
/// stdout, but what `held` says the other end holds the same.
pub(crate) fn state_send(
    name: &str,
    phase: Phase,
    move_id: &str,
    held: &Have,
) -> anyhow::Result<()> {
    moving::check_move_id(move_id)?;
    let kept = Kept::of(name)?;
    let current = kept.have()?;
    let removed: Vec<&String> = held
        .keys()
        .filter(|path| STREAMED.iter().any(|s| path.starts_with(&format!("{s}/"))))
        .filter(|path| !current.contains_key(*path))
        .collect();
    let manifest = serde_json::json!({
        "format": moving::PROTOCOL.current,
        "phase": phase,
        "move": move_id,
        "team": kept.file,
        "removed": removed,
    });
    let mut tar = tar::Builder::new(std::io::BufWriter::with_capacity(
        64 * 1024,
        link_format::streams::protocol(),
    ));
    moving::append_manifest(&mut tar, &serde_json::to_vec(&manifest)?)?;
    let spool = link_files::layout::Hidden::TransferScratch.path();
    if let Some(shared) = kept.team.shared.as_ref().filter(|s| s.is_dir()) {
        moving::append_folder(&mut tar, shared, SHARED, held, None, &spool)?;
    }
    if kept.memory_dir().is_dir() {
        moving::append_folder(&mut tar, &kept.memory_dir(), MEMORY, held, None, &spool)?;
    }
    moving::append_end(&mut tar)?;
    tar.into_inner()?.flush()?;
    Ok(())
}

/// Move `move_id`'s staging of a team's stream here.
pub(super) fn staging(move_id: &str) -> std::path::PathBuf {
    link_agent::transfer::moving_dir().join(format!("team-{move_id}"))
}

/// `lnk agent team receive`: phase `phase` of team `team_id`'s stream on
/// stdin, into staging here. A copy prints what staging holds; a switch
/// puts the team in place here, its file, its shared folder and its
/// memory, before any member comes.
pub(crate) fn receive(
    out: &mut Out,
    team_id: &str,
    phase: Phase,
    move_id: &str,
) -> anyhow::Result<()> {
    link_machine::machine::check_id(team_id)?;
    moving::check_move_id(move_id)?;
    let root = staging(move_id);
    let mut file = None;
    moving::unpack(std::io::stdin().lock(), |manifest, head| {
        ensure!(
            head.move_id == move_id && head.phase == phase,
            "another team move's stream"
        );
        let text = manifest["team"]
            .as_str()
            .within("the team's stream holds no team file")?;
        let team = link_agent_spec::parse_team(text)?;
        ensure!(team.id == team_id, "another team's stream");
        for removed in &head.removed {
            ensure!(
                STREAMED
                    .iter()
                    .any(|s| removed.starts_with(&format!("{s}/"))),
                "a team's stream removes only its shared folder's and its memory's files"
            );
            moving::remove_under(&root, removed)?;
        }
        file = Some(text.to_string());
        Ok(root.clone())
    })?;
    let file = file.within("the team's stream holds no team file")?;
    // Its copy's staging goes once the move is over (`left`).
    let _landing = crate::moving::claim::landing(team_id)?;
    if phase == Phase::Switch && !root.join(TEAM_FILE).exists() {
        link_format::aside_unless_missing(&root, std::fs::remove_dir_all(&root));
        return Err(link_format::refused(anyhow::anyhow!(
            "the team isn't put in place here: that move is over"
        )));
    }
    link_files::write_private(&root.join(TEAM_FILE), file.as_bytes())?;
    if phase == Phase::Copy {
        return print_staged(out, &root);
    }
    // Staging keeps the team's file and where an earlier folder was put
    // aside, for `left --undo` to put it back; it goes with the move.
    for note in place_team(&root, &file)? {
        out.block(Note(Sentence::adopt(&note)));
    }
    Ok(())
}

/// What staging `root` holds, as a [`Have`], printed on one line for
/// the side that sent it.
fn print_staged(out: &mut Out, root: &std::path::Path) -> anyhow::Result<()> {
    let mut have = moving::have_of(&root.join(SHARED), SHARED)?;
    have.extend(moving::have_of(&root.join(MEMORY), MEMORY)?);
    out.data(format!("{}\n", serde_json::to_string(&have)?).as_bytes());
    Ok(())
}

/// The team of `file` put in place here from staging `root`: its ID taken
/// in its ledger, its shared folder and memory where its file says, at
/// `~/Link/Teams/<team>/`, never at a path another machine named. Its
/// memory, when its file turns it on, is served at each member's start.
/// Coming back from a box, its file is held to the one this machine kept
/// when it left ([`transfer::settle_team`]). Returns what to say of it.
pub(super) fn place_team(root: &std::path::Path, file: &str) -> anyhow::Result<Vec<String>> {
    let mut away = box_teams::Away::load()?;
    let (file, notes) = match away.teams.remove(&link_agent_spec::parse_team(file)?.id) {
        Some(left) => transfer::settle_team(file, Some(&left.file), &left.members)?,
        None => (file.to_string(), Vec::new()),
    };
    let file = file.as_str();
    let team = link_agent_spec::parse_team(file)?;
    link_machine::machine::check_name(&team.name)?;
    let path = settings::team_path(&team.name);
    if path.exists() {
        let here = settings::team(&team.name)?;
        ensure!(
            here.id == team.id,
            "team {} here is another team: not putting the one moving in its place",
            team.name
        );
    }
    settings::ids::TEAMS.arrive(&team.name, &team.id)?;
    let dir = settings::team_dir(&team.name);
    // Left by an earlier stay: put aside, never mixed with what came, and
    // noted in staging so a move that doesn't finish puts it back.
    if dir.symlink_metadata().is_ok() {
        let aside = moved::aside_for(&format!("team-{}", team.name))?;
        crate::teams::aside::place(&dir, &aside).within(format!(
            "moving {} to {}",
            dir.display(),
            aside.display()
        ))?;
        link_files::write_private(&root.join(ASIDE), aside.display().to_string().as_bytes())?;
    }
    link_files::create_private_dir(&dir)?;
    let mut table: toml::Table = toml::from_str(file)?;
    let portable = settings::shared_text(&team.name, std::path::Path::new("shared"));
    let verbatim = table
        .get("files")
        .and_then(|files| files.get("shared"))
        .is_none_or(|shared| shared.as_str() == Some(portable.as_str()));
    if team.shared.is_some() {
        let shared = dir.join("shared");
        match root.join(SHARED).is_dir() {
            true => crate::teams::aside::place(&root.join(SHARED), &shared)?,
            false => link_files::create_private_dir(&shared)?,
        }
        table.insert(
            "files".into(),
            toml::Value::Table(toml::Table::from_iter([(
                "shared".into(),
                toml::Value::String(settings::shared_text(
                    &team.name,
                    std::path::Path::new("shared"),
                )),
            )])),
        );
    }
    if root.join(MEMORY).is_dir() {
        crate::teams::aside::place(&root.join(MEMORY), &dir.join("memory"))?;
    }
    // Its file as it came, byte for byte, where its folder's path is the
    // one every machine reads alike; written again where it named another.
    match verbatim {
        true => {
            link_files::create_private_dir(&settings::teams_dir())?;
            link_files::write_private(&path, file.as_bytes())
                .within(format!("writing {}", path.display()))?;
        }
        // In the order its file where it was gave, the lead first.
        false => crate::teams::write_team_listed(
            &team.name,
            &table,
            &link_agent_spec::listed_members(file)?,
        )?,
    }
    Ok(notes)
}

/// `lnk agent team left`: team `name` (`team_id`) left this machine. Its
/// file goes, and its own folder, its shared folder in it, is kept 30
/// days as a moved agent's files are, so nobody edits a copy the team no
/// longer reads. `undo`: the team's move here didn't finish, so what it
/// put here goes, staging too.
pub(crate) fn left(
    name: &str,
    team_id: &str,
    move_id: Option<&str>,
    undo: bool,
) -> anyhow::Result<()> {
    link_machine::machine::check_name(name)?;
    link_machine::machine::check_id(team_id)?;
    if let Some(move_id) = move_id {
        moving::check_move_id(move_id)?;
    }
    let _landing = crate::moving::claim::landing(team_id)?;
    // Where this move put an earlier folder aside, if it did: only ever a
    // folder of the moved files' own.
    let aside = move_id
        .and_then(|m| std::fs::read_to_string(staging(m).join(ASIDE)).ok())
        .map(std::path::PathBuf::from)
        .filter(|a| a.starts_with(moved::files_dir()) && a.is_dir());
    let path = settings::team_path(name);
    let team = match path.exists() {
        true => Some(settings::team(name)?),
        false => None,
    };
    if let Some(team) = &team {
        ensure!(
            team.id == team_id,
            "team {name} here is another team: not removing it"
        );
        crate::memory::forget_team(team);
    }
    let dir = settings::team_dir(name);
    match (undo, team.is_some()) {
        // What this move put here, which only it could have, as no team of
        // this name was here before it: gone, and what it put aside back.
        (true, true) => {
            if dir.symlink_metadata().is_ok() {
                std::fs::remove_dir_all(&dir)?;
            }
            if let Some(aside) = aside {
                crate::teams::aside::place(&aside, &dir)
                    .within(format!("putting {} back", dir.display()))?;
            }
        }
        // Its switch never came here: nothing of the team is to remove.
        (true, false) => {}
        (false, _) => {
            crate::teams::put_aside(name)?;
        }
    }
    if team.is_some() {
        std::fs::remove_file(&path).within(format!("removing {}", path.display()))?;
    }
    if let Some(move_id) = move_id {
        link_format::aside_unless_missing(
            AsRef::<std::path::Path>::as_ref(&staging(move_id)),
            std::fs::remove_dir_all(staging(move_id)),
        );
    }
    Ok(())
}

/// `lnk agent team <args>` on `at`: here, or on a box through `lnk box
/// run`.
pub(super) fn team_at(at: &Option<String>, args: &[&str]) -> std::process::Command {
    let mut command = link_core::lnk();
    if let Some(name) = at {
        command.args(["box", "run", name, "--"]);
    }
    command.args(["agent", "team"]).args(args);
    command
}

/// Phase `phase` of team `name`'s (`team_id`'s) stream, from `from` to
/// `to`, but what `have` says `to` holds: what staging there holds after
/// a copy.
pub(super) fn carry(
    name: &str,
    team_id: &str,
    from: &Option<String>,
    to: &Option<String>,
    phase: Phase,
    move_id: &str,
    have: &Have,
) -> anyhow::Result<Have> {
    let mut sender = team_at(
        from,
        &[
            "state-send",
            name,
            "--phase",
            phase.name(),
            "--move",
            move_id,
            "--held",
            "-",
        ],
    )
    .stdin(Stdio::piped())
    .stdout(Stdio::piped())
    .spawn()
    .within("running lnk agent team state-send")?;
    sender
        .stdin
        .take()
        .within("no input to send")?
        .write_all(&serde_json::to_vec(have)?)?;
    let mut receiver = team_at(
        to,
        &[
            "receive",
            "--team-id",
            team_id,
            "--phase",
            phase.name(),
            "--move",
            move_id,
        ],
    )
    .stdin(Stdio::piped())
    .stdout(Stdio::piped())
    .spawn()
    .within("running lnk agent team receive")?;
    let piped = super::super::sending::pipe(&mut sender, &mut receiver, None, true);
    let sent = sender.wait()?;
    let output = receiver.wait_with_output()?;
    ensure!(
        sent.success(),
        "sending team {name}'s folder from {} failed (above)",
        place(from)
    );
    ensure!(
        output.status.success(),
        "receiving team {name}'s folder on {} failed (above)",
        place(to)
    );
    piped.within("carrying the team's folder")?;
    match phase {
        Phase::Copy => moving::read_have(output.stdout.as_slice()),
        _ => Ok(Have::new()),
    }
}

/// Team `name` (`team_id`) gone from `at` (`lnk agent team left`), or what
/// its move there put there gone (`undo`), as `whole` says the other end of
/// that move has it: whether it is.
pub(super) fn team_left(
    at: &Option<String>,
    (name, team_id): (&str, &str),
    move_id: &str,
    undo: bool,
    whole: &WholeTeam,
) -> bool {
    if !whole.frees(team_id, at) {
        return false;
    }
    let mut args = vec!["left", name, "--team-id", team_id, "--move", move_id];
    if undo {
        args.push("--undo");
    }
    team_at(at, &args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}
