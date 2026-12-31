//! Who the agent is, both ways between Link's spec and a harness's own
//! files: its persona, its owner, its standing instructions and its
//! skills.
//!
//! Into a harness, Link hands them in [`Settings::identity`]
//! (`super::Settings`), and copies the agent's skills into the harness's
//! home at [`skills_relative`]; its adapter writes each text into a block of its
//! own files ([`write_block`]), the rest of each file as the harness or
//! its owner left it, and points the harness's skills at the copy.
//!
//! Out of one, the adapter answers `lnk-<name> state export` with what
//! the harness holds of its own in ASP's portable forms
//! ([`link_agent_state_protocol::State`]): its files' text outside Link's block
//! ([`outside_block`]) as one `AGENTS.md` ([`Identity::all`]), each
//! skill it made as an Agent Skills folder ([`skill_form`]), and its
//! memory as notes. Link takes each where the agent's spec has none
//! ([`Identity::of_agents_md`]), so a switch carries what the agent
//! became on the harness it leaves.

use std::ffi::{OsStr, OsString};
use std::io;
use std::path::{Component, Path, PathBuf};

use anyhow::Context;
use link_files::nofollow::{Copying, Dir, Kind, Links};

use serde::{Deserialize, Serialize};

pub mod memory;
mod skill_forms;
pub use skill_forms::{SKILL_FILE_MAX, SKILL_FILES_MAX, skill_form, skill_forms};

/// Where in a harness's home Link copies the agent's skills, a folder
/// per skill (`<name>/SKILL.md`), replaced whole at each start.
pub fn skills_relative() -> std::path::PathBuf {
    link_files::layout::Hidden::AgentPlaces
        .relative_to_home()
        .join("skills")
}

/// The line opening Link's block in a harness's file.
pub const BEGIN: &str = "<!-- link:begin: written by Link from the agent's spec at each start; \
                         change the agent's own instructions/ instead -->";

/// The line closing it.
pub const END: &str = "<!-- link:end -->";

/// The most of each text read or handed, in bytes: the spec's sections
/// are cut far below it.
pub const TEXT_MAX: usize = 256 << 10;

/// Who the agent is, as its spec says: each text the spec turns on,
/// read from the agent's own folder, and its skills' names.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Identity {
    /// Who it is (`instructions/persona.md`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub persona: Option<String>,
    /// Who its owner is (`instructions/owner.md`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner: Option<String>,
    /// What its owner tells it to be (`instructions/instruction.md`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub standing: Option<String>,
    /// Its skills, by name, copied to [`skills_relative`] in the harness's home.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub skills: Vec<String>,
}

impl Identity {
    /// The persona and owner as one Markdown text, each under its
    /// heading, for a harness that reads them from one file: none when
    /// neither is set.
    pub fn who(&self) -> Option<String> {
        sections(&[
            ("Who you are", self.persona.as_deref()),
            ("Your owner", self.owner.as_deref()),
        ])
    }

    /// The standing instructions as their owner wrote them: none when
    /// unset.
    pub fn instructions(&self) -> Option<String> {
        let text = self.standing.as_deref().map(str::trim)?;
        (!text.is_empty()).then(|| text.to_string())
    }

    /// Every text, for a harness that reads them all from one file: the
    /// standing instructions first, as written, then the persona and
    /// owner under their headings.
    pub fn all(&self) -> Option<String> {
        let parts: Vec<String> = [self.instructions(), self.who()]
            .into_iter()
            .flatten()
            .collect();
        (!parts.is_empty()).then(|| parts.join("\n\n"))
    }
}

/// What an adapter whose harness reads everything from one file writes
/// into Link's block of it: every text of `settings`' identity
/// ([`Identity::all`]), then each team it's on
/// ([`super::teams::section`]). None when it has neither.
pub fn block(settings: &super::Settings) -> Option<String> {
    let parts: Vec<String> = [
        settings.identity.as_ref().and_then(Identity::all),
        super::teams::section(settings.environment.as_ref()),
    ]
    .into_iter()
    .flatten()
    .collect();
    (!parts.is_empty()).then(|| parts.join("\n\n"))
}

/// The headings [`Identity::who`] puts the persona and owner under.
const HEADINGS: [&str; 2] = ["Who you are", "Your owner"];

