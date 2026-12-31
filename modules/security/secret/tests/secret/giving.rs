//! Whom a secret is given to: an agent alone, never an environment or a
//! job, and a grant taken away leaves the secret kept until it's deleted.

use super::*;

/// A secret is given to an agent alone, by the service it acts as:
/// never to an environment or a job, which `lnk env approval` gives it.
#[test]
fn a_secret_is_given_to_no_environment_or_job() {
    let world = World::new("no-workloads");
    for flag in ["--job", "--env"] {
        let out = world.add(&["NPM_TOKEN", flag, "books"]);
        assert!(!out.status.success(), "{flag}");
        assert!(text(&out.stderr).contains(flag), "{}", text(&out.stderr));
    }
}

#[test]
fn a_secret_is_granted_only_to_an_agent() {
    let world = World::new("grants");
    // Given nowhere, so refused.
    let out = world.run(&["add", "NPM_TOKEN"]);
    assert!(!out.status.success());
    // Where it is given is a flag of its type: a box's user, a team and a
    // word that is not a grant have none.
    for to in ["--user", "--box", "--team", "--agent"] {
        let out = world.add(&[
            "NPM_TOKEN",
            to,
            "ann",
            "--internet-host",
            "registry.npmjs.org",
        ]);
        assert!(!out.status.success(), "{to}");
        assert!(text(&out.stderr).contains(to), "{}", text(&out.stderr));
    }
    // An ID that names no secret here, or isn't one.
    for which in ["secret:a1b2c3d4e5f6", "secret:", "a1b2c3d4e5f6"] {
        let out = world.run(&["show", which]);
        assert!(!out.status.success(), "{which}");
    }
    // A header that can't hold a secret.
    let out = world.add(&[
        "STRIPE_KEY",
        "--to",
        "agent:main",
        "--internet-host",
        "api.stripe.com",
        "--header",
        "Cookie",
    ]);
    assert!(!out.status.success());
    assert!(text(&out.stderr).contains("a sealed secret goes in Authorization"));
    // Nothing refused was kept.
    assert!(!world.store().exists());
}

/// A grant is the connection: `lnk secret remove` takes it away and the
/// secret stays kept, `lnk secret delete` takes the secret.
#[test]
fn a_grant_is_taken_away_and_the_secret_stays_kept_until_deleted() {
    let world = World::new("ungrant");
    let out = world.add(&[
        "STRIPE_KEY",
        "--to",
        "agent:main",
        "--internet-host",
        "api.stripe.com",
    ]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    let out = world.run(&["remove", "STRIPE_KEY", "--to", "agent:main"]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert!(
        text(&out.stdout).contains(&format!("no longer given to main ({MAIN_WORKLOAD})")),
        "{}",
        text(&out.stdout)
    );
    let listed = world.listed();
    assert_eq!(listed.as_array().unwrap().len(), 1);
    assert_eq!(listed[0]["to"], serde_json::json!([]));
    // Given again, then the secret deleted with its grants.
    let out = world.run(&["add", "STRIPE_KEY", "--to", "agent:main"]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    let out = world.run(&["delete", "STRIPE_KEY"]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert_eq!(world.listed().as_array().unwrap().len(), 0);
}
