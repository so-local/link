//! `lnk location list`, `set` and `create`, and the question asked once when
//! the Link folder isn't where it was: where it went, or whether to make a
//! new one. Link never searches the disk for it. Where each location is on
//! this machine is the map's, `~/.lnk/safe/link/map.toml`.

use std::path::{Path, PathBuf};

use crate::failed;
use link_files::layout::map::{self, Entry};
use link_format::{
    Count, Done, Exit, Foreign, Note, Out, Path as Shown, Question, Report, Table, Value,
    WithinExt, cmd, phrase, prose, sentence,
};
use link_settings::folders::{self, Found};

/// The most paths a move that couldn't reach them all names.
const LEFT_NAMED: usize = 10;

/// Before a command: the Link folder where this machine's settings say,
/// or the question of where it went, on a terminal, else the commands
/// that answer it.
///
/// `upgrading`, a file a newer release wrote passes: this `lnk` can't tell
/// where the folder is, and upgrading is what every other command's
/// refusal of that file asks for.
pub fn check(out: &mut Out, upgrading: bool) -> Result<(), Report> {
    let dir = match folders::inspect() {
        Ok(Found::Lost(dir)) => dir,
        Ok(_) => return Ok(()),
        Err(err) if upgrading && link_files::schema::is_newer(&err) => {
            // An upgrade in a run goes on in a copy of itself started
            // apart, which this record is between: both name one place,
            // as neither can read the map for it.
            let hidden = link_files::try_installation_dir()?;
            link_service::apart::keep_in(link_files::layout::Hidden::Apart.at_default(&hidden))?;
            return Ok(());
        }
        Err(err) => return Err(untrusted(err)),
    };
    let lost = match dir.exists() {
        true => sentence!(
            "{} holds files, but not the Link folder this machine used.",
            Shown::new(&dir)
        ),
        false => sentence!(
            "Link can't find your Link folder: it isn't at {} anymore.",
            Shown::new(&dir)
        ),
    };
    if !out.can_ask() {
        return Err(Report::error(lost)
            .why(prose!("Nothing was run."))
            .next(
                cmd!("lnk location set link <path>"),
                phrase!("point Link at it, if you moved it"),
            )
            .next(
                cmd!("lnk location create"),
                phrase!("start a new, empty one"),
            )
            .exit(Exit::Usage));
    }
    out.block(Report::warning(lost));
    let answer = out.ask(Question::text(sentence!(
        "Where is it now? Its path, or new for a new, empty one at ~/Link?"
    )))?;
    let made = match answer.as_str() {
        "new" => make_new()?,
        path => {
            let to = real(&expand(path)?);
            let agents = agents_folders()?;
            let noted = folders::moving(Entry::Link, &dir, &to, &agents, true);
            let made = noted.and_then(|()| folders::point_at(&to).map_err(undone));
            let made = made.map_err(|err| {
                if err.is::<folders::OutsideHome>() {
                    return outside_home(&to, true);
                }
                if err
                    .chain()
                    .any(|e| e.downcast_ref::<link_files::fs::Untrusted>().is_some())
                {
                    return untrusted(err);
                }
                failed(
                    sentence!("Couldn't point Link at {}.", Foreign::new(path)),
                    err,
                )
                .exit(Exit::Usage)
            })?;
            if let Some(left) = moved(out, Entry::Link, &made)? {
                out.block(left);
            }
            made
        }
    };
    out.block(Note(sentence!("Link's folder is {}.", Shown::new(&made))));
    Ok(())
}

/// The refusal of `err`, of reading Link's settings or map, with what
/// mends it, else `otherwise`'s: a map that's damaged, or a folder that
/// made them untrusted, its owner and why.
pub(super) fn unread_or(
    err: anyhow::Error,
    otherwise: impl FnOnce(anyhow::Error) -> Report,
) -> Report {
    if err.chain().any(|e| e.is::<link_files::fs::Untrusted>()) {
        return untrusted_in(err, link_files::try_home_dir().ok().as_deref());
    }
    if let Some(map::SetAside(aside)) = err.downcast_ref() {
        return Report::error(sentence!(
            "Link's damaged map was moved to {}.",
            Shown::new(aside)
        ))
        .why(prose!(
            "It said where your folders are, so Link can't tell which of them you moved. Set each one you moved, then delete the damaged copy. Nothing was changed."
        ))
        .next(
            cmd!("lnk location set <location> <path>"),
            phrase!("point Link at each folder you moved, the Link folder first"),
        )
        .next(
            cmd!("lnk location list"),
            phrase!("see where Link looks for each"),
        )
        .next(
            cmd!("rm {}", Shown::new(aside)),
            phrase!("go on, once each is where you have it"),
        )
        .exit(Exit::Usage);
    }
    match err.downcast_ref::<map::Damaged>() {
        Some(map::Damaged(path)) => {
            let aside = map::aside(path);
            // A parser draws the line below its first.
            let cause = err.root_cause().to_string();
            let cause = link_format::clean(cause.lines().next().unwrap_or_default());
            Report::error(sentence!("Link can't read its map, {}.", Shown::new(path)))
                .why(link_format::Prose::from(link_format::Sentence::adopt(
                    &format!(
                        "{}. Nothing was changed. The map says where your folders are. \
                         Restore it from a backup. With none, move it away: Link then \
                         runs nothing until you've set each folder you moved.",
                        cause.trim_end_matches('.')
                    ),
                )))
                .next(
                    cmd!("mv {} {}", Shown::new(path), Shown::new(&aside)),
                    phrase!("set your folders again, if you have no backup"),
                )
        }
        None => otherwise(err),
    }
}

