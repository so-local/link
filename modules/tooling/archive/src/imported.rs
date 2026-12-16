//! What `lnk archive import` says of what it brought, in the archive's
//! order ([`Imported`]): one success naming each thing asked for and how
//! many it brought along, what its owner says it is, what still needs
//! setting up, what each thing opens as one section, what all of them
//! open said once, and the commands that start it.

use link_archive::{Imported, ImportedThing, Setup};
use link_format::{
    Command, Done, Fields, Note, Out, Section, Sentence, Table, Value, phrase, sentence,
};

/// Writes what `imported` says to `out`, and the result it ends on.
pub fn show(out: &mut Out, imported: &Imported) -> Done {
    let things = &imported.things;
    let here = |thing: &ImportedThing| thing.was.named(&thing.name).ok();
    // A thing no other brought: each is named in the success, with what
    // it brought counted.
    let tops: Vec<&ImportedThing> = things
        .iter()
        .filter(|thing| {
            !things
                .iter()
                .any(|other| here(thing).is_some_and(|s| other.with.contains(&s)))
        })
        .collect();
    let named: Vec<String> = tops.iter().map(|thing| clause(thing)).collect();
    let mut done = Done::success(Sentence::adopt(&format!("Imported {}", listed(&named))));
    for thing in things {
        if !thing.facts.is_empty() {
            let mut fields = Fields::new();
            for (label, values) in &thing.facts {
                let list = Value::List(values.iter().map(|v| Value::from(v.clone())).collect());
                fields = fields.row(phrase!("{}", label.clone()), list);
            }
            out.block(fields);
        }
    }
    needs(out, things);
    opens(out, things);
    for thing in things {
        for note in &thing.notes {
            out.block(Note(Sentence::adopt(note)));
        }
        // A thing another brought along starts with it, by its command.
        if !thing.brought {
            let asks = things.iter().any(|t| {
                start_of(things, t) == thing.next
                    && t.missing.iter().any(|need| need.setup == Setup::Start)
            });
            let why = match asks {
                true => phrase!("start it, asking what it needs"),
                false => phrase!("start it"),
            };
            done.next.push(Command::written(&thing.next), why);
            // And it moves to a cloud by its own command, its members
            // with it.
            if let Some(moves) = &thing.moves {
                done.next
                    .push(Command::written(moves), phrase!("move it to a cloud"));
            }
        }
    }
    // One thing's grants are taken back by its own command; several
    // things' each by theirs, as the archives page says.
    let opening: Vec<&ImportedThing> = things.iter().filter(|t| !t.opens.is_empty()).collect();
    if let [thing] = opening.as_slice()
        && let Some(take_back) = &thing.take_back
    {
        done.next.push(
            Command::written(take_back).and("<flag>"),
            phrase!("take back what it opens"),
        );
    }
    done
}

/// What each thing still needs, as one table, written to `out` when any
/// does. A need its start asks is set up by the start that starts it,
/// its bringer's for a thing another brought along, as a team's start
/// asks each need once for every member. Things needing the same share a
/// row, `every member` when all of a team's do. When every need is a
/// start's, the Next already names how, so the table names what alone.
fn needs(out: &mut Out, things: &[ImportedThing]) {
    // Each need, set up by its command or a start's, and who needs it.
    let mut rows: Vec<(Vec<&str>, &str, &str, bool)> = Vec::new();
    for thing in things {
        for need in &thing.missing {
            let (setup, by_start) = match &need.setup {
                Setup::Start => (start_of(things, thing), true),
                Setup::Command(command) => (command.as_str(), false),
            };
            match rows
                .iter_mut()
                .find(|(_, what, how, _)| *what == need.what && *how == setup)
            {
                Some((names, ..)) => names.push(&thing.name),
                None => rows.push((vec![&thing.name], &need.what, setup, by_start)),
            }
        }
    }
    if rows.is_empty() {
        return;
    }
    let how = rows.iter().any(|(.., by_start)| !by_start);
    let empty = sentence!("It needs nothing more.");
    let mut table = match how {
        true => Table::new(["Name", "Needs", "Set up with"], empty),
        false => Table::new(["Name", "Needs"], empty),
    };
    for (names, what, setup, _) in rows {
        let who = every(things, &names).unwrap_or_else(|| names.join(", "));
        let mut cells = vec![who, what.to_string()];
        if how {
            cells.push(setup.to_string());
        }
        table.row(cells);
    }
    out.block(table);
}

