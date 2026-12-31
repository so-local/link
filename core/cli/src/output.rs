//! `lnk output list`, `get` and `set`: how output looks, `[output]` in
//! the settings file, each setting also a variable that wins over the
//! file ([`link_format::look::Settings`]).

use link_actions::value::Words;
use link_cli::cli::{Output, OutputFrom, OutputKey};
use link_format::look::{self, Source};
use link_format::{
    Done, Exit, Foreign, Note, Out, Path as Shown, Report, Table, Value, cmd, phrase, sentence,
};
use link_settings::folders::Settings;

use crate::failed;

/// `lnk output list`, and `lnk output`: every setting, its value as it
/// applies now, and where the value comes from.
pub fn list(out: &mut Out) -> Result<Done, Report> {
    let file = file()?;
    let settings: Vec<Output> = OutputKey::all().map(|key| shown(&file, key)).collect();
    let mut table = Table::new(
        ["Setting", "Value", "From"],
        sentence!("Output has no settings."),
    );
    for setting in &settings {
        let from = match &setting.variable {
            Some(variable) => variable.clone(),
            None => setting.from.word().to_string(),
        };
        table.row([
            Value::from(setting.setting.word()),
            Value::from(setting.value.clone()),
            Value::from(from),
        ]);
    }
    out.block(table);
    out.reply(&settings);
    Ok(Done::shown().next(
        cmd!("lnk output set <setting> <value>"),
        phrase!("change one"),
    ))
}

/// `lnk output get <setting>`: its value as it applies now, a line for a
/// script, or its record with `--json`.
pub fn get(out: &mut Out, key: OutputKey) -> Result<Done, Report> {
    let setting = shown(&file()?, key);
    match out.is_json() {
        true => out.reply(&setting),
        false => out.data(format!("{}\n", setting.value).as_bytes()),
    }
    Ok(Done::shown())
}

/// `lnk output set <setting> <value>`: the setting written to the
/// settings file, refused with what it takes when it's given something
/// else.
pub fn set(out: &mut Out, key: OutputKey, value: &str) -> Result<Done, Report> {
    let mut settings = Settings::load().map_err(unread)?;
    settings.output = settings.output.set(key.word(), value).map_err(|takes| {
        Report::error(sentence!(
            "{} isn't a value of {}.",
            Foreign::new(value),
            Foreign::new(key.word())
        ))
        .why(link_format::Prose::from(link_format::Sentence::adopt(
            &format!("It takes {takes}."),
        )))
        .next(cmd!("lnk output list"), phrase!("see every setting"))
        .exit(Exit::Usage)
    })?;
    settings
        .save()
        .map_err(|err| failed(sentence!("Couldn't save your settings."), err).exit(Exit::Usage))?;
    let now = shown(&settings.output, key);
    if let Some(variable) = &now.variable {
        out.block(Note(sentence!(
            "{} is set, so it wins over the file while it is.",
            Foreign::new(variable)
        )));
    }
    let written = settings.output.get(key.word()).unwrap_or_default();
    let file = link_settings::folders::try_link_dir()
        .map(|dir| link_files::layout::Home::Settings.at(&dir))
        .map_err(|err| failed(sentence!("Couldn't find your settings."), err))?;
    Ok(Done::success(sentence!(
        "Set output {} to {} in {}.",
        Foreign::new(key.word()),
        Foreign::new(&written),
        Shown::new(&file)
    ))
    .next(cmd!("lnk output list"), phrase!("see every setting")))
}

/// The settings file's `[output]`, or the defaults where there's none.
fn file() -> Result<look::Settings, Report> {
    Settings::load().map(|s| s.output).map_err(unread)
}

/// The refusal of `err`, of reading the settings.
fn unread(err: anyhow::Error) -> Report {
    crate::locations::unread_or(err, |err| {
        failed(sentence!("Couldn't read your settings."), err).exit(Exit::Usage)
    })
}

/// `key` as it applies now: the file's value under the variables, and
/// where it comes from.
fn shown(file: &look::Settings, key: OutputKey) -> Output {
    shown_under(file, key, |name| std::env::var(name).ok())
}

fn shown_under(
    file: &look::Settings,
    key: OutputKey,
    var: impl Fn(&str) -> Option<String>,
) -> Output {
    let now = file.under(&var);
    let (from, variable) = match file.source(key.word(), &var) {
        Source::Default => (OutputFrom::Default, None),
        Source::File => (OutputFrom::Settings, None),
        Source::Variable(name) => (OutputFrom::Variable, Some(name)),
    };
    Output {
        setting: key,
        value: now.get(key.word()).unwrap_or_default(),
        from,
        variable,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The command's settings are `link-format`'s, each by its key: the
    /// declaration and the look name the same five, in the same order.
    #[test]
    fn the_declared_keys_are_the_looks() {
        let declared: Vec<&str> = OutputKey::all().map(Words::word).collect();
        assert_eq!(declared, look::KEYS);
    }

    /// A setting shows its value as it applies now: a variable's over the
    /// file's, and the file's over the default, naming where it's from.
    #[test]
    fn a_setting_shows_its_value_and_where_it_comes_from() {
        let file = look::Settings::default().set("width", "100").unwrap();
        let none = |_: &str| None;
        let width = shown_under(&file, OutputKey::Width, none);
        assert_eq!(
            (width.value.as_str(), width.from),
            ("100", OutputFrom::Settings)
        );
        let links = shown_under(&file, OutputKey::Links, none);
        assert_eq!(
            (links.value.as_str(), links.from),
            ("auto", OutputFrom::Default)
        );
        let off = |n: &str| (n == "LNK_OUTPUT_WIDTH").then(|| "off".to_string());
        let width = shown_under(&file, OutputKey::Width, off);
        assert_eq!(width.value, "off");
        assert_eq!(width.from, OutputFrom::Variable);
        assert_eq!(width.variable.as_deref(), Some("LNK_OUTPUT_WIDTH"));
    }
}
