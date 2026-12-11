//! A copy of an install keeping none of the secrets Link took: every
//! file under the agent's harness home, whatever its name or format, the
//! harness's service file, a log and a backup among them. Each database
//! loses the value from every text cell and is rebuilt
//! ([`crate::databases::forget`]); each other text file loses each line
//! assigning it (`NAME=value`) and the value from every other line; then
//! no file may hold it ([`left_in_copy`]), or the migration stops naming
//! the file.

use std::io::Read;

use link_format::WithinExt;

use super::*;

/// The secrets Link took of `journal`'s migration from home folder
/// `home`, each by its name: each a step made Link's (the agent's model
/// key, a sealed secret, a bot's token), and each its harness's own store
/// keeps ([`secrets_of`]'s `stored`). A `.env` variable left in the
/// original is only taken out of the copy's `.env`: Link doesn't know it's
/// a secret.
pub(super) fn taken(
    journal: &Journal,
    home: &Path,
) -> anyhow::Result<Vec<(String, link_secretive::Secret)>> {
    let (env, stored) = secrets_of(journal, home)?;
    let mut taken: Vec<(String, link_secretive::Secret)> = Vec::new();
    for entry in &journal.entries {
        let (name, from) = match &entry.step {
            Step::Model { name } | Step::Sealed { name } | Step::Connection { name } => {
                (name, env.iter().chain(&stored).find(|(n, _)| n == name))
            }
            Step::Secret { name } => (name, stored.iter().find(|(n, _)| n == name)),
            _ => continue,
        };
        if let Some((_, value)) = from
            && !value.expose().is_empty()
            && !taken.iter().any(|(_, v)| v == value)
        {
            taken.push((
                name.clone(),
                link_secretive::Secret::new(value.expose_owned()),
            ));
        }
    }
    Ok(taken)
}

/// Secret `value` taken out of every file under `root`, a copy, as the
/// module says: each database holding it first, then each text file.
pub(super) fn scrub(root: &Path, value: &link_secretive::Secret) -> anyhow::Result<()> {
    let value = value.expose().as_str();
    if value.is_empty() {
        return Ok(());
    }
    for file in files(root)? {
        if is_main_database(&file) && database_holds(&file, value)? {
            crate::databases::forget(&file, &[value])
                .within(format!("taking a secret out of {}", file.display()))?;
        }
    }
    link_settings::folders::rewrite_texts(root, &|text| without(text, value))?;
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
            if holds(&file, value.expose().as_bytes())? {
                held.push((file.clone(), name.clone()));
            }
        }
    }
    Ok(held)
}

/// Text `text` without `value`: a line assigning it (`NAME=value`, as a
/// `.env` or a service's environment file does) goes whole, and every
/// other line loses each occurrence.
fn without(text: &str, value: &str) -> String {
    if !text.contains(value) {
        return text.to_string();
    }
    let mut kept = String::with_capacity(text.len());
    for line in text.split_inclusive('\n') {
        if !line.contains(value) {
            kept.push_str(line);
        } else if assignment(line).is_none_or(|(_, v)| v != value) {
            kept.push_str(&line.replace(value, ""));
        }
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
}
