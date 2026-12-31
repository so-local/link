//! rclone's config file and the Keychain: its sections written, renamed and
//! removed, and on a Mac the secret settings kept in the Keychain.

use super::*;
use crate::constants::UNMARKED_SECRETS;
use link_format::WithinExt;

/// One of rclone's storage types.
#[derive(Debug, Clone)]
pub struct Provider {
    pub name: String,
    /// What its settings' variables start with, after `RCLONE_`.
    prefix: String,
    /// The settings that are secret or sensitive (passwords, keys, account
    /// ids), as rclone marks them or [`UNMARKED_SECRETS`] says.
    pub secret: Vec<String>,
}

impl Provider {
    /// The variable rclone reads setting `name` from.
    pub(super) fn variable(&self, name: &str) -> String {
        format!("RCLONE_{}_{name}", self.prefix)
            .replace([' ', '-'], "_")
            .to_uppercase()
    }
}

impl Rclone {
    /// Adds (or replaces) the config section `name` with `settings`.
    pub fn set_section(&self, name: &str, settings: &[(&str, &str)]) -> anyhow::Result<()> {
        self.changed();
        put_section(&self.config, name, settings)
    }

    pub fn remove_section(&self, name: &str) -> anyhow::Result<()> {
        self.changed();
        remove_section(&self.config, name)
    }

    /// Runs rclone's own setup, `args`, in this terminal ([`Rclone::set_up_with`]).
    pub(super) fn set_up(&self, args: &[&str]) -> anyhow::Result<std::process::ExitStatus> {
        self.set_up_with(|copy| {
            self.command_on(args, Some(copy), None)?
                .status()
                .within("running rclone")
        })
    }

    /// Runs `setup` on a copy of the config file, and saves the sections it
    /// changed once it ends: a person may take minutes in a browser, and no
    /// other command waits.
    pub(super) fn set_up_with<T>(
        &self,
        setup: impl FnOnce(&Path) -> anyhow::Result<T>,
    ) -> anyhow::Result<T> {
        let before = std::fs::read_to_string(&self.config)
            .within(format!("reading {}", self.config.display()))?;
        let copy = self.run_path("conf")?;
        link_files::write_private(&copy, before.as_bytes())?;
        let done = setup(&copy).and_then(|done| {
            let after =
                std::fs::read_to_string(&copy).within("reading the settings rclone wrote")?;
            merging::merge(&self.config, &before, &after)?;
            Ok(done)
        });
        self.changed();
        link_format::aside_unless_missing(&copy, std::fs::remove_file(&copy));
        done
    }

    /// The storage types rclone knows (`s3`, `b2`, `drive`, ...).
    pub fn backends(&self) -> anyhow::Result<Vec<String>> {
        Ok(self.providers()?.into_iter().map(|p| p.name).collect())
    }

    /// Each storage type.
    pub fn providers(&self) -> anyhow::Result<Vec<Provider>> {
        let output = self.run(&["config", "providers"])?;
        let providers: Vec<serde_json::Value> =
            serde_json::from_slice(&output.stdout).within("reading rclone's providers")?;
        Ok(providers
            .iter()
            .filter_map(|p| {
                let name = p["Name"].as_str()?.to_string();
                let secret = p["Options"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|o| {
                        o["IsPassword"].as_bool().unwrap_or(false)
                            || o["Sensitive"].as_bool().unwrap_or(false)
                            || o["Name"]
                                .as_str()
                                .is_some_and(|n| UNMARKED_SECRETS.contains(&n))
                    })
                    .filter_map(|o| o["Name"].as_str().map(str::to_string))
                    .collect();
                let prefix = p["Prefix"].as_str().unwrap_or(&name).to_string();
                Some(Provider {
                    name,
                    prefix,
                    secret,
                })
            })
            .collect())
    }

