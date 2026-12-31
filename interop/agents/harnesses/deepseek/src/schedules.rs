//! `dsh`'s own scheduled tasks (`storages/schedule.json`, which `dsh
//! web` keeps), as Link's scheduler takes them. What it can't keep stays
//! in the store, named.

use std::path::Path;

use anyhow::{Context, bail, ensure};
use jiff::civil::DateTime;
use link_harness_contract::asp::schedules::{
    Destination, DestinationOwner, NotCarried, Origin, Schedule, ScheduleId, Schedules, When,
    WhenAt, WhenCron, WhenEvery,
};
use link_harness_contract::harness::schedules as source;
use link_scheduler_tool_contract::timing;
use serde_json::{Map, Value};

const ADAPTER: &str = "deepseek";
pub(crate) const STORE: &str = "storages/schedule.json";
/// Under Link's own folder, which a move out leaves behind.
const ARCHIVE: &str = ".lnk/schedule-imports";

/// The store's document and its bytes; none where there's no store.
fn read(home: &Path) -> anyhow::Result<Option<(Value, Vec<u8>)>> {
    let Some(bytes) = source::read(&home.join(STORE))? else {
        return Ok(None);
    };
    let store: Value = serde_json::from_slice(&bytes).context("reading dsh's schedules")?;
    ensure!(
        store["unit"]["name"] == "schedule"
            && matches!(store["unit"]["version"].as_u64(), Some(1 | 2)),
        "dsh's schedule store is of a version Link doesn't read"
    );
    Ok(Some((store, bytes)))
}

fn tasks(store: &Value) -> anyhow::Result<&Map<String, Value>> {
    store["tables"]["tasks"]
        .as_object()
        .context("dsh's schedule store holds no tasks table")
}

/// Every task still to fire in `dsh`'s home `home`, carried or named,
/// as it stands at `now` (Unix seconds).
fn export_at(home: &Path, now: u64) -> anyhow::Result<Schedules> {
    let Some((store, bytes)) = read(home)? else {
        return Ok(Schedules::default());
    };
    let mut out = Schedules {
        source_revision: Some(link_digest::sha256(&bytes)),
        ..Default::default()
    };
    for (id, task) in tasks(&store)? {
        // One that has ended never fires again: it stays as history.
        if matches!(task["status"].as_str(), Some("ended" | "inactive")) {
            continue;
        }
        let name = task["record"]["title"]
            .as_str()
            .filter(|title| !title.trim().is_empty())
            .unwrap_or("unnamed task");
        match convert(id, name, task, now) {
            Ok(schedule) => out.carried.push(schedule),
            Err(err) => out.not_carried.push(NotCarried {
                job: id.clone(),
                name: name.into(),
                reason: format!("{err:#}"),
            }),
        }
    }
    Ok(out)
}

fn now() -> anyhow::Result<u64> {
    Ok(u64::try_from(jiff::Timestamp::now().as_second())?)
}

/// `state schedules <home>`.
pub fn export(home: &Path) -> anyhow::Result<Schedules> {
    export_at(home, now()?)
}

/// [`export`], or — when the store can't be read or parsed at all — its
/// file named not carried, so a migration or a clean names it and goes on
/// rather than failing outright on a store it can't read.
pub fn export_or_named(home: &Path) -> Schedules {
    source::or_named(export(home), &home.join(STORE))
}

/// `state clear-schedules <revision> <home>`: what was carried taken out
/// of the store, the whole of it kept in the archive first.
pub fn clear(home: &Path, revision: &str) -> anyhow::Result<()> {
    let Some((mut store, bytes)) = read(home)? else {
        bail!("dsh's schedule store is gone; export again before clearing");
    };
    let carried = export(home)?.carried;
    let before = tasks(&store)?.len();
    if let Some(tasks) = store["tables"]["tasks"].as_object_mut() {
        tasks.retain(|id, _| {
            !carried
                .iter()
                .any(|s| s.origin.as_ref().is_some_and(|o| o.job == *id))
        });
    }
    // With nothing to take, as when cleared already, it stays byte for byte.
    let left = if tasks(&store)?.len() == before {
        bytes
    } else {
        format!("{}\n", serde_json::to_string_pretty(&store)?).into_bytes()
    };
    source::clear(&home.join(STORE), &home.join(ARCHIVE), revision, &left)
}