/// [`unread_or`], else the error as it is.
pub(super) fn untrusted(err: anyhow::Error) -> Report {
    unread_or(err, Report::from)
}

/// [`untrusted`], with the home folder `home`: a folder written by
/// others names the `chmod` that takes their write away, through all of
/// it where it's Link's own, inside the home folder.
fn untrusted_in(err: anyhow::Error, home: Option<&Path>) -> Report {
    use link_files::fs::{Distrust, Untrusted};
    let Some(refused) = err.chain().find_map(|e| e.downcast_ref::<Untrusted>()) else {
        return err.into();
    };
    let why = match refused.why {
        Distrust::Owner => prose!(
            "{} is owned by user {}, neither root nor you, so Link reads none of its settings through it.",
            Shown::new(&refused.folder),
            refused.owner.to_string()
        ),
        Distrust::Written => prose!(
            "{} is written by others than its owner, so Link reads none of its settings through it.",
            Shown::new(&refused.folder)
        ),
    };
    let report = Report::error(sentence!("Link can't trust {}.", Shown::new(&refused.file)))
        .why(why)
        .exit(Exit::Refused);
    match refused.why {
        Distrust::Owner => report,
        Distrust::Written => {
            let inside =
                home.is_some_and(|home| refused.folder != home && refused.folder.starts_with(home));
            let fix = match inside {
                true => cmd!("chmod -R go-w {}", Shown::new(&refused.folder)),
                false => cmd!("chmod go-w {}", Shown::new(&refused.folder)),
            };
            report.next(fix, phrase!("let only its owner write it"))
        }
    }
}

/// The refusal of the Link folder at `to`, outside the home folder:
/// `there` already, moved by hand, it has to come back, else what can go
/// there in its place.
fn outside_home(to: &Path, there: bool) -> Report {
    use link_files::layout::Home;
    let refused = Report::error(sentence!(
        "Couldn't set link to {}: the Link folder stays in your home folder.",
        Shown::new(to)
    ))
    .exit(Exit::Usage);
    if there {
        return refused
            .why(prose!("Move it back into your home folder first."))
            .next(
                cmd!("lnk location set link <path>"),
                phrase!("point Link at it there"),
            );
    }
    let beside = to.parent().unwrap_or(to);
    [
        (Home::Drive, phrase!("move Link Drive there")),
        (Home::Agents, phrase!("move your agents' work there")),
        (Home::Archive, phrase!("move the archive there")),
    ]
    .into_iter()
    .fold(
        refused.why(prose!(
            "Nothing was moved. What fills it can go there: for one already made, on another disk, copy its folder there and delete the original first."
        )),
        |report, (home, what)| {
            let key = Entry::Home(home);
            let place = beside.join(key.default_path()).display().to_string();
            report.next(
                crate::lnk_command(["location", "set", &key.name(), &place]),
                what,
            )
        },
    )
}

/// A new, empty Link folder at `~/Link`, refused where something is
/// there already but the empty Safe startup prepares.
fn make_new() -> Result<PathBuf, Report> {
    let there = link_files::layout::Root::Home.default_in(&link_files::try_home_dir()?);
    folders::make_new().map_err(|err| {
        unread_or(err, |err| {
            failed(sentence!("Couldn't make {}.", Shown::new(&there)), err)
                .next(
                    cmd!("lnk location set link {}", Shown::new(&there)),
                    phrase!("point Link at it"),
                )
                .exit(Exit::Usage)
        })
    })
}

/// Where the files of agents and their harnesses are, which name Link's
/// folders by their paths.
fn agents_folders() -> anyhow::Result<[PathBuf; 4]> {
    use link_files::layout::{Hidden, Home};
    let link = link_settings::try_link_dir()?;
    Ok([
        Home::Agents.at(&link),
        Home::AgentSettings.at(&link),
        Hidden::Agents.try_path()?,
        Hidden::AgentData.try_path()?,
    ])
}