    /// Whether the storage under `remote` (`name:`) holds buckets (S3, B2,
    /// Azure) rather than folders (Drive, Dropbox, SFTP).
    pub fn bucket_based(&self, remote: &str) -> anyhow::Result<bool> {
        let features = self.features(remote)?;
        Ok(features["Features"]["BucketBased"]
            .as_bool()
            .unwrap_or(false))
    }

    /// Runs rclone with `args` as given, in this terminal, on the clouds
    /// Link connected (each is a remote named after its cloud). Returns its
    /// exit code.
    pub fn passthrough(&self, args: &[String]) -> anyhow::Result<i32> {
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        let status = match args.as_slice() {
            // Those that only read it say where it is, too.
            ["config", asked, ..] if SHOWS.contains(asked) => self.command(&args)?.status(),
            // rclone's own setup reads the config file and writes it back.
            ["config", ..] => Ok(self.set_up(&args)?),
            _ => self.command(&args)?.status(),
        }
        .within("running rclone")?;
        Ok(status.code().unwrap_or(1))
    }

    /// `password` as rclone keeps it in its config (obscured, which is
    /// not encryption: the file's permissions are what protect it).
    pub fn obscure(&self, password: &str) -> anyhow::Result<String> {
        let mut child = self
            .command(&["obscure", "-"])?
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .within("running rclone")?;
        child
            .stdin
            .take()
            .within("no stdin")?
            .write_all(password.as_bytes())?;
        let output = child.wait_with_output()?;
        ensure!(output.status.success(), "{}", said(&output));
        Ok(String::from_utf8(output.stdout)?.trim().to_string())
    }
}

/// The commands of `rclone config` that change nothing.
const SHOWS: [&str; 8] = [
    "dump",
    "file",
    "help",
    "paths",
    "providers",
    "redacted",
    "show",
    "string",
];

/// The sections of `text`, an rclone config, by name.
pub(super) fn section_names(text: &str) -> impl Iterator<Item = &str> {
    text.lines()
        .filter_map(|line| line.trim().strip_prefix('[')?.strip_suffix(']'))
}

/// Adds section `name` with `settings` at the end of `text`.
pub(super) fn add_section(text: &mut String, name: &str, settings: &[(String, String)]) {
    if !text.is_empty() && !text.ends_with("\n\n") {
        text.push('\n');
    }
    *text += &format!("[{name}]\n");
    for (key, value) in settings {
        *text += &format!("{key} = {value}\n");
    }
}

/// The config file in the module's folder `dir`.
pub fn config_in(dir: &Path) -> PathBuf {
    dir.join("rclone.conf")
}

/// Held while the config file `config`, or the list of what's in the
/// Keychain beside it, is read, changed and written back, so no writer
/// loses another's section. Its own lock, taken after
/// [`crate::files::config_lock`] where a command holds that: a run that
/// ends saves what rclone changed whether or not one does. What a setup
/// that stopped left between two names in the Keychain is settled first.
pub(super) fn locked(config: &Path) -> anyhow::Result<std::fs::File> {
    let held = crate::files::waited_lock(&config.with_file_name("lock-rclone"))?;
    merging::settle(config)?;
    Ok(held)
}

/// Deletes the section `name` from the config file `config`, if there;
/// needs no engine installed.
pub fn remove_section(config: &Path, name: &str) -> anyhow::Result<()> {
    let _held = locked(config)?;
    let text = match std::fs::read_to_string(config) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e.into()),
    };
    link_files::write_private(config, without_section(&text, name).as_bytes())?;
    forget_keychain(config, name)
}

/// [`put_section`] where section `name` is still there: one removed since
/// it was read never comes back.
pub(super) fn update_section(
    config: &Path,
    name: &str,
    settings: &[(&str, &str)],
) -> anyhow::Result<()> {
    let _held = locked(config)?;
    match file_section(config, name)? {
        Some(_) => write_section(config, name, settings),
        None => Ok(()),
    }
}

