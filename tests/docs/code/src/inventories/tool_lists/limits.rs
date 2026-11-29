//! Each tool's fixed values, the keys of the `limits.toml` files its crates
//! keep beside their code, listed on its section page under its limits
//! subject with each key's comment as written.
//!
//! A file says what a key means in a comment, in one of three ways: the
//! lines right above the key, the end of the key's own line, or the lines
//! above several keys written one after another, which share it. A comment
//! with a blank line after it names the group of keys below it, and so does
//! one right above keys whose comments end their lines, until the next
//! blank line. The file's opening comment, a blank line before its first
//! key, introduces the file and is left out.

use std::path::{Path, PathBuf};

use link_docs_check::Tree;

use super::super::relative;

/// The file a tool's crate keeps its fixed values in, under its `src/`.
const FILE: &str = "limits.toml";

/// One meaning of a limits file: the keys it covers, each with its value as
/// TOML writes it, and its comment.
#[derive(Debug, PartialEq)]
pub struct Entry {
    pub keys: Vec<(String, String)>,
    pub comment: String,
}

/// Keys that belong together: those under a heading comment, or none.
#[derive(Debug, PartialEq)]
pub struct Group {
    pub name: Option<String>,
    pub entries: Vec<Entry>,
}

/// The groups of the limits file `text`, in its order. A key with no
/// comment of its own, and none it shares, is an error naming it.
pub fn parse(text: &str) -> Result<Vec<Group>, String> {
    let values: toml::Table = toml::from_str(text).map_err(|e| e.to_string())?;
    let mut groups = vec![Group {
        name: None,
        entries: Vec::new(),
    }];
    // The comment lines read since the last key or blank line.
    let mut pending: Vec<String> = Vec::new();
    // Whether the next key with no comment shares the last entry's.
    let mut shared = false;
    // Whether the current group ends at the next blank line.
    let mut until_blank = false;
    let mut table = String::new();
    // Whether the file's opening, its first comment or key, is behind.
    let mut opened = false;
    for line in text.lines().map(str::trim) {
        if line.is_empty() {
            shared = false;
            if until_blank {
                until_blank = false;
                start(&mut groups, None);
            }
            if pending.is_empty() {
                continue;
            }
            let heading = std::mem::take(&mut pending).join(" ");
            // The file's opening comment introduces the file alone.
            if opened {
                start(&mut groups, Some(heading));
            }
            opened = true;
        } else if let Some(comment) = line.strip_prefix('#') {
            shared = false;
            pending.push(comment.trim().to_owned());
        } else if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            // A table's keys are named by its path; a comment above it is
            // its first key's.
            shared = false;
            table = format!("{}.", name.trim());
        } else if let Some((key, rest)) = line.split_once('=') {
            let key = key.trim();
            if !key
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
            {
                return Err(format!("`{key}`: only a bare key is read"));
            }
            opened = true;
            let path = format!("{table}{key}");
            let value = value(&values, &path)?;
            if let Some(after) = trailing(rest) {
                if !pending.is_empty() {
                    start(&mut groups, Some(std::mem::take(&mut pending).join(" ")));
                    until_blank = true;
                }
                push(&mut groups, path, value, after.to_owned());
                shared = false;
            } else if !pending.is_empty() {
                push(
                    &mut groups,
                    path,
                    value,
                    std::mem::take(&mut pending).join(" "),
                );
                shared = true;
            } else if shared {
                let last = groups.last_mut().and_then(|g| g.entries.last_mut());
                last.expect("a shared entry").keys.push((path, value));
            } else {
                return Err(format!("`{path}` has no comment saying what it is"));
            }
        }
        // Any other line continues a value written over several lines.
    }
    groups.retain(|g| !g.entries.is_empty());
    Ok(groups)
}

/// Starts a group named `name`, or none.
fn start(groups: &mut Vec<Group>, name: Option<String>) {
    groups.push(Group {
        name,
        entries: Vec::new(),
    });
}

/// Adds the entry of `key`, its `value` and its `comment` to the last group.
fn push(groups: &mut [Group], key: String, value: String, comment: String) {
    let group = groups.last_mut().expect("a group");
    group.entries.push(Entry {
        keys: vec![(key, value)],
        comment,
    });
}

/// The value at the dotted `path` of `values`, as TOML writes it.
fn value(values: &toml::Table, path: &str) -> Result<String, String> {
    let mut parts = path.split('.');
    let first = parts.next().unwrap_or_default();
    let mut found = values.get(first);
    for part in parts {
        found = found.and_then(|v| v.get(part));
    }
    found
        .map(ToString::to_string)
        .ok_or_else(|| format!("`{path}` holds no value"))
}

/// The comment ending a key's line, past its value `rest`: a `#` outside
/// any string.
fn trailing(rest: &str) -> Option<&str> {
    let mut quote: Option<char> = None;
    let mut escaped = false;
    for (at, c) in rest.char_indices() {
        match quote {
            Some('"') if escaped => escaped = false,
            Some('"') if c == '\\' => escaped = true,
            Some(q) if c == q => quote = None,
            Some(_) => {}
            None if c == '"' || c == '\'' => quote = Some(c),
            None if c == '#' => return Some(rest[at + 1..].trim()),
            None => {}
        }
    }
    None
}

