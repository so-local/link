//! `lnk agent skill add`, `list` and `remove`: a skill's folder (the Agent Skills standard's,
//! [`link_harness_wire::skill`]) copied into the agent's `skills/`, from this
//! machine or a git repository, named as its `SKILL.md` says. A harness
//! that keeps to Link's layout lists it in its prompt from its next
//! message; nothing restarts.
//!
//! What's copied is checked first and copied whole or not at all: its
//! `SKILL.md` must say a name and a description, links and anything but
//! files and folders are left out, and at most [`FILES_MAX`] files and
//! [`BYTES_MAX`] bytes are taken. It's put in place by a rename, so an
//! agent never lists a skill half copied.

use link_format::WithinExt;
use std::ffi::{OsStr, OsString};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Stdio;

use anyhow::{anyhow, bail, ensure};
use link_harness_contract::harness::layout;
use link_harness_wire::skill::{self, Skill};

use link_files::nofollow::{Copying, Dir, Kind, Limit, Links};

/// The most files a skill may hold.
pub const FILES_MAX: usize = 1000;

/// The most bytes a skill's files may hold together.
pub const BYTES_MAX: u64 = 64 << 20;

/// The most folders a skill may hold.
pub const FOLDERS_MAX: usize = 1000;

/// The deepest a folder in a skill may be.
pub const DEPTH_MAX: usize = 32;

/// The largest `SKILL.md` read.
const SKILL_FILE_MAX: u64 = 1 << 20;

/// What was added: the skill, where it is now, and what was left out
/// (links, pipes), by their paths in it.
#[derive(Debug)]
pub struct Added {
    pub skill: Skill,
    pub at: PathBuf,
    pub replaced: bool,
    pub left_out: Vec<String>,
    /// What was given, by path in the agent's folder: what's there now may
    /// be another's already, since the harness writes there.
    pub given: crate::bridge::own_files::Files,
}

/// Where a skill comes from: a folder here, or a folder in a git
/// repository.
#[derive(Debug, PartialEq, Eq)]
pub enum Source {
    Path(PathBuf),
    Git {
        url: String,
        /// The branch or tag; none: the repository's default.
        reference: Option<String>,
        /// The skill's folder in it; empty: its top.
        folder: String,
    },
}

impl Source {
    /// `text` as a source: an `https://` or `file://` URL is a git
    /// repository (GitHub's `/tree/<branch>/<folder>` and
    /// `/blob/<branch>/<folder>/SKILL.md` name a folder in one); anything
    /// else is a path here, to a skill's folder or its `SKILL.md`.
    pub fn parse(text: &str) -> anyhow::Result<Self> {
        if !text.contains("://") {
            let path = PathBuf::from(text);
            let path = match path.file_name().is_some_and(|n| n == skill::FILE) {
                true => path.parent().map(Path::to_path_buf).unwrap_or_default(),
                false => path,
            };
            return Ok(Self::Path(match path.as_os_str().is_empty() {
                true => PathBuf::from("."),
                false => path,
            }));
        }
        ensure!(
            text.starts_with("https://") || text.starts_with("file://"),
            "{:?}: a skill comes from a path here, or a git repository's https:// or file:// URL",
            link_format::clean(text)
        );
        ensure!(
            !text.chars().any(|c| c.is_control() || c.is_whitespace()) && text.len() <= 2048,
            "{:?} isn't a URL",
            link_format::clean(text)
        );
        let trimmed = text.trim_end_matches('/');
        // GitHub's page of a folder, or of a file in it, at a branch.
        if let Some(rest) = trimmed.strip_prefix("https://github.com/") {
            let parts: Vec<&str> = rest.split('/').collect();
            if parts.len() >= 4 && (parts[2] == "tree" || parts[2] == "blob") {
                let mut folder: Vec<&str> = parts[4..].to_vec();
                if folder.last() == Some(&skill::FILE) {
                    folder.pop();
                }
                let folder = folder.join("/");
                check_folder(&folder)?;
                return Ok(Self::Git {
                    url: format!("https://github.com/{}/{}", parts[0], parts[1]),
                    reference: Some(parts[3].to_string()),
                    folder,
                });
            }
        }
        Ok(Self::Git {
            url: trimmed.to_string(),
            reference: None,
            folder: String::new(),
        })
    }
}

