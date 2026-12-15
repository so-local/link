//! A secret given to an agent that has moved to a box stays here, and
//! `lnk secret list` says so with how to add it there; one given to an
//! agent that runs says how it takes it.

use super::*;

/// The agent module's answer to `secret.grantee` for `agent:main`, as the
/// files beside the stand-in say: on the box `main-on` names, else here,
/// with how it takes a new grant while `main-runs` is there.
fn main_answers(world: &World) {
    link_test_kit::write_program(
        &world.dir.join("lnk-agent"),
        format!(
            r#"#!/bin/sh
here=$(dirname "$0")
case "$*" in
  "--link-answer secret.grantee")
    read -r asked
    case "$asked" in
      '{{"protocol":2,"question":"agent:main"}}')
        if [ -e "$here/main-on" ]; then
          at='{{"on": {{"place": "'"$(cat "$here/main-on")"'"}}}}'
        elif [ -e "$here/main-runs" ]; then
          at='{{"here": {{"workload": "{MAIN_WORKLOAD}", "principal": "service:{MAIN}", "again": "lnk agent restart --agent main"}}}}'
        else
          at='{{"here": {{"workload": "{MAIN_WORKLOAD}", "principal": "service:{MAIN}"}}}}'
        fi ;;
      *) at='"none"' ;;
    esac
    echo '{{"protocol": 2, "answer": '"$at"'}}' ;;
  *) exit 1 ;;
esac
"#
        ),
    )
    .unwrap();
}

/// A secret given to an agent that runs says how the agent takes it now:
/// what runs was given its secrets when it started.
#[test]
fn adding_a_secret_to_a_running_agent_says_how_it_takes_it() {
    let world = World::new("running");
    main_answers(&world);
    std::fs::write(world.dir.join("main-runs"), "").unwrap();
    let out = world.add(&[
        "HTTPBIN_TOKEN",
        "--to",
        "agent:main",
        "--internet-host",
        "httpbin.org",
    ]);
    let said = format!("{}{}", text(&out.stdout), text(&out.stderr));
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert!(said.contains("lnk agent restart --agent main"), "{said}");
    // An agent that doesn't run takes it at its start: nothing to say.
    std::fs::remove_file(world.dir.join("main-runs")).unwrap();
    let out = world.run(&["add", "HTTPBIN_TOKEN", "--to", "agent:main"]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    let said = format!("{}{}", text(&out.stdout), text(&out.stderr));
    assert!(!said.contains("restart"), "{said}");
}

/// The agent moved to a box: its secret stays here, granted, and the
/// list says so, with how to add it on the box.
#[test]
fn a_secret_of_an_agent_on_a_box_stays_here_and_says_how_to_add_it_there() {
    let world = World::new("staying");
    main_answers(&world);
    let out = world.add(&[
        "HTTPBIN_TOKEN",
        "--to",
        "agent:main",
        "--internet-host",
        "httpbin.org",
    ]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    std::fs::write(world.dir.join("main-on"), "gcp-1").unwrap();
    let out = world.run(&["list"]);
    let said = format!("{}{}", text(&out.stdout), text(&out.stderr));
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert!(said.contains("stays here while main is on gcp-1"), "{said}");
    assert!(
        said.contains(
            "lnk box run gcp-1 -- secret create HTTPBIN_TOKEN --internet-host httpbin.org"
        ),
        "{said}"
    );
    assert!(
        said.contains("lnk box run gcp-1 -- secret add HTTPBIN_TOKEN --to agent:main"),
        "{said}"
    );
    // Still granted here, for when it's back.
    assert_eq!(world.listed()[0]["to"][0]["name"], "main");
}

/// Listing for a workload that isn't here names what was typed and where
/// the agents are listed, a refusal with no issue offered (the agent
/// journeys' grades: "That isn't a workload here." with only `lnk secret
/// list` after it).
#[test]
fn a_list_for_no_workload_here_names_what_was_typed() {
    let world = World::new("list-nobody");
    let out = world.run(&["list", "--to", "agent:nobody"]);
    let said = text(&out.stderr);
    assert_eq!(out.status.code(), Some(2), "{said}");
    assert!(
        said.contains("\"agent:nobody\" isn't a workload here."),
        "{said}"
    );
    assert!(said.contains("lnk agent list"), "{said}");
    assert!(!said.contains("Report it"), "{said}");
}
