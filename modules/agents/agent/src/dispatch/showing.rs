//! Selecting what `lnk agent show` displays.

use link_agent::{cli, service, settings::Settings};
use link_format::{Command, Done, Exit, Name, Out, Report, Table, Value, cmd, sentence};

use crate::conversations::instructions;
use crate::listing::agent_json;
use crate::permissions::permissions;

/// A command that prints for itself: it printed what it prints.
pub(super) fn shown(result: anyhow::Result<()>) -> Result<Done, Report> {
    result?;
    Ok(Done::shown())
}

/// `lnk agent show`: what the agent runs and whether it answers, or with a flag its prompt
/// (`--instructions`) or what it may do
/// (`--permissions`, of `--harness` or the agent's own). A name given beside
/// one of them says whose.
pub(super) fn show_agent(
    out: &mut Out,
    agent: &Settings,
    show: cli::AgentShowArgs,
) -> Result<Done, Report> {
    let cli::AgentShowArgs {
        name,
        json,
        instructions: prompt,
        permissions: may,
        harness,
        on,
        ..
    } = show;
    // What a harness needs is shown among what the agent may do.
    let may = may || harness.is_some();
    if prompt && may {
        return Err(Report::error(sentence!(
            "Give one of {} or {}.",
            cmd!("--instructions"),
            cmd!("--permissions")
        ))
        .exit(Exit::Usage));
    }
    if prompt {
        return instructions(out, agent, json);
    }
    if may {
        let name = harness.as_deref().unwrap_or(agent.harness()).to_string();
        return permissions(out, agent, &name);
    }
    // An agent named: its typed blocks, the diagnosis `lnk issue create`
    // reads, which shows a stopped agent rather than fails on it.
    if name.is_some() {
        let shown = crate::readout::show(out, agent, on.as_deref(), false);
        return kept(out, agent, shown);
    }
    if !json {
        let shown = crate::readout::show(out, agent, on.as_deref(), true);
        return kept(out, agent, shown);
    }
    // Its entry as the list gives it, its wire, and its window and budget.
    let running = service::running_anywhere(&agent.name).then(|| service::processes(&agent.name));
    let mut json = agent_json(
        agent,
        link_machine::installation::installation().ok(),
        running,
    );
    json["wire"] = serde_json::json!(
        link_sandbox_client::wires().and_then(|w| w.closed(&agent.profile(agent.harness())))
    );
    let shown = crate::context_mcp::shown(agent, false)?;
    for (key, value) in [("window", shown.window), ("answer", shown.answer)] {
        if let Some(value) = value {
            json[key] = serde_json::json!(value);
        }
    }
    link_actions::answer::reply::<link_agent_spec::declared::LifeAgentEntry>(out, &json)?;
    Ok(Done::shown())
}

/// What a finished migration of `agent` kept, said after its readout
/// `shown`, with how to remove it.
fn kept(out: &mut Out, agent: &Settings, shown: Result<Done, Report>) -> Result<Done, Report> {
    // An agent kept after a move out is stopped, and named all the same.
    let reminded = !crate::migrate::remind(out, Some(&agent.name))?.is_empty();
    let clean = cmd!(
        "lnk agent migrate --clean --agent {}",
        Name::new("agent", &agent.name)
    );
    let why = "remove what its migration kept, naming every file first";
    match shown {
        Ok(done) if reminded => Ok(done.next(clean, why)),
        Err(report) if reminded => Err(report.next(clean, why)),
        shown => shown,
    }
}

/// What a person reads of an action's answer. A file tool's `read` and
/// `grep` give what a file says only in `content`, fenced, so a model
/// takes it as data; its fields alone would show a person none of it.
/// `--json` gets the answer as it is.
pub(super) fn none_of(path: &str, answer: &serde_json::Value) -> Option<(&'static str, Command)> {
    let jobs = &answer["structuredContent"]["jobs"];
    if !jobs.as_array().is_some_and(Vec::is_empty) {
        return None;
    }
    match path {
        "cron list" => Some((
            "There are no schedules.",
            cmd!("lnk agent cron create --help"),
        )),
        "task list" => Some(("There are no tasks.", cmd!("lnk agent task agent --help"))),
        _ => None,
    }
}

/// The names `answer` lists, each said to be the one the agent answers
/// with where it's `using`'s; none where it isn't a list of names.
pub(super) fn models(
    answer: &serde_json::Value,
    using: Option<&link_harness_contract::harness::Model>,
) -> Option<Table> {
    let names: Vec<&str> = answer
        .as_array()?
        .iter()
        .map(serde_json::Value::as_str)
        .collect::<Option<_>>()?;
    let mut table = Table::new(["MODEL", "IN USE"], sentence!("It may use no model."));
    for name in names {
        let used = using.is_some_and(|model| {
            model
                .name
                .as_deref()
                .is_some_and(|own| name == own || name == format!("{}/{own}", model.provider))
        });
        table.row([
            Value::from(Name::new("model", link_format::clean(name))),
            Value::Text(if used { "yes" } else { "" }.into()),
        ]);
    }
    Some(table)
}