/// An error for a folder in a repository that could reach outside it.
fn check_folder(folder: &str) -> anyhow::Result<()> {
    ensure!(
        folder.is_empty()
            || folder
                .split('/')
                .all(|part| !part.is_empty() && part != "." && part != ".."),
        "{:?} isn't a folder in the repository",
        link_format::clean(folder)
    );
    Ok(())
}

/// A folder of ours, removed when dropped.
struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        link_format::aside_unless_missing(&self.0, std::fs::remove_dir_all(&self.0));
    }
}

/// The folder something is put together in (a skill, a workspace's file),
/// or an old one put aside, in `.0`, removed when dropped.
pub(crate) struct Beside<'a>(&'a Dir, pub(crate) OsString);

impl<'a> Beside<'a> {
    /// `name` in `dir`, with nothing there.
    pub(crate) fn cleared(dir: &'a Dir, name: String) -> Self {
        let beside = Self(dir, name.into());
        beside.clear();
        beside
    }

    fn clear(&self) {
        link_format::aside_unless_missing(Path::new(&self.1), self.0.remove_all(&self.1));
    }
}

impl Drop for Beside<'_> {
    fn drop(&mut self) {
        self.clear();
    }
}

/// Folder `skills`, an agent's `skills/`, open: none where it has none,
/// and refused where it's a link.
fn opened(skills: &Path) -> anyhow::Result<Option<Dir>> {
    match Dir::open_unlinked(skills) {
        Ok(dir) => Ok(Some(dir)),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(err) => Err(err).within(format!(
            "opening {} (a link? not following it)",
            skills.display()
        )),
    }
}

/// The skills in `own`'s `skills/` (the agent's own folder), by name: each folder whose
/// `SKILL.md` says one, links passed over.
pub fn list(own: &Path) -> anyhow::Result<Vec<Skill>> {
    let Some(skills) = opened(&own.join(layout::SKILLS))? else {
        return Ok(Vec::new());
    };
    let mut found: Vec<Skill> = found(&skills)?
        .into_iter()
        .map(|(_, skill)| skill)
        .collect();
    found.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(found)
}

/// Each skill in the open folder `skills`, with its folder's name, which
/// a person may have made another than its own.
fn found(skills: &Dir) -> anyhow::Result<Vec<(OsString, Skill)>> {
    let mut found = Vec::new();
    for name in skills.names()? {
        let Ok(folder) = skills.folder(&name) else {
            continue;
        };
        let Ok(bytes) = folder.read(OsStr::new(skill::FILE), SKILL_FILE_MAX) else {
            continue;
        };
        if let Ok(skill) = String::from_utf8(bytes)
            .map_err(anyhow::Error::from)
            .and_then(|text| skill::parse(&text))
        {
            found.push((name, skill));
        }
    }
    Ok(found)
}

/// The folder in `skills` of the skill named `name`: the one called that,
/// unless its `SKILL.md` says another name and some other's says this one.
fn folder_of(skills: &Dir, name: &str) -> anyhow::Result<OsString> {
    let mut named: Vec<OsString> = found(skills)?
        .into_iter()
        .filter(|(_, skill)| skill.name == name)
        .map(|(folder, _)| folder)
        .collect();
    named.sort_by_key(|folder| (folder != name, folder.clone()));
    Ok(named.into_iter().next().unwrap_or_else(|| name.into()))
}

