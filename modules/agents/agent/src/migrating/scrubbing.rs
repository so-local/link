//! A copy of an install keeping none of the secrets Link took: every
//! file under the agent's harness home, whatever its name or format, the
//! harness's service file, a log and a backup among them. Each database
//! loses the value from every text cell and is rebuilt
//! ([`crate::databases::forget`]); each other text file loses the lines
//! assigning it (`NAME=value`) and the value from every other line; then
//! no file may hold it ([`left_in_copy`]), or the migration stops naming
//! the file.

use std::io::Read;

use link_format::WithinExt;

use super::*;

/// The secrets Link took of `journal`'s migration from home folder
/// `home`, each by its name, with every value the install holds by it (two
/// keys of one provider among them): each a step made Link's (the agent's model
/// key, a sealed secret, a bot's token), and each its harness's own store
/// keeps ([`secrets_of`]'s `stored`), and one left as another value is kept
/// by its name. Any other `.env` variable left in the original is only taken out of the copy's `.env`: Link doesn't know it's
/// a secret.
pub(super) fn taken(
    journal: &Journal,
    home: &Path,
) -> anyhow::Result<Vec<(String, link_secretive::Secret)>> {
    let (env, stored) = secrets_of(journal, home)?;
    let mut taken: Vec<(String, link_secretive::Secret)> = Vec::new();
    for entry in &journal.entries {
        let (name, dotenv) = match &entry.step {
            Step::Model { name }
            | Step::Sealed { name, .. }
            | Step::Secret { name, kept: true }
            | Step::Connection { name } => (name, env.as_slice()),
            Step::Secret { name, .. } => (name, [].as_slice()),
            _ => continue,
        };
        // What the harness's own store keeps is a secret by whatever name
        // the `.env` has the same value.
        let held_here = |value| env.iter().any(|(n, v)| n == name && v == value);
        let from = dotenv
            .iter()
            .filter(|(n, _)| n == name)
            .chain((stored.iter()).filter(|(n, value)| n == name || held_here(value)));
        for (_, value) in from {
            if !value.expose().is_empty() && !taken.iter().any(|(_, v)| v == value) {
                let value = link_secretive::Secret::new(value.expose_owned());
                taken.push((name.clone(), value));
            }
        }
    }
    Ok(taken)
}

/// Secret `name` taken out of every secrets file of the agent's copy: its
/// harness reads it from Link, never from a file of its home. One Link
/// took ([`taken`]) then leaves every other file of the copy
/// too, whatever its name or format ([`scrub`]).
pub(super) fn take_out(journal: &Journal, home: &Path, name: &str) -> anyhow::Result<()> {
    let adapter = crate::adapter::Adapter::find(&journal.harness)?;
    let forget = adapter.contract()?.forget;
    let harness_home = Settings::load_without_keys(&journal.agent)?.box_of(&journal.harness);
    for file in secrets_files(journal, home, &adapter, &harness_home) {
        // A copy of the person's install, before an agent runs in it.
        let kept = link_harness_contract::harness::home_files::Kept::theirs(&file);
        link_harness_contract::harness::merge_env_file(&kept, &[(name, None)])
            .within(format!("taking {name} out of {}", file.display()))?;
    }
    let taken = taken(journal, home)?;
    let values = || taken.iter().filter(|(n, _)| n == name).map(|(_, v)| v);
    // And out of the files of the harness's own it may keep it in too.
    if forget {
        let held: Vec<&str> = values().map(|v| v.expose().as_str()).collect();
        adapter
            .forget(&harness_home, &held)
            .within(format!("taking {name} out of {}", harness_home.display()))?;
    }
    for value in values() {
        scrub(&harness_home, value)
            .within(format!("taking {name} out of {}", harness_home.display()))?;
    }
    Ok(())
}

