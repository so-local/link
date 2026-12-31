//! The preferences the browser's profile is given before each start
//! (`browser.toml`), for what no flag of Chromium's says.

use std::ffi::OsStr;
use std::path::Path;

use anyhow::{Context, Result};
use link_files::nofollow::Dir;
use serde_json::{Map, Value};

/// The folder in the profile Chromium keeps its one user's things in, and
/// its preferences there.
const USER: &str = "Default";
const FILE: &str = "Preferences";

/// Puts `wanted` in the preferences of `profile`, the rest of them as they
/// were. The browser writes that folder, so no link in it is followed.
pub(crate) fn keep(profile: &Path, wanted: &Map<String, Value>, most: u64) -> Result<()> {
    let name = OsStr::new(FILE);
    let of = || format!("the browser's preferences in {}", profile.display());
    let folder = Dir::open(profile)
        .and_then(|profile| profile.create_folder(OsStr::new(USER), 0o700))
        .with_context(of)?;
    let was = match folder.read(name, most) {
        Ok(was) => serde_json::from_slice(&was).unwrap_or_else(|why| {
            // Chromium starts such a profile's preferences anew too.
            link_format::aside_failed("read the browser's preferences", &why);
            Value::Null
        }),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Value::Null,
        Err(err) => return Err(err).with_context(of),
    };
    let mut now = was.clone();
    merge(&mut now, wanted);
    if now == was {
        return Ok(());
    }
    folder
        .write_whole(name, &serde_json::to_vec(&now)?, 0o600)
        .with_context(of)
}

/// `wanted` put in `into`, table by table.
fn merge(into: &mut Value, wanted: &Map<String, Value>) {
    if !into.is_object() {
        *into = Value::Object(Map::new());
    }
    let Some(into) = into.as_object_mut() else {
        return;
    };
    for (key, value) in wanted {
        let at = into.entry(key).or_insert(Value::Null);
        match value {
            Value::Object(value) => merge(at, value),
            value => *at = value.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The browser asks no one whether a password typed on a page is known
    /// to be stolen: the warning it opens takes the page's every click.
    #[test]
    fn a_profile_keeps_its_preferences_and_gains_ours() {
        let dir = link_test_kit::TempDir::new("browser-preferences");
        let settings = crate::settings::get();
        let put = || keep(&dir, &settings.preferences, settings.preferences_bytes);
        let file = dir.join("Default/Preferences");
        let read = || serde_json::from_slice::<Value>(&std::fs::read(&file).unwrap()).unwrap();
        put().unwrap();
        assert_eq!(read()["profile"]["password_manager_leak_detection"], false);
        std::fs::write(
            &file,
            r#"{"a": 1, "profile": {"name": "x", "password_manager_leak_detection": true}}"#,
        )
        .unwrap();
        put().unwrap();
        assert_eq!(
            read(),
            serde_json::json!({"a": 1, "profile":
                {"name": "x", "password_manager_leak_detection": false}})
        );
        std::fs::write(&file, "torn").unwrap();
        put().unwrap();
        assert_eq!(read()["profile"]["password_manager_leak_detection"], false);
    }

    /// A page that broke out into the browser can't have the tool write
    /// elsewhere through its profile.
    #[test]
    fn a_link_in_the_profile_is_never_followed() {
        let dir = link_test_kit::TempDir::new("browser-preferences-link");
        let (profile, away) = (dir.join("Browser"), dir.join("away"));
        std::fs::create_dir_all(&profile).unwrap();
        std::fs::create_dir_all(&away).unwrap();
        std::os::unix::fs::symlink(&away, profile.join("Default")).unwrap();
        let settings = crate::settings::get();
        assert!(keep(&profile, &settings.preferences, settings.preferences_bytes).is_err());
        assert!(!away.join("Preferences").exists());
    }
}
