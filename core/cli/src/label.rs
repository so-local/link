//! `lnk label list`, `get` and `set`: the labels Link puts beside other
//! people's text, `[labels]` in the settings file, each copied beside the
//! programs where every run reads it and none writes it.

use link_actions::value::Words;
use link_cli::cli::{Label, LabelFrom, LabelKey};
use link_format::{Done, Exit, Foreign, Note, Out, Report, Table, Value, cmd, phrase, sentence};
use link_settings::folders::Settings;
use link_untrusted::Labels;

use crate::failed;

/// What gives a label Link's words back.
const DEFAULT: &str = "default";

/// `lnk label list`, and `lnk label`.
pub fn list(out: &mut Out) -> Result<Done, Report> {
    let labels = read()?.labels;
    let shown: Vec<Label> = LabelKey::all().map(|key| shown(&labels, key)).collect();
    let mut table = Table::new(["Label", "From", "Words"], sentence!("Link has no labels."));
    for label in &shown {
        table.row([
            Value::from(label.label.word()),
            Value::from(label.from.word()),
            Value::from(label.words.clone()),
        ]);
    }
    out.block(table);
    let refused = link_settings::labels::refused(&labels);
    if !refused.is_empty() {
        out.block(Note(sentence!(
            "Link says its own words for {}: yours in the settings file aren't one line it can use.",
            Foreign::new(&refused.join(" and "))
        )));
    }
    out.reply(&shown);
    Ok(Done::shown().next(cmd!("lnk label set <label> <words>"), phrase!("change one")))
}

/// `lnk label get <label>`: its words, a line for a script.
pub fn get(out: &mut Out, key: LabelKey) -> Result<Done, Report> {
    let label = shown(&read()?.labels, key);
    match out.is_json() {
        true => out.reply(&label),
        false => out.data(format!("{}\n", label.words).as_bytes()),
    }
    Ok(Done::shown())
}

/// `lnk label set <label> <words>`.
pub fn set(key: LabelKey, words: &str) -> Result<Done, Report> {
    let set = match words {
        DEFAULT => None,
        link_untrusted::NONE => Some(words),
        words => {
            link_untrusted::check(words).map_err(|takes| {
                Report::error(sentence!("Those words can't be a label."))
                    .why(link_format::Prose::from(link_format::Sentence::adopt(
                        &format!("It takes {takes}, or {DEFAULT}."),
                    )))
                    .next(cmd!("lnk label list"), phrase!("see every label"))
                    .exit(Exit::Usage)
            })?;
            Some(words)
        }
    };
    let mut settings = read()?;
    let slot = match key {
        LabelKey::Page => &mut settings.labels.page,
        LabelKey::Outside => &mut settings.labels.outside,
    };
    *slot = set.map(str::to_string);
    settings
        .save()
        .map_err(|err| failed(sentence!("Couldn't save your settings."), err).exit(Exit::Usage))?;
    link_secretive::process::program()
        .and_then(|program| program.canonicalize())
        .map_err(anyhow::Error::from)
        .and_then(|program| link_settings::labels::publish(&settings.labels, &program))
        .map_err(|err| {
            failed(
                sentence!("Couldn't copy your labels where runs read them."),
                err,
            )
        })?;
    Ok(Done::success(sentence!(
        "Set the {} label. Programs started from now say it. A running agent says it after {}.",
        Foreign::new(key.word()),
        cmd!("lnk agent restart")
    ))
    .next(cmd!("lnk label list"), phrase!("see every label")))
}

fn read() -> Result<Settings, Report> {
    Settings::load().map_err(|err| {
        crate::locations::unread_or(err, |err| {
            failed(sentence!("Couldn't read your settings."), err).exit(Exit::Usage)
        })
    })
}

fn shown(labels: &Labels, key: LabelKey) -> Label {
    let (set, words) = match key {
        LabelKey::Page => (labels.page.is_some(), labels.page()),
        LabelKey::Outside => (labels.outside.is_some(), labels.outside()),
    };
    Label {
        label: key,
        words: words.to_string(),
        from: match set {
            true => LabelFrom::Settings,
            false => LabelFrom::Default,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A label shows the person's words over Link's, and says whose.
    #[test]
    fn a_label_says_whose_its_words_are() {
        let labels = Labels {
            outside: Some(link_untrusted::NONE.into()),
            page: None,
        };
        let outside = shown(&labels, LabelKey::Outside);
        assert_eq!(
            (outside.words.as_str(), outside.from),
            ("", LabelFrom::Settings)
        );
        let page = shown(&labels, LabelKey::Page);
        assert_eq!(page.from, LabelFrom::Default);
        assert!(page.words.contains("never your owner"), "{}", page.words);
    }
}