/// One limits file: what it's of, where it is, and its groups.
struct File {
    /// The name of a module the tool runs, which keeps it: none for the
    /// tool's own.
    module: Option<String>,
    path: PathBuf,
    groups: Vec<Group>,
}

/// The block of the tool whose module is at `directory` and whose section
/// page, titled `title`, is at `page`: each limits file of its crates, the
/// tool's own first, then each module it holds under its name.
pub fn block(tree: &Tree, directory: &Path, page: &Path, title: &str) -> Result<String, String> {
    let files = files(tree, directory)?;
    if files.is_empty() {
        return Ok(format!(
            "{title} has no fixed limits of its own in a `{FILE}` file."
        ));
    }
    let folder = page.parent().unwrap_or(Path::new(""));
    let mut parts = Vec::new();
    for file in &files {
        let shown = file.path.strip_prefix(directory).unwrap_or(&file.path);
        let link = format!("[`{}`]({})", shown.display(), relative(folder, &file.path));
        let mut part = String::new();
        let owner = match &file.module {
            Some(module) => {
                part += &format!("### {module}\n\n");
                module.as_str()
            }
            None => title,
        };
        part += &list(
            &format!("{link} holds {owner}'s fixed values."),
            &file.groups,
        );
        parts.push(part);
    }
    Ok(parts.join("\n\n"))
}

/// The groups as a list: an entry of no group is an item, and a group's
/// name an item holding its entries. Fewer than three items are
/// sentences that end the paragraph `lead`, since a list is three or more
/// and a paragraph needs a heading between it and the next.
fn list(lead: &str, groups: &[Group]) -> String {
    let items: usize = groups
        .iter()
        .map(|g| match g.name {
            Some(_) => 1,
            None => g.entries.len(),
        })
        .sum();
    let said = |entry: &Entry| {
        let keys: Vec<String> = entry
            .keys
            .iter()
            .map(|(key, value)| format!("`{key} = {value}`"))
            .collect();
        format!("{}: {}", super::listed(&keys, "and"), entry.comment)
    };
    if items < 3 {
        let mut sentences = vec![lead.to_owned()];
        for group in groups {
            sentences.extend(group.name.clone());
            sentences.extend(group.entries.iter().map(said));
        }
        let ended: Vec<String> = sentences
            .into_iter()
            .map(|s| match s.ends_with('.') {
                true => s,
                false => format!("{s}."),
            })
            .collect();
        return ended.join(" ");
    }
    let mut lines = Vec::new();
    for group in groups {
        let indent = match &group.name {
            Some(name) => {
                lines.push(format!("- {name}"));
                "  "
            }
            None => "",
        };
        for entry in &group.entries {
            lines.push(format!("{indent}- {}", said(entry)));
        }
    }
    format!("{lead}\n\n{}", lines.join("\n"))
}

/// Each limits file of the crates under the tool's `directory`, parsed: the
/// tool's own, those of its packages among them, by path, then each held
/// module's, by its name.
fn files(tree: &Tree, directory: &Path) -> Result<Vec<File>, String> {
    let mut files = Vec::new();
    for crate_folder in tree
        .files
        .keys()
        .filter(|path| path.file_name().is_some_and(|n| n == "Cargo.toml"))
        .filter_map(|path| path.parent())
        .filter(|folder| folder.starts_with(directory))
    {
        let path = crate_folder.join("src").join(FILE);
        // A crate's `src/` isn't in the tree: its file is read from the disk.
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        let groups = parse(&text).map_err(|e| format!("{}: {e}", tree.shown(&path)))?;
        files.push(File {
            module: holder(tree, crate_folder, directory)?,
            path,
            groups,
        });
    }
    files.sort_by(|a, b| (&a.module, &a.path).cmp(&(&b.module, &b.path)));
    Ok(files)
}

/// The name of the module under the tool's `directory` that holds the
/// crate at `folder`, the nearest `module.toml` that isn't a package's, in
/// title case (`document-converter` is Document Converter): none where
/// it's the tool's own.
fn holder(tree: &Tree, folder: &Path, directory: &Path) -> Result<Option<String>, String> {
    for owner in folder.ancestors().take_while(|a| *a != directory) {
        let declaration = owner.join("module.toml");
        let Some(text) = tree.text(&declaration) else {
            continue;
        };
        let table: toml::Table =
            toml::from_str(text).map_err(|e| format!("{}: {e}", tree.shown(&declaration)))?;
        let module = table.get("module");
        let field = |name: &str| module.and_then(|m| m.get(name)).and_then(|v| v.as_str());
        if field("kind") == Some("package") {
            continue;
        }
        let id = field("id").ok_or_else(|| format!("{}: no id", tree.shown(&declaration)))?;
        return Ok(Some(titled(id)));
    }
    Ok(None)
}

