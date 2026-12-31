//! What a backup doesn't hold, named at its end.

use link_agent::settings::Settings;
use link_format::{Count, Done, Note, Out, Table, Value, sentence};

/// How many of the files a backup left out are listed; the rest are counted.
const SHOWN: usize = 10;

/// Each schedule of agent `settings` a backup doesn't hold: its spec's by
/// name, and those made in a chat or by `lnk agent cron create`, which the
/// scheduler's store keeps, by their message.
pub(super) fn schedules_missing(settings: &Settings) -> anyhow::Result<Vec<String>> {
    let mut missing: Vec<String> = settings
        .own_spec()?
        .and_then(|spec| spec.schedules)
        .into_iter()
        .flatten()
        .map(|schedule| schedule.name)
        .collect();
    for message in link_agent::transfer::made_schedules(settings)? {
        let first = message.lines().next().unwrap_or_default();
        missing.push(first.chars().take(60).collect());
    }
    Ok(missing)
}

/// The end of a backup of `agent`: each schedule it doesn't hold, and each
/// file it left out, which makes it a partial one.
pub(super) fn said(
    out: &mut Out,
    agent: link_format::Name,
    schedules: anyhow::Result<Vec<String>>,
    left: &[String],
) -> Done {
    // The backup is made: schedules that can't be read don't fail it.
    let schedules = schedules.unwrap_or_else(|err| {
        // The error ends the sentence, so it's taken as it comes.
        out.block(Note(link_format::Sentence::adopt(&format!(
            "Its schedules couldn't be read, so check them with lnk agent cron list: {err:#}"
        ))));
        Vec::new()
    });
    if !schedules.is_empty() {
        let mut table = Table::new(["Schedule not in the backup"], sentence!("None."));
        for schedule in &schedules {
            table.row([link_format::clean(schedule)]);
        }
        out.block(table);
        out.block(Note(sentence!(
            "A backup holds no schedules, those it set for itself included: restored elsewhere, \
             it has none. Make each again with lnk agent cron create."
        )));
    }
    if left.is_empty() {
        return Done::success(sentence!("Backed up {}.", agent));
    }
    let mut table = Table::new(["File not in the backup"], sentence!("None."));
    for path in left.iter().take(SHOWN) {
        table.row([link_format::clean(path)]);
    }
    out.block(table);
    if left.len() > SHOWN {
        out.block(Note(sentence!(
            "And {} more.",
            Value::from(left.len() - SHOWN)
        )));
    }
    Done::success(sentence!(
        "Partial backup of {}: {} in it, as a link or a name clouds can't keep.",
        agent,
        Count::new(left.len() as u64, "file isn't", "files aren't")
    ))
}

#[cfg(test)]
mod unread_tests {
    use super::*;

    #[test]
    fn schedules_that_cant_be_read_are_said_without_crashing() {
        let (mut out, capture) = Out::capture(false, &["lnk", "agent", "archive"]);
        let agent = link_format::Name::new("agent", "main");
        let unread = Err(anyhow::anyhow!("no scheduler"));
        let done = said(&mut out, agent, unread, &[]);
        out.finish(Ok(done));
        let written = format!("{}{}", capture.stdout(), capture.stderr());
        assert!(written.contains("no scheduler"), "{written}");
    }
}
