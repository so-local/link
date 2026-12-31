//! `dsh web`'s scheduled tasks as `dsh` 0.3.0-rc.4 stores them, carried
//! into Link's scheduler, and what it can't keep left where it is.

#![cfg(unix)]

use link_test_kit::{TempDir, env};
use serde_json::{Value, json};

const PROGRAM: &str = env!("CARGO_BIN_EXE_lnk-deepseek");

fn output(home: &std::path::Path, args: &[&str]) -> std::process::Output {
    env::command(PROGRAM, home).args(args).output().unwrap()
}

fn said(home: &std::path::Path, args: &[&str]) -> Value {
    let out = output(home, args);
    assert!(out.status.success(), "{out:?}");
    serde_json::from_slice(&out.stdout).unwrap()
}

/// One task as `dsh` writes it, its `record` as given.
fn task(record: Value, status: &str) -> Value {
    json!({"record": record, "status": status, "involvedSessionIds": ["s"],
        "target": {"kind": "session", "sessionId": "s"}})
}

fn rrule(title: &str, start: &str, rule: &str, next: &str) -> Value {
    json!({"id": title, "kind": "rrule", "title": title, "prompt": format!("do {title}"),
        "rrule": format!("DTSTART{start}\nRRULE:{rule}"), "scheduledAt": next})
}

fn store() -> Value {
    let paris = ";TZID=Europe/Paris:20200101T070000";
    let next = "2099-01-01T06:00:00.000Z";
    let mut preset = task(rrule("preset", paris, "FREQ=DAILY", next), "active");
    preset["target"] = json!({"kind": "new", "create": {"agentPreset": "ptc"}});
    let tasks = [
        task(
            rrule(
                "weekdays",
                ";TZID=Europe/London:20200106T090000",
                "FREQ=WEEKLY;BYDAY=MO,TU,FR",
                next,
            ),
            "active",
        ),
        task(
            rrule(
                "hourly",
                ":20200101T000000Z",
                "FREQ=HOURLY;INTERVAL=2",
                next,
            ),
            "active",
        ),
        task(
            rrule(
                "once",
                ";TZID=Europe/Paris:20990301T150000",
                "FREQ=DAILY;COUNT=1",
                "2099-03-01T14:00:00.000Z",
            ),
            "active",
        ),
        task(
            rrule("monthly", paris, "FREQ=MONTHLY;BYMONTHDAY=1,15", next),
            "paused",
        ),
        task(
            json!({"id": "daily", "kind": "daily", "title": "daily", "prompt": "do daily",
            "time": "08:30:00.000", "timeZone": "Europe/Paris", "scheduledAt": next}),
            "active",
        ),
        task(
            json!({"id": "every", "kind": "every", "title": "every", "prompt": "do every",
            "everySeconds": 600, "scheduledAt": next}),
            "active",
        ),
        task(
            rrule("alternate", paris, "FREQ=DAILY;INTERVAL=2", next),
            "active",
        ),
        task(rrule("finite", paris, "FREQ=DAILY;COUNT=3", next), "active"),
        preset,
        task(rrule("done", paris, "FREQ=DAILY", next), "ended"),
    ];
    let tasks: serde_json::Map<String, Value> = tasks
        .into_iter()
        .map(|t| (t["record"]["id"].as_str().unwrap().to_string(), t))
        .collect();
    json!({"unit": {"name": "schedule", "version": 2}, "global": null, "tables": {"tasks": tasks}})
}

#[test]
fn its_scheduled_tasks_are_carried_and_the_rest_stay() {
    let home = TempDir::new("deepseek-schedules");
    let [native, managed] = ["native", "managed"].map(|at| {
        let root = home.join(at);
        std::fs::create_dir_all(root.join("storages")).unwrap();
        let bytes = serde_json::to_vec_pretty(&store()).unwrap();
        std::fs::write(root.join("storages/schedule.json"), bytes).unwrap();
        root
    });
    let original = std::fs::read(native.join("storages/schedule.json")).unwrap();
    let root = managed.to_str().unwrap();

    let state = said(&home, &["state", "schedules", root]);
    let mut carried: Vec<(&str, &Value, bool)> = state["carried"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| {
            (
                s["name"].as_str().unwrap(),
                &s["when"],
                s["enabled"] == true,
            )
        })
        .collect();
    carried.sort_by_key(|c| c.0);
    let cron = |cron: &str, zone: &str| json!({"kind": "cron", "cron": cron, "zone": zone});
    let every =
        |seconds: u64| json!({"kind": "every", "seconds": seconds, "anchor": 4070930400_u64});
    let expected = [
        ("daily", cron("30 8 * * *", "Europe/Paris"), true),
        ("every", every(600), true),
        ("hourly", every(7200), true),
        ("monthly", cron("0 7 1,15 * *", "Europe/Paris"), false),
        ("once", json!({"kind": "at", "at": 4076056800_u64}), true),
        ("weekdays", cron("0 9 * * 1,2,5", "Europe/London"), true),
    ];
    assert_eq!(
        carried,
        expected
            .iter()
            .map(|(n, w, e)| (*n, w, *e))
            .collect::<Vec<_>>(),
        "{state}"
    );
    assert_eq!(state["carried"][0]["message"], "do weekdays");
    assert_eq!(state["carried"][0]["to"], json!({"kind": "owner"}));
    let mut left: Vec<&str> = state["notCarried"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["name"].as_str().unwrap())
        .collect();
    left.sort();
    assert_eq!(left, ["alternate", "finite", "preset"], "{state}");

    // Clearing takes what was carried alone, and again is no harm.
    let revision = state["sourceRevision"].as_str().unwrap();
    for _ in 0..2 {
        let cleared = output(&home, &["state", "clear-schedules", revision, root]);
        assert!(cleared.status.success(), "{cleared:?}");
    }
    let kept: Value =
        serde_json::from_slice(&std::fs::read(managed.join("storages/schedule.json")).unwrap())
            .unwrap();
    let mut kept: Vec<&String> = kept["tables"]["tasks"]
        .as_object()
        .unwrap()
        .keys()
        .collect();
    kept.sort();
    assert_eq!(kept, ["alternate", "done", "finite", "preset"]);
    let archive = managed.join(format!(".lnk/schedule-imports/{revision}.json"));
    assert_eq!(std::fs::read(archive).unwrap(), original);
    assert_eq!(
        std::fs::read(native.join("storages/schedule.json")).unwrap(),
        original
    );
}

/// Its contract says it gives schedules, so a move in asks for them.
#[test]
fn its_contract_gives_schedules() {
    let home = TempDir::new("deepseek-schedule-contract");
    let contract = said(&home, &["contract"]);
    let export = contract["state"]["export"].as_array().unwrap();
    assert!(export.contains(&json!("schedules")), "{contract}");
}
