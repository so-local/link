//! State kept where an agent writes: whatever it puts where a file, its
//! folder or its lock should be is named, and the other files go on.

use std::os::unix::fs::{PermissionsExt, symlink};

use super::*;
use crate::nofollow::Dir;

#[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Memo {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    text: Option<String>,
}

crate::specification!(Memo, include_str!("memo.schema.toml"));

const MEMO: &str = "schema = 1\nsaid = \"hi\"\n";
const CONVERTED: &str = "schema = 2\ntext = \"hi\"\n";

/// Two agents' memos, `scout`'s and `writer`'s: the first is the one
/// something stands in the way of.
struct Agents {
    _dir: link_test_kit::TempDir,
    roots: Roots,
    folder: PathBuf,
    file: PathBuf,
    other: PathBuf,
}

fn agents(name: &str) -> Option<Agents> {
    let (dir, roots) = machine(name)?;
    let data = Hidden::AgentData.at_default(&roots.hidden);
    let at = |agent: &str| data.join(agent).join(".mini").join("memo-1.toml");
    let (file, other) = (at("scout"), at("writer"));
    for file in [&file, &other] {
        crate::write_private(file, MEMO.as_bytes()).unwrap();
    }
    Some(Agents {
        _dir: dir,
        roots,
        folder: file.parent().unwrap().to_path_buf(),
        file,
        other,
    })
}

/// The upgrade of `agents` ends in time, names `at` and converts the
/// other agent's memo.
fn goes_on(agents: &Agents, at: &Path, what: &str) {
    let roots = agents.roots.clone();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || tx.send(upgrade_of(&[Saved::of::<Memo>()], &roots)));
    let changes = rx
        .recv_timeout(std::time::Duration::from_secs(60))
        .unwrap_or_else(|err| panic!("{what}: the upgrade never ended: {err}"))
        .unwrap_or_else(|err| panic!("{what}: the upgrade stopped: {err:#}"));
    assert!(
        changes
            .iter()
            .any(|change| matches!(change, Change::Unread { file, .. } if file == at)),
        "{what}: {changes:?}"
    );
    assert_eq!(
        std::fs::read_to_string(&agents.other).unwrap(),
        CONVERTED,
        "{what}"
    );
}

#[test]
fn a_file_that_cannot_be_trusted_or_is_too_large_is_named_and_the_rest_converted() {
    let Some(at) = agents("upgrade-linked-twice") else {
        return;
    };
    std::fs::hard_link(&at.file, at.folder.join("another")).unwrap();
    goes_on(&at, &at.file, "a second hard link");
    let Some(at) = agents("upgrade-others-write") else {
        return;
    };
    std::fs::set_permissions(&at.file, std::fs::Permissions::from_mode(0o666)).unwrap();
    goes_on(&at, &at.file, "written by others");
    let Some(at) = agents("upgrade-too-large") else {
        return;
    };
    let long = "x".repeat(constants::DATA_TOML_BYTES as usize);
    std::fs::write(&at.file, format!("# {long}\n{MEMO}")).unwrap();
    goes_on(&at, &at.file, "past the limit");
}

/// A file already in the current schema is told by its `schema` alone,
/// whatever else it holds: a value of the rest takes many times its text.
#[test]
fn a_current_json_files_other_values_are_passed_over() {
    // One no value holds, so one read into a value would be refused.
    let text = "{\"x\": 1e999999, \"schema\": 2}";
    assert!(serde_json::from_str::<serde_json::Value>(text).is_err());
    assert_eq!(schema_of(Memo::format(), Encoding::Json, text).unwrap(), 2);
}

/// A JSON file in the current schema is read to see that, however long a
/// conversation it holds; one to convert is bounded by what that takes.
#[test]
fn a_long_json_file_is_too_long_only_to_convert() {
    let Some(at) = agents("upgrade-long-json") else {
        return;
    };
    let file = at.folder.join("memo-long.json");
    let long = "x".repeat(constants::DATA_JSON_BYTES as usize);
    let planned = |text: String| {
        std::fs::write(&file, text).unwrap();
        conversion(&Saved::of::<Memo>(), Encoding::Json, &file, &[], None)
    };
    let current = planned(format!("{{\"schema\": 2, \"text\": \"{long}\"}}"));
    assert!(matches!(current, Ok(None)));
    let Err(Failed::Unread(why)) = planned(format!("{{\"schema\": 1, \"said\": \"{long}\"}}"))
    else {
        panic!("a file too long to convert was planned");
    };
    assert!(format!("{why:#}").contains("too long"), "{why:#}");
}

