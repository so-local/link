//! What an uninstall keeps with a part it was asked to keep: the parts that
//! one uses, and what no module claims, where it may be.

use std::collections::BTreeSet;

use link_format::{Name, Out, Report, Value, prose, sentence};

use super::{Part, part_names};

/// The parts that `name`, kept, doesn't work without, as the module keeping
/// it declares, installed or not.
pub(super) fn used_by(name: &str) -> impl Iterator<Item = &'static str> {
    crate::registry::REGISTRY
        .values()
        .filter_map(|declared| declared.removal.as_ref())
        .filter(move |removal| removal.parts.iter().any(|part| part == name))
        .flat_map(|removal| removal.uses.iter().map(String::as_str))
}

/// Keeps each part that one in `keeping`, or one named that no module here
/// keeps (`absent`), uses: one of those `here`, else one `unsaid`, which is
/// then `absent` too. One in use by something else needs none of Link's.
pub(super) fn keep_used(
    out: &mut Out,
    parts: &[Part],
    here: &[usize],
    unsaid: &BTreeSet<&str>,
    absent: &mut Vec<String>,
    keeping: &mut Vec<usize>,
) {
    let kept: Vec<String> = keeping
        .iter()
        .filter(|&&i| !parts[i].in_use)
        .map(|&i| parts[i].name.clone())
        .chain(absent.iter().cloned())
        .collect();
    for part in kept {
        for used in used_by(&part) {
            match here.iter().copied().find(|&i| parts[i].name == used) {
                Some(i) if keeping.contains(&i) => continue,
                Some(i) => keeping.push(i),
                None if unsaid.contains(used) && !absent.iter().any(|part| part == used) => {
                    absent.push(used.to_string());
                }
                None => continue,
            }
            out.block(
                Report::warning(sentence!("{} is kept too.", Name::new("part", used))).why(prose!(
                    "What you're keeping of {} doesn't work without it.",
                    Name::new("part", part.as_str())
                )),
            );
        }
    }
}

/// Keeps `rest` too when something of what's kept may be in it: a part
/// kept that's `unsaid`, or one named that no module here keeps
/// (`absent`). Nothing kept goes for want of a module to say where it is.
pub(super) fn keep_unsaid(
    out: &mut Out,
    parts: &[Part],
    unsaid: &BTreeSet<&str>,
    absent: &[String],
    keeping: &mut Vec<usize>,
) {
    let rest = parts.len() - 1;
    let in_rest = part_names(
        keeping
            .iter()
            .map(|&i| parts[i].name.as_str())
            .filter(|name| unsaid.contains(name))
            .chain(absent.iter().map(String::as_str)),
    );
    if in_rest.is_empty() || keeping.contains(&rest) {
        return;
    }
    keeping.push(rest);
    out.block(
        Report::warning(sentence!(
            "Everything no module claims is kept too, as {}.",
            Name::new("part", parts[rest].name.as_str())
        ))
        .why(prose!(
            "Not every module that keeps {} is installed and answers, so what you're keeping may be there.",
            Value::List(in_rest)
        )),
    );
}
