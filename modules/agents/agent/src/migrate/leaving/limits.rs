//! What a move out of Link leaves, and what it changes for the agent, as its
//! plan says before the question.

use super::*;
use link_settings::folders::tilde;

/// What a move of `agent` out of Link as `to` can't take, a line each. One
/// only `passing` through Link goes from there once it's out.
pub(super) fn of(
    agent: &str,
    to: &str,
    settings: &Settings,
    stays: &set_aside::leaving::Stays,
    passing: bool,
) -> anyhow::Result<Vec<String>> {
    let name = name_of(to);
    let files = tilde(&settings.files());
    let mut lines = vec![
        format!(
            "{name}'s own install runs outside Link's sandbox and reaches your whole computer. \
             The agent's model key is written in its settings, as {name} reads it."
        ),
        format!(
            "Left with {agent} under Link: its bots, its schedules, and secrets other than its \
             model key. {name}'s own settings connect its bots again."
        ),
        format!("{agent}'s schedules don't run while it's out."),
        match to {
            "hermes" => {
                format!("{agent}'s files stay in {files}, where {name} keeps working in them.")
            }
            "openclaw" => format!(
                "{agent}'s files stay in {files}. OpenClaw works in a folder of its own, \
                 ~/.openclaw/workspace: give it their path there."
            ),
            _ => format!("{agent}'s files stay in {files}: start {name} there to work in them."),
        },
    ];
    if let Some(id) = settings.agent_id() {
        let teams = link_agent::settings::teams_of(id)?;
        if !teams.is_empty() {
            let teams: Vec<String> = teams.iter().map(|team| team.name.to_string()).collect();
            lines.push(format!(
                "The team {} goes on without {agent} while it's out.",
                link_format::clean(&teams.join(", "))
            ));
        }
    }
    let aside = settings::config_of(agent).join(link_agent::constants::SET_ASIDE_FOLDER);
    let aside = tilde(&aside);
    if !stays.home.is_empty() {
        let home = tilde(&settings.box_of(to));
        let place = match (passing, stays.back) {
            (true, _) => format!("go from {home} to a folder it names at its end"),
            (_, true) => format!("stay with {agent} under Link, in {home}"),
            (_, false) => format!("go from {home} to {aside}"),
        };
        lines.push(format!(
            "What {name} would run, trust, or sign in with by itself doesn't go with it. These \
             {place}: {}.",
            set_aside::leaving::some(&stays.home)
        ));
    }
    if !stays.files.is_empty() {
        lines.push(format!(
            "{name} would run or trust these in {files}, so they go to {}: {}.",
            match passing {
                true => "a folder it names at its end",
                false => &aside,
            },
            set_aside::leaving::some(&stays.files)
        ));
    }
    let notes = settings.files().join("memory");
    let kept = std::fs::read_dir(&notes).is_ok_and(|mut entries| entries.next().is_some());
    if kept && !passing {
        let notes = tilde(&notes);
        lines.push(match Adapter::find_or_add(to)?.contract()?.workspace {
            Some(_) => format!(
                "The notes in {notes} go into {name}'s memory with it. One whose name is \
                 taken there goes in beside it, under a name of its own."
            ),
            None => format!("The notes in {notes} stay there: {name} doesn't read them."),
        });
    }
    if to == "openclaw" || to == "deepseek" {
        lines.push(format!(
            "{name}'s own install takes no conversations from elsewhere. Those it didn't hold \
             itself stay with {agent} under Link."
        ));
    }
    if to == "openclaw" {
        lines.push("OpenClaw doesn't take tool server definitions from another harness.".into());
    }
    if to == "deepseek" {
        lines.push(
            "DeepSeek has no memory of its own: the agent's memory stays in its files.".into(),
        );
        lines.push(format!(
            "DeepSeek takes Link's tool servers only with each session: {agent}'s stay with it \
             under Link."
        ));
    }
    Ok(lines)
}
