//! What `lnk secret create` and `delete` answer: their `--json`, and a
//! Keychain item a replaced secret leaves.

use super::*;

/// `lnk secret create` and `delete` answer `--json` with the secret, as
/// `secret:<id>` under `resource`.
#[test]
fn create_and_delete_answer_json_with_the_secrets_id() {
    let world = World::new("json");
    let out = world.run_with(&["create", "NPM_TOKEN", "--json"], &format!("{VALUE}\n"));
    assert!(out.status.success(), "{}", text(&out.stderr));
    let created: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    link_test_kit::ids::assert_named(&created);
    let id = world.first_id();
    assert_eq!(
        created,
        serde_json::json!({"resource": format!("secret:{id}")})
    );
    let out = world.run(&["delete", "NPM_TOKEN", "--json"]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    let deleted: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    link_test_kit::ids::assert_named(&deleted);
    assert_eq!(
        deleted,
        serde_json::json!({
            "resource": format!("secret:{id}"),
            "removed": true,
            "copies": [],
            "left": [],
        })
    );
}

/// A new secret's Next names it, so it's typed as it stands: a sealed one
/// is given to an agent, and a plain one, which no agent is given, is
/// sealed first.
#[test]
fn a_new_secrets_next_names_it_and_works_from_there() {
    let world = World::new("next-names");
    let made = |args: &[&str]| {
        let out = world.run_with(args, &format!("{VALUE}\n"));
        assert!(out.status.success(), "{}", text(&out.stderr));
        format!("{}{}", text(&out.stdout), text(&out.stderr))
    };
    let plain = made(&["create", "NOTES_TOKEN"]);
    assert!(
        plain.contains("lnk secret create NOTES_TOKEN --internet-host <host> "),
        "{plain}"
    );
    assert!(!plain.contains("lnk secret add"), "{plain}");
    // A local server's token has no host to seal it for.
    assert!(
        plain.contains("lnk sandbox tool add <tool> --env NOTES_TOKEN -- <command>"),
        "{plain}"
    );
    let sealed = made(&[
        "create",
        "NOTES_TOKEN",
        "--internet-host",
        "api.example.com",
    ]);
    assert!(
        sealed.contains("lnk secret add NOTES_TOKEN --to agent:<name> "),
        "{sealed}"
    );
}

/// A secret made again replaces the first, whose Keychain item a Keychain
/// that won't let go of it leaves: the new one is kept all the same, and
/// the item left is named, never a failed create.
#[test]
fn a_replaced_secrets_item_the_keychain_keeps_is_a_warning() {
    let mut world = World::with_keychain("replaced");
    let out = world.add(&["NPM_TOKEN"]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    let first = world.first_id();
    // The stand-in, but deleting nothing.
    let keeping = world.dir.join("security-keeping");
    link_test_kit::write_program(
        &keeping,
        format!(
            "#!/bin/sh\n[ \"$1\" = delete-generic-password ] && {{ echo 'security: The \
             item could not be deleted.' >&2; exit 1; }}\nexec {:?} \"$@\"\n",
            world.security.as_ref().unwrap()
        ),
    )
    .unwrap();
    world.security = Some(keeping);
    let out = world.add(&["NPM_TOKEN"]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    let said = text(&out.stderr);
    assert!(said.contains(&format!("link:secret/{first}")), "{said}");
    let second = world.first_id();
    assert_ne!(first, second);
    assert!(world.dir.join(format!("items/secret/{first}")).exists());
    assert_eq!(
        std::fs::read_to_string(world.dir.join(format!("items/secret/{second}")))
            .unwrap()
            .trim(),
        VALUE
    );
}

/// A create refused for how it was typed is given again as it was typed,
/// so a sealed secret isn't kept plain, and never with the value.
#[test]
fn a_refused_create_is_given_again_with_its_host() {
    let world = World::new("again");
    let out = world.run(&[
        "create",
        "API_KEY",
        "--internet-host",
        "api.example",
        "--value",
        VALUE,
    ]);
    let said = text(&out.stderr);
    assert!(!out.status.success(), "{said}");
    let again = "lnk secret create API_KEY --internet-host api.example";
    assert!(said.contains(again), "{said}");
    assert!(!said.contains(VALUE), "{said}");
    let out = world.run(&["create", "API_KEY", "--header", "X-Api-Key"]);
    let said = text(&out.stderr);
    let again = "lnk secret create API_KEY --header X-Api-Key --internet-host <host>";
    assert!(said.contains(again), "{said}");
}

/// A plain secret refused to a workload names what does take one as it is:
/// a tool's server, which runs outside the sandbox.
#[test]
fn a_plain_secret_refused_to_an_agent_names_a_tools_server() {
    let world = World::new("plain-tool");
    let out = world.add(&["NOTES_TOKEN", "--to", "agent:main"]);
    let said = text(&out.stderr);
    assert!(!out.status.success(), "{said}");
    let said = said.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(
        said.contains("lnk sandbox tool add <tool> --env NOTES_TOKEN -- <command>"),
        "{said}"
    );
}
