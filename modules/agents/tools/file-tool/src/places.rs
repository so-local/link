//! Where a call's path is: its parts, the team it's of, and the folder
//! opened on the way to it, never through a link.

use super::*;

/// The parts of `path`, as the model gives it: relative, without `..`.
pub(super) fn parts(path: &str) -> anyhow::Result<Vec<String>> {
    let relative = Path::new(path);
    ensure!(
        !path.is_empty()
            && relative
                .components()
                .all(|c| matches!(c, Component::Normal(_) | Component::CurDir)),
        "{path:?} isn't a path in your files folder: give it relative, as 'work/plan.md'"
    );
    Ok(relative
        .components()
        .filter_map(|c| match c {
            Component::Normal(part) => Some(part.to_string_lossy().into_owned()),
            _ => None,
        })
        .collect())
}

/// `path` as the model gave it, made relative where it's absolute and
/// in a folder the tool shows: a team's shared folder, where it is on
/// this machine (`/home/me/Link/Teams/news/shared/x.md`), as its
/// `teams/<team>/` (`teams/news/shared/x.md`), and the files folder's
/// Home as its own path. One naming the agent's own folders (its
/// instructions, skills or chats, which a relative path reaches by name)
/// stays as given, as does any other: refused by [`parts`]. A path from
/// `~/`, as instructions write one, is from your home folder.
pub(super) fn given(files: &Files, path: &str) -> String {
    given_from(files, path, &link_files::home_dir())
}

/// [`given`], `~/` being `home`.
fn given_from(files: &Files, path: &str, home: &Path) -> String {
    let expanded;
    let at = match path.strip_prefix("~/") {
        Some(rest) => {
            expanded = home.join(rest);
            expanded.as_path()
        }
        None => Path::new(path),
    };
    if !at.is_absolute() {
        return path.to_string();
    }
    let joined = |top: String, rest: &Path| match rest.as_os_str().is_empty() {
        true => top,
        false => format!("{top}/{}", rest.display()),
    };
    for team in &files.teams {
        if let Ok(rest) = at.strip_prefix(&team.root) {
            return joined(format!("{}/{}", team_paths(), team.name), rest);
        }
    }
    if let Ok(rest) = at.strip_prefix(&files.folder.home) {
        let top = rest
            .components()
            .next()
            .map(|c| c.as_os_str().to_string_lossy().into_owned());
        let own = top.as_deref().is_some_and(|top| {
            link_agent_contract::folder::seen_collection(top).is_some() || top == team_paths()
        });
        if !own {
            return match rest.as_os_str().is_empty() {
                true => ".".into(),
                false => rest.display().to_string(),
            };
        }
    }
    path.to_string()
}

/// The owner's folder `path` is in, given as `~/Downloads/x` or by its
/// absolute path, and the rest of it there: only parts that are names,
/// never `..`.
fn yours_of<'a>(files: &'a Files, path: &str) -> Option<(&'a Yours, Vec<String>)> {
    let home = link_files::home_dir();
    let at = match path.strip_prefix("~/") {
        Some(rest) => home.join(rest),
        None => PathBuf::from(path),
    };
    if !at.is_absolute() || at.components().any(|c| matches!(c, Component::ParentDir)) {
        return None;
    }
    files.yours.iter().find_map(|yours| {
        let rest = at.strip_prefix(&yours.root).ok()?;
        let parts = rest
            .components()
            .filter_map(|c| match c {
                Component::Normal(part) => Some(part.to_string_lossy().into_owned()),
                _ => None,
            })
            .collect();
        Some((yours, parts))
    })
}

/// A place in the owner's folder `yours`, shown as `path` was given.
fn yours_place(yours: &Yours, parts: Vec<String>) -> Place {
    Place {
        root: yours.root.clone(),
        shown: format!("{}/", yours.root.display()),
        parts,
    }
}

/// The team `path` is in (`teams/<team>/...`), and the rest of it there.
fn team_of<'a>(files: &'a Files, path: &str) -> anyhow::Result<Option<(&'a Team, Vec<String>)>> {
    let parts = parts(path)?;
    let team = match parts.as_slice() {
        [top, name, ..] if *top == team_paths() => files.teams.iter().find(|t| t.name == *name),
        _ => None,
    };
    Ok(team.map(|team| (team, parts[2..].to_vec())))
}