/// Removes skill `name` from `own`'s `skills/`: where it was. Its name
/// as the standard takes it, and a folder, never a link, nor one that
/// holds another skill by its `SKILL.md`.
pub fn remove(own: &Path, name: &str) -> anyhow::Result<PathBuf> {
    skill::check_name(name)?;
    let skills = own.join(layout::SKILLS);
    let dir = opened(&skills)?.ok_or_else(|| none_named(name))?;
    let folder = folder_of(&dir, name)?;
    if let Some((_, other)) = found(&dir)?
        .into_iter()
        .find(|(at, skill)| *at == folder && skill.name != name)
    {
        return Err(link_format::refused(anyhow!(
            "no skill {name}: {} holds skill {}, which lnk agent skill remove {} removes",
            skills.join(&folder).display(),
            other.name,
            other.name
        )));
    }
    remove_in(&dir, name, &folder, &skills)?;
    Ok(skills.join(folder))
}

fn none_named(name: &str) -> anyhow::Error {
    link_format::refused(anyhow!("no skill {name}: lnk agent skill list lists them"))
}

/// [`remove`], its folder `folder` in the open folder `skills`, at `at`.
fn remove_in(skills: &Dir, name: &str, folder: &OsStr, at: &Path) -> anyhow::Result<()> {
    let at = at.join(folder);
    let kind = match skills.kind(folder) {
        Ok(kind) => kind,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Err(none_named(name)),
        Err(err) => return Err(err).within(format!("reading {}", at.display())),
    };
    ensure!(
        kind == Kind::Folder,
        "{} isn't a skill's folder: not removing it",
        at.display()
    );
    skills
        .remove_all(folder)
        .within(format!("removing {}", at.display()))
}

/// Makes the open folder `into`, at `at`, hold skills `names` of `own`'s
/// `skills/`, each replaced whole, and no other. What else is there goes
/// by its name in the folder, whatever its `SKILL.md` says: the harness
/// writes both.
pub(crate) fn copy_all(own: &Path, names: &[String], into: &Dir, at: &Path) -> anyhow::Result<()> {
    for there in into.names().within(format!("reading {}", at.display()))? {
        if !names.iter().any(|name| there == name.as_str()) {
            into.remove_all(&there)
                .within(format!("removing {}", at.join(&there).display()))?;
        }
    }
    let skills = own.join(layout::SKILLS);
    let from = opened(&skills)?;
    for name in names {
        let shown = skills.join(name).display().to_string();
        from.as_ref()
            .within("the agent has no skills")
            .and_then(|from| {
                let from = from
                    .folder(&folder_of(from, name)?)
                    .within(format!("opening {shown}"))?;
                put(&from, &shown, into, at, true)
            })
            .within(format!("copying skill {name} for the harness"))?;
    }
    Ok(())
}