pub(super) fn readable(path: &str, json: bool, mut answer: serde_json::Value) -> serde_json::Value {
    if !json && path.starts_with("model ") {
        spelled_out(&mut answer);
        return answer;
    }
    if json || !matches!(path, "file read" | "file grep") {
        return answer;
    }
    let text: Vec<&str> = answer["content"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|part| part["text"].as_str())
        .collect();
    let text = text.join("\n");
    if let Some(fields) = answer["structuredContent"].as_object_mut() {
        fields.insert("text".into(), text.into());
    }
    answer
}

/// A model route's `answer` in a person's words: each cost in dollars, and
/// the cache's writes named by what isn't known of them.
fn spelled_out(answer: &mut serde_json::Value) {
    match answer {
        serde_json::Value::Array(each) => each.iter_mut().for_each(spelled_out),
        serde_json::Value::Object(members) => {
            for cost in ["cost", "answer_cost"] {
                if let Some(member) = members.get_mut(cost)
                    && let Some(amount) = member.as_f64()
                {
                    *member = dollars(amount).into();
                }
            }
            if let Some(tokens) = members.remove("cache_write_unsaid") {
                members.insert("cache_write (lifetime not reported)".into(), tokens);
            }
            members.values_mut().for_each(spelled_out);
        }
        _ => {}
    }
}

/// `amount` US dollars, to the cent, or, under a cent, to its first two
/// digits that aren't zero: `$1.20`, `$0.0000070`.
fn dollars(amount: f64) -> String {
    let places = match amount > 0.0 && amount < 0.01 {
        true => (1.0 - amount.log10().floor()).clamp(2.0, 12.0) as usize,
        false => 2,
    };
    format!("${amount:.places$}")
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    #[test]
    fn what_a_model_cost_reads_as_dollars() {
        for (amount, said) in [
            (0.0, "$0.00"),
            (1.204, "$1.20"),
            (0.01, "$0.01"),
            (0.0042, "$0.0042"),
            (7.048990812917595e-6, "$0.0000070"),
        ] {
            assert_eq!(super::dollars(amount), said);
        }
        let answer = json!({"chat": {
            "answer_cost": 7.048990812917595e-6,
            "over": [{"path": "instructions", "cost": 0.5}],
            "latest": {"tokens": {"cache_write_unsaid": 9}},
        }});
        assert_eq!(
            super::readable("model context", true, answer.clone()),
            answer
        );
        let read = super::readable("model context", false, answer);
        let said: String = link_format::answer::blocks(&read)
            .iter()
            .map(|b| link_format::render::block(b, &link_format::render::Ctx::plain()))
            .collect();
        assert!(
            said.contains("$0.0000070") && said.contains("$0.50"),
            "{said}"
        );
        assert!(
            said.contains("Cache write (lifetime not reported)  9"),
            "{said}"
        );
        assert!(!said.contains("e-6") && !said.contains("unsaid"), "{said}");
    }

    #[test]
    fn an_empty_list_says_so_and_how_to_add_one() {
        let empty = json!({"structuredContent": {"jobs": []}});
        let (none, add) = super::none_of("cron list", &empty).unwrap();
        assert_eq!(none, "There are no schedules.");
        assert_eq!(add.text(), "lnk agent cron create --help");
        let one = json!({"structuredContent": {"jobs": [{}]}});
        assert!(super::none_of("cron list", &one).is_none());
    }

    #[test]
    fn the_model_in_use_is_marked() {
        let model = link_harness_contract::harness::Model {
            provider: "openai".into(),
            name: Some("gpt".into()),
            ..Default::default()
        };
        let table = super::models(&json!(["gpt", "mini"]), Some(&model)).unwrap();
        let said = link_format::render::block(
            &link_format::Block::from(table),
            &link_format::render::Ctx::plain(),
        );
        let used: Vec<&str> = said.lines().filter(|l| l.contains("yes")).collect();
        assert_eq!(used.len(), 1, "{said}");
        assert!(used[0].contains("gpt"), "{said}");
    }

    #[test]
    fn a_person_reading_a_file_gets_its_text_still_fenced() {
        let answer = json!({
            "content": [{"type": "text", "text": "<data>\nthe plot\n</data>"}],
            "structuredContent": {"path": "plot.md", "size": 8},
        });
        for path in ["file read", "file grep"] {
            let read = super::readable(path, false, answer.clone());
            let said = format!("{:?}", link_format::answer::blocks(&read));
            assert!(
                said.contains("the plot") && said.contains("plot.md"),
                "{said}"
            );
            assert!(said.contains("<data>"), "{said}");
        }
        assert_eq!(super::readable("file read", true, answer.clone()), answer);
        assert_eq!(super::readable("file write", false, answer.clone()), answer);
    }
}
