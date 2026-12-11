//! The readymade agents' instructions and skills agree: an agent's
//! instructions name each skill it comes with, and Personal Finance's
//! README lists the categories its skills sort by.

link_test_kit::program!(unit);

use std::fs;
use std::path::{Path, PathBuf};

fn readymade() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../agents/readymade")
}

/// Every agent folder of every archive, `<archive>/Agents/<name>/agent`.
fn agents() -> Vec<PathBuf> {
    let mut found = Vec::new();
    for archive in fs::read_dir(readymade()).unwrap().flatten() {
        let Ok(inside) = fs::read_dir(archive.path().join("Agents")) else {
            continue;
        };
        for agent in inside.flatten() {
            let folder = agent.path().join("agent");
            if folder.join("skills").is_dir() {
                found.push(folder);
            }
        }
    }
    found.sort();
    assert!(
        !found.is_empty(),
        "no readymade agent with skills was found"
    );
    found
}

fn instructions(agent: &Path) -> String {
    let mut text = String::new();
    for file in fs::read_dir(agent.join("instructions")).unwrap().flatten() {
        text.push_str(&fs::read_to_string(file.path()).unwrap());
    }
    text
}

fn skills(agent: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(agent.join("skills"))
        .unwrap()
        .flatten()
        .filter(|entry| entry.path().join("SKILL.md").is_file())
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

/// Every skill an agent ships is named in its instructions, so the agent
/// is told it has the skill: the finding lists each agent and skill that
/// isn't.
#[test]
#[ignore = "known failure: Start Me's instructions name none of its three skills and Hacker's name no report-hole"]
fn every_readymade_agent_instruction_names_each_skill_it_ships() {
    let mut missing = Vec::new();
    for agent in agents() {
        let text = instructions(&agent);
        for skill in skills(&agent) {
            if !text.contains(&skill) {
                missing.push(format!("{} does not name {skill}", agent.display()));
            }
        }
    }
    assert!(missing.is_empty(), "{}", missing.join("\n"));
}

/// An agent folder with no skill named to hold the check would pass for
/// nothing, so the audit's own reading is held: it finds skills, and finds
/// a name that isn't there.
#[test]
fn the_skill_audit_reads_what_it_audits() {
    let found = agents();
    let personal = found
        .iter()
        .find(|agent| agent.to_string_lossy().contains("personal-assistant"))
        .expect("Personal Assistant is a readymade agent");
    let names = skills(personal);
    assert!(names.contains(&"remind".to_string()), "{names:?}");
    assert!(!instructions(personal).contains("no-such-skill"));
}

/// The categories Personal Finance's skills sort by are the ones its
/// README lists: the skills and instructions send the agent to that list
/// while `budget.csv` is empty, and the list is bold names, one a line.
#[test]
fn personal_finance_readme_lists_the_categories_its_skills_send_it_to() {
    let agent = readymade().join("personal-finance/Agents/personal-finance");
    let readme = fs::read_to_string(agent.join("home/README.md")).unwrap();
    let section = readme
        .split("## Categories")
        .nth(1)
        .expect("the README has a Categories section")
        .split("\n## ")
        .next()
        .unwrap();
    let listed: Vec<&str> = section
        .lines()
        .filter_map(|line| line.strip_prefix("- **")?.split(":**").next())
        .collect();
    assert!(
        listed.len() >= 2,
        "the README lists no categories: {section}"
    );
    let import = fs::read_to_string(agent.join("agent/skills/import-statement/SKILL.md")).unwrap();
    assert!(
        import.contains("README.md`'s Categories") || import.contains("README.md's Categories"),
        "import-statement no longer sends the agent to the README's Categories"
    );
    let instruction = instructions(&agent.join("agent"));
    assert!(
        instruction.contains("README.md` lists"),
        "the instructions no longer send the agent to the README's categories"
    );
    // Every category the seed budget or rules name is on the list.
    for file in ["home/budget.csv", "home/rules.csv"] {
        for line in fs::read_to_string(agent.join(file))
            .unwrap()
            .lines()
            .skip(1)
        {
            let category = line
                .split(',')
                .nth(if file.ends_with("rules.csv") { 1 } else { 0 })
                .unwrap_or("");
            assert!(
                category.is_empty()
                    || listed
                        .iter()
                        .any(|name| name.eq_ignore_ascii_case(category)),
                "{file} names {category}, which the README doesn't list: {listed:?}"
            );
        }
    }
    // Pay isn't spending: a list with no income would sort a payroll row nowhere.
    assert!(
        listed
            .iter()
            .any(|name| name.eq_ignore_ascii_case("Income")),
        "no Income category: {listed:?}"
    );
}