/// Secret `value` taken out of every file under `root`, a copy, as the
/// module says: each database holding it first, then each text file.
pub(super) fn scrub(root: &Path, value: &link_secretive::Secret) -> anyhow::Result<()> {
    let value = value.expose().as_str();
    if value.is_empty() {
        return Ok(());
    }
    for file in files(root)? {
        // A word's cells may be the person's own text.
        if key_like(value) && is_main_database(&file) && database_holds(&file, value)? {
            crate::databases::forget(&file, &[value])
                .within(format!("taking a secret out of {}", file.display()))?;
        }
    }
    link_settings::folders::rewrite_texts(root, &|text| without(text, value))?;
    // A word is left in the person's own text, and where it's seen is said.
    if !key_like(value) {
        for file in files(root)? {
            if holds(&file, value.as_bytes())? {
                link_format::aside(link_format::Note(link_format::sentence!(
                    "{} still holds one of your secrets, which reads as plain text, so it's left as written.",
                    link_format::Path::new(&file)
                )));
            }
        }
    }
    Ok(())
}

/// Each file under the copy of `journal`'s migration still holding a
/// secret Link took, and the secret's name: the check after every secret
/// was taken out, so no key stays behind unsaid. A file in a form Link
/// can't edit, as a binary, keeps one.
pub fn left_in_copy(journal: &Journal, home: &Path) -> anyhow::Result<Vec<(PathBuf, String)>> {
    let taken = taken(journal, home)?;
    if taken.is_empty() {
        return Ok(Vec::new());
    }
    let root = Settings::load_without_keys(&journal.agent)?.box_of(&journal.harness);
    let mut held = Vec::new();
    for file in files(&root)? {
        for (name, value) in &taken {
            if holds_still(&file, value.expose())? {
                held.push((file.clone(), name.clone()));
            }
        }
    }
    Ok(held)
}

/// Whether `value` has a key's own shape: a maker's prefix, or long and
/// random. Another may be a word, as a password a person chose often is.
fn key_like(value: &str) -> bool {
    let prefixed = [
        "sk-",
        "ghp_",
        "github_pat_",
        "xoxb-",
        "xapp-",
        "AIza",
        "gsk_",
    ];
    let has = |kind: fn(&char) -> bool| value.chars().any(|c| kind(&c));
    !value.contains(char::is_whitespace)
        && (value.len() >= 8 && prefixed.iter().any(|p| value.starts_with(p))
            || value.len() >= 20
                && !value.contains('/')
                && has(char::is_ascii_alphabetic)
                && (has(char::is_ascii_digit)
                    || has(char::is_ascii_lowercase) && has(char::is_ascii_uppercase)))
}

/// Whether `before`, what a line holds ahead of a value, names a secret's
/// field there: `"password": "`, `API_TOKEN=`, `Authorization: `.
fn names_a_secret(before: &str) -> bool {
    let mut before = before.trim_end_matches(|c: char| c.is_whitespace() || "\"'".contains(c));
    // A header's scheme stands between its name and the key.
    for scheme in ["Bearer", "Basic", "Token"] {
        if let Some(named) = before.strip_suffix(scheme) {
            before = named.trim_end_matches(|c: char| c.is_whitespace() || "\"'".contains(c));
        }
    }
    let Some(before) = before.strip_suffix([':', '=']) else {
        return false;
    };
    let name: String = before
        .chars()
        .rev()
        .skip_while(|c| c.is_whitespace() || "\"'".contains(*c))
        .take_while(|c| c.is_ascii_alphanumeric() || "_-".contains(*c))
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_lowercase())
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    [
        "key",
        "token",
        "secret",
        "password",
        "authorization",
        "cookie",
    ]
    .iter()
    .any(|end| name.ends_with(end))
}

/// Whether file `path` still holds secret `value` where it's to go: its
/// bytes anywhere, or for one that may be a word, a field that names a
/// secret.
fn holds_still(path: &Path, value: &str) -> anyhow::Result<bool> {
    if !holds(path, value.as_bytes())? {
        return Ok(false);
    }
    if key_like(value) {
        return Ok(true);
    }
    // One that isn't text has no field to name.
    Ok(std::fs::read_to_string(path).is_ok_and(|text| without(&text, value) != text))
}

