//! A harness's own skills in ASP's portable form, and what of them the
//! form can't hold.

use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use link_agent_state_protocol::{self as asp, forms::Skill, methods::NotTaken};
use link_files::nofollow::{Dir, Kind};
use link_harness_wire::skill;

use super::{TEXT_MAX, folder};

/// The most files of a skill given in portable form, and the most
/// bytes of each: what's past them, or isn't text, is left out.
pub const SKILL_FILES_MAX: usize = 200;
pub const SKILL_FILE_MAX: u64 = 1 << 20;

/// The skill in folder `dir` in ASP's portable form: its name as its
/// `SKILL.md` says, and its text files by their paths in it. None for a
/// folder whose `SKILL.md` isn't a skill's. No link is followed.
pub fn skill_form(dir: &Path) -> Option<Skill> {
    formed(dir).map(|(skill, _)| skill)
}

/// The skills in `folders` of `home` in ASP's portable form ([`skill_form`]).
/// What stays behind is named in `omissions`.
pub fn skill_forms(home: &Path, folders: &[String], omissions: &mut Vec<NotTaken>) -> Vec<Skill> {
    let mut skills = Vec::new();
    let mut omit = |reason| {
        omissions.push(NotTaken {
            kind: asp::Kind::Skills,
            reason,
        });
    };
    for folder in folders {
        let Some((skill, left)) = formed(&home.join(folder)) else {
            omit(format!(
                "{folder} stays where it is: its SKILL.md says no skill's name"
            ));
            continue;
        };
        if !left.files.is_empty() {
            omit(format!(
                "Skill {} comes without these files, which stay where they are: {}. Only text \
                 files of up to 1 MiB come, {SKILL_FILES_MAX} at most, and no links",
                skill.name,
                left.files.join(", ")
            ));
        }
        if !left.runs.is_empty() {
            omit(format!(
                "Skill {}'s {} can't be run as programs where they come to: no first line of \
                 theirs says how (#!)",
                skill.name,
                left.runs.join(", ")
            ));
        }
        skills.push(skill);
    }
    skills
}

/// What of a skill its portable form can't hold, by the paths in it.
#[derive(Default)]
struct Left {
    files: Vec<String>,
    /// Those that may be run, though nothing in them says so.
    runs: Vec<String>,
}

/// [`skill_form`], and what it leaves.
fn formed(dir: &Path) -> Option<(Skill, Left)> {
    /// One handle is held for each folder on the way down.
    fn walk(
        dir: &Dir,
        at: &Path,
        depth: u32,
        files: &mut BTreeMap<String, String>,
        left: &mut Left,
    ) {
        let Ok(names) = dir.names() else {
            return left.files.push(at.display().to_string());
        };
        for name in names {
            let path = at.join(&name);
            let shown = path.display().to_string();
            // Python makes its own again.
            if name == "__pycache__" {
                continue;
            }
            match dir.kind(&name) {
                Ok(Kind::Folder) if depth < 8 => {
                    if let Ok(inside) = dir.folder(&name) {
                        walk(&inside, &path, depth + 1, files, left);
                        continue;
                    }
                }
                Ok(Kind::File) if files.len() < SKILL_FILES_MAX => {
                    if let Ok(bytes) = dir.read(&name, SKILL_FILE_MAX)
                        && let Ok(text) = String::from_utf8(bytes)
                    {
                        if !skill::runs(&text) && may_run(dir, &name) {
                            left.runs.push(shown.clone());
                        }
                        files.insert(shown, text);
                        continue;
                    }
                }
                _ => {}
            }
            left.files.push(shown);
        }
    }
    let root = folder(dir, None).ok()?;
    let own = OsStr::new(skill::FILE);
    let own = root.read(own, 2 * TEXT_MAX as u64).ok()?;
    let named = skill::parse(&String::from_utf8_lossy(&own)).ok()?;
    let mut files = BTreeMap::new();
    let mut left = Left::default();
    walk(&root, Path::new(""), 0, &mut files, &mut left);
    left.files.sort();
    left.runs.sort();
    let skill = Skill {
        name: named.name,
        files,
    };
    Some((skill, left))
}

/// Whether file `name` of `dir` may be run.
fn may_run(dir: &Dir, name: &OsStr) -> bool {
    let meta = dir.open_entry(name).and_then(|file| file.metadata());
    meta.is_ok_and(|meta| meta.permissions().mode() & 0o111 != 0)
}

#[cfg(test)]
mod tests {
    use super::super::write_skill;
    use super::*;

    #[test]
    fn a_skill_is_given_with_its_text_files() {
        let dir = link_test_kit::TempDir::new("identity-skill-form");
        assert_eq!(skill_form(&dir), None);
        std::fs::write(
            dir.join("SKILL.md"),
            "---\nname: test\ndescription: test skill\n---\nSay test.\n",
        )
        .unwrap();
        std::fs::create_dir_all(dir.join("scripts")).unwrap();
        std::fs::write(dir.join("scripts/run.sh"), "echo test\n").unwrap();
        std::fs::write(dir.join("logo.png"), [0xff, 0xfe, 0x00]).unwrap();
        std::os::unix::fs::symlink("logo.png", dir.join("linked.png")).unwrap();
        std::fs::create_dir_all(dir.join("__pycache__")).unwrap();
        std::fs::write(dir.join("__pycache__/run.pyc"), [0xff]).unwrap();
        for (file, text) in [("scripts/go", "#!/bin/sh\n"), ("scripts/bare", "echo\n")] {
            std::fs::write(dir.join(file), text).unwrap();
            let runs = std::fs::Permissions::from_mode(0o755);
            std::fs::set_permissions(dir.join(file), runs).unwrap();
        }
        std::fs::create_dir_all(dir.join("else")).unwrap();
        std::fs::write(dir.join("else/SKILL.md"), "no skill").unwrap();
        let mut omissions = Vec::new();
        let folders = [String::new(), "else".into()];
        let skills = skill_forms(&dir, &folders, &mut omissions);
        assert_eq!(skills.len(), 1);
        let skill = &skills[0];
        assert_eq!(skill.name, "test");
        assert_eq!(
            skill.files.keys().collect::<Vec<_>>(),
            [
                "SKILL.md",
                "else/SKILL.md",
                "scripts/bare",
                "scripts/go",
                "scripts/run.sh"
            ]
        );
        let named: Vec<&str> = omissions.iter().map(|o| o.reason.as_str()).collect();
        assert_eq!(named.len(), 3, "{named:?}");
        assert!(named[0].contains(": linked.png, logo.png."), "{named:?}");
        assert!(named[1].contains("'s scripts/bare can't"), "{named:?}");
        assert!(named[2].starts_with("else"), "{named:?}");

        // Where it goes, what says how it's run can be run.
        let to = link_test_kit::TempDir::new("identity-skill-written");
        write_skill(&to, skill).unwrap();
        let mode = |file: &str| {
            let file = to.join("test").join(file);
            std::fs::metadata(file).unwrap().permissions().mode() & 0o111
        };
        assert_ne!(mode("scripts/go"), 0);
        assert_eq!(mode("scripts/run.sh"), 0);
    }
}
