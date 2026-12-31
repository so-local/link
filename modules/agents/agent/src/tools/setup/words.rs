//! What a person reads before a tool's sandbox access is saved: what their
//! agent may do that it couldn't before, in words, then the lines of its
//! sandbox file that change.
use super::*;
use link_format::Verbatim;
use link_interactions::render::escaped;

/// What saving `next` for `agent` in place of `previous` lets it do, which
/// is `needed`. `present` says which programs this machine has.
pub(super) fn change(
    agent: &Settings,
    needed: &Spec,
    [previous, next]: [&str; 2],
    present: impl Fn(&str) -> bool,
) -> Verbatim {
    let may = may(needed, &agent.files(), present);
    let file = sandbox_file::path(&agent.name);
    said(&agent.name, &may, [previous, next], &file)
}

/// The words of [`change`], of what `agent` `may` do and what of `file`
/// changes.
fn said(
    agent: &str,
    may: &[String],
    [previous, next]: [&str; 2],
    file: &std::path::Path,
) -> Verbatim {
    let mut lines = vec![format!("This lets {agent} do what it couldn't before:")];
    lines.push(String::new());
    lines.extend(may.iter().flat_map(|one| wrapped("- ", one)));
    lines.push(String::new());
    lines.push("Its sandbox file changes by these lines (+ added, - taken out):".into());
    lines.push(String::new());
    lines.extend(
        changed(previous, next)
            .iter()
            .map(|line| format!("  {line}")),
    );
    lines.push(String::new());
    lines.push(format!("The file: {}", short(file)));
    lines.extend(wrapped(
        "",
        "It stays so until you change it. What is running now keeps the access it started with.",
    ));
    // Nothing in it may hide or pass for another line.
    lines
        .iter()
        .fold(Verbatim::new(), |block, line| block.line(escaped(line)))
}

/// Each thing `needed` opens, in words.
fn may(needed: &Spec, files: &std::path::Path, present: impl Fn(&str) -> bool) -> Vec<String> {
    let mut may = Vec::new();
    if let Some(commands) = &needed.commands {
        let toolchains = commands.toolchains.as_deref().unwrap_or_default();
        may.extend(toolchains.iter().map(|one| runs(*one, &present)));
        if let Some(last) = may.last_mut() {
            last.push_str(" See them all with lnk sandbox permission list.");
        }
        if let Some(allow) = &commands.allow {
            may.push(format!("Run {}.", allow.join(", ")));
        }
    }
    if let Some(write) = needed.files.as_ref().and_then(|files| files.write.as_ref()) {
        may.push(format!(
            "Change files in {}. Its work folder is {}.",
            and_list(write),
            short(&files.join("work"))
        ));
    }
    if let Some(read) = needed.files.as_ref().and_then(|files| files.read.as_ref()) {
        may.push(format!("Read the files in {}.", and_list(read)));
    }
    if needed.host_network() {
        may.push(
            "Use this machine's network as it is, with no proxy. It can reach any host, and \
             nothing is filtered or logged."
                .into(),
        );
    }
    may
}

/// What `toolchain` lets an agent run: what it is, with the first of its
/// programs this machine has and how many more there are.
fn runs(toolchain: Toolchain, present: impl Fn(&str) -> bool) -> String {
    let programs: Vec<&str> = link_sandbox_contract::toolchains::named(toolchain)
        .programs
        .iter()
        .map(String::as_str)
        .filter(|program| present(program))
        .collect();
    let (first, more) = programs.split_at(programs.len().min(NAMED));
    let here = match (first, more.len()) {
        ([], _) => "This machine has none of its programs yet.".to_string(),
        (_, 0) => format!("On this machine: {}.", first.join(", ")),
        (_, more) => format!("On this machine: {}, and {more} more.", first.join(", ")),
    };
    match toolchain.meaning() {
        Some(meaning) => format!("Use the {} toolchain. {meaning}. {here}", toolchain.word()),
        None => format!("Use the {} toolchain. {here}", toolchain.word()),
    }
}