/// Copies the skill at `source` into `own`'s `skills/`, as
/// `skills/<name>/`: refused when one of that name is there, unless
/// `replace`.
///
/// The harness writes `skills/` while this runs, outside its sandbox, so
/// a repository is cloned into a private folder of the system's, never
/// there, and every file is read and written through its folder's
/// handle, never following a link: one swapped in for a file or a
/// folder, in what's copied or where it's copied to, is refused, never
/// followed. The copy is put in place by a rename.
pub fn add(own: &Path, source: &Source, replace: bool) -> anyhow::Result<Added> {
    let skills = own.join(layout::SKILLS);
    std::fs::create_dir_all(&skills).within(format!("creating {}", skills.display()))?;
    let skills_dir =
        opened(&skills)?.within(format!("{} went as it was made", skills.display()))?;
    let (_clone, from) = match source {
        Source::Path(path) => {
            let dir = Dir::open_unlinked(path).within(format!(
                "{} isn't a skill's folder: a folder holding {}, not a link to one",
                path.display(),
                skill::FILE
            ))?;
            (None, dir)
        }
        Source::Git {
            url,
            reference,
            folder,
        } => {
            let clone = Scratch(
                link_files::private_temp_dir("skill").within("making a folder to clone into")?,
            );
            let into = clone.0.join("repository");
            git_clone(url, reference.as_deref(), &into)?;
            if !into.join(folder).join(skill::FILE).is_file() {
                let found = skills_in(&into);
                if !found.is_empty() {
                    return Err(link_format::refused(anyhow!(
                        "{url} holds no {} at {}; it holds skills in {}: name one, as \
                         lnk agent skill add <url>/tree/<branch>/<folder> on GitHub",
                        skill::FILE,
                        match folder.is_empty() {
                            true => "its top",
                            false => folder,
                        },
                        found.join(", ")
                    )));
                }
            }
            // Each folder on the way opened without following a link: a
            // committed link can't lead out of the clone.
            let mut dir = Dir::open(&into).within(format!("opening {}", into.display()))?;
            for part in folder.split('/').filter(|p| !p.is_empty()) {
                dir = dir.folder(OsStr::new(part)).within(format!(
                    "{url}'s {folder} isn't a folder in it (a link is refused)"
                ))?;
            }
            (Some(clone), dir)
        }
    };
    let shown = match source {
        Source::Path(path) => path.display().to_string(),
        Source::Git { url, folder, .. } => format!("{url} {folder}").trim_end().to_string(),
    };
    put(&from, &shown, &skills_dir, &skills, replace)
}

/// Copies the skill the open folder `from` holds, `shown` naming it, into
/// the open folder `skills`, at `at`: whole beside where it goes, then
/// renamed there.
fn put(from: &Dir, shown: &str, skills: &Dir, at: &Path, replace: bool) -> anyhow::Result<Added> {
    let found = read_skill(from, shown)?;
    let name = OsStr::new(&found.name);
    let at = at.join(&found.name);
    let there = skills.stat(name).is_ok();
    ensure!(
        !there || replace,
        "your agent has a skill {} already, at {}: --replace replaces it",
        found.name,
        at.display()
    );
    let stage = Beside::cleared(skills, format!("{}.lnk-{}", found.name, std::process::id()));
    let into = skills
        .create_new_folder(&stage.1, 0o755)
        .within(format!("creating a folder beside {}", at.display()))?;
    let left_out = copy_skill(from, &into)?;
    let given = crate::bridge::own_files::given(from, &found.name);
    let _old = match there {
        true => {
            let old = Beside::cleared(
                skills,
                format!("{}.old.lnk-{}", found.name, std::process::id()),
            );
            skills
                .rename(name, &old.1)
                .within(format!("moving {}", at.display()))?;
            Some(old)
        }
        false => None,
    };
    skills
        .rename(&stage.1, name)
        .within(format!("writing {}", at.display()))?;
    Ok(Added {
        skill: found,
        at,
        replaced: there,
        left_out,
        given,
    })
}

/// The skill folder `dir` holds, by its `SKILL.md`; `shown` names the
/// folder.
fn read_skill(dir: &Dir, shown: &str) -> anyhow::Result<Skill> {
    let file = dir.open_entry(OsStr::new(skill::FILE)).within(format!(
        "{shown} isn't a skill's folder: it holds no {}",
        skill::FILE
    ))?;
    ensure!(
        file.metadata()?.is_file(),
        "{shown}'s {} isn't a file",
        skill::FILE
    );
    let mut text = String::new();
    file.take(SKILL_FILE_MAX)
        .read_to_string(&mut text)
        .within(format!("reading {shown}'s {}", skill::FILE))?;
    skill::parse(&text).within(format!("reading {shown}'s {}", skill::FILE))
}