fn instant(value: &Value) -> anyhow::Result<u64> {
    let text = value.as_str().context("it has no next time")?;
    let at: jiff::Timestamp = text.parse().context("its next time isn't a time")?;
    Ok(u64::try_from(at.as_second())?)
}

fn convert(id: &str, name: &str, task: &Value, now: u64) -> anyhow::Result<Schedule> {
    let create = &task["target"]["create"];
    if let Some(preset) = create["agentPreset"].as_str() {
        bail!("it starts a session with dsh's {preset} preset, which Link has no like of");
    }
    if let Some(cwd) = create["cwd"].as_str() {
        bail!("it starts a session in {cwd}, which a Link schedule can't");
    }
    let record = &task["record"];
    let next = instant(&record["scheduledAt"])?;
    let text = |key: &str| {
        record[key]
            .as_str()
            .with_context(|| format!("it has no {key}"))
    };
    let when = match record["kind"].as_str() {
        Some("after" | "at") => When::At(WhenAt { at: next }),
        Some("every") => When::Every(WhenEvery {
            seconds: record["everySeconds"]
                .as_u64()
                .context("it has no interval")?,
            anchor: next,
        }),
        Some("daily") => by_clock(text("time")?, "*", text("timeZone")?)?,
        Some("weekly") => {
            let days = record["weekdays"]
                .as_array()
                .context("it has no weekdays")?
                .iter()
                .map(|day| Ok((day.as_u64().context("a weekday isn't a number")? % 7).to_string()))
                .collect::<anyhow::Result<Vec<_>>>()?;
            by_clock(text("time")?, &days.join(","), text("timeZone")?)?
        }
        Some("cron") => When::Cron(WhenCron {
            cron: text("expression")?.into(),
            zone: text("timeZone")?.into(),
        }),
        Some("rrule") => rrule(text("rrule")?, next, now)?,
        other => bail!("Link doesn't read its timing {other:?}"),
    };
    if let When::At(WhenAt { at }) = when {
        ensure!(at > now, "its time has passed");
    }
    let schedule = Schedule {
        id: ScheduleId(format!("{ADAPTER}:{id}")),
        name: name.into(),
        when,
        message: text("prompt")?.into(),
        to: Destination::Owner(DestinationOwner { connection: None }),
        enabled: task["status"].as_str() != Some("paused"),
        revision: 1,
        origin: Some(Origin {
            adapter: ADAPTER.into(),
            job: id.into(),
        }),
    };
    timing::check(&schedule)?;
    Ok(schedule)
}

/// A wall time `HH:mm[:00[.000]]` on `days` of the week.
fn by_clock(time: &str, days: &str, zone: &str) -> anyhow::Result<When> {
    let time: jiff::civil::Time = time.parse().context("its time isn't a time")?;
    ensure!(
        time.second() == 0 && time.subsec_nanosecond() == 0,
        "it fires at a second, which cron can't say"
    );
    Ok(When::Cron(WhenCron {
        cron: format!("{} {} * * {days}", time.minute(), time.hour()),
        zone: zone.into(),
    }))
}

