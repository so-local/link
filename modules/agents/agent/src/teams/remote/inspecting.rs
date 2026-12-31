//! Show or delete a hosted team without making team state here, each one
//! typed call (`agent.team.show`, `agent.team.delete`).
use super::*;
use link_format::{Note, Question, prose};

pub(in crate::teams) fn show(
    out: &mut Out,
    named: &str,
    only: Option<&str>,
    json: bool,
) -> Result<Done, Report> {
    let (account, hosted) = find(named)?;
    let mut args = serde_json::json!({"team": hosted.resource()});
    if let Some(member) = only {
        args["member"] = member.into();
    }
    let mut shown = rest(&account, "agent.team.show", args, None)?;
    // The account it's on, as this machine names it.
    shown["account"] = account.name.clone().into();
    if json {
        link_actions::answer::reply::<link_agent_spec::declared::TeamsHostedShown>(out, &shown)?;
        return Ok(Done::shown());
    }
    let shown: link_agent_spec::declared::TeamsHostedShown =
        serde_json::from_value(shown).within("the team the account showed")?;
    let mut table = Table::new(
        ["Member", "Agent", "Purpose", "Membership", "Lead"],
        sentence!("No one is on it yet."),
    );
    for member in &shown.members {
        table.row([
            Name::new("member", &member.name).into(),
            Value::from(
                member
                    .workload
                    .0
                    .strip_prefix("agent:")
                    .unwrap_or(&member.workload.0)
                    .to_string(),
            ),
            Value::from(member.purpose.clone().unwrap_or_default()),
            Value::from(if member.joined { "joined" } else { "invited" }),
            Value::from(if shown.lead.as_ref() == Some(&member.name) {
                "yes"
            } else {
                ""
            }),
        ]);
    }
    out.block(table);
    Ok(Done::shown())
}

pub(in crate::teams) fn delete(out: &mut Out, named: &str, yes: bool) -> Result<Done, Report> {
    let (account, team) = find(named)?;
    let shown = Name::new("team", format!("{}@{}", team.name, account.name));
    let why = || {
        prose!(
            "Its members stay as agents, and its shared folder there is deleted with \
             the messages it held: pull the folder first with lnk storage pull to keep \
             its files."
        )
    };
    // --yes skips the question, never what it warns of.
    if yes {
        out.block(Report::warning(sentence!("Deleting team {}.", &shown)).why(why()));
    }
    if !out.ask(
        Question::confirm(sentence!("Delete team {}?", &shown), false)
            .why(why())
            .yes(yes),
    )? {
        out.block(Note(sentence!("Nothing deleted.")));
        return Ok(Done::shown());
    }
    act(
        out,
        &account,
        "agent.team.delete",
        serde_json::json!({"team": team.resource()}),
    )
}