/// Writes section `name` of `config` with `settings`, replacing it; on a
/// Mac the secret ones go to the Keychain, before any it had goes. On any
/// error the section, its secrets among it, is put back as it was.
pub(super) fn put_section(
    config: &Path,
    name: &str,
    settings: &[(&str, &str)],
) -> anyhow::Result<()> {
    let _held = locked(config)?;
    write_section(config, name, settings)
}

/// [`put_section`], its lock held. The Keychain's new values are kept
/// before an old one goes, each listed first, so a stop at any point
/// loses none and leaves none unlisted.
fn write_section(config: &Path, name: &str, settings: &[(&str, &str)]) -> anyhow::Result<()> {
    for (key, value) in settings {
        ensure!(
            !key.contains(['\n', '\r', '=']) && !value.contains(['\n', '\r']),
            "a setting can't span lines"
        );
    }
    let in_keychain = keychain(config);
    let secrets: Vec<(&str, link_secretive::Secret)> = settings
        .iter()
        .filter(|(key, _)| in_keychain && SECRET_KEYS.contains(key))
        .map(|(key, value)| (*key, (*value).to_string().into()))
        .collect();
    let mut before = Before {
        config,
        text: std::fs::read_to_string(config)?,
        listed: keychain_list(config)?,
        secrets: Vec::new(),
        list_saved: false,
        text_saved: false,
    };
    replace_section(&mut before, name, settings, &secrets).map_err(|why| match before.put_back() {
        Ok(()) => why,
        Err(left) => why.context(format!(
            "{name} may have some of its new settings beside its old ones, so connect it \
                 again: its old settings couldn't all be put back ({left:#})"
        )),
    })
}

/// What a change to a section has replaced so far, to put back when it
/// fails.
struct Before<'a> {
    config: &'a Path,
    text: String,
    listed: BTreeMap<String, Vec<String>>,
    /// Each secret changed, by its account: none where there was none.
    secrets: Vec<(String, Option<link_secretive::Secret>)>,
    list_saved: bool,
    text_saved: bool,
}

impl Before<'_> {
    /// Keeps `account`'s secret, which is about to change.
    fn keep(&mut self, account: &str) -> anyhow::Result<()> {
        let had = link_keychain::fetch(account, None)?;
        self.secrets.push((account.to_string(), had));
        Ok(())
    }

    /// Everything as it was, as far as it goes: an error is all that
    /// couldn't be.
    fn put_back(&self) -> anyhow::Result<()> {
        let mut left = Vec::new();
        for (account, had) in &self.secrets {
            // One the Keychain refused to change may refuse this too.
            if link_keychain::fetch(account, None).is_ok_and(|now| now == *had) {
                continue;
            }
            if let Err(why) = link_keychain::stash(account, had.as_ref()) {
                left.push(format!("{account}: {why:#}"));
            }
        }
        // One that stays in the Keychain stays listed, as the list is now.
        if self.list_saved
            && left.is_empty()
            && let Err(why) = save_keychain_list(self.config, &self.listed)
        {
            left.push(format!("{why:#}"));
        }
        if self.text_saved
            && let Err(why) = link_files::write_private(self.config, self.text.as_bytes())
        {
            left.push(format!("{}: {why}", self.config.display()));
        }
        ensure!(left.is_empty(), "{}", left.join("; "));
        Ok(())
    }
}

