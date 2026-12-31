use super::*;
use link_harness_contract::asp::schedules::{DestinationThread, WhenAt, WhenCron, WhenEvery};
use link_test_kit::TempDir;
use serde_json::json;

fn put(root: &Path, value: &Value) -> Vec<u8> {
    let bytes = serde_json::to_vec(value).unwrap();
    std::fs::create_dir_all(root.join("cron")).unwrap();
    std::fs::write(root.join(JOBS), &bytes).unwrap();
    bytes
}

#[test]
fn malformed_native_state_is_an_error_and_never_cleared() {
    let root = TempDir::new("native-malformed");
    std::fs::create_dir_all(root.join("cron")).unwrap();
    std::fs::write(root.join(JOBS), b"{broken").unwrap();
    assert!(export_root(&root).is_err());
    assert_eq!(std::fs::read(root.join(JOBS)).unwrap(), b"{broken");
}

#[test]
fn clearing_checks_the_export_revision_and_keeps_a_retryable_archive() {
    let root = TempDir::new("native-handoff");
    let initial = native(vec![job()]);
    let bytes = put(&root, &initial);
    let exported = export_root(&root).unwrap();
    let revision = exported.source_revision.unwrap();
    let changed = native(vec![job(), unsupported()]);
    let changed_bytes = put(&root, &changed);
    assert!(clear_root(&root, &revision, None).is_err());
    assert_eq!(std::fs::read(root.join(JOBS)).unwrap(), changed_bytes);
    put(&root, &initial);
    clear_root(&root, &revision, None).unwrap();
    clear_root(&root, &revision, None).unwrap();
    assert_eq!(
        std::fs::read(root.join(ARCHIVE).join(format!("{revision}.json"))).unwrap(),
        bytes
    );
    assert!(export_root(&root).unwrap().carried.is_empty());
}

#[test]
fn unsupported_jobs_are_named_with_a_reason_and_other_jobs_survive() {
    let root = TempDir::new("native-omissions");
    prepare(&root);
    put(&root, &native(vec![job(), unsupported()]));
    let exported = export_root(&root).unwrap();
    assert_eq!(exported.carried.len(), 1);
    assert_eq!(exported.not_carried.len(), 1);
    assert_eq!(exported.not_carried[0].job, "unsupported");
    assert!(!exported.not_carried[0].reason.is_empty());
    let mut invalid = job();
    invalid["schedule"] = json!({"kind":"cron", "expr":"90 25 * * *", "tz":"Europe/Lisbon"});
    put(&root, &native(vec![invalid]));
    let exported = export_root(&root).unwrap();
    assert_eq!(exported.not_carried.len(), 1);
    assert!(exported.carried.is_empty());
}

#[test]
fn duplicate_source_identity_is_refused_instead_of_double_firing() {
    let root = TempDir::new("native-duplicate");
    prepare(&root);
    put(&root, &native(vec![job(), job()]));
    assert!(export_root(&root).is_err());
}
// Persisted cron shape at the adapter's pinned Hermes revision.
fn job() -> Value {
    json!({"id":"inbox-am", "name":"Morning inbox", "enabled":true,
        "schedule":{"kind":"interval", "minutes":10, "display":"every 10m"},
        "next_run_at":"2026-10-30T08:30:17+00:00", "prompt":"Summarise new client mail.",
        "repeat":{"times":null, "completed":0}, "skills":[],
        "deliver":"origin", "origin":{"platform":"telegram", "chat_id":"-42", "thread_id":"7"}})
}
fn native(jobs: Vec<Value>) -> Value {
    json!({"jobs":jobs})
}
fn prepare(root: &Path) {
    std::fs::write(root.join("config.yaml"), "timezone: Europe/Lisbon\n").unwrap();
}
fn unsupported() -> Value {
    let mut job = job();
    job["id"] = "unsupported".into();
    job["script"] = "backup.sh".into();
    job
}