/// A path the model gave, where it is: `parts` under `root`, a folder
/// of Link's own (the files folder, the agent's own, a team's), shown to
/// the model after `shown` (a team's `teams/<team>/`). Opened a folder
/// at a time from the one before, never through a link, so a link
/// swapped in for a folder after a check is refused, not followed.
pub(super) struct Place {
    pub(super) root: PathBuf,
    pub(super) shown: String,
    pub(super) parts: Vec<String>,
}

impl Place {
    /// Its first `n` parts, as the model sees them.
    pub(super) fn shown(&self, n: usize) -> String {
        format!("{}{}", self.shown, self.parts[..n].join("/"))
    }

    /// The folder its first `n` parts are, each opened from the one
    /// before, a link refused; `make`: each missing one made. Its root is
    /// opened only to pass through, since a sandbox may grant only the
    /// folders in it (an agent's `agent/`, whose `skills/` it reads), and
    /// read only when it's the folder asked for.
    fn open(&self, n: usize, make: bool) -> anyhow::Result<Dir> {
        let root = Dir::open_passing(&self.root).and_then(|root| match n {
            0 => root.readable(),
            _ => Ok(root),
        });
        let mut dir = root.with_context(|| {
            format!(
                "opening {}",
                match self.shown.is_empty() {
                    true => "your files folder".to_string(),
                    false => self.shown.clone(),
                }
            )
        })?;
        for (i, part) in self.parts[..n].iter().enumerate() {
            let name = OsStr::new(part);
            let next = match make {
                true => dir.create_folder(name, 0o777),
                false => dir.folder(name),
            };
            dir = next.map_err(|e| self.refused(&dir, i, e))?;
        }
        Ok(dir)
    }

    /// The folder it is.
    pub(super) fn folder(&self) -> anyhow::Result<Dir> {
        self.open(self.parts.len(), false)
    }

    /// The folder it's in, opened, and its last part, never a link;
    /// `make`: the folders on the way made.
    pub(super) fn parent(&self, make: bool) -> anyhow::Result<(Dir, &OsStr)> {
        let n = self.parts.len();
        let last = self
            .parts
            .last()
            .with_context(|| format!("{} isn't a file", self.shown(n)))?;
        let dir = self.open(n - 1, make)?;
        let name = OsStr::new(last);
        if let Ok(Kind::Link) = dir.kind(name) {
            bail!("{} is a link, which file doesn't follow", self.shown(n));
        }
        Ok((dir, name))
    }

    /// Why part `n` wasn't opened in `dir`: a link, which file never
    /// follows; missing; or `err`.
    fn refused(&self, dir: &Dir, n: usize, err: std::io::Error) -> anyhow::Error {
        let shown = self.shown(n + 1);
        match dir.kind(OsStr::new(&self.parts[n])) {
            Ok(Kind::Link) => anyhow!("{shown} is a link, which file doesn't follow"),
            Err(_) => anyhow!("no file {}", self.shown(self.parts.len())),
            Ok(_) => anyhow::Error::new(err).context(format!("opening {shown}")),
        }
    }
}

/// Path `path` in the files folder, or a team's, as the model gives it:
/// relative, without `..`, and with no link on the way, which it never
/// follows; in a team's, only what the agent's granted of it. Routed by
/// its parsed parts, so `./instructions/x.md` and `.//instructions/x.md`
/// are both the agent's own `instructions/`.
pub(super) fn inside(files: &Files, path: &str) -> anyhow::Result<Place> {
    if let Some((yours, parts)) = yours_of(files, path) {
        return Ok(yours_place(yours, parts));
    }
    let path = &given(files, path);
    outside(files, path, "read")?;
    if let Some((team, rest)) = team_of(files, path)? {
        ensure!(
            team.reaches(rest.first().map(String::as_str), false),
            "you may reach only {} of team {}'s folder: {path} isn't",
            team.granted(),
            team.name
        );
        return Ok(Place {
            root: team.root.clone(),
            shown: format!("{}/{}/", team_paths(), team.name),
            parts: rest,
        });
    }
    let parts = parts(path)?;
    Ok(Place {
        root: files
            .own_of(&parts)
            .unwrap_or(&files.folder.home)
            .to_path_buf(),
        shown: String::new(),
        parts,
    })
}