/// [`put_section`]'s writes, each noted in `before` as it's made.
fn replace_section(
    before: &mut Before,
    name: &str,
    settings: &[(&str, &str)],
    secrets: &[(&str, link_secretive::Secret)],
) -> anyhow::Result<()> {
    let config = before.config;
    let mut text = without_section(&before.text, name);
    let plain: Vec<(String, String)> = settings
        .iter()
        .filter(|(key, _)| !secrets.iter().any(|(secret, _)| secret == key))
        .map(|(key, value)| (key.to_string(), value.to_string()))
        .collect();
    let mut listed = before.listed.clone();
    let old = listed.get(name).cloned().unwrap_or_default();
    let new: Vec<String> = secrets.iter().map(|(key, _)| key.to_string()).collect();
    let (stale, mut all): (Vec<String>, Vec<String>) =
        old.iter().cloned().partition(|key| !new.contains(key));
    all.extend(new.iter().filter(|key| !old.contains(key)).cloned());
    if all.len() + stale.len() > old.len() {
        listed.insert(name.into(), [all.clone(), stale.clone()].concat());
        before.list_saved = true;
        save_keychain_list(config, &listed)?;
    }
    for (key, secret) in secrets {
        let account = key_account(name, key);
        before.keep(&account)?;
        link_keychain::stash(&account, Some(secret))?;
    }
    add_section(&mut text, name, &plain);
    before.text_saved = true;
    link_files::write_private(config, text.as_bytes())?;
    if stale.is_empty() {
        return Ok(());
    }
    for key in stale {
        let account = key_account(name, &key);
        before.keep(&account)?;
        link_keychain::delete(&account)?;
    }
    match all.is_empty() {
        true => listed.remove(name),
        false => listed.insert(name.into(), all),
    };
    before.list_saved = true;
    save_keychain_list(config, &listed)
}

/// The settings rclone reads that Link writes and that are secret: cloud
/// keys and encryption passwords (obscured, as rclone keeps them).
pub const SECRET_KEYS: &[&str] = &[
    "secret_access_key",
    "session_token",
    "password",
    "password2",
    "service_account_credentials",
];

/// Whether `config`'s secrets go to the Keychain: there is one, and it is
/// the usual file (not a test's).
pub(super) fn keychain(config: &Path) -> bool {
    link_keychain::available()
        && crate::files::config_dir().is_ok_and(|dir| config_in(&dir) == config)
}

pub(super) fn key_account(section: &str, key: &str) -> String {
    format!("storage/{section}/{key}")
}

/// Where a secret setting of the engine's config is kept, never its
/// value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Kept {
    /// In the config file itself, readable only by you.
    File(PathBuf),
    /// In the Keychain, under this account of Link's service.
    Keychain(String),
}

impl Kept {
    /// Where it is, for people and `lnk secret list`.
    pub fn describe(&self) -> String {
        match self {
            Kept::File(path) => format!("{} (only yours)", path.display()),
            Kept::Keychain(account) => {
                format!("the Keychain ({}:{account})", link_keychain::SERVICE)
            }
        }
    }
}

/// Each secret setting `config` holds, by section: its key and where it
/// is kept.
fn secrets(config: &Path) -> BTreeMap<String, Vec<(String, Kept)>> {
    let text = std::fs::read_to_string(config).unwrap_or_default();
    let mut found: BTreeMap<String, Vec<(String, Kept)>> = BTreeMap::new();
    let mut section = String::new();
    for line in text.lines().map(str::trim) {
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            section = name.to_string();
        } else if let Some((key, _)) = line.split_once('=')
            && SECRET_KEYS.contains(&key.trim())
        {
            found
                .entry(section.clone())
                .or_default()
                .push((key.trim().into(), Kept::File(config.to_path_buf())));
        }
    }
    // Shown, never saved: a list that can't be read shows none of its own.
    for (section, keys) in keychain_list(config).unwrap_or_default() {
        for key in keys {
            let kept = Kept::Keychain(key_account(&section, &key));
            found.entry(section.clone()).or_default().push((key, kept));
        }
    }
    found
}

/// Where setting `key` of section `name` in `config` is kept; none when
/// it isn't set.
pub fn kept(config: &Path, name: &str, key: &str) -> Option<Kept> {
    secrets(config)
        .remove(name)?
        .into_iter()
        .find_map(|(k, kept)| (k == key).then_some(kept))
}

