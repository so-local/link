//! The jobs a Hermes install holds as `hermes cron create` writes them:
//! in no time zone or its own, sent nowhere or to the chat they were
//! made in.

use super::*;
use link_harness_contract::asp::schedules::{DestinationOwner, WhenCron};
use link_test_kit::TempDir;
use serde_json::json;

const MACHINE: &str = "Asia/Tokyo";

/// A job as `hermes cron create` writes it outside any chat.
fn created(id: &str) -> Value {
    json!({"id": id, "name": id, "prompt": "Say good morning", "enabled": true,
        "schedule": {"kind": "cron", "expr": "0 9 * * *", "display": "0 9 * * *"},
        "repeat": {"times": null, "completed": 0}, "skills": [],
        "deliver": "local", "origin": null,
        "next_run_at": "2026-12-23T09:00:00+00:00"})
}

/// Each job of `jobs` exported from a home with `config`, on a machine in
/// zone [`MACHINE`]: its zone and destination.
fn carried(config: Option<&str>, jobs: Vec<Value>) -> Vec<(String, Destination)> {
    let root = TempDir::new("hermes-carried");
    if let Some(config) = config {
        std::fs::write(root.join("config.yaml"), config).unwrap();
    }
    std::fs::create_dir_all(root.join("cron")).unwrap();
    let bytes = serde_json::to_vec(&json!({ "jobs": jobs })).unwrap();
    std::fs::write(root.join(JOBS), bytes).unwrap();
    let out = export_in(&root, Some(MACHINE)).unwrap();
    assert!(out.not_carried.is_empty(), "{:?}", out.not_carried);
    out.carried
        .into_iter()
        .map(|job| match job.when {
            When::Cron(WhenCron { zone, .. }) => (zone, job.to),
            other => panic!("not a cron job: {other:?}"),
        })
        .collect()
}

fn owner() -> Destination {
    Destination::Owner(DestinationOwner { connection: None })
}

#[test]
fn a_job_naming_no_zone_takes_the_machine_s_as_hermes_runs_it() {
    for config in [
        None,
        Some("model: {}\n"),
        Some("timezone: ''\n"),
        // One Hermes can't load: it warns and runs by the machine's.
        Some("timezone: Nowhere/Never\n"),
    ] {
        let jobs = carried(config, vec![created("morning")]);
        assert_eq!(jobs[0].0, MACHINE, "{config:?}");
    }
}

#[test]
fn a_job_s_own_zone_wins_over_the_profile_s_and_the_machine_s() {
    let mut own = created("own");
    own["timezone"] = "Africa/Cairo".into();
    let config = Some("timezone: Europe/Lisbon\n");
    let jobs = carried(config, vec![own.clone(), created("profile")]);
    assert_eq!(jobs[0].0, "Africa/Cairo");
    assert_eq!(jobs[1].0, "Europe/Lisbon");
    assert_eq!(carried(None, vec![own])[0].0, "Africa/Cairo");
}

#[test]
fn a_job_sent_nowhere_or_to_a_chat_it_has_none_of_goes_to_the_owner() {
    let nowhere = created("nowhere");
    let mut unsaid = created("unsaid");
    unsaid.as_object_mut().unwrap().remove("deliver");
    let mut originless = created("originless");
    originless["deliver"] = "origin".into();
    // An origin Hermes can't send to is none to it.
    let mut api = originless.clone();
    api["id"] = "api".into();
    api["origin"] = json!({"platform": "api_server", "chat_id": "x"});
    for (_, to) in carried(None, vec![nowhere, unsaid, originless, api]) {
        assert_eq!(to, owner());
    }
}

/// Settings that can't be read may name a zone or a chat, so no job is
/// carried by a guess, and the rest of the install still comes.
#[test]
fn no_job_is_carried_past_settings_that_cant_be_read() {
    let root = TempDir::new("hermes-carried-unread");
    std::fs::write(root.join("config.yaml"), "timezone: [unclosed\n").unwrap();
    std::fs::create_dir_all(root.join("cron")).unwrap();
    let mut zoned = created("zoned");
    zoned["timezone"] = "Europe/Lisbon".into();
    let bytes = serde_json::to_vec(&json!({"jobs": [created("morning"), zoned]})).unwrap();
    std::fs::write(root.join(JOBS), bytes).unwrap();
    let out = export_in(&root, Some(MACHINE)).unwrap();
    assert!(out.carried.is_empty(), "{:?}", out.carried);
    assert_eq!(out.not_carried.len(), 2, "{:?}", out.not_carried);
    assert!(out.not_carried[0].reason.contains("config.yaml"));
}