/// Text `text` without `value`: an assignment of it (`NAME=value`, as a
/// `.env` or a service's environment file has it) goes whole, every line of
/// it, and every other line loses each occurrence, a YAML file's `name:
/// value` among them. One that may be a word ([`key_like`]) goes only from
/// a field that names a secret: anywhere else it's the person's own text.
fn without(text: &str, value: &str) -> String {
    if !text.contains(value) {
        return text.to_string();
    }
    let anywhere = key_like(value);
    let assigned = link_harness_contract::env_file::without(text, |entry| {
        entry.sign == '='
            && entry.value == value
            && (anywhere || names_a_secret(&format!("{}=", entry.name)))
    });
    if anywhere {
        return assigned.replace(value, "");
    }
    let mut kept = String::with_capacity(assigned.len());
    for line in assigned.split_inclusive('\n') {
        let mut rest = line;
        let mut before = String::new();
        while let Some(at) = rest.find(value) {
            before.push_str(&rest[..at]);
            if !names_a_secret(&before) {
                before.push_str(value);
            }
            rest = &rest[at + value.len()..];
        }
        before.push_str(rest);
        kept.push_str(&before);
    }
    kept
}

/// Every regular file under `root`, never through a link.
fn files(root: &Path) -> anyhow::Result<Vec<PathBuf>> {
    let mut found = Vec::new();
    let mut folders = vec![root.to_path_buf()];
    while let Some(folder) = folders.pop() {
        let Ok(entries) = std::fs::read_dir(&folder) else {
            continue;
        };
        for entry in entries {
            let entry = entry.within(format!("reading {}", folder.display()))?;
            let kind = entry.file_type()?;
            if kind.is_dir() {
                folders.push(entry.path());
            } else if kind.is_file() {
                found.push(entry.path());
            }
        }
    }
    found.sort();
    Ok(found)
}