/// Refuses `path` when [`given`] left it absolute outside the files
/// folder: in no folder the agent was given, which its owner may grant to
/// `verb` (read or write), as a refused program names its toolchain's grant.
fn outside(files: &Files, path: &str, verb: &str) -> anyhow::Result<()> {
    let at = Path::new(path);
    if !at.is_absolute() || at.starts_with(&files.folder.home) {
        return Ok(());
    }
    let folder = at.parent().unwrap_or(at).display();
    Err(link_format::refused(anyhow::anyhow!(
        "{path:?} isn't in your files folder or a folder you were given: give it relative, as \
         'work/plan.md', or ask your owner, who grants its folder with lnk agent permission \
         add --files.{verb} {folder}"
    )))
}

/// Path `path`, in a folder the agent may write: a team's as its grants
/// say, else Home's or its own folder's as [`home_writable`] says.
pub(super) fn writable(files: &Files, path: &str) -> anyhow::Result<Place> {
    if let Some((yours, parts)) = yours_of(files, path) {
        ensure!(
            yours.write && !parts.is_empty(),
            "you may only read in {}: {path} isn't a file you may write",
            yours.root.display()
        );
        refuse_dot_files(&parts, path)?;
        return Ok(yours_place(yours, parts));
    }
    let path = &given(files, path);
    outside(files, path, "write")?;
    let parts = parts(path)?;
    refuse_dot_files(&parts, path)?;
    if let Some((team, rest)) = team_of(files, path)? {
        let top = rest.first().map(String::as_str);
        ensure!(
            rest.len() > usize::from(!team.write.iter().any(|n| n == WHOLE))
                && team.reaches(top, true),
            "you may write only in {} of team {}'s folder: {path} isn't",
            team.granted(),
            team.name
        );
        return Ok(Place {
            root: team.root.clone(),
            shown: format!("{}/{}/", team_paths(), team.name),
            parts: rest,
        });
    }
    home_writable(&files.write, &parts, path)?;
    inside(files, path)
}

/// Never a name a person's tools run outside the sandbox (`.git`,
/// `.envrc`, `.vscode`, `.idea`), at any depth, as the sandbox's
/// contract lists them.
fn refuse_dot_files(parts: &[String], path: &str) -> anyhow::Result<()> {
    if let Some(part) = parts
        .iter()
        .find(|part| link_sandbox_contract::dot_files::named(part))
    {
        bail!(
            "file doesn't write {path}: a person's tools run {part} outside your sandbox (git, \
             direnv or an editor), so it's never written in Link's folders"
        );
    }
    Ok(())
}

/// Never a file git would read as a repository's own, which makes its
/// folder one, whatever is beside it yet: `content`, what `path` would hold.
pub(super) fn refuse_repository(path: &str, content: &str) -> anyhow::Result<()> {
    let name = Path::new(path).file_name().and_then(OsStr::to_str);
    let made = name.filter(|name| {
        link_sandbox_contract::dot_files::makes_a_repository(name, content.as_bytes())
    });
    match made {
        Some(name) => bail!(
            "file doesn't write this to {path}: a file named {name} that names a branch or a \
             commit makes its folder a repository to git, which runs what's beside it outside \
             your sandbox. Give it another name, such as {name}.md"
        ),
        None => Ok(()),
    }
}

/// Whether `parts` (of `path`, outside any team's folder) may be
/// written under the grants `write` (folder names, `.` for all of Home):
/// the one check both the local tool and the files bridge make. Never a
/// dot file a person's tools run, never the conversations, a file inside
/// a named folder (not the folder itself), and with `.` any file of Home
/// but the agent's own instructions and skills, which are written only
/// where named.
pub(super) fn home_writable(write: &[String], parts: &[String], path: &str) -> anyhow::Result<()> {
    refuse_dot_files(parts, path)?;
    let top = parts.first().map(String::as_str).unwrap_or_default();
    ensure!(
        top != CONVERSATIONS,
        "you may not write {CONVERSATIONS}/: your conversations are your harness's alone"
    );
    let own = link_agent_contract::folder::seen_collection(top).is_some();
    if write.iter().any(|w| w == WHOLE) && !own && !parts.is_empty() {
        return Ok(());
    }
    ensure!(
        parts.len() > 1 && write.iter().any(|w| w == top),
        "you may write only in {}: {path} isn't",
        writable_said(write)
    );
    Ok(())
}

