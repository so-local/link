//! A tool's secret, one you kept (`lnk secret create`) and gave the agent
//! (`lnk secret add --to`), stays behind on a move: it stays where it
//! was, granted, the move says how to add it where the agent went, and
//! the agent has it again once it's back.

use super::*;

/// The secret's name, and the value it keeps.
const TOKEN: &str = "HTTPBIN_TOKEN";
const VALUE: &str = "tool-token-kept-here";

/// Your secret `TOKEN`, sealed for httpbin.org, granted to agent `main`
/// as a variable, in `home`'s store, as `lnk secret create` and `lnk
/// secret add --to agent:main` keep it.
fn a_tool_secret_for_main(home: &Path) {
    let store = link_files::layout::Hidden::Secrets.in_home(home);
    let mut kept: toml::Table = std::fs::read_to_string(&store)
        .map(|t| t.parse().unwrap())
        .unwrap_or_default();
    let id = link_id::candidate().unwrap();
    let main = link_secret_contract::Grantee::new(
        &format!("agent:{ID}"),
        "main",
        &crate::common::service_of(ID),
    )
    .unwrap();
    let grant =
        link_secret_contract::Grant::new(&main, link_secret_contract::Use::Variable, &id, true)
            .unwrap();
    let mut entry = toml::Table::new();
    entry.insert("kind".into(), "named".into());
    entry.insert("name".into(), TOKEN.into());
    entry.insert("value".into(), VALUE.into());
    entry.insert(
        "sealed".into(),
        toml::Value::try_from(
            link_secret_contract::Sealing::new("httpbin.org", None, None, None).unwrap(),
        )
        .unwrap(),
    );
    entry.insert(
        "to".into(),
        toml::Value::Array(vec![toml::Value::try_from(grant).unwrap()]),
    );
    kept.entry("entry")
        .or_insert_with(|| toml::Table::new().into())
        .as_table_mut()
        .unwrap()
        .insert(id, entry.into());
    kept.entry("schema")
        .or_insert_with(|| toml::Value::Integer(1));
    link_files::write_private(&store, toml::to_string(&kept).unwrap().as_bytes()).unwrap();
}

/// Whether `home`'s store keeps `TOKEN`, its value, and grants it to
/// agent `main` as a variable.
fn granted_to_main(home: &Path) -> bool {
    let Ok(store) = std::fs::read_to_string(link_files::layout::Hidden::Secrets.in_home(home))
    else {
        return false;
    };
    let store: toml::Table = store.parse().unwrap();
    store
        .get("entry")
        .and_then(toml::Value::as_table)
        .into_iter()
        .flat_map(|entries| entries.values())
        .filter(|entry| entry.get("name").and_then(toml::Value::as_str) == Some(TOKEN))
        .filter(|entry| entry.get("value").and_then(toml::Value::as_str) == Some(VALUE))
        .flat_map(|entry| entry.get("to").and_then(toml::Value::as_array).cloned())
        .flatten()
        .filter_map(|g| g.try_into::<link_secret_contract::Grant>().ok())
        .any(|g| g.name == "main" && g.r#as == link_secret_contract::Use::Variable)
}

/// What the player of Keep My Secrets did: a tool's secret granted to the
/// agent, then a move to a box and back. It stays here with its grant,
/// never sent; the move names it and how to add it on the box; back
/// here, it's granted again with nothing to do.
#[test]
fn a_tool_secret_stays_here_through_a_move_and_is_granted_again_back_home() {
    let world = World::new("tool-secret");
    an_agent_with_files(&world);
    a_tool_secret_for_main(&world.here);
    assert!(granted_to_main(&world.here));

    let moved = ok(&world.lnk_agent(&["move", "--on", "b1", "--no-start"]));
    // Never sent: the box keeps no copy of it, nor its value.
    let there = std::fs::read_to_string(world.there.join(".lnk/safe/secrets/secrets.toml"))
        .unwrap_or_default();
    assert!(!there.contains(TOKEN), "{there}");
    assert!(!there.contains(VALUE), "{there}");
    // It stays here, granted, nothing lost.
    assert!(granted_to_main(&world.here), "{moved}");
    // The move says it stayed, and how to add it on the box.
    assert!(
        moved.contains(&format!("{TOKEN} stays on this machine")),
        "{moved}"
    );
    assert!(
        moved.contains(&format!(
            "lnk box run b1 -- secret create {TOKEN} --internet-host httpbin.org"
        )),
        "{moved}"
    );
    assert!(
        moved.contains(&format!(
            "lnk box run b1 -- secret add {TOKEN} --to agent:main"
        )),
        "{moved}"
    );
    assert!(!moved.contains(VALUE), "{moved}");

    // Home again: still granted here, with nothing to add.
    let back = ok(&world.lnk_agent(&["move", "--here", "--agent", "main", "--no-start"]));
    assert!(granted_to_main(&world.here), "{back}");
    assert!(!back.contains(VALUE), "{back}");
}