impl Identity {
    /// The texts of `AGENTS.md` `text`, as [`Identity::all`] writes
    /// them: the persona and owner each under its heading; what's under
    /// neither is standing instructions, an `AGENTS.md` of a harness's
    /// own being what it was told to be.
    pub fn of_agents_md(text: &str) -> Self {
        let mut parts: [Vec<&str>; 3] = Default::default();
        let mut at = 2;
        for line in text.lines() {
            if let Some(i) = line
                .strip_prefix("## ")
                .and_then(|h| HEADINGS.iter().position(|known| *known == h.trim()))
            {
                at = i;
                continue;
            }
            parts[at].push(line);
        }
        let [persona, owner, standing] = parts.map(|lines| {
            let text = lines.join("\n");
            let text = text.trim();
            (!text.is_empty()).then(|| text.to_string())
        });
        Self {
            persona,
            owner,
            standing,
            skills: Vec::new(),
        }
    }
}

fn sections(parts: &[(&str, Option<&str>)]) -> Option<String> {
    let parts: Vec<String> = parts
        .iter()
        .filter_map(|(heading, text)| {
            let text = text.map(str::trim).filter(|t| !t.is_empty())?;
            Some(format!("## {heading}\n\n{text}"))
        })
        .collect();
    (!parts.is_empty()).then(|| parts.join("\n\n"))
}

/// `text` with Link's block replaced by `body`, or added first when it
/// has none; with no `body`, the block taken out. The rest stays as it
/// was. A block left open (a `BEGIN` with no `END`) runs to the end. A
/// marker in `body` is written as plain words, so the block ends where
/// Link ends it.
pub fn with_block(text: &str, body: Option<&str>) -> String {
    let (before, after) = match text.find(BEGIN) {
        Some(start) => {
            let rest = &text[start + BEGIN.len()..];
            let after = rest.find(END).map_or("", |end| &rest[end + END.len()..]);
            (&text[..start], after)
        }
        None => ("", text),
    };
    let (before, after) = (before.trim_end(), after.trim());
    let block = body.map(|body| {
        let body = body
            .replace(BEGIN, "(link:begin)")
            .replace(END, "(link:end)");
        format!("{BEGIN}\n{}\n{END}", body.trim())
    });
    let parts: Vec<&str> = [Some(before), block.as_deref(), Some(after)]
        .into_iter()
        .flatten()
        .filter(|p| !p.is_empty())
        .collect();
    match parts.is_empty() {
        true => String::new(),
        false => parts.join("\n\n") + "\n",
    }
}

/// `text` with Link's block's lines gone and what it held kept in its
/// place as the file's own: a harness's file written out of Link keeps
/// who the agent is, with nothing of Link's around it. Unchanged when it
/// holds no block.
pub fn unmarked(text: &str) -> String {
    let Some(start) = text.find(BEGIN) else {
        return text.to_string();
    };
    let rest = &text[start + BEGIN.len()..];
    let (body, after) = match rest.find(END) {
        Some(end) => (&rest[..end], &rest[end + END.len()..]),
        None => (rest, ""),
    };
    let parts: Vec<&str> = [text[..start].trim_end(), body.trim(), after.trim()]
        .into_iter()
        .filter(|p| !p.is_empty())
        .collect();
    match parts.is_empty() {
        true => String::new(),
        false => parts.join("\n\n") + "\n",
    }
}

/// `text` without Link's block, trimmed: what the harness or its owner
/// wrote. None when that's nothing.
pub fn outside_block(text: &str) -> Option<String> {
    let outside = with_block(text, None);
    let outside = outside.trim();
    (!outside.is_empty()).then(|| outside.to_string())
}

/// What Link's block of `text` holds, trimmed: none without a block, or
/// with an empty one.
pub fn inside_block(text: &str) -> Option<&str> {
    let start = text.find(BEGIN)? + BEGIN.len();
    let rest = &text[start..];
    let inside = rest[..rest.find(END).unwrap_or(rest.len())].trim();
    (!inside.is_empty()).then_some(inside)
}

/// Writes Link's block of file `path` as [`with_block`] says, the file's
/// mode 600 and the rest of it kept, unless the rest is `taken`: what
/// came out of it into the agent's spec, now in the block. A file that
/// would be empty is removed. Unchanged: nothing written. An error for a
/// link, on the way to it too, or a file past [`TEXT_MAX`] twice over.
pub fn write_block(path: &Path, body: Option<&str>, taken: Option<&str>) -> anyhow::Result<()> {
    let (top, relative) = below(path)?;
    write_block_in(&top, &relative, body, taken)
}