/// Copies the skill's folder `from` into `to` (made already): files and
/// folders only, never `.git`, a link or a pipe (what it left out, by
/// their paths in it); an error past [`FILES_MAX`], [`BYTES_MAX`],
/// [`FOLDERS_MAX`] or [`DEPTH_MAX`], or for
/// a link swapped in meanwhile, on either side ([`Dir::copy_into`]).
fn copy_skill(from: &Dir, to: &Dir) -> anyhow::Result<Vec<String>> {
    let copied = from.copy_into(
        to,
        &Copying {
            skip: &|path| path.file_name().is_some_and(|name| name == ".git"),
            links: Links::LeaveOut,
            limit: Some(Limit {
                files: FILES_MAX,
                bytes: BYTES_MAX,
                folders: FOLDERS_MAX,
                depth: DEPTH_MAX,
                what: "the skill",
            }),
            private: false,
        },
    )?;
    Ok(copied
        .left_out
        .iter()
        .map(|path| path.display().to_string())
        .collect())
}

/// The folders under `root` holding a `SKILL.md`, by their paths in it,
/// three deep at most, at most ten.
fn skills_in(root: &Path) -> Vec<String> {
    fn walk(root: &Path, at: &Path, depth: usize, found: &mut Vec<String>) {
        let Ok(entries) = std::fs::read_dir(root.join(at)) else {
            return;
        };
        let mut names: Vec<_> = entries
            .flatten()
            .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
            .map(|e| e.file_name())
            .filter(|n| !n.to_string_lossy().starts_with('.'))
            .collect();
        names.sort();
        for name in names {
            let inside = at.join(&name);
            if root.join(&inside).join(skill::FILE).is_file() {
                found.push(inside.display().to_string());
            } else if depth < 3 {
                walk(root, &inside, depth + 1, found);
            }
            if found.len() >= 10 {
                return;
            }
        }
    }
    let mut found = Vec::new();
    walk(root, Path::new(""), 1, &mut found);
    found
}