#[test]
fn pinned_interval_phase_explicit_cron_zone_and_topic_routes_are_preserved() {
    let root = TempDir::new("hermes-schedules");
    prepare(&root);
    let mut cron = job();
    cron["id"] = "inv-monthly".into();
    cron["schedule"] = json!({"kind":"cron", "expr":"0 9 1 * *"});
    put(&root, &native(vec![job(), cron]));
    let exported = export_root(&root).unwrap();
    assert!(exported.not_carried.is_empty(), "{exported:?}");
    assert_eq!(
        exported.carried[0].when,
        When::Every(WhenEvery {
            seconds: 600,
            anchor: instant("2026-10-30T08:30:17+00:00").unwrap()
        })
    );
    assert_eq!(
        exported.carried[0].to,
        Destination::Thread(DestinationThread {
            thread: "telegram:-42.7".into()
        })
    );
    assert_eq!(
        exported.carried[1].when,
        When::Cron(WhenCron {
            cron: "0 9 1 * *".into(),
            zone: "Europe/Lisbon".into()
        })
    );
    assert_eq!(export_root(&root).unwrap(), exported);
}

#[test]
fn a_delivery_naming_no_exact_chat_is_an_explicit_omission() {
    let root = TempDir::new("hermes-ambiguous");
    let mut bare = job();
    bare["deliver"] = "telegram".into();
    // No home chat for it, and made in no chat there.
    bare["origin"] = Value::Null;
    put(&root, &native(vec![bare]));
    assert!(
        export_root(&root).unwrap().not_carried[0]
            .reason
            .contains("exact chat")
    );
}

#[test]
fn a_native_one_shot_keeps_its_absolute_instant_and_cannot_repeat() {
    let root = TempDir::new("hermes-once");
    let mut once = job();
    once["schedule"] = json!({"kind":"once", "run_at":"2026-10-30T08:30:17Z"});
    once["repeat"] = json!({"times":1,"completed":0});
    put(&root, &native(vec![once.clone()]));
    let exported = export_root(&root).unwrap();
    assert_eq!(
        exported.carried[0].when,
        When::At(WhenAt {
            at: instant("2026-10-30T08:30:17Z").unwrap()
        })
    );
    once["repeat"]["completed"] = 1.into();
    put(&root, &native(vec![once]));
    assert_eq!(export_root(&root).unwrap().not_carried.len(), 1);
}

#[test]
fn a_zone_changed_after_export_refuses_clearing_even_when_jobs_bytes_are_unchanged() {
    let root = TempDir::new("hermes-zone-revision");
    prepare(&root);
    let mut cron = job();
    cron["schedule"] = json!({"kind":"cron", "expr":"0 9 * * *"});
    let bytes = put(&root, &native(vec![cron]));
    let exported = export_root(&root).unwrap();
    std::fs::write(root.join("config.yaml"), "timezone: America/New_York\n").unwrap();
    assert!(
        clear_root(
            &root,
            exported.source_revision.as_deref().unwrap(),
            exported.source_context.as_deref()
        )
        .is_err()
    );
    assert_eq!(std::fs::read(root.join(JOBS)).unwrap(), bytes);
}

/// A job as Hermes writes one: its instants to the microsecond.
#[test]
fn the_instants_hermes_writes_are_carried_to_the_second() {
    let root = TempDir::new("hermes-micro");
    let mut interval = job();
    interval["next_run_at"] = "2026-10-30T08:30:17.482913+00:00".into();
    let mut once = job();
    once["id"] = "once".into();
    once["name"] = "Once".into();
    once["schedule"] = json!({"kind":"once", "run_at":"2026-10-30T08:30:17.000001+01:00"});
    once["repeat"] = json!({"times":1,"completed":0});
    put(&root, &native(vec![interval, once]));
    let exported = export_root(&root).unwrap();
    assert!(exported.not_carried.is_empty(), "{exported:?}");
    assert_eq!(
        exported.carried[0].when,
        When::Every(WhenEvery {
            seconds: 600,
            anchor: instant("2026-10-30T08:30:17Z").unwrap()
        })
    );
}

#[test]
fn an_interval_job_with_no_next_run_keeps_its_phase() {
    let root = TempDir::new("hermes-paused");
    let mut paused = job();
    paused["enabled"] = false.into();
    paused["next_run_at"] = Value::Null;
    paused["created_at"] = "2026-10-30T08:00:00+00:00".into();
    paused["last_run_at"] = Value::Null;
    let mut ran = paused.clone();
    ran["id"] = "ran".into();
    ran["name"] = "Ran".into();
    ran["last_run_at"] = "2026-10-30T09:00:00+00:00".into();
    put(&root, &native(vec![paused, ran]));
    let exported = export_root(&root).unwrap();
    let anchors: Vec<_> = exported.carried.iter().map(|job| &job.when).collect();
    let every = |anchor| {
        When::Every(WhenEvery {
            seconds: 600,
            anchor: instant(anchor).unwrap(),
        })
    };
    assert_eq!(
        anchors,
        [
            &every("2026-10-30T08:10:00Z"),
            &every("2026-10-30T09:10:00Z")
        ],
        "{exported:?}"
    );
    assert!(!exported.carried[0].enabled);
}