/// `err`, which undid a move noted before it, with that note taken back.
fn undone(err: anyhow::Error) -> anyhow::Error {
    link_format::Reported::reported(folders::unmoved(), "take back the note of the move");
    err
}

/// Once the location `key` is at `now`: the paths agents' harnesses keep
/// in their settings and state, pointed at where they are now, by this
/// move and each earlier one some file missed ([`folders::follow`]). What
/// every start writes again (Link's own files in `~/.lnk`) is written
/// right at the next start. An agent's folder that can't be read or
/// written keeps none of the others' from it: what was left is a report,
/// naming the command that finishes it, the same again.
fn moved(out: &mut Out, key: Entry, now: &Path) -> Result<Option<Report>, Report> {
    let (changed, left) = folders::follow(&agents_folders()?)?;
    if changed > 0 {
        out.block(Note(sentence!(
            "Pointed {} of your agents' harnesses at where things are now.",
            Count::new(changed as u64, "file", "files")
        )));
    }
    if left.is_empty() {
        return Ok(None);
    }
    let mut named: Vec<String> = left
        .iter()
        .take(LEFT_NAMED)
        .map(|(path, why)| format!("{}: {why:#}", path.display()))
        .collect();
    if left.len() > named.len() {
        named.push(format!("and {} more", left.len() - named.len()));
    }
    Ok(Some(
        Report::warning(sentence!(
            "{} is {} now, but {} of your agents may still name an earlier place.",
            Foreign::new(&key.name()),
            Shown::new(now),
            Count::new(left.len() as u64, "file or folder", "files or folders")
        ))
        .why(link_format::Prose::from(link_format::Sentence::adopt(
            &link_format::clean(&named.join("; ")),
        )))
        .next(
            crate::lnk_command(["location", "set", &key.name(), &now.display().to_string()]),
            phrase!("finish, once each can be read and written"),
        ),
    ))
}

/// `lnk location create`.
pub fn create() -> Result<Done, Report> {
    map::placing();
    let made = make_new()?;
    Ok(Done::success(sentence!(
        "Made a new Link folder, {}.",
        Shown::new(&made)
    )))
}

/// `lnk location set <location> <path>`: the location's files and its entry
/// in the map, with what's inside it; for the Link folder that's gone from
/// where it was, Link pointed at where it is now. What agents' files say
/// of where it was says where it is, once every one was reached: until
/// then the same command goes on from there.
pub fn set(out: &mut Out, location: &str, path: &Path) -> Result<Done, Report> {
    map::placing();
    let key = Entry::parse(location).map_err(|err| {
        failed(sentence!("Couldn't set {}.", Foreign::new(location)), err)
            .next(cmd!("lnk location list"), phrase!("see every location"))
            .exit(Exit::Usage)
    })?;
    let to = expand(&path.display().to_string())?;
    let to = match key {
        Entry::Link => real(&to),
        _ => to,
    };
    let home = link_files::try_home_dir()?;
    let machine = link_files::try_installation_dir().within("finding this machine's folder")?;
    let was = map::load(&home, &machine).map_err(untrusted)?.path(
        key,
        &map::Roots {
            user_home: home.clone(),
            hidden: machine.clone(),
        },
    );
    // One moved by hand is where they say, whatever is at its old place.
    let by_hand = key == Entry::Link && matches!(folders::inspect(), Ok(Found::Lost(_)));
    let unset = |err: anyhow::Error| {
        if err.is::<folders::OutsideHome>() {
            return outside_home(&to, by_hand || was == to);
        }
        // A folder on the way others may write: that folder, and its
        // chmod, as every command says it.
        unread_or(err, |err| {
            failed(
                sentence!(
                    "Couldn't set {} to {}.",
                    Foreign::new(location),
                    Shown::new(&to)
                ),
                err,
            )
            .next(
                cmd!("lnk location list"),
                phrase!("see where each location is"),
            )
            .exit(Exit::Usage)
        })
    };
    // Setting the Link folder ends pointed at it, marked as the person's,
    // whether its files moved here or were already where they say.
    // The move is noted first, so one cut short is finished too.
    if was != to {
        folders::moving(key, &was, &to, &agents_folders()?, by_hand).map_err(unset)?;
    }
    let now = match key {
        Entry::Link if by_hand => folders::point_at(&to),
        Entry::Link => folders::move_to(&to),
        _ => map::set(&home, &machine, key, &to).map(|_| to.clone()),
    };
    let now = now.map_err(|err| unset(undone(err)))?;
    if let Some(mut left) = moved(out, key, &now)? {
        left.kind = link_format::Kind::Error;
        return Err(left);
    }
    Ok(Done::success(sentence!(
        "{} is {}.",
        Foreign::new(location),
        Shown::new(&now)
    )))
}