/// A module's id in title case, each word capitalized.
fn titled(id: &str) -> String {
    id.split('-')
        .map(|word| {
            let mut chars = word.chars();
            chars
                .next()
                .map(|c| c.to_uppercase().chain(chars).collect::<String>())
                .unwrap_or_default()
        })
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::{Entry, Group, parse};

    fn entry(keys: &[(&str, &str)], comment: &str) -> Entry {
        Entry {
            keys: keys
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect(),
            comment: comment.into(),
        }
    }

    #[test]
    fn a_comment_above_a_key_says_what_it_is_and_the_opening_is_left_out() {
        let text = "# The file's limits, read once.\n\n# The most jobs\n# kept.\njobs = 10\n";
        assert_eq!(
            parse(text).unwrap(),
            [Group {
                name: None,
                entries: vec![entry(&[("jobs", "10")], "The most jobs kept.")],
            }]
        );
    }

    #[test]
    fn a_comment_ending_a_line_is_its_keys_under_its_group_heading() {
        let text = "# Opening.\n\n# An answer.\nlisted = 200 # places listed\n\
                    line = 80   # characters of a line\n\n# On its own.\nalone = 1\n";
        assert_eq!(
            parse(text).unwrap(),
            [
                Group {
                    name: Some("An answer.".into()),
                    entries: vec![
                        entry(&[("listed", "200")], "places listed"),
                        entry(&[("line", "80")], "characters of a line"),
                    ],
                },
                Group {
                    name: None,
                    entries: vec![entry(&[("alone", "1")], "On its own.")],
                },
            ]
        );
    }

    #[test]
    fn one_comment_over_several_keys_lists_them_together() {
        let text = "# How long a start takes, and how often it's asked.\n\
                    start-ms = 10000\nstart-poll-ms = 50\n# Steps.\nsteps = 3\n";
        assert_eq!(
            parse(text).unwrap(),
            [Group {
                name: None,
                entries: vec![
                    entry(
                        &[("start-ms", "10000"), ("start-poll-ms", "50")],
                        "How long a start takes, and how often it's asked."
                    ),
                    entry(&[("steps", "3")], "Steps."),
                ],
            }]
        );
    }

    #[test]
    fn a_heading_followed_by_a_blank_line_names_the_keys_below_it() {
        let text = "# Opening.\n\n# A firing.\n\n# Tries.\nretries = 5\n\n# Wait.\nwait = 60\n\n\
                    # A job.\n\n# Most.\nmost = 9\n";
        let groups = parse(text).unwrap();
        let names: Vec<_> = groups.iter().map(|g| g.name.as_deref()).collect();
        assert_eq!(names, [Some("A firing."), Some("A job.")]);
        assert_eq!(groups[0].entries.len(), 2);
    }

    #[test]
    fn values_that_arent_numbers_are_written_as_toml_writes_them() {
        let text = "# Folders.\nfolders = [\"/usr\", \"/bin\"]\n\n# Marks # not a comment.\n\
                    mark = \"#\" # the mark\n\n# A share.\nshare = 0.5\n\
                    # Addresses.\n[addresses]\nbrave = \"https://b.example\"\ntavily = 't'\n";
        let groups = parse(text).unwrap();
        let entries = &groups[0].entries;
        assert_eq!(
            entries[0],
            entry(&[("folders", "[\"/usr\", \"/bin\"]")], "Folders.")
        );
        assert_eq!(groups[1].name.as_deref(), Some("Marks # not a comment."));
        assert_eq!(
            groups[1].entries[0],
            entry(&[("mark", "\"#\"")], "the mark")
        );
        assert_eq!(groups[2].entries[0], entry(&[("share", "0.5")], "A share."));
        assert_eq!(
            groups[2].entries[1],
            entry(
                &[
                    ("addresses.brave", "\"https://b.example\""),
                    ("addresses.tavily", "\"t\"")
                ],
                "Addresses."
            )
        );
    }

    #[test]
    fn a_key_with_no_comment_is_refused_by_name() {
        let error = parse("# Opening.\n\nbare = 1\n").unwrap_err();
        assert!(error.contains("`bare`"), "{error}");
    }

    #[test]
    fn fewer_than_three_items_end_the_paragraph_and_more_are_a_list() {
        let one = |key: &str| Group {
            name: None,
            entries: vec![entry(&[(key, "1")], "one")],
        };
        assert_eq!(
            super::list("Lead.", &[one("a"), one("b")]),
            "Lead. `a = 1`: one. `b = 1`: one."
        );
        assert_eq!(
            super::list("Lead.", &[one("a"), one("b"), one("c")]),
            "Lead.\n\n- `a = 1`: one\n- `b = 1`: one\n- `c = 1`: one"
        );
    }

    #[test]
    fn a_module_id_reads_in_title_case() {
        assert_eq!(super::titled("document-converter"), "Document Converter");
    }
}