/// How many of a toolchain's programs are named here:
/// `lnk sandbox permission list` names them all.
const NAMED: usize = 6;

/// `path` as Link's own words show one: under the home folder, from `~`.
fn short(path: &std::path::Path) -> String {
    link_format::render::value(&Path::new(path).into(), &link_format::render::Ctx::plain())
}

/// `words` with `and` before the last.
fn and_list(words: &[String]) -> String {
    match words {
        [] => String::new(),
        [one] => one.clone(),
        [one, two] => format!("{one} and {two}"),
        [first @ .., last] => format!("{}, and {last}", first.join(", ")),
    }
}

/// `text` after `mark`, in lines a terminal of [`WIDE`] columns shows
/// whole, those after the first set in under its words.
fn wrapped(mark: &str, text: &str) -> Vec<String> {
    let inner = " ".repeat(mark.len());
    let mut lines = Vec::new();
    let mut line = mark.to_string();
    let mut empty = true;
    for word in text.split_whitespace() {
        if !empty && line.chars().count() + 1 + word.chars().count() > WIDE {
            lines.push(std::mem::replace(&mut line, inner.clone()));
            empty = true;
        }
        if !empty {
            line.push(' ');
        }
        line.push_str(word);
        empty = false;
    }
    lines.push(line);
    lines
}

/// The columns a line fills at most, set in on a terminal of 80.
const WIDE: usize = 76;

