//! `lnk-archive`: the archive module's commands. `lnk` runs it for `lnk
//! archive ...`.

use link_archive::{Roots, Selection, names::Ask};
use link_archive_module::cli::{
    self, ArchiveExportArgs as Export, ArchiveImportArgs as Import, Command,
};
use link_archive_module::owners::Installed;
use link_format::{
    Done, Exit, Out, Path as Where, Prose, Question, Report, Sentence, Size, Table, cmd, phrase,
    sentence,
};

fn main() -> std::process::ExitCode {
    link_secretive::process::guard();
    link_core::describe_component!();
    link_settings::output::run(try_main)
}

/// A failure, headed by what didn't happen, with its cause's words.
fn failed(headline: Sentence, err: anyhow::Error) -> Report {
    Report::error(headline).why(Prose::from(Sentence::adopt(&format!("{err:#}"))))
}

fn try_main(out: &mut Out) -> Result<Done, Report> {
    let command = cli::parse();
    let roots =
        Roots::here().map_err(|e| failed(sentence!("Link's folders can't be found."), e))?;
    let owners = Installed::here();
    match command {
        Command::ArchiveExport(export) => export_things(out, &roots, &owners, export),
        Command::ArchiveImport(import) => import_archive(out, &roots, &owners, import),
    }
}

fn today() -> String {
    link_format::time::date(std::time::SystemTime::now())
}

fn export_things(
    out: &mut Out,
    roots: &Roots,
    owners: &Installed,
    export: Export,
) -> Result<Done, Report> {
    if let Some(folder) = &export.from {
        return export_folder(roots, folder, export.to.as_deref());
    }
    let things: Vec<Selection> = match &export.select {
        Some(names) => {
            let picks = link_archive::parse_picks(names)
                .map_err(|e| failed(sentence!("Nothing was exported."), e))?;
            if let Some(pick) = picks.iter().find(|p| p.to.is_some()) {
                return Err(Report::error(sentence!(
                    "An export keeps each thing's name: {} names another.",
                    pick.thing.to_string()
                ))
                .exit(Exit::Usage)
                .next(
                    cmd!("lnk archive import <path> --select <kind.name>=<kind.new-name>"),
                    phrase!("rename it as it's imported"),
                ));
            }
            picks.into_iter().map(|p| p.thing).collect()
        }
        None => link_archive::everything(roots, owners)
            .map_err(|e| failed(sentence!("Nothing was exported."), e))?,
    };
    if things.is_empty() {
        return Err(Report::error(sentence!("Nothing here exports.")).next(
            cmd!("lnk archive export --help"),
            phrase!("see what exports"),
        ));
    }
    let to = export
        .to
        .clone()
        .unwrap_or_else(|| link_archive::default_name(roots, &things, &today()));
    let description = things
        .iter()
        .map(Selection::to_string)
        .collect::<Vec<_>>()
        .join(", ");
    let exported = link_archive::export_without(
        roots,
        &things,
        owners,
        &to,
        &description,
        &export.without.iter().map(Into::into).collect::<Vec<_>>(),
    )
    .map_err(|e| failed(sentence!("Nothing was exported."), e))?;
    let mut table = Table::new(["Thing", "Size"], sentence!("It holds nothing."));
    for (thing, bytes) in &exported.things {
        table.row([
            link_format::Value::from(thing.to_string()),
            Size(*bytes).into(),
        ]);
    }
    out.block(table);
    let shown = link_archive::limits().listed_files;
    let mut held = Table::new(["In the archive"], sentence!("It holds no files."));
    for file in exported.files.iter().take(shown) {
        held.row([link_format::Value::from(file.clone())]);
    }
    out.block(held);
    if let Some(more) = exported.files.len().checked_sub(shown).filter(|n| *n > 0) {
        out.block(link_format::Note(sentence!(
            "And {} more files: {} names every one.",
            more.to_string(),
            cmd!("tar -tzf {}", Where::new(&exported.path))
        )));
    }
    if !exported.left_out.is_empty() {
        let mut left = Table::new(["Thing", "Left out"], sentence!("Nothing was left out."));
        for (thing, path) in &exported.left_out {
            left.row([
                link_format::Value::from(thing.to_string()),
                path.clone().into(),
            ]);
        }
        out.block(left);
    }
    for note in &exported.notes {
        out.block(link_format::Note(Sentence::adopt(note)));
    }
    let mut done = Done::success(match exported.missing || !exported.left_out.is_empty() {
        true => sentence!("Exported to {}.", Where::new(&exported.path)),
        false => sentence!(
            "Exported to {}. It holds everything of each: its files, and an agent's chats and memory.",
            Where::new(&exported.path)
        ),
    });
    done.next.push(
        cmd!("lnk archive import {}", Where::new(&exported.path)),
        phrase!("import it on another machine"),
    );
    if exported.left_out.is_empty() {
        done.next.push(
            cmd!(
                "lnk archive export --select {} --without <path> --to <file>",
                description.replace(", ", ",")
            ),
            phrase!("leave a private file out of a new one, changing nothing here"),
        );
    }
    Ok(done)
}

