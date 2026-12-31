//! The moves of Link's folders that agents' files still have to follow:
//! each file one couldn't reach is noted, and pointed at where everything
//! is now, through every move it missed, by the next that runs.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use link_files::layout::map::{self, Entry};

use super::{Settings, replace_paths, rewriting};

/// A move of a location that some of agents' files still have to follow.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Moving {
    /// The location, as `lnk location list` names it.
    pub location: String,
    /// Where it was.
    pub from: PathBuf,
    /// Where it is.
    pub to: PathBuf,
    /// The files and folders, by where they are now, that still follow
    /// neither this move nor any made since.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub left: Vec<PathBuf>,
}

/// A path a move left, with the first of the moves it still has to follow.
type Left = (PathBuf, usize);

/// Notes that the location `key` is about to move from `from` to `to`,
/// with every file in `folders`, where agents' files are, to follow it;
/// `by_hand`, its files are there already. A place it can't be at is
/// refused here, before it changes what earlier ones left.
pub fn moving(
    key: Entry,
    from: &Path,
    to: &Path,
    folders: &[PathBuf],
    by_hand: bool,
) -> anyhow::Result<()> {
    let (user_home, hidden) = (
        link_files::try_home_dir()?,
        link_files::try_installation_dir()?,
    );
    if key == Entry::Link {
        super::in_home(&user_home, to)?;
    }
    map::check(&user_home, &hidden, key, to, !by_hand)?;
    let mut settings = Settings::load()?;
    take_back(&mut settings.moving)?;
    settings.moving.push(Moving {
        location: key.name(),
        from: from.to_path_buf(),
        to: to.to_path_buf(),
        left: folders.to_vec(),
    });
    carry(&mut settings.moving, from, to);
    if let Err(err) = settings.check_length(&hidden) {
        let [.., earlier, _] = &settings.moving[..] else {
            return Err(err);
        };
        let at = map::load(&user_home, &hidden)?.path(
            Entry::parse(&earlier.location)?,
            &map::Roots { user_home, hidden },
        );
        return Err(link_format::refused(anyhow::anyhow!(
            "{err:#}: earlier moves left too many files to note this one beside them: finish those first \
             with lnk location set {} {}, once each can be read and written",
            earlier.location,
            at.display()
        )));
    }
    settings.save()
}

/// Takes back the note [`moving`] made of a move that failed, and was
/// undone: what earlier ones left is as it was before.
pub fn unmoved() -> anyhow::Result<()> {
    let mut settings = Settings::load()?;
    take_back(&mut settings.moving)?;
    settings.save()
}

/// Points each file a move left at where everything is now, `folders`
/// being where agents' files are: how many changed, and each still left,
/// with why.
pub fn follow(folders: &[PathBuf]) -> anyhow::Result<(usize, Vec<(PathBuf, anyhow::Error)>)> {
    let mut settings = Settings::load()?;
    if settings.moving.is_empty() {
        return Ok((0, Vec::new()));
    }
    take_back(&mut settings.moving)?;
    let moves = settings.moving.clone();
    let noted: Vec<Left> = moves
        .iter()
        .enumerate()
        .flat_map(|(at, moved)| moved.left.iter().map(move |left| (left, at)))
        .filter_map(|(left, at)| Some((still_there(left, folders)?, at)))
        .collect();
    let (mut changed, mut left) = (0, Vec::new());
    for path in outermost(&noted) {
        let (here, past) = rewriting::rewrite_reachable(&path, &|path, text| {
            moves[first(&noted, path)..]
                .iter()
                .fold(text.to_string(), |text, moved| {
                    let (from, to) = (moved.from.display(), moved.to.display());
                    replace_paths(&text, &from.to_string(), &to.to_string())
                })
        })?;
        changed += here;
        left.extend(past);
    }
    // One not reached keeps what was noted in it, which wasn't either.
    let mut still: Vec<Left> = left
        .iter()
        .map(|(path, _)| (path.clone(), first(&noted, path)))
        .collect();
    let inside = |path: &Path| left.iter().any(|(past, _)| path.starts_with(past));
    still.extend(noted.iter().filter(|(path, _)| inside(path)).cloned());
    shorten(&mut still, folders);
    for (at, moved) in settings.moving.iter_mut().enumerate() {
        moved.left = still
            .iter()
            .filter(|(_, first)| *first == at)
            .map(|(path, _)| path.clone())
            .collect();
    }
    // Those before the first any file missed are over.
    let over = settings.moving.iter().take_while(|m| m.left.is_empty());
    let over = over.count();
    settings.moving.drain(..over);
    settings.save()?;
    Ok((changed, left))
}

/// Takes back the last of `moves` when its location is still not where it
/// went: it was refused, or cut short, before anything moved.
fn take_back(moves: &mut Vec<Moving>) -> anyhow::Result<()> {
    let Some(last) = moves.last() else {
        return Ok(());
    };
    let (user_home, hidden) = (
        link_files::try_home_dir()?,
        link_files::try_installation_dir()?,
    );
    let map = map::load(&user_home, &hidden)?;
    let at = map.path(
        Entry::parse(&last.location)?,
        &map::Roots { user_home, hidden },
    );
    if at != last.to
        && let Some(last) = moves.pop()
    {
        carry(moves, &last.to, &last.from);
    }
    Ok(())
}

/// Moves each path `moves` left in `from` to its place in `to`.
fn carry(moves: &mut [Moving], from: &Path, to: &Path) {
    for left in moves.iter_mut().flat_map(|moved| &mut moved.left) {
        if let Ok(rest) = left.strip_prefix(from) {
            *left = to.join(rest).components().collect();
        }
    }
}

