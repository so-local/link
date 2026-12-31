//! What a refresh changed in what each level recommends, for a person.

use super::{
    File, policy,
    resolve::{Request, entries, recommend},
    route::PROVIDERS,
    sourced::day,
};

/// One line for each service and level whose recommended model moved, and
/// one for how many held models have a score. `before` is the file the
/// refresh started from and `after` the one it made.
pub fn report(before: &File, after: &File, today: &str) -> Vec<String> {
    let Some(today) = day(today) else {
        return Vec::new();
    };
    let shipped = policy::shipped();
    let name = |file: &File, service: &str, level| {
        recommend(
            file,
            policy::rules(),
            &shipped,
            &Request {
                service,
                level,
                maker: None,
                rows: 1,
                today,
            },
        )
    };
    let mut lines = Vec::new();
    for service in PROVIDERS {
        let mut same = 0;
        for level in policy::LEVELS {
            let (was, now) = (name(before, service, level), name(after, service, level));
            if was.as_ref().map(|e| &e.id) == now.as_ref().map(|e| &e.id) {
                same += 1;
                continue;
            }
            let shown = |entry: &Option<super::resolve::Entry>| {
                entry.as_ref().map_or("none".to_string(), |e| {
                    format!(
                        "{} (${}, {})",
                        e.name,
                        e.price.unwrap_or_default(),
                        e.score.map_or("no score".to_string(), |s| s.to_string())
                    )
                })
            };
            let why = match (&was, &now) {
                (Some(was), _) if !holds(after, service, &was.id) => {
                    format!("{} is no longer offered", was.name)
                }
                (_, Some(now)) if !holds(before, service, &now.id) => {
                    format!("{} is new", now.name)
                }
                _ => "a score or a price moved".to_string(),
            };
            lines.push(format!(
                "{service} {level}: {} became {}, because {why}",
                shown(&was),
                shown(&now)
            ));
        }
        if same == policy::LEVELS.len() {
            lines.push(format!("{service}: every level keeps its model"));
        }
    }
    let rules = policy::rules();
    let placed = |file: &File| -> std::collections::BTreeMap<
        String,
        (String, String, crate::declared::Level),
    > {
        entries(file, "openrouter")
            .into_iter()
            .map(|e| {
                let level = rules.level_of(e.level_score().unwrap_or(-1.0));
                (e.id.clone(), (e.name.clone(), e.how().to_string(), level))
            })
            .collect()
    };
    let (was, now) = (placed(before), placed(after));
    for (id, (name, how, level)) in &now {
        let Some((_, was_how, was_level)) = was.get(id) else {
            continue;
        };
        if was_level != level {
            lines.push(format!("{name} moved from {was_level} to {level}"));
        } else if was_how != how && how == "listed" {
            lines.push(format!("{name} now has a listed score, was {was_how}"));
        }
    }
    let count =
        |file: &std::collections::BTreeMap<String, (String, String, crate::declared::Level)>,
         how: &str| { file.values().filter(|v| v.1 == how).count() };
    lines.push(format!(
        "{} listed, {} estimated and {} guessed of {} held models, from {} listed before",
        count(&now, "listed"),
        count(&now, "estimated"),
        count(&now, "guessed"),
        now.len(),
        count(&was, "listed")
    ));
    lines
}

/// Whether `service` still offers the model with this id.
fn holds(file: &File, service: &str, id: &str) -> bool {
    super::resolve::entries(file, service)
        .iter()
        .any(|entry| entry.id == id)
}