/// The secrets `config` holds, by section, as `lnk secret list` shows them:
/// where each is kept, never its value.
pub fn held(config: &Path) -> Vec<link_core::uninstall::Held> {
    secrets(config)
        .into_iter()
        .flat_map(|(section, keys)| {
            keys.into_iter().map(move |(key, kept)| {
                let password = key.starts_with("password");
                link_core::uninstall::Held {
                    what: match password {
                        true => {
                            link_core::uninstall::CredentialKind::BucketEncryptionPassword.into()
                        }
                        false => link_core::uninstall::CredentialKind::BucketKeys.into(),
                    },
                    of: format!("{section} ({key})"),
                    kept: kept.describe(),
                    may: match password {
                        true => format!("Reads and writes what's encrypted in {section}"),
                        false => format!("Reaches {section}'s storage as your cloud account"),
                    },
                }
            })
        })
        .collect()
}

/// `rclone-keychain.toml`: which settings of which section are in the
/// Keychain.
pub(super) fn keychain_list_path(config: &Path) -> PathBuf {
    config.with_file_name("rclone-keychain.toml")
}

/// `rclone-keychain.toml`, as read: each section's settings in the
/// Keychain, by the section's name, under `[sections]` so no name meets
/// its `schema`.
#[derive(Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct KeychainList {
    /// The change a setup is making to them, until it's whole.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) change: Option<merging::Change>,
    #[serde(default)]
    pub(super) sections: Sections,
}

/// Which settings each section has in the Keychain, by its name.
pub(super) type Sections = BTreeMap<String, Vec<String>>;

link_files::specification!(KeychainList, include_str!("keychain.schema.toml"));

/// The storage keychain list, which an upgrade converts.
pub fn keychain_saved() -> link_files::upgrade::Saved {
    link_files::upgrade::Saved::of::<KeychainList>()
}

/// The list: empty only when its file is missing. One that can't be read
/// is refused by name, never read as empty, since the next save would
/// drop what it lists and orphan those Keychain settings.
pub(super) fn keychain_list(config: &Path) -> anyhow::Result<Sections> {
    Ok(saved_list(config)?.sections)
}

/// The list's file, [`keychain_list`] and any change under way.
pub(super) fn saved_list(config: &Path) -> anyhow::Result<KeychainList> {
    let path = keychain_list_path(config);
    Ok(link_files::saved::read_optional::<KeychainList>(&path)?.unwrap_or_default())
}

fn save_keychain_list(config: &Path, listed: &Sections) -> anyhow::Result<()> {
    let list = KeychainList {
        change: None,
        sections: listed.clone(),
    };
    save_list(config, &list)
}

/// Saves the list's file: none when it lists nothing.
pub(super) fn save_list(config: &Path, list: &KeychainList) -> anyhow::Result<()> {
    let path = keychain_list_path(config);
    if list.sections.is_empty() && list.change.is_none() {
        match std::fs::remove_file(&path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
            _ => return Ok(()),
        }
    }
    link_files::write_private(&path, link_files::saved::print(list)?.as_bytes())?;
    Ok(())
}

/// Removes section `name`'s settings from the Keychain.
fn forget_keychain(config: &Path, name: &str) -> anyhow::Result<()> {
    let mut listed = keychain_list(config)?;
    let Some(keys) = listed.remove(name) else {
        return Ok(());
    };
    for key in keys {
        link_keychain::delete(&key_account(name, &key))?;
    }
    save_keychain_list(config, &listed)
}

/// Every setting of `config` that is in the Keychain: (section, key,
/// value).
pub(super) fn keychain_settings(config: &Path) -> anyhow::Result<Vec<(String, String, Secret)>> {
    if !keychain(config) {
        return Ok(Vec::new());
    }
    merging::settled(config)?;
    let mut found = Vec::new();
    for (section, keys) in keychain_list(config)? {
        for key in keys {
            if let Some(value) = link_keychain::fetch(&key_account(&section, &key), None)? {
                found.push((section.clone(), key, value));
            }
        }
    }
    Ok(found)
}