/// `DTSTART` and `RRULE` lines, as `dsh` keeps one; `next` is when it
/// fires next.
fn rrule(rule: &str, next: u64, now: u64) -> anyhow::Result<When> {
    let (start, rule) = rule
        .split_once('\n')
        .context("its rule isn't a DTSTART and an RRULE")?;
    let (zone, start) = match start.strip_prefix("DTSTART;TZID=") {
        Some(zoned) => zoned.split_once(':').context("its DTSTART has no time")?,
        None => (
            "UTC",
            start
                .strip_prefix("DTSTART:")
                .and_then(|utc| utc.strip_suffix('Z'))
                .context("its DTSTART isn't UTC or zoned")?,
        ),
    };
    let start = DateTime::strptime("%Y%m%dT%H%M%S", start).context("its DTSTART isn't a time")?;
    let parts: std::collections::BTreeMap<&str, &str> = rule
        .strip_prefix("RRULE:")
        .context("its rule has no RRULE")?
        .split(';')
        .filter_map(|part| part.split_once('='))
        .collect();
    if parts.get("COUNT") == Some(&"1") {
        return Ok(When::At(WhenAt { at: next }));
    }
    ensure!(
        !parts.contains_key("COUNT") && !parts.contains_key("UNTIL"),
        "it stops after a time, which a Link schedule can't"
    );
    let only = |allowed: &[&str]| {
        let odd: Vec<&str> = parts
            .keys()
            .copied()
            .filter(|key| !["FREQ", "INTERVAL", "WKST"].contains(key) && !allowed.contains(key))
            .collect();
        ensure!(odd.is_empty(), "cron can't say its {}", odd.join(", "));
        Ok(())
    };
    let interval: u64 = parts.get("INTERVAL").unwrap_or(&"1").parse()?;
    let frequency = *parts.get("FREQ").context("its rule has no FREQ")?;
    if let Some(unit) = match frequency {
        "MINUTELY" => Some(60),
        "HOURLY" => Some(3600),
        _ => None,
    } {
        only(&[])?;
        return Ok(When::Every(WhenEvery {
            seconds: interval
                .checked_mul(unit)
                .context("its interval is too long")?,
            anchor: next,
        }));
    }
    ensure!(
        interval == 1,
        "cron can't say every {interval} of its {frequency} periods"
    );
    ensure!(
        start.second() == 0 && parts.get("BYSECOND").is_none_or(|s| *s == "0"),
        "it fires at a second, which cron can't say"
    );
    let numbers = |key: &str, or: i8| -> anyhow::Result<String> {
        let Some(list) = parts.get(key) else {
            return Ok(or.to_string());
        };
        ensure!(
            list.split(',').all(|n| n.parse::<u8>().is_ok()),
            "cron can't count its {key} from the end"
        );
        Ok((*list).to_string())
    };
    const DAYS: [&str; 7] = ["SU", "MO", "TU", "WE", "TH", "FR", "SA"];
    let weekdays = |list: &str| -> anyhow::Result<String> {
        let days = list
            .split(',')
            .map(|day| {
                let at = DAYS.iter().position(|d| *d == day);
                Ok(at
                    .with_context(|| format!("cron can't say its day {day}"))?
                    .to_string())
            })
            .collect::<anyhow::Result<Vec<_>>>()?;
        Ok(days.join(","))
    };
    let (mut day, mut month, mut weekday) = ("*".to_string(), "*".to_string(), "*".to_string());
    match frequency {
        "DAILY" | "WEEKLY" => {
            only(&["BYDAY", "BYHOUR", "BYMINUTE", "BYSECOND"])?;
            let own = DAYS[start.date().weekday().to_sunday_zero_offset() as usize];
            let or = (frequency == "WEEKLY").then_some(own);
            if let Some(list) = parts.get("BYDAY").copied().or(or) {
                weekday = weekdays(list)?;
            }
        }
        "MONTHLY" => {
            only(&["BYMONTHDAY", "BYHOUR", "BYMINUTE", "BYSECOND"])?;
            day = numbers("BYMONTHDAY", start.day())?;
        }
        "YEARLY" => {
            only(&["BYMONTH", "BYMONTHDAY", "BYHOUR", "BYMINUTE", "BYSECOND"])?;
            day = numbers("BYMONTHDAY", start.day())?;
            month = numbers("BYMONTH", start.month())?;
        }
        other => bail!("cron can't say FREQ={other}"),
    }
    let minute = numbers("BYMINUTE", start.minute())?;
    let hour = numbers("BYHOUR", start.hour())?;
    let cron = format!("{minute} {hour} {day} {month} {weekday}");
    // A cron schedule fires from now: one that starts later is kept only
    // where its first time is the next one.
    let starts = start.in_tz(zone)?.timestamp().as_second();
    if u64::try_from(starts).is_ok_and(|starts| starts > now) {
        let when = When::Cron(WhenCron {
            cron: cron.clone(),
            zone: zone.into(),
        });
        ensure!(
            timing::next(&when, now)? == Some(next),
            "it starts later, and a Link schedule starts at once"
        );
    }
    Ok(When::Cron(WhenCron {
        cron,
        zone: zone.into(),
    }))
}
