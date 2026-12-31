//! Each readymade agent's spec, read as its archive holds it: how it
//! runs, and Newsroom's team finishing a story in one ask.

use super::*;

/// Each readymade agent's spec fits how it runs: it recommends a model
/// level and lets its owner select a service;
/// a run tool it turns on has the shell its calls run in, in its sandbox
/// file; a run or code tool's own timeout is within the `[tools]` timeout
/// every call waits for, its own or Link's, which the agent refuses to
/// serve the tool past; and an awake one with the scheduler lets its
/// recurring schedules through.
#[test]
fn every_readymade_agents_spec_fits_how_it_runs() {
    let agents =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../../agents/readymade");
    let link = crate::link();
    let calls = |spec: &Spec| spec.tools.as_ref().and_then(|tools| tools.timeout);
    let mut seen = 0;
    for agent in std::fs::read_dir(&agents).unwrap() {
        let Ok(owners) = std::fs::read_dir(agent.unwrap().path().join("Safe/Agents")) else {
            continue;
        };
        for owner in owners {
            let path = owner.unwrap().path().join("agent.toml");
            let mut file: toml::Table =
                toml::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
            let mut behavior = match file.remove("behavior") {
                Some(toml::Value::Table(behavior)) => behavior,
                _ => toml::Table::new(),
            };
            behavior.insert("schema".into(), 1.into());
            let spec = parse(&toml::to_string(&behavior).unwrap())
                .unwrap_or_else(|err| panic!("{}: {err:#}", path.display()));
            let model = spec.model.as_ref().expect("a recommended level");
            assert!(model.level.is_some(), "{}: no model level", path.display());
            assert!(
                model.default.is_none() && model.service.is_none() && model.maker.is_none(),
                "{}: the readymade chooses its owner's service or model",
                path.display()
            );
            for provider in [
                &model.anthropic,
                &model.openai,
                &model.openrouter,
                &model.ollama,
                &model.local,
            ] {
                assert!(
                    provider.as_ref().is_none_or(|p| p.default.is_none()),
                    "{}: a pinned model",
                    path.display()
                );
                assert!(
                    provider
                        .as_ref()
                        .is_none_or(|p| p.thinking.is_none() && p.thinking_budget.is_none()),
                    "{}: a vendor's own thinking setting, where the shared one serves",
                    path.display()
                );
            }
            if spec.tool("run").enabled == Some(true) {
                let sandbox: toml::Table = toml::from_str(
                    &std::fs::read_to_string(path.with_file_name("sandbox.toml")).unwrap(),
                )
                .unwrap();
                let listed = |key: &str| -> Vec<String> {
                    sandbox
                        .get("commands")
                        .and_then(|c| c.get(key))
                        .and_then(toml::Value::as_array)
                        .into_iter()
                        .flatten()
                        .filter_map(|v| v.as_str().map(str::to_string))
                        .collect()
                };
                assert!(
                    listed("toolchains").iter().any(|t| t == "shell")
                        || listed("allow").iter().any(|p| p == "sh" || p == "*"),
                    "{}: its run tool is on, but its sandbox file allows no shell for its calls to run in",
                    path.display()
                );
            }
            let all = calls(&spec).or(calls(&link)).unwrap();
            for name in ["run", "code"] {
                let own = spec
                    .tool
                    .get(name)
                    .and_then(|tool| tool.timeout)
                    .or(link.tool(name).timeout);
                if let Some(own) = own {
                    assert!(
                        millis(&own) <= millis(&all),
                        "{}: [tool.{name}] timeout {own} is above [tools] timeout {all}",
                        path.display()
                    );
                }
            }
            // An awake one with the scheduler makes its recurring
            // schedules itself (a fitness coach's check-ins, a morning brief),
            // often with no one there to answer: they start without asking.
            let scheduler = spec.tool("scheduler");
            if file.get("awake").and_then(toml::Value::as_bool) == Some(true)
                && scheduler.enabled == Some(true)
            {
                assert_eq!(
                    scheduler.recurring,
                    Some(SchedulerRecurring::Allow),
                    "{}: its recurring schedules would ask, with no one to answer",
                    path.display()
                );
            }
            seen += 1;
        }
    }
    assert!(
        seen >= 4,
        "{seen} readymade agents found in {}",
        agents.display()
    );
}