/// The first of the moves the file at `path` still has to follow: what
/// was noted of it, or of a folder it's in.
fn first(noted: &[Left], path: &Path) -> usize {
    noted
        .iter()
        .filter(|(left, _)| path.starts_with(left))
        .map(|(_, first)| *first)
        .min()
        .unwrap_or(usize::MAX)
}

/// `path`, or where it's gone the folder in one of `folders` it was in,
/// where a person mending it may have put it: none once that's gone too.
fn still_there(path: &Path, folders: &[PathBuf]) -> Option<PathBuf> {
    use std::io::ErrorKind::{NotADirectory, NotFound};
    let mut at = path;
    loop {
        match at.symlink_metadata() {
            Err(err) if matches!(err.kind(), NotFound | NotADirectory) => at = at.parent()?,
            _ => return Some(at.to_path_buf()), // there, or in a folder that can't be read, which the walk names
        }
        if !folders.iter().any(|f| at.starts_with(f) && at != f) {
            return None;
        }
    }
}

/// Each path of `noted` in none of the others.
fn outermost(noted: &[Left]) -> std::collections::BTreeSet<PathBuf> {
    let within = |path: &Path| {
        noted
            .iter()
            .any(|(other, _)| path != other && path.starts_with(other))
    };
    noted
        .iter()
        .filter(|(path, _)| !within(path))
        .map(|(path, _)| path.clone())
        .collect()
}

/// Names the folder in place of what's in it, the deepest first, until
/// `left` fits in the settings, however many paths an agent made that
/// can't be reached; and in place of a name the settings can't hold. One
/// of `folders` is named itself at the least: a folder it's in holds files
/// that are no agent's.
fn shorten(left: &mut Vec<Left>, folders: &[PathBuf]) {
    let within = |path: &Path| {
        let up = path.parent();
        up.is_some_and(|up| folders.iter().any(|folder| up.starts_with(folder)))
    };
    for (path, _) in left.iter_mut() {
        while path.to_str().is_none() && within(path) && path.pop() {}
    }
    loop {
        let mut kept: std::collections::BTreeMap<PathBuf, usize> = Default::default();
        for (path, first) in left.drain(..) {
            let at = kept.entry(path).or_insert(first);
            *at = first.min(*at);
        }
        left.extend(kept);
        let length: usize = left.iter().map(|(path, _)| written(path)).sum();
        let depth = |path: &Path| path.components().count();
        let inside = left.iter().filter(|(path, _)| within(path));
        let deepest = inside.map(|(path, _)| depth(path)).max();
        let Some(deepest) = deepest.filter(|_| length > rewriting::max_left_bytes()) else {
            return;
        };
        for (path, _) in left.iter_mut() {
            if depth(path) == deepest && within(path) {
                path.pop();
            }
        }
    }
}

/// How many bytes `path` takes in the settings, on a line of its own: a
/// control character is written as six.
fn written(path: &Path) -> usize {
    const AROUND: usize = "    ,\n".len();
    toml::Value::String(path.display().to_string())
        .to_string()
        .len()
        + AROUND
}

#[cfg(test)]
mod tests {
    use super::*;

    /// However many paths were left, what's noted of them fits, by the
    /// folders they're in, and each still follows every move it missed.
    #[test]
    fn many_paths_left_are_noted_by_their_folders() {
        let mut left: Vec<Left> = (0..20_000)
            .map(|n| (PathBuf::from(format!("/h/Agents/a/x/{n}")), n % 2 + 1))
            .collect();
        left.push(("/h/Agents/b".into(), 0));
        shorten(&mut left, &["/h/Agents".into()]);
        assert_eq!(
            left,
            [("/h/Agents/a/x".into(), 1), ("/h/Agents/b".into(), 0)]
        );
    }

    /// What's noted fits as the settings write it, whatever an agent named
    /// its files.
    #[test]
    fn the_paths_left_fit_as_the_settings_write_them() {
        let odd = "\u{1}".repeat(200);
        let mut left: Vec<Left> = (0..70)
            .map(|n| (format!("/h/Agents/a/x/{n}{odd}").into(), 0))
            .collect();
        shorten(&mut left, &["/h/Agents".into()]);
        assert_eq!(left, [("/h/Agents/a/x".into(), 0)]);
    }

    /// A folder agents' files are in is named itself at the least, and
    /// never one it's in, however shallow another of them is.
    #[test]
    fn paths_left_are_never_noted_above_the_agents_folders() {
        let folders = ["/h/agents".into(), "/h/.lnk/data/agents".into()];
        let mut left: Vec<Left> = (0..400)
            .map(|n| (format!("/h/agents/a/{n}{}", "x".repeat(200)).into(), 1))
            .collect();
        left.push(("/h/.lnk/data/agents/a/late".into(), 0));
        shorten(&mut left, &folders);
        assert_eq!(
            left,
            [("/h/.lnk/data/agents".into(), 0), ("/h/agents/a".into(), 1)]
        );
        // As deep as they go, each is kept, whether they fit or not.
        let many = (0..400).map(|n| PathBuf::from(format!("/h/{n}{}", "x".repeat(200))));
        let many: Vec<PathBuf> = many.collect();
        let mut left: Vec<Left> = many.iter().map(|at| (at.join("late"), 0)).collect();
        shorten(&mut left, &many);
        assert!(many.iter().all(|at| left.contains(&(at.clone(), 0))));
        assert_eq!(left.len(), many.len());
    }
}