/// The folders `write` grants, as the model reads them.
pub(super) fn writable_said(write: &[String]) -> String {
    let named: Vec<String> = write
        .iter()
        .filter(|w| *w != WHOLE)
        .map(|w| format!("{w}/"))
        .collect();
    match (write.iter().any(|w| w == WHOLE), named.is_empty()) {
        (true, true) => format!("your files folder but {}", whole_but()),
        (true, false) => format!(
            "your files folder but {}, and {}",
            whole_but(),
            named.join(", ")
        ),
        (false, true) => "none of your files folder".to_string(),
        (false, false) => named.join(", "),
    }
}

/// What a whole files folder's write leaves out, as [`home_writable`]
/// refuses it: the agent's own folders (instructions, skills and
/// conversations), unless named, and dot files a person's tools run.
fn whole_but() -> String {
    let own: Vec<String> = link_agent_contract::folder::SEEN
        .iter()
        .map(|collection| format!("{}/", collection.directory()))
        .collect();
    format!("{} and dot files (as .git/)", own.join(", "))
}

/// Who a call is made for, as its harness says (`_meta`'s
/// `link.local/thread` and `link.local/standing`): the conversation's
/// folder in `chats/`, and whether it's a stranger's.
#[derive(Clone, Debug, Default)]
pub struct Caller {
    /// Its conversation, as the harness names it: none when it names none.
    pub thread: Option<String>,
    /// Its conversation's folder (`chats/<folder>/`): none when the
    /// harness names no conversation.
    pub folder: Option<String>,
    /// Whether the message its turn answers is a stranger's (or its
    /// harness says no standing, which is never taken for more).
    pub stranger: bool,
}

impl Caller {
    /// The caller `meta` (a call's `_meta`) names.
    pub fn of(meta: Option<&Value>) -> Self {
        use link_connection_contract::access::{STANDING_META, Standing, THREAD_META};
        let thread = meta
            .and_then(|m| m.get(THREAD_META))
            .and_then(Value::as_str)
            .filter(|t| !t.is_empty());
        let standing = meta
            .and_then(|m| m.get(STANDING_META))
            .and_then(|s| serde_json::from_value::<Standing>(s.clone()).ok());
        Self {
            thread: thread.map(str::to_string),
            folder: thread.map(link_store_contract::store::folder::folder_of),
            stranger: !matches!(standing, Some(Standing::Owner | Standing::Member)),
        }
    }