/// Newsroom's members hand one story back and forth within one ask: the
/// editor assigns it to the reporter and the analyst, the fact-checker
/// checks it, and a returned story goes back to the reporter, fixed and
/// checked again, twice at most. Each hand-off is a message and the answer
/// that comes back, two hops, so each member's cap ([tool.scheduler] hops,
/// its own or Link's) lets that whole loop through, where Link's 8 stopped
/// it at the first re-check.
#[test]
fn newsrooms_team_finishes_a_story_in_one_ask() {
    // Assign, check, return, check again, return, check again.
    const HAND_OFFS: u32 = 6;
    let members = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../../../agents/readymade/newsroom/Safe/Agents");
    let link = crate::link().tool("scheduler").hops.unwrap();
    let mut seen = 0;
    for member in std::fs::read_dir(&members).unwrap() {
        let path = member.unwrap().path().join("agent.toml");
        let mut file: toml::Table =
            toml::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        let mut behavior = match file.remove("behavior") {
            Some(toml::Value::Table(behavior)) => behavior,
            _ => toml::Table::new(),
        };
        behavior.insert("schema".into(), 1.into());
        let spec = parse(&toml::to_string(&behavior).unwrap())
            .unwrap_or_else(|err| panic!("{}: {err:#}", path.display()));
        let hops = spec.tool("scheduler").hops.unwrap_or(link);
        assert!(
            hops >= 2 * HAND_OFFS,
            "{}: [tool.scheduler] hops {hops} stops the team before its {HAND_OFFS} hand-offs",
            path.display()
        );
        seen += 1;
    }
    assert_eq!(seen, 4, "Newsroom's members in {}", members.display());
}

/// No skill step asks a teammate for what its agent's instructions say
/// never to ask them: the owner would meet a stall or a leak between the
/// two. Executive Suite's COO says "Never ask the cfo for" a finance
/// figure, and its `hiring-plan` skill says to ask the cfo whether the
/// budget holds a hire's cost.
#[test]
#[ignore = "known failure: the COO's hiring-plan skill asks the cfo what its instructions say never to ask"]
fn no_readymade_skill_asks_whom_its_instructions_never_ask() {
    let agents =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../../agents/readymade");
    let (mut refused, mut skills) = (0, 0);
    for suite in std::fs::read_dir(&agents).unwrap() {
        let Ok(owners) = std::fs::read_dir(suite.unwrap().path().join("Agents")) else {
            continue;
        };
        for owner in owners {
            let owner = owner.unwrap().path().join("agent");
            let Ok(text) = std::fs::read_to_string(owner.join("instructions/instruction.md"))
            else {
                continue;
            };
            let text = flat_text(&text);
            let never: Vec<&str> = text
                .split("never ask the ")
                .skip(1)
                // "never ask the cfo for one": a teammate, and for what.
                .filter_map(|rest| {
                    let (whom, after) = rest.split_once(' ')?;
                    after.starts_with("for ").then_some(whom)
                })
                .collect();
            refused += never.len();
            let Ok(entries) = std::fs::read_dir(owner.join("skills")) else {
                continue;
            };
            for skill in entries {
                let path = skill.unwrap().path().join("SKILL.md");
                let steps = flat_text(&std::fs::read_to_string(&path).unwrap());
                skills += 1;
                for whom in &never {
                    assert!(
                        !steps.contains(&format!("ask the {whom}")),
                        "{}: a step asks the {whom}, which {}'s instructions say never to do",
                        path.display(),
                        owner.display()
                    );
                }
            }
        }
    }
    assert!(
        refused > 0 && skills > 0,
        "no rule or skill was read in {}",
        agents.display()
    );
}

fn flat_text(text: &str) -> String {
    text.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_ascii_lowercase()
}

/// A helper Link Up makes starts with no tools, so it can read its own
/// skill only through the file tool: Link Up's make-a-helper skill adds it
/// every time, or the helper answers "I can't open your notes" (Dogfood
/// pass of Dec 15 2026, A Helper for My Hobby).
#[test]
fn link_up_gives_each_helper_the_file_tool_to_read_its_skill() {
    let skill = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(
        "../../../../../agents/readymade/link-up/Agents/link-up/agent/skills/make-a-helper/SKILL.md",
    );
    let text = std::fs::read_to_string(&skill).unwrap();
    assert!(
        text.contains("agent tool add file --agent <name>"),
        "{}: it never tells Link Up to add the file tool, so a helper can't read its skill",
        skill.display()
    );
}

/// Link Up shares an agent by leaving private files out of the archive,
/// which changes nothing here. It was taught to edit them out of the
/// owner's original, and did: two private lines of an owner's notes were
/// gone (share game, Dec 24 2026).
#[test]
fn link_up_shares_an_agent_without_changing_it() {
    let skill = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(
        "../../../../../agents/readymade/link-up/Agents/link-up/agent/skills/share-an-agent/SKILL.md",
    );
    let text = std::fs::read_to_string(&skill).unwrap();
    assert!(
        text.contains("--without <path>"),
        "{}: it never tells Link Up to leave private files out of the export",
        skill.display()
    );
    for changes in ["agent file edit", "agent file write"] {
        assert!(
            !text.contains(changes),
            "{}: `{changes}` changes the owner's original",
            skill.display()
        );
    }
}