/// Whether database `path`, or its log or journal beside it, holds `value`.
fn database_holds(path: &Path, value: &str) -> anyhow::Result<bool> {
    for end in ["", "-wal", "-journal"] {
        let mut name = path.as_os_str().to_owned();
        name.push(end);
        let file = PathBuf::from(name);
        if file.is_file() && holds(&file, value.as_bytes())? {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Whether file `path` holds `needle`'s bytes, read a piece at a time.
fn holds(path: &Path, needle: &[u8]) -> anyhow::Result<bool> {
    if needle.is_empty() {
        return Ok(false);
    }
    let mut file = std::fs::File::open(path).within(format!("reading {}", path.display()))?;
    let mut window: Vec<u8> = Vec::new();
    let mut piece = vec![0u8; 1 << 16];
    loop {
        let read = file
            .read(&mut piece)
            .within(format!("reading {}", path.display()))?;
        if read == 0 {
            return Ok(false);
        }
        window.extend_from_slice(&piece[..read]);
        if window.windows(needle.len()).any(|w| w == needle) {
            return Ok(true);
        }
        let keep = needle.len().saturating_sub(1).min(window.len());
        window.drain(..window.len() - keep);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: &str = "sk-ant-api03-scrub-tail8key";

    fn holding(root: &Path) -> Vec<PathBuf> {
        files(root)
            .unwrap()
            .into_iter()
            .filter(|f| holds(f, KEY.as_bytes()).unwrap())
            .collect()
    }

    /// A service's environment file loses the line assigning the key and
    /// keeps its others; a log and a JSON settings file lose the value and
    /// keep the rest; a file not holding it is left as it was.
    #[test]
    fn every_text_file_loses_the_key() {
        let root = link_test_kit::TempDir::new("scrub-texts");
        std::fs::create_dir_all(root.join("logs")).unwrap();
        let env = root.join("gateway.systemd.env");
        std::fs::write(&env, format!("ANTHROPIC_API_KEY={KEY}\nPORT=18789\n")).unwrap();
        std::fs::write(root.join("logs/onboard.log"), format!("up\nkey {KEY} ok\n")).unwrap();
        std::fs::write(
            root.join("app.json"),
            format!("{{\"apiKey\": \"{KEY}\"}}\n"),
        )
        .unwrap();
        std::fs::write(root.join("app.yaml"), format!("model:\n  apiKey: {KEY}\n")).unwrap();
        std::fs::write(root.join("other.txt"), "nothing\n").unwrap();
        scrub(&root, &KEY.to_string().into()).unwrap();
        assert_eq!(holding(&root), Vec::<PathBuf>::new());
        assert_eq!(std::fs::read_to_string(&env).unwrap(), "PORT=18789\n");
        assert_eq!(
            std::fs::read_to_string(root.join("logs/onboard.log")).unwrap(),
            "up\nkey  ok\n"
        );
        assert_eq!(
            std::fs::read_to_string(root.join("app.json")).unwrap(),
            "{\"apiKey\": \"\"}\n"
        );
        assert_eq!(
            std::fs::read_to_string(root.join("app.yaml")).unwrap(),
            "model:\n  apiKey: \n"
        );
        assert_eq!(
            std::fs::read_to_string(root.join("other.txt")).unwrap(),
            "nothing\n"
        );
    }

    /// A database holding the key in any text cell, its log too, keeps
    /// none of it, not even in a freed page, and keeps every other row.
    #[test]
    fn a_database_loses_the_key() {
        let root = link_test_kit::TempDir::new("scrub-database");
        let path = root.join("state.sqlite");
        let db = rusqlite::Connection::open(&path).unwrap();
        db.execute_batch(
            "PRAGMA journal_mode = WAL; PRAGMA wal_autocheckpoint = 0;
             CREATE TABLE t (k TEXT, v TEXT);
             INSERT INTO t VALUES ('port', '18789');",
        )
        .unwrap();
        db.execute("INSERT INTO t VALUES ('key', ?1)", [KEY])
            .unwrap();
        drop(db);
        scrub(&root, &KEY.to_string().into()).unwrap();
        assert_eq!(holding(&root), Vec::<PathBuf>::new());
        let db = rusqlite::Connection::open(&path).unwrap();
        let port: String = db
            .query_row("SELECT v FROM t WHERE k = 'port'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(port, "18789");
    }

    /// A file holding the key in a form Link can't edit, a binary, is
    /// left as it is, and the check after says it.
    #[test]
    fn a_binary_holding_the_key_is_found() {
        let root = link_test_kit::TempDir::new("scrub-binary");
        let mut bytes = vec![0u8, 159, 146, 150];
        bytes.extend_from_slice(KEY.as_bytes());
        std::fs::write(root.join("cache.bin"), &bytes).unwrap();
        scrub(&root, &KEY.to_string().into()).unwrap();
        assert_eq!(holding(&root), vec![root.join("cache.bin")]);
    }

    /// A key split across two pieces of a large file is still found.
    #[test]
    fn a_key_across_two_pieces_is_found() {
        let root = link_test_kit::TempDir::new("scrub-pieces");
        let mut bytes = vec![b'x'; (1 << 16) - 5];
        bytes.extend_from_slice(KEY.as_bytes());
        std::fs::write(root.join("big.log"), &bytes).unwrap();
        assert!(holds(&root.join("big.log"), KEY.as_bytes()).unwrap());
    }

    #[test]
    fn a_password_of_words_is_never_cut_from_a_sentence() {
        for word in ["blue-sky", "sunflower7", "a-long-but-plain-name"] {
            let text = format!("I said {word} to Sam.\nAuthorization: Bearer {word}\n");
            assert_eq!(
                without(&text, word),
                format!("I said {word} to Sam.\nAuthorization: Bearer \n")
            );
        }
    }

    #[test]
    fn a_wordlike_password_leaves_only_the_fields_that_name_it() {
        let text = "I run on openclaw, at ~/.openclaw/workspace.\n\
            {\"gateway\": {\"auth\": {\"password\": \"openclaw\"}}, \"name\": \"openclaw\"}\n\
            GATEWAY_PASSWORD=openclaw\nHARNESS=openclaw\n";
        assert_eq!(
            without(text, "openclaw"),
            "I run on openclaw, at ~/.openclaw/workspace.\n\
            {\"gateway\": {\"auth\": {\"password\": \"\"}}, \"name\": \"openclaw\"}\n\
            HARNESS=openclaw\n"
        );
    }
}