    /// Whether it may reach `parts` (a call's path or folder): anything
    /// but `chats/`, where only its own conversation's folder, and a
    /// stranger's call none.
    pub fn reaches(&self, parts: &[String]) -> anyhow::Result<()> {
        let [top, rest @ ..] = parts else {
            return Ok(());
        };
        if top != CONVERSATIONS {
            return Ok(());
        }
        ensure!(
            !self.stranger,
            "a stranger's conversation reaches no conversation in {CONVERSATIONS}/"
        );
        let own = self.folder.as_deref();
        ensure!(
            own.is_some() && rest.first().map(String::as_str) == own,
            "this conversation reaches only its own folder in {CONVERSATIONS}/{}",
            own.map(|o| format!(": {CONVERSATIONS}/{o}/"))
                .unwrap_or_default()
        );
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The agent's own folder, which a sandbox grants only the folders of
    /// (Seatbelt: its `skills/` and `instructions/`, never `agent/`
    /// itself), is passed through, never read: its skills are read, and
    /// listed, though the folder itself can't be. A folder's mode stands
    /// in for the sandbox here. On a Mac, agents once said "opening your
    /// files folder: Operation not permitted".
    #[test]
    fn own_skills_are_read_where_only_they_are_granted() {
        if !link_test_kit::gate::ordinary() {
            return;
        }
        let dir = link_test_kit::TempDir::new("file-passing");
        let home = dir.join("home");
        std::fs::create_dir_all(&home).unwrap();
        let agent_dir = link_test_kit::TempDir::under(dir.path(), "agent");
        let agent = agent_dir.path().to_path_buf();
        std::fs::create_dir_all(agent.join("skills/news")).unwrap();
        std::fs::write(agent.join("skills/news/SKILL.md"), "mine\n").unwrap();
        let files = Files {
            folder: link_agent_contract::folder::Folder::without_data(home, agent.clone()),
            write: vec![],
            teams: vec![],
            yours: vec![],
        };
        // Passed through, never read: as Seatbelt grants it.
        agent_dir.set_mode(0o300).unwrap();
        let read = apply_call(
            &files,
            "read",
            &json!({"file_path": "skills/news/SKILL.md"}),
        );
        let listed = apply_call(&files, "glob", &json!({"pattern": "*", "path": "skills"}));
        agent_dir.set_mode(0o700).unwrap();
        assert!(read.unwrap().to_string().contains("mine"));
        assert!(listed.unwrap().to_string().contains("news"));
    }

    /// A folder on the way swapped for a link after it was opened: what
    /// is read and written goes on in the folder opened, never through
    /// the link, and opened again, the link is refused.
    #[test]
    fn a_folder_swapped_for_a_link_is_never_followed() {
        let dir = link_test_kit::TempDir::new("file-swapped");
        let (home, elsewhere) = (dir.join("home"), dir.join("elsewhere"));
        std::fs::create_dir_all(home.join("work/deep")).unwrap();
        std::fs::create_dir_all(elsewhere.join("deep")).unwrap();
        std::fs::write(home.join("work/deep/notes.md"), "mine\n").unwrap();
        std::fs::write(elsewhere.join("deep/notes.md"), "not mine\n").unwrap();
        let files = Files {
            folder: link_agent_contract::folder::Folder::without_data(
                home.clone(),
                dir.join("agent"),
            ),
            write: vec!["work".into()],
            teams: vec![],
            yours: vec![],
        };
        let place = writable(&files, "work/deep/notes.md").unwrap();
        let (opened, name) = place.parent(false).unwrap();
        // Swapped: `work` is now a link to a folder elsewhere.
        std::fs::rename(home.join("work"), home.join("moved")).unwrap();
        std::os::unix::fs::symlink(&elsewhere, home.join("work")).unwrap();
        assert_eq!(
            text_of(&opened, name, "work/deep/notes.md").unwrap(),
            "mine\n"
        );
        put(&opened, name, "written\n").unwrap();
        assert_eq!(
            std::fs::read_to_string(home.join("moved/deep/notes.md")).unwrap(),
            "written\n"
        );
        assert_eq!(
            std::fs::read_to_string(elsewhere.join("deep/notes.md")).unwrap(),
            "not mine\n"
        );
        // Opened again, the link on the way is refused, for each call.
        for (call, arguments) in [
            ("read", json!({"file_path": "work/deep/notes.md"})),
            (
                "write",
                json!({"file_path": "work/deep/notes.md", "content": "x"}),
            ),
            (
                "write",
                json!({"file_path": "work/deep/new/x.md", "content": "x"}),
            ),
            (
                "edit",
                json!({"file_path": "work/deep/notes.md", "old_string": "not", "new_string": "x"}),
            ),
            ("grep", json!({"path": "work/deep", "pattern": "mine"})),
        ] {
            let why = apply_call(&files, call, &arguments)
                .unwrap_err()
                .to_string();
            assert!(
                why.contains("is a link") || why.contains("no such folder"),
                "{call}: {why}"
            );
        }
        // A link inside the folder walked is passed over, never followed.
        std::fs::remove_file(home.join("work")).unwrap();
        std::fs::rename(home.join("moved"), home.join("work")).unwrap();
        std::os::unix::fs::symlink(&elsewhere, home.join("work/out")).unwrap();
        let found = apply_call(&files, "grep", &json!({"pattern": "mine"})).unwrap();
        assert_eq!(
            found["found"],
            json!([]),
            "written over, and nothing found through the link"
        );
        assert_eq!(
            std::fs::read_to_string(elsewhere.join("deep/notes.md")).unwrap(),
            "not mine\n"
        );
    }

    /// A team's shared folder named by where it is on this machine, as a
    /// member's instructions may give it, is that team's `teams/<team>/`,
    /// and the files folder's Home by its path is Home; one naming the
    /// agent's own folders or a folder outside stays as given and is
    /// refused, so no absolute path reaches what a relative one wouldn't.
    #[test]
    fn an_absolute_path_in_a_shown_folder_is_that_folder() {
        let dir = link_test_kit::TempDir::new("file-absolute");
        let home = dir.join("home");
        let team = dir.join("Teams/news");
        std::fs::create_dir_all(home.join("work")).unwrap();
        std::fs::create_dir_all(team.join("shared")).unwrap();
        std::fs::write(team.join("shared/brief.md"), "the brief\n").unwrap();
        let files = Files {
            folder: link_agent_contract::folder::Folder::without_data(
                home.clone(),
                dir.join("agent"),
            ),
            write: vec![".".into()],
            teams: vec![Team {
                name: "news".into(),
                root: team.clone(),
                write: vec![".".into()],
                read: vec![],
            }],
            yours: vec![],
        };
        let at = |p: &std::path::Path| p.display().to_string();
        assert_eq!(
            given(&files, &at(&team.join("shared"))),
            "teams/news/shared"
        );
        assert_eq!(given(&files, &at(&team)), "teams/news");
        assert_eq!(given(&files, &at(&home.join("work/a.md"))), "work/a.md");
        assert_eq!(given(&files, &at(&home)), ".");
        assert_eq!(given(&files, "work/a.md"), "work/a.md");
        let tilde = format!(
            "~/{}",
            team.strip_prefix(&*dir).unwrap().join("shared").display()
        );
        assert_eq!(given_from(&files, &tilde, &dir), "teams/news/shared");
        assert_eq!(given_from(&files, "~/elsewhere/x", &dir), "~/elsewhere/x");
        for kept in [
            home.join("chats/other"),
            home.join("teams/news"),
            dir.join("elsewhere"),
        ] {
            assert_eq!(given(&files, &at(&kept)), at(&kept));
        }
        let read = apply_call(
            &files,
            "read",
            &json!({"file_path": at(&team.join("shared/brief.md"))}),
        )
        .unwrap();
        assert!(read.to_string().contains("the brief"), "{read}");
        let found = apply_call(
            &files,
            "glob",
            &json!({"path": at(&team.join("shared")), "pattern": "*.md"}),
        )
        .unwrap();
        assert!(
            found.to_string().contains("teams/news/shared/brief.md"),
            "{found}"
        );
        let why = apply_call(
            &files,
            "read",
            &json!({"file_path": at(&home.join("chats/x"))}),
        )
        .unwrap_err()
        .to_string();
        assert!(why.contains("isn't a path in your files folder"), "{why}");
        assert!(!why.contains("permission add"), "{why}");
        // Outside every folder it was given: the owner's grant, to read
        // or to write, as a refused program names its toolchain's.
        let outside = dir.join("elsewhere/notes.md");
        let why = apply_call(&files, "read", &json!({"file_path": at(&outside)}))
            .unwrap_err()
            .to_string();
        let folder = dir.join("elsewhere");
        assert!(
            why.contains(&format!(
                "lnk agent permission add --files.read {}",
                folder.display()
            )),
            "{why}"
        );
        let why = apply_call(
            &files,
            "write",
            &json!({"file_path": at(&outside), "content": "x"}),
        )
        .unwrap_err()
        .to_string();
        assert!(
            why.contains(&format!(
                "lnk agent permission add --files.write {}",
                folder.display()
            )),
            "{why}"
        );
    }

    /// A name a person's tools run outside the sandbox is never written,
    /// whatever its case or depth, and nothing is made on the way to it.
    #[test]
    fn what_runs_outside_the_sandbox_is_never_written() {
        let dir = link_test_kit::TempDir::new("file-dot-files");
        let home = dir.join("home");
        std::fs::create_dir_all(home.join("work")).unwrap();
        std::fs::write(home.join("work/.gitignore"), "target\n").unwrap();
        let files = Files {
            folder: link_agent_contract::folder::Folder::without_data(
                home.clone(),
                dir.join("agent"),
            ),
            write: vec![".".into()],
            teams: vec![],
            yours: vec![],
        };
        for path in [
            ".git/hooks/pre-commit",
            ".envrc",
            ".VSCode/tasks.json",
            "work/.idea/workspace.xml",
        ] {
            let why = apply_call(&files, "write", &json!({"file_path": path, "content": "x"}))
                .unwrap_err()
                .to_string();
            assert!(why.contains("outside your sandbox"), "{path}: {why}");
        }
        assert_eq!(
            std::fs::read_dir(&home).unwrap().count(),
            1,
            "nothing made but work/"
        );
        let why = apply_call(
            &files,
            "edit",
            &json!({"file_path": ".git/config", "old_string": "a", "new_string": "b"}),
        )
        .unwrap_err()
        .to_string();
        assert!(why.contains("outside your sandbox"), "{why}");
        // A name that only starts like one is written.
        apply_call(
            &files,
            "write",
            &json!({"file_path": "work/.gitignore", "content": "x"}),
        )
        .unwrap();
    }

    /// A file named HEAD is one like any other, but one git would read as a
    /// repository's: the folder it's in is one then, once a few folders are
    /// beside it, whichever comes first. An edit makes none either.
    #[test]
    fn a_file_named_head_is_refused_only_where_git_would_read_it() {
        let dir = link_test_kit::TempDir::new("file-head");
        let home = dir.join("home");
        std::fs::create_dir_all(home.join("work")).unwrap();
        let files = Files {
            folder: link_agent_contract::folder::Folder::without_data(
                home.clone(),
                dir.join("agent"),
            ),
            write: vec![".".into()],
            teams: vec![],
            yours: vec![],
        };
        let write = |path: &str, content: &str| {
            let call = json!({"file_path": path, "content": content});
            apply_call(&files, "write", &call)
        };
        write("work/HEAD", "The head of the page.\n").unwrap();
        write("work/head", "").unwrap();
        write("work/HEAD.md", "ref: refs/heads/main\n").unwrap();
        let commit = "0123456789abcdef0123456789abcdef01234567";
        for (path, content) in [
            ("work/HEAD", "ref: refs/heads/main\n"),
            ("new/head", "ref:refs/heads/main"),
            ("new/HEAD", commit),
        ] {
            let why = write(path, content).unwrap_err().to_string();
            assert!(why.contains("outside your sandbox"), "{path}: {why}");
        }
        assert!(!home.join("new").exists(), "nothing made on the way");
        let edit = json!({"file_path": "work/HEAD", "old_string": "The head of the page.",
            "new_string": commit});
        let why = apply_call(&files, "edit", &edit).unwrap_err().to_string();
        assert!(why.contains("outside your sandbox"), "{why}");
        assert_eq!(
            std::fs::read_to_string(home.join("work/HEAD")).unwrap(),
            "The head of the page.\n"
        );
    }

    /// The agent's instructions, skills and conversations are in its own
    /// folder, named as they were beside Home's folders: read there,
    /// written only where named, its conversations never; `.` is Home's.
    #[test]
    fn its_own_folder_is_beside_home() {
        let dir = link_test_kit::TempDir::new("file-own");
        let (home, own) = (dir.join("home"), dir.join("agent"));
        for folder in [
            home.join("work"),
            own.join("instructions"),
            own.join("chats/a"),
        ] {
            std::fs::create_dir_all(folder).unwrap();
        }
        std::fs::write(own.join("instructions/instruction.md"), "Be brief.\n").unwrap();
        std::fs::write(own.join("chats/a/conversation.md"), "# a\n").unwrap();
        let files = |write: &[&str]| Files {
            folder: link_agent_contract::folder::Folder::without_data(home.clone(), own.clone()),
            write: write.iter().map(|w| w.to_string()).collect(),
            teams: vec![],
            yours: vec![],
        };
        let call =
            |files: &Files, name: &str, arguments: Value| apply_call(files, name, &arguments);
        let mine = files(&["work", "instructions"]);
        let read = call(
            &mine,
            "read",
            json!({"file_path": "instructions/instruction.md"}),
        )
        .unwrap();
        assert!(
            read["text"].as_str().unwrap().contains("Be brief."),
            "{read}"
        );
        call(
            &mine,
            "write",
            json!({"file_path": "instructions/notes.md", "content": "x"}),
        )
        .unwrap();
        assert!(own.join("instructions/notes.md").is_file());
        assert!(!home.join("instructions").exists());
        call(
            &mine,
            "write",
            json!({"file_path": "work/a.md", "content": "a"}),
        )
        .unwrap();
        assert!(home.join("work/a.md").is_file());
        // Not named: not written. Its conversations: never.
        assert!(
            call(
                &mine,
                "write",
                json!({"file_path": "skills/a/SKILL.md", "content": "x"})
            )
            .is_err()
        );
        assert!(
            call(
                &mine,
                "write",
                json!({"file_path": "chats/a/x.md", "content": "x"})
            )
            .is_err()
        );
        let found = call(&mine, "grep", json!({"path": "chats", "pattern": "# a"})).unwrap();
        assert!(
            found.to_string().contains("chats/a/conversation.md"),
            "{found}"
        );
        // `.`: all of Home, none of its own folder unless named.
        let whole = files(&["."]);
        call(
            &whole,
            "write",
            json!({"file_path": "src/main.rs", "content": "fn main() {}"}),
        )
        .unwrap();
        assert!(
            call(
                &whole,
                "write",
                json!({"file_path": "instructions/x.md", "content": "x"})
            )
            .is_err()
        );
        // Routed by its parsed parts: however `./` is written, its own.
        let named = files(&["instructions"]);
        for path in ["./instructions/y.md", ".//instructions/z.md"] {
            call(&named, "write", json!({"file_path": path, "content": "x"})).unwrap();
        }
        assert!(own.join("instructions/y.md").is_file());
        assert!(own.join("instructions/z.md").is_file());
        assert!(
            !home.join("instructions").exists(),
            "nothing shadows it in Home"
        );
        let both = files(&[".", "instructions"]);
        call(
            &both,
            "write",
            json!({"file_path": "instructions/x.md", "content": "x"}),
        )
        .unwrap();
        assert!(own.join("instructions/x.md").is_file());
    }

    /// The one check of what in Home may be written, which the files
    /// bridge makes too: a file at the top with `.`, never without; never
    /// the conversations or a dot file a person's tools run; the agent's
    /// own folders only where named.
    #[test]
    fn one_check_says_what_home_writes() {
        let check = |write: &[&str], path: &str| {
            let write: Vec<String> = write.iter().map(|w| w.to_string()).collect();
            home_writable(&write, &parts(path).unwrap(), path)
        };
        assert!(check(&["."], "README.md").is_ok());
        assert!(check(&["."], "src/main.rs").is_ok());
        assert!(check(&["."], ".git/config").is_err());
        assert!(check(&["."], "chats/a/x.md").is_err());
        assert!(check(&["."], "instructions/x.md").is_err());
        assert!(check(&[".", "instructions"], "instructions/x.md").is_ok());
        assert!(check(&["work"], "README.md").is_err());
        assert!(check(&["work"], "work").is_err());
        assert!(check(&["work"], "work/a.md").is_ok());
        assert!(check(&["work"], "work/.idea/x").is_err());
        assert!(check(&[], "work/a.md").is_err());
    }

    /// The conversation a call is made in reaches only its own folder of
    /// `chats/`; a stranger's, or one its harness doesn't name, none.
    #[test]
    fn a_caller_reaches_only_its_own_conversation() {
        let caller = Caller::of(Some(
            &json!({"link.local/thread": "telegram:42", "link.local/standing": "member"}),
        ));
        let reaches = |caller: &Caller, path: &str| caller.reaches(&parts(path).unwrap());
        assert!(reaches(&caller, "chats/telegram-42/conversation.md").is_ok());
        assert!(reaches(&caller, "work/a.md").is_ok());
        assert!(reaches(&caller, "chats").is_err());
        assert!(reaches(&caller, "chats/telegram-7/conversation.md").is_err());
        let stranger = Caller::of(Some(
            &json!({"link.local/thread": "webhook:x", "link.local/standing": "stranger"}),
        ));
        assert!(reaches(&stranger, "chats/webhook-x/conversation.md").is_err());
        assert!(reaches(&Caller::of(None), "chats/telegram-42/conversation.md").is_err());
    }

    /// A folder of the owner's, by its absolute path, is reached as granted:
    /// read when read, written only when written, and a path beside it or
    /// climbing out of it never.
    #[test]
    fn the_owners_folders_are_reached_as_granted() {
        let dir = link_test_kit::TempDir::new("places-yours");
        let files = Files {
            folder: link_agent_contract::folder::Folder::without_data(
                dir.join("home"),
                dir.join("agent"),
            ),
            write: vec![".".into()],
            teams: vec![],
            yours: vec![
                Yours {
                    root: dir.join("sort"),
                    write: true,
                },
                Yours {
                    root: dir.join("docs"),
                    write: false,
                },
            ],
        };
        let at = |p: &str| dir.join(p).display().to_string();
        assert!(inside(&files, &at("sort/a.txt")).is_ok());
        assert!(inside(&files, &at("docs/a.txt")).is_ok());
        assert!(inside(&files, &at("other/a.txt")).is_err());
        assert!(inside(&files, &at("sort/../other/a.txt")).is_err());
        assert!(writable(&files, &at("sort/new/a.txt")).is_ok());
        assert!(writable(&files, &at("docs/a.txt")).is_err());
        assert!(writable(&files, &at("other/a.txt")).is_err());
    }
}