/// What a row about `names` says in their place when they're all of
/// several things imported: `every member` for a team's members, else
/// `every agent`. None for fewer.
fn every(things: &[ImportedThing], names: &[&str]) -> Option<String> {
    // A thing that brings others, a team, needs and opens nothing itself.
    let all: Vec<&ImportedThing> = things.iter().filter(|t| t.with.is_empty()).collect();
    if names.len() < 2 || names.len() != all.len() {
        return None;
    }
    Some(match all.iter().all(|t| t.brought) {
        true => "every member".into(),
        false => format!("every {}", all[0].was.kind()),
    })
}

/// The command that starts `thing`: its own, or that of the thing that
/// brought it along.
fn start_of<'a>(things: &'a [ImportedThing], thing: &'a ImportedThing) -> &'a str {
    let here = thing.was.named(&thing.name).ok();
    things
        .iter()
        .find(|other| thing.brought && here.as_ref().is_some_and(|s| other.with.contains(s)))
        .map_or(thing.next.as_str(), |bringer| bringer.next.as_str())
}

/// What each sandbox file opens, as one section, writing it to `out`
/// when any opens something. When every thing that could open something
/// does, what they all open is one row first, `every member` for a
/// team's; each thing's row then names only what it opens beyond that,
/// and things opening the same share a row, so every grant is named and
/// none twice.
fn opens(out: &mut Out, things: &[ImportedThing]) {
    let opening: Vec<&ImportedThing> = things.iter().filter(|t| !t.opens.is_empty()).collect();
    if opening.is_empty() {
        return;
    }
    let names: Vec<&str> = opening.iter().map(|t| t.name.as_str()).collect();
    let mut fields = Fields::new();
    let mut common: Vec<&String> = Vec::new();
    if let Some(every) = every(things, &names) {
        common = opening[0]
            .opens
            .iter()
            .filter(|o| opening.iter().all(|t| t.opens.contains(o)))
            .collect();
        if !common.is_empty() {
            fields = fields.row(phrase!("{}", every), joined(&common));
        }
    }
    // Things that open the same beyond that share a row, in the
    // archive's order.
    let mut rows: Vec<(Vec<&str>, Vec<&String>)> = Vec::new();
    for thing in &opening {
        let beyond: Vec<&String> = thing.opens.iter().filter(|o| !common.contains(o)).collect();
        if beyond.is_empty() {
            continue;
        }
        match rows.iter_mut().find(|(_, opens)| *opens == beyond) {
            Some((names, _)) => names.push(&thing.name),
            None => rows.push((vec![&thing.name], beyond)),
        }
    }
    for (names, opens) in rows {
        fields = fields.row(phrase!("{}", names.join(", ")), joined(&opens));
    }
    let heading = match opening.len() {
        1 => "What Its Sandbox File Opens",
        _ => "What Each Sandbox File Opens",
    };
    out.block(Section::new(heading).with(fields));
}

/// Flags as a row shows them, each whole: `--files.write ., --tools.names
/// web`.
fn joined(opens: &[&String]) -> String {
    opens
        .iter()
        .map(|o| o.as_str())
        .collect::<Vec<_>>()
        .join(", ")
}

/// `team company and its 6 agents`, or `agent work`.
fn clause(thing: &ImportedThing) -> String {
    let mut kinds: Vec<(&str, usize)> = Vec::new();
    for brought in &thing.with {
        match kinds.iter_mut().find(|(kind, _)| *kind == brought.kind()) {
            Some((_, n)) => *n += 1,
            None => kinds.push((brought.kind(), 1)),
        }
    }
    let own = format!("{} {}", thing.was.kind(), thing.name);
    if kinds.is_empty() {
        return own;
    }
    let counted: Vec<String> = kinds
        .into_iter()
        .map(|(kind, n)| match n {
            1 => format!("1 {kind}"),
            n => format!("{n} {kind}s"),
        })
        .collect();
    format!("{own} and its {}", listed(&counted))
}

/// `a`, `a and b`, or `a, b, and c`.
fn listed(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [one] => one.clone(),
        [a, b] => format!("{a} and {b}"),
        [rest @ .., last] => format!("{}, and {last}", rest.join(", ")),
    }
}

#[cfg(test)]
mod tests;