#[test]
fn a_bare_platform_goes_to_the_home_chat_hermes_has_for_it() {
    let root = TempDir::new("hermes-home-chat");
    let thread = |deliver: &str, origin: Value| {
        let mut bare = job();
        bare["deliver"] = deliver.into();
        bare["origin"] = origin;
        put(&root, &native(vec![bare]));
        let mut exported = export_root(&root).unwrap();
        match exported.carried.pop().map(|job| job.to) {
            Some(Destination::Thread(to)) => Ok(to.thread),
            Some(Destination::Owner(_)) => Ok("owner".into()),
            None => Err(exported.not_carried[0].reason.clone()),
        }
    };
    let from = json!({"platform":"slack","chat_id":"C1"});
    assert_eq!(thread("slack", from.clone()).unwrap(), "slack:C1");
    assert!(
        thread("telegram", Value::Null)
            .unwrap_err()
            .contains("home chat")
    );
    std::fs::write(
        root.join("config.yaml"),
        "platforms:\n  discord:\n    home_channel:\n      chat_id: 99\n",
    )
    .unwrap();
    std::fs::write(
        root.join(".env"),
        "TELEGRAM_HOME_CHANNEL=-100\nTELEGRAM_CRON_THREAD_ID=5\n",
    )
    .unwrap();
    assert_eq!(thread("telegram", Value::Null).unwrap(), "telegram:-100.5");
    assert_eq!(thread("discord", from).unwrap(), "discord:99");
    // Made in no chat: the first home chat, as Hermes picks it.
    assert_eq!(thread("origin", Value::Null).unwrap(), "telegram:-100.5");
    assert_eq!(
        thread("local,telegram:-7:3", Value::Null).unwrap(),
        "telegram:-7.3"
    );
    assert_eq!(thread("bot-chat", Value::Null).unwrap(), "owner");
    for (deliver, why) in [
        ("telegram:-1,discord:2", "one chat"),
        ("all", "exact chat"),
        ("discord:#general", "exact chat"),
        ("matrix:!room:server", "no matrix connection"),
    ] {
        let said = thread(deliver, Value::Null).unwrap_err();
        assert!(said.contains(why), "{deliver}: {said}");
    }
}

#[test]
fn a_setting_link_s_schedules_have_no_place_for_is_named() {
    let root = TempDir::new("hermes-settings");
    let mut set = job();
    set["grace_minutes"] = 10.into();
    set["catch_up"] = false.into();
    set["jitter_seconds"] = 30.into();
    set["failure_deliver"] = "local".into();
    let mut plain = job();
    plain["id"] = "plain".into();
    plain["name"] = "Plain".into();
    put(&root, &native(vec![set, plain]));
    std::fs::write(
        root.join("config.yaml"),
        "cron:\n  catch_up_missed: false\n",
    )
    .unwrap();
    let exported = export_root(&root).unwrap();
    assert_eq!(exported.carried.len(), 2, "{exported:?}");
    let named: Vec<_> = exported
        .not_carried
        .iter()
        .map(|n| n.job.as_str())
        .collect();
    assert_eq!(
        named,
        [
            "inbox-am:grace_minutes",
            "inbox-am:catch_up",
            "inbox-am:jitter_seconds",
            "inbox-am:failure_deliver",
            "plain:cron.catch_up_missed",
        ]
    );
}

#[test]
fn jobs_hermes_names_alike_or_over_lines_come_on_one_line_each_as_its_own() {
    let root = TempDir::new("hermes-names");
    let mut first = job();
    first["name"] = "Check mail\nand reply".into();
    let mut second = first.clone();
    second["id"] = "second".into();
    put(&root, &native(vec![first, second]));
    let exported = export_root(&root).unwrap();
    let names: Vec<_> = exported.carried.iter().map(|j| j.name.as_str()).collect();
    assert_eq!(
        names,
        ["Check mail and reply", "Check mail and reply"],
        "{exported:?}"
    );
}