/// [`write_block`], of file `relative` in folder `top`, a folder of
/// Link's own.
pub fn write_block_in(
    top: &Path,
    relative: &Path,
    body: Option<&str>,
    taken: Option<&str>,
) -> anyhow::Result<()> {
    let old = read_in(top, relative)?.unwrap_or_default();
    let came_out =
        outside_block(&old).is_some_and(|own| Some(own.as_str()) == taken.map(str::trim));
    let new = with_block(if came_out { "" } else { &old }, body);
    if new == old {
        return Ok(());
    }
    if new.is_empty() {
        let (folder, name) = parent(top, relative, None)?;
        return match folder.remove_file(&name) {
            Err(err) if err.kind() != io::ErrorKind::NotFound => Err(err.into()),
            _ => Ok(()),
        };
    }
    write_in(top, relative, new.as_bytes())
}

/// Writes `text` as file `path`'s own, what came in from another
/// harness: Link's block in it kept as it is.
pub fn write_outside(path: &Path, text: &str) -> anyhow::Result<()> {
    let (top, relative) = below(path)?;
    let old = read_in(&top, &relative)?.unwrap_or_default();
    write_in(
        &top,
        &relative,
        with_block(text, inside_block(&old)).as_bytes(),
    )
}

/// Writes file `relative` in folder `top` whole, mode 600, its folders
/// made where they're missing and none reached through a link.
pub fn write_in(top: &Path, relative: &Path, bytes: &[u8]) -> anyhow::Result<()> {
    write_mode(top, relative, bytes, 0o600)
}

/// [`write_in`], with mode `mode`.
fn write_mode(top: &Path, relative: &Path, bytes: &[u8], mode: u32) -> anyhow::Result<()> {
    let written = parent(top, relative, Some(0o755))
        .and_then(|(folder, name)| folder.write_whole(&name, bytes, mode));
    written.with_context(|| format!("writing {}", top.join(relative).display()))
}

/// Each skill folder in `from`, a folder Link copied the agent's skills
/// to, copied into `to`, a harness's own skills folder, where none of its
/// name is already: a harness written out of Link keeps the agent's skills
/// as its own. Nothing where `from` holds none. Links are left out. A `to`
/// behind a link is somewhere else, so none is copied, and that's said.
pub fn own_skills(from: &Path, to: &Path) -> anyhow::Result<()> {
    let skills = match folder(from, None) {
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(()),
        opened => opened.with_context(|| format!("opening {}", from.display()))?,
    };
    for name in skills.names()? {
        if skills.kind(&name)? != Kind::Folder {
            continue;
        }
        let skill = skills.folder(&name)?;
        if !is_skill(&skill) {
            continue;
        }
        let into = match folder(to, Some(0o755)) {
            Err(err) if super::home_files::elsewhere(&err) => {
                let what = format!("copy the skills in {} to {}", from.display(), to.display());
                link_format::Reported::reported(Err::<(), _>(err), &what);
                return Ok(());
            }
            opened => opened.with_context(|| format!("opening {}", to.display()))?,
        };
        match into.stat(&name) {
            Err(err) if err.kind() == io::ErrorKind::NotFound => {}
            there => {
                there?;
                continue;
            }
        }
        skill
            .copy_into(
                &into.create_new_folder(&name, 0o700)?,
                &Copying::private(Links::LeaveOut),
            )
            .with_context(|| format!("copying {}", from.join(&name).display()))?;
    }
    Ok(())
}

/// Puts the skills Link copied to [`skills_relative`] in `home` where a
/// harness that takes no other folder looks: a link to each of `names` in its
/// own `skills`, and none to one that's gone. What else is there stays, and
/// keeps its name.
pub fn link_skills(home: &Path, skills: &Path, names: &[String]) -> anyhow::Result<()> {
    let from = home.join(skills_relative());
    // A link its agent put there leads out of the harness's own folder: the
    // folder takes its place, and what the link leads to stays.
    let (top, relative) = below(skills)?;
    match parent(&top, &relative, None).and_then(|(dir, name)| Ok((dir.kind(&name)?, dir, name))) {
        Ok((Kind::Link, ..)) if names.is_empty() => return Ok(()),
        Ok((Kind::Link, dir, name)) => dir.remove_file(&name)?,
        Ok(_) => {}
        Err(err) if err.kind() == io::ErrorKind::NotFound => {}
        Err(err) => return Err(err.into()),
    }
    let dir = match folder(skills, (!names.is_empty()).then_some(0o755)) {
        Err(err) if names.is_empty() && err.kind() == io::ErrorKind::NotFound => return Ok(()),
        dir => dir?,
    };
    for name in dir.names()? {
        if dir.kind(&name)? == Kind::Link && dir.read_link(&name)?.starts_with(&from) {
            dir.remove_file(&name)?;
        }
    }
    for name in names {
        match dir.symlink(&from.join(name), name.as_ref()) {
            Err(err) if err.kind() == io::ErrorKind::AlreadyExists => {}
            linked => linked?,
        }
    }
    Ok(())
}