/// The settings of section `name` in the config file `config`, in order;
/// none when it isn't there.
pub fn section(config: &Path, name: &str) -> anyhow::Result<Option<Vec<(String, String)>>> {
    let mut found = file_section(config, name)?;
    if let Some(settings) = found.as_mut()
        && keychain(config)
    {
        merging::settled(config)?;
        for key in keychain_list(config)?.remove(name).unwrap_or_default() {
            // Back among the section's settings, as rclone reads them.
            if let Some(value) = link_keychain::fetch(&key_account(name, &key), None)? {
                settings.push((key, value.expose_owned()));
            }
        }
    }
    Ok(found)
}

/// The settings of section `name` as the file `config` holds them, in
/// order, none of the Keychain's; none when it isn't there.
pub(crate) fn file_section(
    config: &Path,
    name: &str,
) -> anyhow::Result<Option<Vec<(String, String)>>> {
    let text = match std::fs::read_to_string(config) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    Ok(section_of(&text, name))
}

/// The settings of section `name` in `text`, an rclone config, in order.
pub(super) fn section_of(text: &str, name: &str) -> Option<Vec<(String, String)>> {
    let header = format!("[{name}]");
    let mut found = None;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            if found.is_some() {
                break;
            }
            if line == header {
                found = Some(Vec::new());
            }
            continue;
        }
        if let (Some(settings), Some((key, value))) = (found.as_mut(), line.split_once('=')) {
            settings.push((key.trim().to_string(), value.trim().to_string()));
        }
    }
    found
}