/// `lnk location list`, and `lnk location`: the map, the Link folder first.
pub fn list(out: &mut Out) -> Result<Done, Report> {
    map::placing();
    let mut done = Done::shown();
    if let Found::Lost(_) = folders::inspect().map_err(untrusted)? {
        out.block(Note(sentence!("The Link folder isn't there anymore.")));
        done = done.next(
            cmd!("lnk location set link <path>"),
            phrase!("point Link at where it is now"),
        );
    }
    let home = link_files::try_home_dir()?;
    let machine = link_files::try_installation_dir().within("finding this machine's folder")?;
    let pinned = map::load(&home, &machine).map_err(untrusted)?;
    let roots = map::Roots {
        user_home: home,
        hidden: machine,
    };
    let map = link_files::layout::Hidden::Map.at_default(&roots.hidden);
    let mut table = Table::new(
        ["Location", "Path", "Made"],
        sentence!("No locations are mapped."),
    );
    let mut json = serde_json::Map::new();
    for key in Entry::all() {
        let path = pinned.path(key, &roots);
        json.insert(key.name(), path.display().to_string().into());
        let made = made(&path);
        table.row([
            Value::from(key.name()),
            Value::from(Shown::new(path)),
            Value::from(made),
        ]);
    }
    out.block(table);
    out.block(Note(sentence!(
        "The map itself, which says where each location is, is {}.",
        Shown::new(&map)
    )));
    if out.is_json() {
        out.reply(&serde_json::Value::Object(json));
    }
    Ok(done
        .next(
            cmd!("lnk location set <location> <path>"),
            phrase!("move one"),
        )
        .next(
            cmd!("lnk location check"),
            phrase!("find staging files a write left behind"),
        ))
}

/// Whether a location is on disk yet, as `lnk location list` says it: a
/// location is made by what first uses it, so a new install lists many
/// that aren't there yet.
fn made(path: &Path) -> &'static str {
    if path.exists() {
        "yes"
    } else {
        "when first used"
    }
}

/// `path` with a leading `~` as the home folder, relative to here
/// otherwise, and no slash at its end: a path is kept, and looked for in
/// files, as text.
fn expand(path: &str) -> anyhow::Result<PathBuf> {
    let home = link_files::try_home_dir()?;
    let path = match path.strip_prefix("~/") {
        Some(rest) => home.join(rest),
        None if path == "~" => home,
        None => std::env::current_dir()?.join(path),
    };
    Ok(path.components().collect())
}

/// `path` with the links in what's there of it followed, as the Link
/// folder's place is kept.
fn real(path: &Path) -> PathBuf {
    path.ancestors()
        .find_map(|there| {
            let rest = path.strip_prefix(there).ok()?;
            Some(there.canonicalize().ok()?.join(rest).components().collect()) // one not made yet is its folder's to follow
        })
        .unwrap_or_else(|| path.to_path_buf())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A location on disk is made; one that isn't yet says what makes it.
    #[test]
    fn a_location_says_whether_it_is_made() {
        let dir = link_test_kit::TempDir::new("location-made");
        assert_eq!(made(&dir), "yes");
        assert_eq!(made(&dir.join("Boxes")), "when first used");
    }
    use link_files::fs::{Distrust, Untrusted};

    /// A folder written by others, as a umask of 0002 leaves `~/.lnk`,
    /// is refused with the command that fixes it, through all of
    /// Link's folder; one outside Link's, such as the home folder
    /// itself, only that folder.
    #[test]
    fn a_folder_written_by_others_names_the_chmod_that_fixes_it() {
        let home = Path::new("/home/someone");
        let refusal = |folder: &Path| {
            let err = anyhow::Error::new(Untrusted {
                file: home.join(".lnk/safe/link/map.toml"),
                folder: folder.to_path_buf(),
                owner: 1000,
                why: Distrust::Written,
            });
            let (mut out, captured) = Out::capture(false, &["lnk", "up"]);
            out.block(untrusted_in(err, Some(home)));
            drop(out);
            format!("{}{}", captured.stdout(), captured.stderr())
        };
        let link = refusal(&home.join(".lnk"));
        assert!(link.contains("chmod -R go-w /home/someone/.lnk"), "{link}");
        let own = refusal(home);
        assert!(own.contains("chmod go-w /home/someone"), "{own}");
        assert!(!own.contains("-R"), "{own}");
    }
}