/// Whether the open folder `dir` holds a skill's own file.
fn is_skill(dir: &Dir) -> bool {
    dir.kind(OsStr::new(link_harness_wire::skill::FILE))
        .is_ok_and(|kind| kind == Kind::File)
}

/// Writes Agent Skills folder `skill` under `root`: a name or a file's
/// path that would leave its folder is refused.
pub fn write_skill(
    root: &Path,
    skill: &link_agent_state_protocol::forms::Skill,
) -> anyhow::Result<()> {
    let plain = |path: &str| {
        let path = Path::new(path);
        !path.as_os_str().is_empty()
            && path
                .components()
                .all(|c| matches!(c, std::path::Component::Normal(_)))
    };
    anyhow::ensure!(
        plain(&skill.name) && !skill.name.contains('/'),
        "skill {:?} isn't a folder's name",
        skill.name
    );
    let folder = root.join(&skill.name);
    for (path, text) in &skill.files {
        anyhow::ensure!(
            plain(path),
            "skill {}'s {path:?} leaves its folder",
            skill.name
        );
        let (top, relative) = below(&folder.join(path))?;
        // Its form says nothing of a mode: a script says it's one itself.
        let mode = match link_harness_wire::skill::runs(text) {
            true => 0o700,
            false => 0o600,
        };
        write_mode(&top, &relative, text.as_bytes(), mode)?;
    }
    Ok(())
}

/// The folder of Link's own `path` lies in, and the way to it from there:
/// Link's folder, this machine's or the person's home, the nearest. No
/// sandbox writes above those, so a link leading to one is the person's
/// or the system's and is followed; everything past it is opened a name
/// at a time, never through a link. A path in none of them starts at its
/// first folder in `/`, which only the system makes.
fn below(path: &Path) -> io::Result<(PathBuf, PathBuf)> {
    let path = std::path::absolute(path)?;
    // One that can't be told here (no `HOME`) holds no path to find.
    let tops = [
        link_files::try_link_dir(),
        link_files::try_installation_dir(),
        link_files::try_home_dir(),
    ];
    let nearest = tops
        .into_iter()
        .flatten()
        .filter(|top| path.starts_with(top))
        .max_by_key(|top| top.components().count());
    let top = nearest.unwrap_or_else(|| {
        let mut parts = path.components();
        let first: PathBuf = parts.by_ref().take(2).collect();
        match parts.next() {
            Some(_) => first,
            None => PathBuf::from("/"),
        }
    });
    let relative = path.strip_prefix(&top).unwrap_or(&path).to_path_buf();
    Ok((top, relative))
}

/// The folder holding `relative` in folder `top`, opened to pass through,
/// and its name there: each folder on the way opened from the one holding
/// it, a link refused, and made with mode `make` first where that's given.
fn parent(top: &Path, relative: &Path, make: Option<u32>) -> io::Result<(Dir, OsString)> {
    let mut names = Vec::new();
    for part in relative.components() {
        match part {
            Component::Normal(name) => names.push(name),
            Component::CurDir => {}
            _ => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    format!("{} leaves its folder", relative.display()),
                ));
            }
        }
    }
    let name = names
        .pop()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "no file is named"))?;
    let mut dir = Dir::open_passing(top)?;
    for part in names {
        dir = match (dir.passing(part, false, 0), make) {
            (Err(err), Some(mode)) if err.kind() == io::ErrorKind::NotFound => {
                dir.passing(part, true, mode)?
            }
            (opened, _) => opened?,
        };
    }
    // Written to a folder is read too, to put on disk what changed in it.
    if make.is_some() {
        dir = dir.readable()?;
    }
    Ok((dir, name.to_owned()))
}

