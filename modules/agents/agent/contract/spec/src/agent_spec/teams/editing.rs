//! A team's file edited as its table: a member taken off, the
//! `[access]` its other accounts' members need, and its memory turned on
//! or off. This machine's team commands edit it here, then write it with
//! [`super::team_text`], which checks it.
//!
//! An edit refuses what the file can't take by name, as a [`Refused`]: a
//! member not on it.

use link_format::WithinExt;

/// Why an edit can't be made to a team's file, said to the person who
/// asked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refused {
    /// No member is named so on the team.
    NoMember { named: String },
}

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoMember { named } => write!(f, "no team member named {named}"),
        }
    }
}

impl std::error::Error for Refused {}

fn members(table: &mut toml::Table) -> anyhow::Result<&mut toml::Table> {
    table
        .entry("member")
        .or_insert_with(|| toml::Table::new().into())
        .as_table_mut()
        .within("its [member] isn't a table")
}

fn id_of(entry: &toml::Value) -> Option<&str> {
    entry.get("id").and_then(toml::Value::as_str)
}

fn owner_of(entry: &toml::Value) -> Option<&str> {
    entry.get("owner").and_then(toml::Value::as_str)
}

/// The member `named` names taken off the team `table` is the file of,
/// by its name there, its agent's ID, or `<owner>/<ID>` for another
/// account's: its name. A lead taken off leaves the team with none, and
/// `[access]` keeps only the other accounts' members still on it.
pub fn remove(table: &mut toml::Table, named: &str) -> anyhow::Result<String> {
    let members = members(table)?;
    let name = members
        .iter()
        .find(|(name, entry)| {
            name.as_str() == named
                || id_of(entry) == Some(named)
                || owner_of(entry)
                    .zip(id_of(entry))
                    .is_some_and(|(owner, id)| named == format!("{owner}/{id}"))
        })
        .map(|(name, _)| name.clone())
        .ok_or_else(|| Refused::NoMember {
            named: named.into(),
        })?;
    members.remove(&name);
    if table.get("lead").and_then(toml::Value::as_str) == Some(name.as_str()) {
        table.remove("lead");
    }
    if table.contains_key("access") {
        access(table);
    }
    Ok(name)
}

/// The team `table` is the file of with `[access] member` naming each of
/// its other accounts' members by its service, `service:<id>`, as a team
/// lets another account's agent on.
pub fn access(table: &mut toml::Table) {
    let principals = table
        .get("member")
        .and_then(toml::Value::as_table)
        .into_iter()
        .flat_map(|members| members.values())
        .filter_map(|entry| {
            owner_of(entry)?;
            Some(toml::Value::String(format!("service:{}", id_of(entry)?)))
        })
        .collect();
    let mut access = toml::Table::new();
    access.insert("member".into(), toml::Value::Array(principals));
    table.insert("access".into(), toml::Value::Table(access));
}

/// The team `table` is the file of with `[settings.memory] enabled` set
/// `on`, and left out when off, its default, with any table that leaves
/// empty: whether it changed.
pub fn set_memory(table: &mut toml::Table, on: bool) -> anyhow::Result<bool> {
    let was = table
        .get("settings")
        .and_then(|s| s.get("memory"))
        .and_then(|m| m.get("enabled"))
        .and_then(toml::Value::as_bool)
        .unwrap_or(false);
    let settings = table
        .entry("settings")
        .or_insert_with(|| toml::Table::new().into())
        .as_table_mut()
        .within("its [settings] isn't a table")?;
    let memory = settings
        .entry("memory")
        .or_insert_with(|| toml::Table::new().into())
        .as_table_mut()
        .within("its [settings.memory] isn't a table")?;
    match on {
        true => memory.insert("enabled".into(), true.into()),
        false => memory.remove("enabled"),
    };
    if memory.is_empty() {
        settings.remove("memory");
    }
    if settings.is_empty() {
        table.remove("settings");
    }
    Ok(was != on)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn team(text: &str) -> toml::Table {
        toml::from_str(text).unwrap()
    }

    /// Another account's member taken off by `<owner>/<ID>` leaves
    /// `[access]` letting it on no more, a lead taken off leaves none, and
    /// a member not on the team is refused by name.
    #[test]
    fn a_member_taken_off_takes_its_access_and_lead() {
        let mut table = team(
            "name = \"research\"\nlead = \"checker\"\n\
             [member.checker]\nid = \"z9y8x7w6v5u4\"\nowner = \"acct-other\"\n\
             [access]\nmember = [\"service:z9y8x7w6v5u4\"]\n",
        );
        assert_eq!(
            remove(&mut table, "acct-other/z9y8x7w6v5u4").unwrap(),
            "checker"
        );
        assert!(table["access"]["member"].as_array().unwrap().is_empty());
        assert!(!table.contains_key("lead"));
        assert!(matches!(
            remove(&mut table, "checker")
                .unwrap_err()
                .downcast_ref::<Refused>(),
            Some(Refused::NoMember { .. })
        ));
    }

    /// On, the setting is written; off, it's left out with any table it
    /// leaves empty, and the rest of `[settings.memory]` stays.
    #[test]
    fn the_memory_setting_is_written_on_and_left_out_off() {
        let mut table = team("name = \"research\"\n");
        assert!(set_memory(&mut table, true).unwrap());
        assert_eq!(table["settings"]["memory"]["enabled"].as_bool(), Some(true));
        assert!(!set_memory(&mut table, true).unwrap());
        assert!(set_memory(&mut table, false).unwrap());
        assert!(!table.contains_key("settings"), "{table}");
        let mut table = team("[settings.memory]\nsemantic = false\nenabled = true\n");
        set_memory(&mut table, false).unwrap();
        assert_eq!(table["settings"]["memory"].as_table().unwrap().len(), 1);
    }
}