/// The lines `next` has that `previous` doesn't (`+`), and the other way
/// about (`-`), each run of them under the table it's in.
fn changed(previous: &str, next: &str) -> Vec<String> {
    let (old, new): (Vec<&str>, Vec<&str>) = (previous.lines().collect(), next.lines().collect());
    // The longest run of lines both keep from each place on.
    let mut kept = vec![vec![0usize; new.len() + 1]; old.len() + 1];
    for i in (0..old.len()).rev() {
        for j in (0..new.len()).rev() {
            kept[i][j] = match old[i] == new[j] {
                true => kept[i + 1][j + 1] + 1,
                false => kept[i + 1][j].max(kept[i][j + 1]),
            };
        }
    }
    let mut out = Vec::new();
    let (mut i, mut j) = (0, 0);
    // The table the lines are in, until it's said.
    let mut table = None;
    while i < old.len() || j < new.len() {
        if i < old.len() && j < new.len() && old[i] == new[j] {
            if new[j].starts_with('[') {
                table = Some(new[j]);
            }
            (i, j) = (i + 1, j + 1);
            continue;
        }
        let (mark, line) = match j >= new.len() || i < old.len() && kept[i + 1][j] >= kept[i][j + 1]
        {
            true => {
                i += 1;
                ('-', old[i - 1])
            }
            false => {
                j += 1;
                ('+', new[j - 1])
            }
        };
        if line.trim().is_empty() {
            continue;
        }
        if line.starts_with('[') {
            table = None;
        }
        out.extend(table.take().map(|table| format!("  {table}")));
        out.push(format!("{mark} {line}"));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(spec: &str) -> String {
        Sandbox::parse(spec).unwrap().text("main").unwrap()
    }

    fn plain(needed: &Spec, previous: &str, next: &str) -> String {
        let has = |program: &str| ["sh", "date", "git", "cargo", "rustc"].contains(&program);
        let may = may(needed, std::path::Path::new("/home/ada/files"), has);
        let block = said(
            "main",
            &may,
            [previous, next],
            std::path::Path::new("/safe/sandbox.toml"),
        );
        link_format::render::block(&block.into(), &link_format::render::Ctx::plain())
    }

    /// The run tool's first grant reads as what the agent may do, then the
    /// file's own lines, each on its own, with no code to reply with.
    #[test]
    fn a_grant_reads_as_what_it_allows_then_its_lines() {
        let needed = Sandbox::parse(
            "schema = 1\n[commands]\ntoolchains = [\"shell\"]\n[files]\nwrite = [\"work\", \"instructions\", \"skills\"]\n",
        )
        .unwrap()
        .spec;
        let next = text(
            "schema = 1\n[commands]\ntoolchains = [\"shell\"]\n[files]\nwrite = [\"work\", \"instructions\", \"skills\"]\n",
        );
        let said = plain(&needed, &text("schema = 1\n"), &next);
        for line in [
            "This lets main do what it couldn't before:",
            "- Use the shell toolchain. A shell and the everyday programs a script runs.",
            "+ [commands]",
            "+ toolchains = [\"shell\"]",
        ] {
            assert!(said.lines().any(|l| l.trim() == line), "{line}:\n{said}");
        }
        let flat = said.split_whitespace().collect::<Vec<_>>().join(" ");
        assert!(flat.contains("On this machine: sh, date."), "{said}");
        assert!(
            flat.contains("Change files in work, instructions, and skills. Its work folder is /home/ada/files/work."),
            "{said}"
        );
        assert!(!said.contains("Reply") && !said.contains("()"), "{said}");
        assert!(
            said.lines().all(|line| line.chars().count() <= 80),
            "{said}"
        );
    }

    /// What it may read is said in words, not only in the file's lines.
    #[test]
    fn what_it_may_read_is_said_in_words() {
        let spec = "schema = 1\n[files]\nread = [\"~/Pictures\", \"/srv/data\"]\n";
        let needed = Sandbox::parse(spec).unwrap().spec;
        let said = plain(&needed, "", "");
        let line = "- Read the files in ~/Pictures and /srv/data.";
        assert!(said.lines().any(|l| l.trim() == line), "{said}");
    }

    /// This machine's own network is said in words, and a proxied one, which
    /// opens nothing by itself, isn't.
    #[test]
    fn the_machines_own_network_is_said_in_words() {
        let said = |mode: &str| {
            let spec = format!("schema = 1\n[network]\nmode = \"{mode}\"\n");
            let needed = Sandbox::parse(&spec).unwrap().spec;
            let said = plain(&needed, "", "");
            said.split_whitespace().collect::<Vec<_>>().join(" ")
        };
        let words = "- Use this machine's network as it is, with no proxy. It can reach any \
                     host, and nothing is filtered or logged.";
        assert!(said("host").contains(words), "{}", said("host"));
        assert!(!said("proxy").contains("network as it is"));
    }

    /// A toolchain this machine has no program of says so, never `go ()`,
    /// and several fit one screen, each saying what it is.
    #[test]
    fn toolchains_with_no_programs_here_say_so() {
        let needed = Sandbox::link().commands().unwrap();
        let needed = Spec {
            commands: Some(Commands {
                toolchains: Some(needed.toolchains),
                ..Default::default()
            }),
            ..Default::default()
        };
        let said = plain(&needed, "", "");
        let flat = said.split_whitespace().collect::<Vec<_>>().join(" ");
        assert!(
            flat.contains(
                "in .go-build/, and what's compiled in the folders the sandbox writes. \
                 This machine has none of its programs yet."
            ),
            "{said}"
        );
        assert!(!said.contains("()"), "{said}");
    }

    /// Lines both files have are left out, but for the table a changed one
    /// is in, and a line replaced shows as it was and as it is.
    #[test]
    fn only_what_changes_is_shown() {
        let before = "# What main may do\n\nschema = 1\n\n[commands]\nallow = [\"rg\"]\n\n[files]\nwrite = [\"work\"]\n";
        let after = before.replace("[\"rg\"]", "[\"rg\", \"clangd\"]");
        assert_eq!(
            changed(before, &after),
            [
                "  [commands]",
                "- allow = [\"rg\"]",
                "+ allow = [\"rg\", \"clangd\"]"
            ]
        );
        assert!(changed(before, before).is_empty());
    }
}