/// The folder at `path`, open, no link followed below Link's own folders
/// ([`below`]), made with mode `make` first where that's given.
fn folder(path: &Path, make: Option<u32>) -> io::Result<Dir> {
    let (top, relative) = below(path)?;
    if relative.as_os_str().is_empty() {
        return Dir::open(&top);
    }
    let (dir, name) = parent(&top, &relative, make)?;
    match (dir.folder(&name), make) {
        (Err(err), Some(mode)) if err.kind() == io::ErrorKind::NotFound => {
            dir.create_folder(&name, mode)
        }
        (opened, _) => opened,
    }
}

/// File `path`'s text, never through a link, on the way to it either;
/// none when there's none. A pipe is refused without waiting on it, and
/// what's checked is the file that's read.
pub fn read(path: &Path) -> anyhow::Result<Option<String>> {
    let (top, relative) = below(path)?;
    read_in(&top, &relative)
}

/// [`read`], of file `relative` in folder `top`, a folder of Link's own: a
/// link at `top` alone is followed.
pub fn read_in(top: &Path, relative: &Path) -> anyhow::Result<Option<String>> {
    let max = 2 * TEXT_MAX as u64;
    let bytes = parent(top, relative, None).and_then(|(folder, name)| folder.read(&name, max));
    match bytes {
        Ok(bytes) => Ok(Some(String::from_utf8_lossy(&bytes).into_owned())),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(err) => Err(err).with_context(|| {
            format!(
                "{} isn't a file Link reads: a link, a folder or past {max} bytes. Put a plain file no longer than that there, or nothing, then try again",
                top.join(relative).display()
            )
        }),
    }
}

/// The folders under `root` holding a `SKILL.md`, at any depth, relative
/// to `home`; those named in `skip` (each folder's name) and anything
/// under a folder starting with `.` left out. No link is followed.
pub fn skill_folders(home: &Path, root: &Path, skip: &[String]) -> Vec<String> {
    /// One handle is held for each folder on the way down.
    fn walk(dir: &Dir, at: &Path, depth: u32, skip: &[String], found: &mut Vec<PathBuf>) {
        for name in dir.names().into_iter().flatten() {
            let shown = name.to_string_lossy();
            if shown.starts_with('.') || skip.iter().any(|skip| *skip == *shown) {
                continue;
            }
            let Ok(inside) = dir.folder(&name) else {
                continue;
            };
            let path = at.join(&name);
            if is_skill(&inside) {
                found.push(path);
            } else if depth < 4 {
                walk(&inside, &path, depth + 1, skip, found);
            }
        }
    }
    let mut found = Vec::new();
    if let Ok(dir) = folder(root, None) {
        walk(&dir, root, 0, skip, &mut found);
    }
    let mut found: Vec<String> = found
        .iter()
        .filter_map(|path| path.strip_prefix(home).ok())
        .map(|relative| relative.display().to_string())
        .collect();
    found.sort();
    found
}