/// `--from`: an archive kept as a folder, written as one archive by the
/// same writer, to `to` or `~/Link/Archive/<folder's name>.tar.gz`.
fn export_folder(
    roots: &Roots,
    folder: &std::path::Path,
    to: Option<&std::path::Path>,
) -> Result<Done, Report> {
    let to = match to {
        Some(to) => to.to_path_buf(),
        None => {
            let name = std::path::absolute(folder)
                .ok()
                .and_then(|f| f.file_name().and_then(|n| n.to_str()).map(str::to_string))
                .ok_or_else(|| {
                    Report::error(sentence!(
                        "{} has no name to give its archive.",
                        Where::new(folder)
                    ))
                    .exit(Exit::Usage)
                    .next(
                        cmd!("lnk archive export --from <folder> --to <file>"),
                        phrase!("name the archive"),
                    )
                })?;
            roots.archive().join(format!("{name}.tar.gz"))
        }
    };
    link_archive::pack(folder, &to).map_err(|e| failed(sentence!("Nothing was exported."), e))?;
    let mut done = Done::success(sentence!(
        "Exported {} to {}.",
        Where::new(folder),
        Where::new(&to)
    ));
    done.next.push(
        cmd!("lnk archive import {}", Where::new(&to)),
        phrase!("import it"),
    );
    Ok(done)
}

/// Import's questions, in this terminal.
struct Terminal<'a>(&'a mut Out);

impl Ask for Terminal<'_> {
    fn confirm(&mut self, question: &str) -> anyhow::Result<bool> {
        self.0
            .ask(Question::confirm(Sentence::adopt(question), false))
            .map_err(|_| anyhow::anyhow!("no answer was given, so nothing was imported"))
    }

    fn line(&mut self, prompt: &str) -> anyhow::Result<String> {
        self.0
            .ask(Question::text(Sentence::adopt(
                prompt.trim_end_matches(' '),
            )))
            .map_err(|_| anyhow::anyhow!("no answer was given, so nothing was imported"))
    }

    fn say(&mut self, text: &str) {
        self.0.block(link_format::Note(Sentence::adopt(text)));
    }
}

fn import_archive(
    out: &mut Out,
    roots: &Roots,
    owners: &Installed,
    import: Import,
) -> Result<Done, Report> {
    let picks = import
        .select
        .as_deref()
        .map(link_archive::parse_picks)
        .transpose()
        .map_err(|e| failed(sentence!("Nothing was imported."), e))?;
    let can_ask = out.can_ask();
    let imported = {
        let mut terminal = Terminal(out);
        let ask: Option<&mut dyn Ask> = match can_ask {
            true => Some(&mut terminal),
            false => None,
        };
        link_archive::import(&import.path, roots, picks.as_deref(), owners, ask)
    }
    .map_err(|e| failed(sentence!("Nothing was imported."), e))?;
    Ok(link_archive_module::imported::show(out, &imported))
}
