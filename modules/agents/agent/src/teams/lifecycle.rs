//! Start and stand down a resolved roster without deleting its state.
use super::*;
use link_format::{Fields, Steps};

pub(super) async fn run(out: &mut Out, named: String, start: bool) -> Result<Done, Report> {
    if remote::is_remote(&named) {
        return remote::lifecycle(out, &named, start);
    }
    let team = team_now(&named)?;
    let ids = by_id()?;
    let mut members = Vec::new();
    for (_, member) in in_order(&team)? {
        let name = ids.get(&member.id).within(
            "a member is away: move the whole team here before changing its local lifecycle",
        )?;
        members.push(here(name)?);
    }
    match start {
        true => {
            let lead = team
                .lead
                .as_ref()
                .and_then(|lead| team.members.get(lead))
                .and_then(|lead| ids.get(&lead.id))
                .cloned();
            start_team(out, &team.name, lead, members).await
        }
        false => stop_team(out, &team.name, &mut members),
    }
}

/// `lnk agent team start`: every member started as one act. What the
/// members would each ask is asked once, and the sandbox checked once,
/// before any starts; each is then one counted step, its own lines kept;
/// and what they start without, or with beyond Link's defaults, is said
/// once after the last, naming every member it applies to.
async fn start_team(
    out: &mut Out,
    team: &str,
    lead: Option<String>,
    mut members: Vec<Settings>,
) -> Result<Done, Report> {
    let shown = Name::new("team", team);
    // Resolve every member before changing any service.
    for agent in &members {
        agent.spec()?;
    }
    if let Some(agent) = members.iter().find(|agent| agent.sandbox) {
        crate::confine::sandbox_can_run(crate::confine::start_without(&agent.name))?;
    }
    crate::creating::ask_for_members(out, &members).await?;
    let mut left_out = crate::tools::provide_team(out, &mut members)?;
    let names: Vec<String> = members.iter().map(|agent| agent.name.clone()).collect();
    let mut steps = Steps::new(members.len());
    crate::confine::gather_left_out();
    for (at, agent) in members.iter_mut().enumerate() {
        let starting = out.wait_step(
            &mut steps,
            phrase!("Starting {}", Name::new("agent", &agent.name)),
        );
        let started = crate::creating::start_member(agent).await;
        drop(starting);
        if let Err(failed) = started {
            crate::confine::left_out();
            return Err(member_failed(&shown, &names[..at], &agent.name, &failed));
        }
    }
    for (tool, agents) in crate::confine::left_out() {
        let all = left_out.entry(tool).or_default();
        for agent in agents {
            if !all.contains(&agent) {
                all.push(agent);
            }
        }
    }
    for note in summary(&members, &left_out)? {
        out.block(Note(note));
    }
    let (fields, done) = started(team, lead.as_deref(), &names);
    out.block(fields);
    Ok(done)
}

/// What a team's start ends on once all its members run: its lead and
/// its members running, and the Nexts that talk to it and move it.
fn started(team: &str, lead: Option<&str>, running: &[String]) -> (Fields, Done) {
    let shown = Name::new("team", team);
    let mut fields = Fields::new();
    if let Some(lead) = lead {
        fields = fields.row("Lead", Name::new("agent", lead));
    }
    let done = Done::success(sentence!("Started team {}.", &shown))
        .next(
            cmd!("lnk agent chat send --team {}", &shown),
            "talk to the team's lead",
        )
        .next(
            cmd!("lnk agent team move {} --cloud <cloud>", &shown),
            "move it to a cloud",
        );
    (fields.row("Running", agents_of(running)), done)
}

/// What a team's start says once after its last member: each tool left
/// out, and who runs beyond Link's defaults, each naming every member it
/// applies to.
fn summary(
    members: &[Settings],
    left_out: &crate::confine::LeftOut,
) -> Result<Vec<Sentence>, Report> {
    let mut said = Vec::new();
    for (tool, agents) in left_out {
        said.push(sentence!(
            "{} {} without tool {}, which isn't on this machine, and {} adds it.",
            agents_of(agents),
            verb(agents.len(), "starts", "start"),
            Name::new("tool", tool),
            cmd!(
                "lnk agent tool add {} --agent <name>",
                Name::new("tool", tool)
            )
        ));
    }
    let mut beyond = Vec::new();
    for agent in members {
        if !crate::permissions::beyond_lines(agent, agent.harness())?.is_empty() {
            beyond.push(agent.name.clone());
        }
    }
    if !beyond.is_empty() {
        said.push(sentence!(
            "{} {} beyond Link's defaults, and {} shows what each opens.",
            agents_of(&beyond),
            verb(beyond.len(), "runs", "run"),
            cmd!("lnk agent show --agent <name>")
        ));
    }
    Ok(said)
}

/// A team's start stopped at member `failed`, whose start said `why`:
/// those before it keep running, and its own start shows all it says.
fn member_failed(team: &Name, started: &[String], failed: &str, why: &Report) -> Report {
    let member = Name::new("agent", failed);
    // Its own words, ended by this sentence's stop.
    let headline = why.headline.to_string();
    let headline = headline.trim_end_matches(['.', '!', '?']).to_string();
    let why = match started {
        [] => prose!("No member started. {} said: {}.", &member, headline),
        started => prose!(
            "{} started and {} running. {} said: {}.",
            agents_of(started),
            verb(started.len(), "keeps", "keep"),
            &member,
            headline
        ),
    };
    Report::error(sentence!(
        "Team {} didn't start whole: {} didn't start.",
        team,
        &member
    ))
    .why(why)
    .next(
        cmd!("lnk agent start --agent {}", &member),
        "start it alone, saying all it does",
    )
}