/// File `path` as a note of the agent's memory, by `name`, its source
/// the harness's (`hermes:MEMORY.md`): none when it's missing or empty.
pub fn note(
    path: &Path,
    name: &str,
    adapter: &str,
) -> anyhow::Result<Option<link_agent_state_protocol::forms::Note>> {
    Ok(read(path)?.filter(|t| !t.trim().is_empty()).map(|text| {
        link_agent_state_protocol::forms::Note {
            path: name.to_string(),
            text,
            source: Some(format!("{adapter}:{name}")),
            deleted: false,
        }
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_harness_s_own_skills_folder_holds_the_agent_s_too() {
        let home = link_test_kit::TempDir::new("identity-skills");
        for name in ["one", "two", "theirs"] {
            let skill = home.join(skills_relative()).join(name);
            std::fs::create_dir_all(&skill).unwrap();
            std::fs::write(skill.join("SKILL.md"), "Link's").unwrap();
        }
        let skills = home.join("harness/skills");
        let names = |names: &[&str]| names.iter().map(ToString::to_string).collect::<Vec<_>>();
        link_skills(&home, &skills, &names(&[])).unwrap();
        assert!(!skills.exists());
        std::fs::create_dir_all(skills.join("theirs")).unwrap();
        std::fs::write(skills.join("theirs/SKILL.md"), "its own").unwrap();
        let text = |name: &str| std::fs::read_to_string(skills.join(name).join("SKILL.md"));
        link_skills(&home, &skills, &names(&["one", "theirs"])).unwrap();
        assert_eq!(text("one").unwrap(), "Link's");
        assert_eq!(text("theirs").unwrap(), "its own");
        link_skills(&home, &skills, &names(&["two"])).unwrap();
        assert!(text("one").is_err() && text("two").is_ok() && text("theirs").is_ok());
        assert!(std::fs::symlink_metadata(skills.join("one")).is_err());
        // The agent put a link there: what it leads to is left alone.
        let elsewhere = home.join("elsewhere");
        std::fs::rename(&skills, &elsewhere).unwrap();
        std::os::unix::fs::symlink(&elsewhere, &skills).unwrap();
        link_skills(&home, &skills, &names(&[])).unwrap();
        link_skills(&home, &skills, &names(&["one"])).unwrap();
        assert_eq!(text("one").unwrap(), "Link's");
        assert!(elsewhere.join("theirs/SKILL.md").exists() && !elsewhere.join("one").exists());
    }

    /// A link anywhere on the way to a file below the home is refused, the
    /// file's own name or a folder's, and so are a pipe, without waiting on
    /// it, and a file too large.
    #[test]
    fn nothing_is_read_through_a_link() {
        let dir = link_test_kit::TempDir::new("identity-links");
        let outside = dir.join("outside");
        std::fs::create_dir(&outside).unwrap();
        std::fs::write(outside.join("persona.md"), "theirs").unwrap();
        let own = dir.join("own");
        std::fs::create_dir_all(own.join("real")).unwrap();
        std::fs::write(own.join("real/persona.md"), "mine").unwrap();
        assert_eq!(
            read(&own.join("real/persona.md")).unwrap().as_deref(),
            Some("mine")
        );
        std::os::unix::fs::symlink(&outside, own.join("linked")).unwrap();
        std::os::unix::fs::symlink(outside.join("persona.md"), own.join("persona.md")).unwrap();
        for refused in ["linked/persona.md", "persona.md", "real"] {
            assert!(read(&own.join(refused)).is_err(), "{refused}");
        }
        assert!(write_block(&own.join("linked/persona.md"), Some("Ours."), None).is_err());
        assert!(write_outside(&own.join("linked/new.md"), "Ours.").is_err());
        assert_eq!(
            std::fs::read_to_string(outside.join("persona.md")).unwrap(),
            "theirs"
        );
        assert!(!outside.join("new.md").exists());
        let pipe = own.join("pipe");
        let name = std::ffi::CString::new(pipe.to_str().unwrap()).unwrap();
        // SAFETY: a valid C string.
        assert_eq!(unsafe { libc::mkfifo(name.as_ptr(), 0o600) }, 0);
        assert!(read(&pipe).is_err());
        std::fs::write(own.join("large.md"), vec![b'a'; 2 * TEXT_MAX + 1]).unwrap();
        let said = format!("{:#}", read(&own.join("large.md")).unwrap_err());
        assert!(said.contains("Put a plain file"), "{said}");
        assert_eq!(read(&own.join("none/none.md")).unwrap(), None);
    }

    /// A file exchanged with a link while it's read gives its own text or a
    /// refusal, never the text of the file the link names.
    #[test]
    fn a_file_exchanged_with_a_link_never_gives_the_links_text() {
        use std::sync::atomic::{AtomicBool, Ordering};
        let dir = link_test_kit::TempDir::new("identity-exchanged");
        std::fs::write(dir.join("outside.md"), "theirs").unwrap();
        let own = dir.join("persona.md");
        let done = AtomicBool::new(false);
        std::thread::scope(|scope| {
            scope.spawn(|| {
                while !done.load(Ordering::Relaxed) {
                    let next = dir.join("next");
                    std::fs::write(&next, "mine").unwrap();
                    std::fs::rename(&next, &own).unwrap();
                    std::os::unix::fs::symlink(dir.join("outside.md"), &next).unwrap();
                    std::fs::rename(&next, &own).unwrap();
                }
            });
            let read: Vec<String> = (0..20_000)
                .filter_map(|_| read(&own).ok().flatten())
                .collect();
            done.store(true, Ordering::Relaxed);
            assert!(!read.iter().any(|text| text.contains("theirs")));
        });
    }

    /// A skill whose files lie past a link, or whose folder is one, gives
    /// none of them, and exporting skills copies none.
    #[test]
    fn a_skills_linked_files_are_left_out() {
        let dir = link_test_kit::TempDir::new("identity-skill-links");
        let outside = dir.join("outside");
        std::fs::create_dir(&outside).unwrap();
        let text = "---\nname: tidy\ndescription: Tidies.\n---\nTidy.\n";
        std::fs::write(outside.join("SKILL.md"), text).unwrap();
        std::fs::write(outside.join("key.txt"), "theirs").unwrap();
        let tidy = dir.join("skills/tidy");
        std::fs::create_dir_all(tidy.join("more")).unwrap();
        std::fs::write(tidy.join("SKILL.md"), text).unwrap();
        std::fs::write(tidy.join("more/how.md"), "mine").unwrap();
        std::os::unix::fs::symlink(&outside, tidy.join("linked")).unwrap();
        std::os::unix::fs::symlink(outside.join("key.txt"), tidy.join("key.txt")).unwrap();
        std::os::unix::fs::symlink(&outside, dir.join("skills/whole")).unwrap();
        let skills = dir.join("skills");
        assert_eq!(skill_folders(&dir, &skills, &[]), ["skills/tidy"]);
        let form = skill_form(&tidy).unwrap();
        let files: Vec<&str> = form.files.keys().map(String::as_str).collect();
        assert_eq!(files, ["SKILL.md", "more/how.md"]);
        assert!(skill_form(&skills.join("whole")).is_none());
        let to = dir.join("to");
        own_skills(&skills, &to).unwrap();
        assert!(to.join("tidy/more/how.md").is_file());
        for gone in ["whole", "tidy/linked", "tidy/key.txt"] {
            assert!(to.join(gone).symlink_metadata().is_err(), "{gone}");
        }
    }

    #[test]
    fn a_block_goes_first_and_keeps_the_rest() {
        let text = with_block("Their own.\n", Some("Who you are: test."));
        assert_eq!(
            text,
            format!("{BEGIN}\nWho you are: test.\n{END}\n\nTheir own.\n")
        );
        assert_eq!(outside_block(&text).as_deref(), Some("Their own."));
    }

    #[test]
    fn a_block_is_replaced_in_place_and_taken_out() {
        let text = format!("Above.\n\n{BEGIN}\nold\n{END}\n\nBelow.\n");
        let replaced = with_block(&text, Some("new"));
        assert_eq!(
            replaced,
            format!("Above.\n\n{BEGIN}\nnew\n{END}\n\nBelow.\n")
        );
        assert_eq!(with_block(&replaced, None), "Above.\n\nBelow.\n");
        assert_eq!(with_block(&format!("{BEGIN}\nonly\n{END}\n"), None), "");
        assert_eq!(outside_block(&format!("{BEGIN}\nonly\n{END}\n")), None);
    }

    #[test]
    fn a_block_unmarked_keeps_what_it_held_as_the_files_own() {
        let text = format!("# Mine\n\n{BEGIN}\nBe brief.\n{END}\n\nAfter.\n");
        assert_eq!(unmarked(&text), "# Mine\n\nBe brief.\n\nAfter.\n");
        assert_eq!(unmarked("no block\n"), "no block\n");
        // Left open: what follows is the block's.
        assert_eq!(unmarked(&format!("{BEGIN}\nBe brief.\n")), "Be brief.\n");
    }

    #[test]
    fn a_block_left_open_runs_to_the_end() {
        assert_eq!(
            with_block(&format!("Mine.\n{BEGIN}\nhalf"), None),
            "Mine.\n"
        );
    }

    /// A file an earlier start wrote holds Link's block under the mark it
    /// has always had: the block is replaced, never kept as the owner's
    /// text beside a second.
    #[test]
    fn a_block_an_earlier_start_wrote_is_replaced() {
        let earlier = "<!-- link:begin: written by Link from the agent's spec at each start; \
                       change the agent's own instructions/ instead -->\nBe brief.\n\
                       <!-- link:end -->\n\nMine.\n";
        let written = with_block(earlier, Some("Be thorough."));
        assert_eq!(written.matches("link:begin").count(), 1, "{written}");
        assert!(!written.contains("Be brief."), "{written}");
        assert!(written.contains("Be thorough.") && written.contains("Mine."));
    }

    /// With no tool or team on, a harness from outside Link is given the
    /// owner's instructions as written, and no word of Link's.
    #[test]
    fn a_block_of_instructions_alone_is_the_owners_text() {
        let settings = crate::harness::Settings {
            identity: Some(Identity {
                standing: Some("You keep my bees.".into()),
                ..Default::default()
            }),
            environment: Some(Default::default()),
            ..Default::default()
        };
        assert_eq!(block(&settings).as_deref(), Some("You keep my bees."));
        let written = with_block("", block(&settings).as_deref());
        assert_eq!(written, format!("{BEGIN}\nYou keep my bees.\n{END}\n"));
    }

    #[test]
    fn the_texts_go_under_their_headings() {
        let identity = Identity {
            persona: Some("test-persona".into()),
            owner: None,
            standing: Some(" \n".into()),
            skills: vec![],
        };
        assert_eq!(
            identity.who().as_deref(),
            Some("## Who you are\n\ntest-persona")
        );
        assert_eq!(identity.instructions(), None);
        assert_eq!(Identity::default().all(), None);
    }

    #[test]
    fn writing_a_block_keeps_the_file_and_removes_an_empty_one() {
        let dir = link_test_kit::TempDir::new("identity");
        let path = dir.path().join("SOUL.md");
        std::fs::write(&path, "Theirs.\n").unwrap();
        write_block(&path, Some("Ours."), None).unwrap();
        assert!(read(&path).unwrap().unwrap().ends_with("Theirs.\n"));
        write_block(&path, None, None).unwrap();
        assert_eq!(read(&path).unwrap().as_deref(), Some("Theirs.\n"));
        let only = dir.path().join("AGENTS.md");
        write_block(&only, Some("Ours."), None).unwrap();
        write_block(&only, None, None).unwrap();
        assert!(!only.exists());
        std::fs::write(&path, "Call me Ada.\n").unwrap();
        write_block(
            &path,
            Some("## Who you are\n\nCall me Ada."),
            Some("Call me Ada.\n"),
        )
        .unwrap();
        assert_eq!(
            outside_block(&read(&path).unwrap().unwrap()),
            None,
            "taken, it isn't twice"
        );
    }

    #[test]
    fn a_link_is_never_read() {
        let dir = link_test_kit::TempDir::new("identity");
        std::fs::write(dir.path().join("elsewhere"), "secret").unwrap();
        std::os::unix::fs::symlink(dir.path().join("elsewhere"), dir.path().join("SOUL.md"))
            .unwrap();
        assert!(read(&dir.path().join("SOUL.md")).is_err());
        assert!(write_block(&dir.path().join("SOUL.md"), Some("x"), None).is_err());
    }

    #[test]
    fn an_agents_md_gives_back_the_texts_under_their_headings() {
        let who = Identity {
            persona: Some("test-persona".into()),
            owner: Some("test-owner".into()),
            standing: Some("test-standing".into()),
            skills: vec![],
        };
        assert_eq!(Identity::of_agents_md(&who.all().unwrap()), who);
        let theirs = Identity::of_agents_md("# Rules\n\nBe kind.\n");
        assert_eq!(theirs.standing.as_deref(), Some("# Rules\n\nBe kind."));
        assert_eq!((theirs.persona, theirs.owner), (None, None));
    }

    #[test]
    fn skills_are_found_by_their_file_and_skipped_by_name() {
        let home = link_test_kit::TempDir::new("identity-skills");
        let root = home.path().join(".hermes/skills");
        for skill in ["notes/summarize", "plain", "bundled", ".hub/hidden"] {
            std::fs::create_dir_all(root.join(skill)).unwrap();
            std::fs::write(root.join(skill).join("SKILL.md"), "---\n").unwrap();
        }
        assert_eq!(
            skill_folders(home.path(), &root, &["bundled".into()]),
            [".hermes/skills/notes/summarize", ".hermes/skills/plain"]
        );
    }

    /// A harness's skills folder left as a link out of its home, or below
    /// one, takes none of the agent's skills there.
    #[test]
    fn a_linked_skills_folder_takes_no_skill() {
        let dir = link_test_kit::TempDir::new("skills-linked");
        let (from, elsewhere) = (dir.join("from"), dir.join("elsewhere"));
        std::fs::create_dir_all(from.join("notes")).unwrap();
        std::fs::write(from.join("notes/SKILL.md"), "Take notes.").unwrap();
        std::fs::create_dir(&elsewhere).unwrap();
        for (home, link) in [("one", "workspace/skills"), ("two", "workspace")] {
            let home = dir.join(home);
            let link = home.join(link);
            std::fs::create_dir_all(link.parent().unwrap()).unwrap();
            std::os::unix::fs::symlink(&elsewhere, &link).unwrap();
            own_skills(&from, &home.join("workspace/skills")).unwrap();
        }
        assert_eq!(std::fs::read_dir(&elsewhere).unwrap().count(), 0);
    }
}