/// Clones `url` at `reference` into `into`, shallowly, asking nothing.
fn git_clone(url: &str, reference: Option<&str>, into: &Path) -> anyhow::Result<()> {
    let mut git = link_secretive::process::command("git");
    git.args(["clone", "--quiet", "--depth", "1", "--no-tags"]);
    if let Some(reference) = reference {
        git.args(["--branch", reference]);
    }
    git.arg("--")
        .arg(url)
        .arg(into)
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(Stdio::null());
    let output = match git.output() {
        Ok(output) => output,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => bail!(
            "adding a skill from a URL needs git: install it, or download the skill's folder and \
             add it by its path"
        ),
        Err(err) => return Err(err).within("running git"),
    };
    ensure!(
        output.status.success(),
        "couldn't clone {url}: {}",
        String::from_utf8_lossy(&output.stderr).trim()
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    fn root(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("lnk-skills-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        root
    }

    fn skill_at(folder: &Path, name: &str, about: &str) {
        std::fs::create_dir_all(folder).unwrap();
        std::fs::write(
            folder.join("SKILL.md"),
            format!("---\nname: {name}\ndescription: {about}\n---\n# {name}\n"),
        )
        .unwrap();
    }

    #[test]
    fn a_source_is_a_path_or_a_repository() {
        assert_eq!(
            Source::parse("./pdf").unwrap(),
            Source::Path("./pdf".into())
        );
        assert_eq!(
            Source::parse("pdf/SKILL.md").unwrap(),
            Source::Path("pdf".into())
        );
        assert_eq!(Source::parse("SKILL.md").unwrap(), Source::Path(".".into()));
        assert_eq!(
            Source::parse("https://github.com/someone/skills/tree/main/skills/pdf/").unwrap(),
            Source::Git {
                url: "https://github.com/someone/skills".into(),
                reference: Some("main".into()),
                folder: "skills/pdf".into(),
            }
        );
        assert_eq!(
            Source::parse("https://github.com/someone/skills/blob/v2/pdf/SKILL.md").unwrap(),
            Source::Git {
                url: "https://github.com/someone/skills".into(),
                reference: Some("v2".into()),
                folder: "pdf".into(),
            }
        );
        assert_eq!(
            Source::parse("https://example.com/pdf.git").unwrap(),
            Source::Git {
                url: "https://example.com/pdf.git".into(),
                reference: None,
                folder: String::new(),
            }
        );
        for refused in [
            "http://example.com/pdf.git",
            "ssh://example.com/pdf.git",
            "https://github.com/a/b/tree/main/../../etc",
            "https://example.com/a b",
        ] {
            assert!(Source::parse(refused).is_err(), "{refused}");
        }
    }

    /// A link where a file or folder is copied to, as a harness writing
    /// `skills/` could plant one, is refused, never written through.
    #[test]
    fn a_copy_never_writes_through_a_planted_link() {
        let root = root("planted");
        let (from, to, outside) = (root.join("from"), root.join("to"), root.join("outside"));
        skill_at(&from, "pdf", "Read PDF files.");
        std::fs::create_dir_all(from.join("scripts")).unwrap();
        std::fs::create_dir_all(&to).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        std::os::unix::fs::symlink(outside.join("SKILL.md"), to.join("SKILL.md")).unwrap();
        let copied = copy_skill(&Dir::open(&from).unwrap(), &Dir::open(&to).unwrap());
        assert!(copied.is_err());
        assert!(
            !outside.join("SKILL.md").exists(),
            "written through the link"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A repository's skill folder that's a committed link, out of the
    /// clone, is refused; the clone is never in the agent's files.
    #[test]
    #[expect(clippy::disallowed_methods, reason = "moves onto the testing kit")]
    fn a_cloned_skill_cant_lead_out_of_its_clone() {
        if Command::new("git").arg("--version").output().is_err() {
            return;
        }
        let root = root("clone-link");
        let (repo, files, outside) = (root.join("repo"), root.join("files"), root.join("outside"));
        skill_at(&outside, "secret", "Not the repository's.");
        std::fs::create_dir_all(&repo).unwrap();
        std::os::unix::fs::symlink(&outside, repo.join("pdf")).unwrap();
        let git = |args: &[&str]| {
            let done = Command::new("git")
                .args(args)
                .current_dir(&repo)
                .env("GIT_AUTHOR_NAME", "t")
                .env("GIT_AUTHOR_EMAIL", "t@example.com")
                .env("GIT_COMMITTER_NAME", "t")
                .env("GIT_COMMITTER_EMAIL", "t@example.com")
                .output()
                .unwrap();
            assert!(done.status.success(), "{done:?}");
        };
        git(&["init", "--quiet"]);
        git(&["add", "-A"]);
        git(&["commit", "--quiet", "-m", "x"]);
        let source = Source::Git {
            url: format!("file://{}", repo.display()),
            reference: None,
            folder: "pdf".into(),
        };
        let err = add(&files, &source, false).unwrap_err();
        assert!(
            format!("{err:#}").contains("isn't a folder in it"),
            "{err:#}"
        );
        assert!(!files.join("skills/secret").exists());
        let names: Vec<_> = std::fs::read_dir(files.join("skills"))
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert!(names.is_empty(), "{names:?}");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_skill_is_copied_whole_by_its_name() {
        let root = root("copy");
        let (from, files) = (root.join("downloads/pdf-helper"), root.join("files"));
        skill_at(&from, "pdf", "Read PDF files.");
        std::fs::create_dir_all(from.join("scripts")).unwrap();
        std::fs::write(from.join("scripts/extract.py"), "print('hi')\n").unwrap();
        std::fs::create_dir_all(from.join(".git")).unwrap();
        std::fs::write(from.join(".git/HEAD"), "ref").unwrap();
        std::os::unix::fs::symlink("/etc/passwd", from.join("passwd")).unwrap();
        let added = add(&files, &Source::Path(from.clone()), false).unwrap();
        assert_eq!(added.skill.name, "pdf");
        assert_eq!(added.at, files.join("skills/pdf"));
        assert!(!added.replaced);
        assert_eq!(added.left_out, ["passwd"]);
        assert!(files.join("skills/pdf/SKILL.md").is_file());
        assert!(files.join("skills/pdf/scripts/extract.py").is_file());
        assert!(!files.join("skills/pdf/.git").exists());
        assert!(!files.join("skills/pdf/passwd").exists());
        // Nothing of ours left beside it.
        let names: Vec<_> = std::fs::read_dir(files.join("skills"))
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(names, ["pdf"]);

        // Again: refused, unless replaced, and then only what's new.
        skill_at(&from, "pdf", "Read and fill PDF files.");
        std::fs::remove_dir_all(from.join("scripts")).unwrap();
        let err = add(&files, &Source::Path(from.clone()), false).unwrap_err();
        assert!(format!("{err:#}").contains("--replace"), "{err:#}");
        let added = add(&files, &Source::Path(from.clone()), true).unwrap();
        assert!(added.replaced);
        assert!(!files.join("skills/pdf/scripts").exists());
        let names: Vec<_> = std::fs::read_dir(files.join("skills"))
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(names, ["pdf"]);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn what_isnt_a_skill_is_refused() {
        let root = root("refused");
        let files = root.join("files");
        // No SKILL.md, no front matter, a name the standard doesn't take.
        std::fs::create_dir_all(root.join("empty")).unwrap();
        std::fs::create_dir_all(root.join("plain")).unwrap();
        std::fs::write(root.join("plain/SKILL.md"), "# Plain\n").unwrap();
        skill_at(&root.join("big"), "Big", "No.");
        for name in ["empty", "plain", "big", "missing"] {
            assert!(
                add(&files, &Source::Path(root.join(name)), false).is_err(),
                "{name}"
            );
        }
        // Too many files.
        let many = root.join("many");
        skill_at(&many, "many", "Too many.");
        for n in 0..FILES_MAX {
            std::fs::write(many.join(format!("{n}.txt")), "").unwrap();
        }
        let err = add(&files, &Source::Path(many), false).unwrap_err();
        assert!(
            format!("{err:#}").contains("more than 1000 files"),
            "{err:#}"
        );
        // Nothing was added, nor left half copied.
        let names: Vec<_> = std::fs::read_dir(files.join("skills"))
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert!(names.is_empty(), "{names:?}");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    #[expect(clippy::disallowed_methods, reason = "moves onto the testing kit")]
    fn a_skill_comes_from_a_repository() {
        let have_git = Command::new("git")
            .arg("--version")
            .output()
            .is_ok_and(|o| o.status.success());
        if !have_git {
            return;
        }
        let root = root("git");
        let (repository, files) = (root.join("repository"), root.join("files"));
        skill_at(
            &repository.join("skills/tides"),
            "tides",
            "Read a tide table.",
        );
        skill_at(&repository.join("skills/bread"), "bread", "Bake bread.");
        let git = |args: &[&str]| {
            let output = Command::new("git")
                .args([
                    "-c",
                    "user.name=t",
                    "-c",
                    "user.email=t@t",
                    "-c",
                    "init.defaultBranch=main",
                ])
                .args(args)
                .current_dir(&repository)
                .output()
                .unwrap();
            assert!(output.status.success(), "{output:?}");
        };
        git(&["init", "--quiet"]);
        git(&["add", "."]);
        git(&["commit", "--quiet", "-m", "skills"]);
        let url = format!("file://{}", repository.display());
        // Its top holds none: it says which folders do.
        let err = add(&files, &Source::parse(&url).unwrap(), false).unwrap_err();
        assert!(
            format!("{err:#}").contains("skills/bread, skills/tides"),
            "{err:#}"
        );
        let source = Source::Git {
            url,
            reference: Some("main".into()),
            folder: "skills/tides".into(),
        };
        let added = add(&files, &source, false).unwrap();
        assert_eq!(added.skill.name, "tides");
        assert!(files.join("skills/tides/SKILL.md").is_file());
        let names: Vec<_> = std::fs::read_dir(files.join("skills"))
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(names, ["tides"]);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A copy the harness nested deep goes all the same, whether it's
    /// removed or replaced, and leaves nothing beside.
    #[test]
    fn a_copy_nested_deep_never_stops_a_start() {
        let base = link_test_kit::TempDir::new("skills-deep-copies");
        let (own, copies) = (base.join("own"), base.join("copies"));
        skill_at(&own.join("skills/kept"), "kept", "Kept.");
        for deep in ["gone", "kept"] {
            skill_at(&copies.join(deep), deep, "Deep.");
            std::fs::create_dir_all(copies.join(deep).join("d/".repeat(3 * DEPTH_MAX))).unwrap();
        }
        let into = Dir::open(&copies).unwrap();
        copy_all(&own, &["kept".into()], &into, &copies).unwrap();
        assert_eq!(into.names().unwrap(), ["kept"]);
        let kept = into.folder(OsStr::new("kept")).unwrap();
        assert_eq!(kept.names().unwrap(), [skill::FILE]);
    }

    /// A copy whose `SKILL.md` the harness gave another's name goes by its
    /// folder's: the harness reads the skills named and no other.
    #[test]
    fn a_copy_that_says_anothers_name_never_stops_a_start() {
        let base = link_test_kit::TempDir::new("skills-renamed-copies");
        let (own, copies) = (base.join("own"), base.join("copies"));
        skill_at(&own.join("skills/kept"), "kept", "Kept.");
        skill_at(&copies.join("x"), "gone", "Another's name.");
        skill_at(&copies.join("y"), "kept", "A kept one's name.");
        let into = Dir::open(&copies).unwrap();
        copy_all(&own, &["kept".into()], &into, &copies).unwrap();
        assert_eq!(into.names().unwrap(), ["kept"]);
    }

    /// A skill goes by the name its `SKILL.md` says, whatever its folder is
    /// called: it's copied for the harness by it, and removed by it.
    #[test]
    fn a_skill_in_a_folder_of_another_name_goes_by_its_own() {
        let base = link_test_kit::TempDir::new("skills-other-folder");
        let (own, copies) = (base.join("own"), base.join("copies"));
        skill_at(&own.join("skills/notes-v2"), "notes", "Renamed by hand.");
        std::fs::create_dir_all(&copies).unwrap();
        let into = Dir::open(&copies).unwrap();
        let names: Vec<String> = list(&own).unwrap().into_iter().map(|s| s.name).collect();
        assert_eq!(names, ["notes"]);
        for _ in 0..2 {
            copy_all(&own, &names, &into, &copies).unwrap();
            assert_eq!(into.names().unwrap(), ["notes"]);
        }
        remove(&own, "notes").unwrap();
        assert!(!own.join("skills/notes-v2").exists());
    }

    /// A folder called by one name whose `SKILL.md` says another is that
    /// other skill: asked to remove the first, which isn't here, nothing
    /// goes, and the one there is named. One that says no name is removed
    /// by its folder's.
    #[test]
    fn removing_a_skill_never_takes_another_in_its_folder() {
        let base = link_test_kit::TempDir::new("skills-other-skill");
        let own = base.join("own");
        skill_at(&own.join("skills/notes"), "journal", "Renamed by hand.");
        let said = remove(&own, "notes").unwrap_err().to_string();
        assert!(own.join("skills/notes/SKILL.md").exists(), "{said}");
        assert!(said.contains("lnk agent skill remove journal"), "{said}");
        std::fs::write(own.join("skills/notes/SKILL.md"), "# Notes\n").unwrap();
        remove(&own, "notes").unwrap();
        assert!(!own.join("skills/notes").exists());
    }
}