/// `agents`, in the team's order, as the one list a team's members show
/// as.
fn agents_of(agents: &[String]) -> Value {
    link_agent::team_members::value(agents)
}

/// `one` for a single agent, else `many`.
fn verb(agents: usize, one: &'static str, many: &'static str) -> &'static str {
    match agents {
        1 => one,
        _ => many,
    }
}

/// `lnk agent team stop`: each member stopped, the rest stopped even
/// when one isn't.
fn stop_team(out: &mut Out, team: &str, members: &mut [Settings]) -> Result<Done, Report> {
    let mut failed = Vec::new();
    for agent in members.iter_mut() {
        if let Err(err) = crate::stopping::stop(agent) {
            failed.push(agent.name.clone());
            out.block(err);
        }
    }
    if !failed.is_empty() {
        return Err(anyhow::anyhow!("could not stop these members: {}", failed.join(", ")).into());
    }
    Ok(Done::success(sentence!(
        "Team {} is stopped; its agents and files are kept.",
        Name::new("team", team)
    )))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A failed member stops the team's start: it names who started and
    /// keeps running, and its Next is the member's own start.
    #[test]
    fn a_member_that_fails_stops_the_start_naming_who_started() {
        let team = Name::new("team", "company");
        let why = Report::error(sentence!("Its harness wouldn't start."));
        let report = member_failed(&team, &["ceo".into(), "coo".into()], "cfo", &why);
        assert_eq!(
            report.headline.to_string(),
            "Team company didn't start whole: cfo didn't start."
        );
        let said = report.why.as_ref().map(ToString::to_string).unwrap();
        assert!(
            said.contains("ceo and coo started and keep running"),
            "{said}"
        );
        assert!(said.contains("Its harness wouldn't start."), "{said}");
        let next: Vec<String> = report.next.0.iter().map(|n| n.command.text()).collect();
        assert_eq!(next, ["lnk agent start --agent cfo"]);
        let alone = member_failed(&team, &[], "ceo", &why);
        let said = alone.why.as_ref().map(ToString::to_string).unwrap();
        assert!(said.starts_with("No member started."), "{said}");
    }

    /// A started team says so, with its lead and its members running,
    /// and its Nexts talk to it and move it, as `actions.toml` declares;
    /// a failed one's Next is the member's own start, declared too.
    #[test]
    fn a_started_team_ends_on_its_lead_and_declared_nexts() {
        let running: Vec<String> = ["ceo", "coo", "cfo"].map(String::from).to_vec();
        let (fields, done) = started("company", Some("ceo"), &running);
        let rows: Vec<(String, String)> = fields
            .rows
            .iter()
            .map(|row| {
                let value = sentence!("{}.", row.value.clone()).to_string();
                (
                    row.label.to_string(),
                    value.trim_end_matches('.').to_string(),
                )
            })
            .collect();
        assert_eq!(
            rows,
            [
                ("Lead".into(), "ceo".into()),
                ("Running".into(), "ceo, coo, and cfo".into())
            ]
        );
        let success = done.success.as_ref().unwrap();
        assert_eq!(success.done.to_string(), "Started team company.");
        let nexts: Vec<String> = done.next.0.iter().map(|n| n.command.text()).collect();
        assert_eq!(
            nexts,
            [
                "lnk agent chat send --team company",
                "lnk agent team move company --cloud <cloud>"
            ]
        );
        let actions: toml::Value = crate::navigation::navigation();
        let declared = |key: &str| -> Vec<String> {
            actions["agent team start"][key]
                .as_array()
                .unwrap()
                .iter()
                .map(|value| value.as_str().unwrap().to_owned())
                .collect()
        };
        let typed = cmd!("lnk agent team start company");
        for next in &done.next.0 {
            assert!(
                link_format::nexts::declares(&declared("next"), &next.command, &typed),
                "undeclared: {}",
                next.command.text()
            );
        }
        let failed = member_failed(
            &Name::new("team", "company"),
            &[],
            "ceo",
            &Report::error(sentence!("Its harness wouldn't start.")),
        );
        for next in &failed.next.0 {
            assert!(
                link_format::nexts::declares(&declared("fail"), &next.command, &typed),
                "undeclared: {}",
                next.command.text()
            );
        }
    }

    /// A tool left out is said once, naming every member without it.
    #[test]
    fn a_tool_left_out_is_said_once_for_every_member() {
        let mut left_out = crate::confine::LeftOut::new();
        left_out.insert("web".into(), vec!["ceo".into(), "coo".into(), "cmo".into()]);
        let said = summary(&[], &left_out).unwrap();
        assert_eq!(said.len(), 1);
        assert_eq!(
            said[0].to_string(),
            "ceo, coo, and cmo start without tool web, which isn't on this machine, and lnk \
             agent tool add web --agent <name> adds it."
        );
    }
}