/// `text` (an rclone config) without the section `name`.
pub(super) fn without_section(text: &str, name: &str) -> String {
    let header = format!("[{name}]");
    let mut out = String::new();
    let mut skipping = false;
    for line in text.lines() {
        if line.trim_start().starts_with('[') {
            skipping = line.trim() == header;
        }
        if !skipping {
            out += line;
            out.push('\n');
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edits_config_sections() {
        let text = "[a]\ntype = s3\n\n[b]\ntype = alias\nremote = /x\n";
        assert_eq!(
            without_section(text, "a"),
            "[b]\ntype = alias\nremote = /x\n"
        );
        assert_eq!(without_section(text, "b"), "[a]\ntype = s3\n\n");
        assert_eq!(without_section(text, "c"), text);
    }

    /// A section removed while a run that read it goes on stays removed,
    /// its token refreshed or not.
    #[test]
    fn a_section_removed_during_a_run_stays_removed() {
        let dir = link_test_kit::TempDir::new("rclone-removed-meanwhile");
        let program = dir.join("rclone");
        link_test_kit::write_program(
            &program,
            "#!/bin/sh\nwhile [ $# -gt 0 ]; do\n  \
             if [ \"$1\" = --config ]; then echo 'token = fresh' >> \"$2\"; fi\n  \
             shift\ndone\necho x\n",
        )
        .unwrap();
        let config = config_in(&dir);
        std::fs::write(&config, "[box]\ntype = drive\ntoken = old\n").unwrap();
        let rclone = Rclone::with(program, &dir).unwrap();
        rclone.object_get("box:x", 10).unwrap();
        remove_section(&config, "box").unwrap();
        drop(rclone);
        assert_eq!(file_section(&config, "box").unwrap(), None);
    }

    /// rclone's own setup, which waits on a person, keeps no other command
    /// waiting, and loses nothing one saved meanwhile.
    #[test]
    fn a_setup_waiting_on_a_person_holds_up_no_other_command() {
        let dir = link_test_kit::TempDir::new("rclone-setup-waits");
        let program = dir.join("rclone");
        let (asking, answered) = (dir.join("asking"), dir.join("answered"));
        link_test_kit::write_program(
            &program,
            format!(
                "#!/bin/sh\n[ \"$1\" = --config ] || exit 1\n: > '{}'\n\
                 while [ ! -e '{}' ]; do sleep 0.05; done\n\
                 printf '[mine]\\ntype = drive\\ntoken = made-up\\n' >> \"$2\"\n",
                asking.display(),
                answered.display()
            ),
        )
        .unwrap();
        let config = config_in(&dir);
        std::fs::write(&config, "[old]\ntype = s3\n\n").unwrap();
        let limit = std::time::Duration::from_secs(20);
        std::thread::scope(|scope| {
            let setup = scope.spawn(|| {
                Rclone::with(program, &dir)
                    .unwrap()
                    .create_interactive("mine", "drive", &[], None)
                    .unwrap();
            });
            link_test_kit::wait::appears("the setup asking", &asking, limit);
            let free = std::fs::File::options()
                .create(true)
                .truncate(false)
                .write(true)
                .open(dir.join("lock-rclone"))
                .unwrap()
                .try_lock()
                .is_ok();
            if free {
                put_section(&config, "other", &[("type", "b2")]).unwrap();
                put_section(&config, "old", &[("type", "s3"), ("region", "x")]).unwrap();
            }
            std::fs::write(&answered, "").unwrap();
            setup.join().unwrap();
            assert!(free, "the setup held the lock");
        });
        for (name, settings) in [("mine", 2), ("other", 1), ("old", 2)] {
            let found = file_section(&config, name).unwrap().unwrap_or_default();
            assert_eq!(found.len(), settings, "{name}: {found:?}");
        }
        let left = std::fs::read_dir(dir.join("runs")).unwrap().count();
        assert_eq!(left, 0, "the copy it worked on stays");
        // Settings rclone encrypted would read as none.
        let sealed = "# Encrypted rclone configuration File\n\nRCLONE_ENCRYPT_V0:\nAAAA\n";
        let text = std::fs::read_to_string(&config).unwrap();
        assert!(merging::merge(&config, &text, sealed).is_err());
        assert_eq!(std::fs::read_to_string(&config).unwrap(), text);
    }

    /// Two commands that change sections at once each keep the other's.
    #[test]
    fn two_writers_at_once_lose_no_section() {
        let dir = link_test_kit::TempDir::new("rclone-two-writers");
        let config = dir.join("rclone.conf");
        std::fs::write(&config, "").unwrap();
        std::thread::scope(|scope| {
            for writer in ["a", "b"] {
                let config = &config;
                scope.spawn(move || {
                    for n in 0..100 {
                        put_section(config, &format!("{writer}{n}"), &[("type", "crypt")]).unwrap();
                        put_section(config, writer, &[("token", &n.to_string())]).unwrap();
                    }
                });
            }
        });
        for writer in ["a", "b"] {
            for n in 0..100 {
                let name = format!("{writer}{n}");
                assert!(file_section(&config, &name).unwrap().is_some(), "{name}");
            }
        }
    }

    /// The list names its schema, and a section named `schema` is one
    /// like any other.
    #[test]
    fn the_keychain_list_round_trips() {
        let dir = link_test_kit::TempDir::new("rclone-keychain");
        let config = dir.join("rclone.conf");
        let listed = std::collections::BTreeMap::from([
            ("schema".to_string(), vec!["password".to_string()]),
            ("aws".to_string(), vec!["secret_access_key".to_string()]),
        ]);
        save_keychain_list(&config, &listed).unwrap();
        let text = std::fs::read_to_string(keychain_list_path(&config)).unwrap();
        assert!(text.starts_with("schema = 1\n"), "{text}");
        assert_eq!(keychain_list(&config).unwrap(), listed);
        save_keychain_list(&config, &Default::default()).unwrap();
        assert!(!keychain_list_path(&config).exists());
        assert!(keychain_list(&config).unwrap().is_empty());
    }

    /// A list that can't be read is refused by name, never read as empty,
    /// so no save drops what it lists.
    #[test]
    fn an_unreadable_keychain_list_is_refused_by_name() {
        let dir = link_test_kit::TempDir::new("rclone-keychain-torn");
        let config = dir.join("rclone.conf");
        std::fs::write(keychain_list_path(&config), "schema = 1\n[sections\n").unwrap();
        let refused = keychain_list(&config).unwrap_err();
        assert!(
            format!("{refused:#}").contains("rclone-keychain.toml"),
            "{refused:#}"
        );
        assert!(forget_keychain(&config, "aws").is_err());
    }
}