#[test]
fn state_longer_than_settings_may_be_is_converted() {
    let Some(at) = agents("upgrade-long") else {
        return;
    };
    let long = "x".repeat(100 << 10);
    std::fs::write(&at.file, MEMO.replace("hi", &long)).unwrap();
    upgrade_of(&[Saved::of::<Memo>()], &at.roots).unwrap();
    assert_eq!(
        std::fs::read_to_string(&at.file).unwrap(),
        CONVERTED.replace("hi", &long)
    );
}

#[test]
fn a_folder_that_cannot_be_walked_is_named_and_the_rest_converted() {
    let Some(at) = agents("upgrade-self-link") else {
        return;
    };
    std::fs::remove_dir_all(&at.folder).unwrap();
    symlink(".mini", &at.folder).unwrap();
    goes_on(&at, &at.folder, "a link to itself");
    let Some(at) = agents("upgrade-elsewhere") else {
        return;
    };
    let elsewhere = at.roots.user_home.join("elsewhere");
    std::fs::rename(&at.folder, &elsewhere).unwrap();
    symlink(&elsewhere, &at.folder).unwrap();
    goes_on(&at, &at.folder, "a link elsewhere");
    assert_eq!(
        std::fs::read_to_string(elsewhere.join("memo-1.toml")).unwrap(),
        MEMO
    );
    let Some(at) = agents("upgrade-no-folder") else {
        return;
    };
    std::fs::remove_dir_all(&at.folder).unwrap();
    std::fs::write(&at.folder, "a file").unwrap();
    goes_on(&at, &at.folder, "a file for a folder");
    // Root reads and writes any folder.
    if link_test_kit::users::root()
        && !link_test_kit::gate::lacks("an ordinary user", "root reads any folder", None)
    {
        return;
    }
    for (name, mode) in [("upgrade-unlisted", 0o000), ("upgrade-unwritten", 0o500)] {
        let Some(at) = agents(name) else {
            return;
        };
        let usual = std::fs::metadata(&at.folder).unwrap().permissions();
        std::fs::set_permissions(&at.folder, std::fs::Permissions::from_mode(mode)).unwrap();
        let named = match mode {
            0 => &at.folder,
            _ => &at.file,
        };
        goes_on(&at, named, name);
        std::fs::set_permissions(&at.folder, usual).unwrap();
        assert_eq!(std::fs::read_to_string(&at.file).unwrap(), MEMO);
    }
}

#[test]
fn a_pipe_or_a_held_lock_never_holds_an_upgrade() {
    let Some(at) = agents("upgrade-pipe") else {
        return;
    };
    let lock = crate::lock_path(&at.file).unwrap();
    let pipe = std::ffi::CString::new(lock.as_os_str().as_encoded_bytes()).unwrap();
    // SAFETY: a NUL-terminated path.
    assert_eq!(unsafe { libc::mkfifo(pipe.as_ptr(), 0o600) }, 0);
    goes_on(&at, &at.file, "a pipe for its lock");
    let Some(at) = agents("upgrade-held") else {
        return;
    };
    let _held = crate::lock_of(&at.file).unwrap();
    goes_on(&at, &at.file, "a lock another holds");
    assert_eq!(std::fs::read_to_string(&at.file).unwrap(), MEMO);
}

#[test]
fn a_file_made_or_changed_after_the_yes_waits_for_the_next_upgrade() {
    let Some(at) = agents("upgrade-after-yes") else {
        return;
    };
    let owners = [Saved::of::<Memo>()];
    let agreed = plan_of(&owners, &at.roots).unwrap();
    let late = at.folder.join("memo-2.toml");
    std::fs::write(&late, MEMO).unwrap();
    std::fs::set_permissions(&late, std::fs::Permissions::from_mode(0o600)).unwrap();
    let made = run(Stage::Convert, &owners, &at.roots, &agreed).unwrap();
    assert!(
        made.iter()
            .any(|change| matches!(change, Change::Unread { file, why, .. }
                if *file == late && why.contains("lnk upgrade"))),
        "{made:?}"
    );
    assert_eq!(std::fs::read_to_string(&late).unwrap(), MEMO);
    assert_eq!(std::fs::read_to_string(&at.file).unwrap(), CONVERTED);
    assert_eq!(std::fs::read_to_string(&at.other).unwrap(), CONVERTED);
}

/// A converted file is written in the folder it was read in: a link put
/// in the folder's place meanwhile is refused, and what it leads to is
/// left alone.
#[test]
fn a_folder_swapped_for_a_link_is_never_written_through() {
    let Some(at) = agents("upgrade-swapped") else {
        return;
    };
    let elsewhere = at.roots.user_home.join("elsewhere");
    std::fs::create_dir(&elsewhere).unwrap();
    std::fs::remove_dir_all(&at.folder).unwrap();
    symlink(&elsewhere, &at.folder).unwrap();
    assert!(replace(&at.file, CONVERTED).is_err());
    assert!(Dir::open(&elsewhere).unwrap().names().unwrap().is_empty());
}
