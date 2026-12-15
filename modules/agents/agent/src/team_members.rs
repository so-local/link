//! A team's members as every command shows them, from an import to a
//! move: one list, in the team's order, its lead first, then the others
//! as its file lists them, joined the way every list is (`ceo, coo and
//! cfo`).

use link_format::{Name, Value};

/// Members `members`, each by its name on the team, in the team's order:
/// its lead, then the others as its file's text (`text`) lists them, then
/// any it doesn't list. A team's file is read into a map, so its own
/// order is its tables' places in its text
/// ([`link_agent_spec::listed_members`]).
pub fn in_order<'a>(
    text: &str,
    lead: Option<&str>,
    members: impl IntoIterator<Item = &'a String>,
) -> anyhow::Result<Vec<String>> {
    let members: Vec<&String> = members.into_iter().collect();
    let mut order: Vec<String> = lead
        .filter(|lead| members.iter().any(|m| m.as_str() == *lead))
        .map(str::to_string)
        .into_iter()
        .collect();
    for name in link_agent_spec::listed_members(text)? {
        if members.contains(&&name) && !order.contains(&name) {
            order.push(name);
        }
    }
    for name in members {
        if !order.contains(name) {
            order.push(name.clone());
        }
    }
    Ok(order)
}

/// Team `team`'s members here, `members` by their names on it, in
/// [`in_order`], its file read from where it is here.
pub fn here<'a>(
    team: &str,
    lead: Option<&str>,
    members: impl IntoIterator<Item = &'a String>,
) -> anyhow::Result<Vec<String>> {
    let path = crate::settings::team_path(team);
    let text = std::fs::read_to_string(&path)
        .map_err(|err| anyhow::anyhow!("reading {}: {err}", path.display()))?;
    in_order(&text, lead, members)
}

/// `agents`, a team's members' agents in the team's order, as the one
/// value every command shows them as: `ceo, coo and cfo`.
pub fn value(agents: &[String]) -> Value {
    Value::List(
        agents
            .iter()
            .map(|agent| Name::new("agent", agent).into())
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEAM: &str = r#"name = "company"
lead = "ceo"

[member.coo]
id = "a2"

[member.ceo]
id = "a1"

[member.cdo]
id = "a3"
"#;

    fn names(names: &[&str]) -> Vec<String> {
        names.iter().map(|n| n.to_string()).collect()
    }

    /// The lead first, then the file's order, never the map's: `cdo`
    /// sorts first, but the file lists it last.
    #[test]
    fn the_lead_comes_first_then_the_files_order() {
        let members = names(&["cdo", "ceo", "coo"]);
        assert_eq!(
            in_order(TEAM, Some("ceo"), &members).unwrap(),
            names(&["ceo", "coo", "cdo"])
        );
        // A member its file doesn't list comes last, and a lead that
        // isn't a member is never shown.
        let members = names(&["cdo", "ceo", "coo", "cpo"]);
        assert_eq!(
            in_order(TEAM, Some("chair"), &members).unwrap(),
            names(&["coo", "ceo", "cdo", "cpo"])
        );
    }

    /// Every list of members reads alike: commas, the last before `and`.
    #[test]
    fn members_read_as_one_list() {
        let shown = link_format::render::value(
            &value(&names(&["ceo", "coo", "cfo"])),
            &link_format::render::Ctx::plain(),
        );
        assert_eq!(shown, "ceo, coo, and cfo");
    }
}
