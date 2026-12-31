//! What an agent still owes as it moves: its answers that wait to be sent,
//! where each conversation's answer goes, and the messages a cloud held
//! that it wasn't given yet, carried by the switch in
//! `connections/.owed/` and put with its settings where it lands.

use super::outbox::{Answer, DELIVERY_LOCKS, PENDING, UNREADABLE, file_of};
use super::*;
use link_connection_contract::{AnswerTo, access::Standing};
use link_files::nofollow::Dir;

/// Its folder among the connections' in a switch: no connection's name
/// begins so.
pub(crate) const CARRIED: &str = ".owed";

/// The messages a cloud held for the agent, not given to it yet, in
/// [`CARRIED`]: `held.jsonl`, as [`super::held_file`] keeps them.
pub(crate) const HELD_CARRIED: &str = "held.jsonl";

/// Where agent `agent`'s are: `~/.lnk/safe/agents/<agent>/owed`.
pub(crate) fn dir(agent: &str) -> PathBuf {
    settings::config_of(agent).join("owed")
}

/// What of them stays: this machine's locks.
pub(crate) fn stays(owed: &std::path::Path) -> PathBuf {
    owed.join(DELIVERY_LOCKS)
}

/// How many of agent `agent`'s answers wait to be sent. One that can't be
/// read is said, and keeps no agent from leaving.
pub(crate) fn waiting(agent: &str) -> anyhow::Result<usize> {
    let mut waiting = 0;
    each(&dir(agent).join(PENDING), ".json", |dir, name| {
        match read::<Answer>(dir, name)? {
            Ok(answer) => waiting += usize::from(!answer.sent),
            Err(err) => link_format::aside_failed(
                &format!("read the waiting answer {}", link_format::clean(name)),
                &format!("{err:#}"),
            ),
        }
        Ok(())
    })?;
    Ok(waiting)
}

/// Those that came in `came` put in `owed`, each read as what it is first.
/// An answer that can't be is put aside, as the bridge does with one here
/// ([`UNREADABLE`]), and where a conversation's answers go is left out, as
/// one the bridge can't read is none: a damaged one keeps no agent from
/// landing. What another machine says stood as the owner comes into a
/// conversation here as a member's, never its owner's.
pub(crate) fn put(came: &std::path::Path, owed: &std::path::Path) -> anyhow::Result<()> {
    let least = |owed: &mut Owed| {
        if matches!(owed.answer, AnswerTo::Thread(_)) {
            owed.standing = owed.standing.at_most(Standing::Member);
        }
    };
    each(came, ".json", |dir, name| {
        let conversation = name.strip_suffix(".json").unwrap_or_default();
        anyhow::ensure!(
            !conversation.is_empty() && conversation.bytes().all(|b| b.is_ascii_hexdigit()),
            "{:?} names no conversation",
            link_format::clean(name)
        );
        let mut way = match read::<Owed>(dir, name)? {
            Ok(way) => way,
            Err(err) => {
                link_format::aside_failed(
                    &format!(
                        "read where a conversation's answers go ({}), so they go to its chat",
                        link_format::clean(name)
                    ),
                    &format!("{err:#}"),
                );
                return Ok(());
            }
        };
        least(&mut way);
        link_files::create_private_dir(owed)?;
        link_files::write_private(&owed.join(name), &link_files::saved::print_json(&way)?)?;
        Ok(())
    })?;
    let pending = owed.join(PENDING);
    let made = || {
        link_files::create_private_dir(owed)?;
        link_files::create_private_dir(&pending)
    };
    // Whole, however large: too large to read may be why it was put aside.
    let aside = |dir: &Dir, name: &str, to: &str| -> anyhow::Result<()> {
        made()?;
        let mut from = dir.open_file(name.as_ref(), libc::O_RDONLY, 0)?;
        Dir::open_unlinked(&pending)?.copy_whole(to.as_ref(), &mut from, 0o600)?;
        Ok(())
    };
    each(&came.join(PENDING), ".json", |dir, name| {
        let read = read::<Answer>(dir, name)?.and_then(|answer| {
            anyhow::ensure!(name == file_of(&answer), "it's another answer's");
            Ok(answer)
        });
        let mut answer = match read {
            Ok(answer) => answer,
            Err(err) => {
                let to = format!("{name}{UNREADABLE}");
                aside(dir, name, &to)?;
                link_format::aside_failed(
                    &format!(
                        "read an answer waiting to go, kept as {}",
                        link_format::clean(&pending.join(&to).display().to_string())
                    ),
                    &format!("{err:#}"),
                );
                return Ok(());
            }
        };
        least(&mut answer.owed);
        made()?;
        link_files::write_private(
            &pending.join(name),
            &link_files::saved::print_json(&answer)?,
        )?;
        Ok(())
    })?;
    // One put aside there, as it couldn't be read, stays so here, unread.
    each(&came.join(PENDING), UNREADABLE, |dir, name| {
        aside(dir, name, name)
    })
}

/// What file `name` in `dir` holds, or why it's no such thing; an error
/// where the disk couldn't say.
fn read<T: link_files::schema::Specification>(
    dir: &Dir,
    name: &str,
) -> anyhow::Result<anyhow::Result<T>> {
    match dir.read(name.as_ref(), WAY_IN.action_max) {
        Ok(bytes) => Ok(link_files::saved::parse_json(&bytes)),
        Err(err) if err.kind() == std::io::ErrorKind::InvalidData => Ok(Err(err.into())),
        Err(err) => Err(err).within(format!("reading {}", link_format::clean(name))),
    }
}

/// Each file in `folder` whose name ends in `end`, never through a link;
/// none where it isn't.
fn each(
    folder: &std::path::Path,
    end: &str,
    mut take: impl FnMut(&Dir, &str) -> anyhow::Result<()>,
) -> anyhow::Result<()> {
    let dir = match Dir::open_unlinked(folder) {
        Ok(dir) => dir,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(err) => return Err(err).within(format!("reading {}", folder.display())),
    };
    for name in dir.names()? {
        let Some(shown) = name.to_str().filter(|name| name.ends_with(end)) else {
            continue;
        };
        take(&dir, shown).within("the answers that wait to be sent")?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An answer that waits, or went and has only its harness to tell.
    fn answer(sent: bool) -> String {
        serde_json::json!({
            "schema": 1, "id": "0123456789abcdef0123456789abcdef",
            "thread": "telegram:42",
            "owed": {"from": "42", "hops": 0, "answer": "chat", "standing": "owner"},
            "text": "hi", "kept": 7, "sent": sent,
        })
        .to_string()
    }

    /// One that can't be read keeps no agent from leaving, and one that
    /// went, with only its harness still to be told, doesn't wait.
    #[test]
    fn what_waits_is_counted_past_one_that_cant_be_read() {
        let agent = "owes-unread";
        let pending = dir(agent).join(PENDING);
        link_files::create_private_dir(&pending).unwrap();
        for (name, text) in [
            ("a.json", answer(false)),
            ("b.json", answer(true)),
            ("c.json", "torn".to_string()),
        ] {
            link_files::write_private(&pending.join(name), text.as_bytes()).unwrap();
        }
        assert_eq!(waiting(agent).unwrap(), 1);
    }

    /// One that can't be read where it lands is put aside, as the bridge
    /// puts aside its own, whatever is wrong with it: it keeps no agent
    /// from coming home, and none of the others from being sent.
    #[test]
    fn what_cant_be_read_lands_put_aside_beside_the_others() {
        let temp = link_test_kit::TempDir::new("owes-lands");
        let (came, owed) = (temp.join("came"), temp.join("owed"));
        let from = came.join(PENDING);
        link_files::create_private_dir(&from).unwrap();
        let (torn, others, large) = ("torn.json", "others.json", "large.json");
        let huge = "huge.json.unreadable";
        let text = answer(false).into_bytes();
        let whole: Answer = link_files::saved::parse_json(&text).unwrap();
        link_files::write_private(&from.join(file_of(&whole)), &text).unwrap();
        link_files::write_private(&from.join(others), &text).unwrap();
        link_files::write_private(&from.join(torn), b"{\"schema\":1,").unwrap();
        let most = usize::try_from(WAY_IN.action_max).unwrap();
        for name in [large, huge] {
            link_files::write_private(&from.join(name), &vec![b' '; most + 1]).unwrap();
        }
        // Where a conversation's answer goes, torn too.
        link_files::write_private(&came.join("6162.json"), b"{").unwrap();
        // A landing cut off and carried on puts them there again.
        for _ in 0..2 {
            put(&came, &owed).unwrap();
        }
        let mut landed: Vec<_> = std::fs::read_dir(owed.join(PENDING))
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        landed.sort();
        let mut all = vec![
            file_of(&whole),
            format!("{torn}{UNREADABLE}"),
            format!("{others}{UNREADABLE}"),
            format!("{large}{UNREADABLE}"),
            huge.to_string(),
        ];
        all.sort();
        assert_eq!(landed, all);
        let kept = std::fs::read(owed.join(PENDING).join(format!("{torn}{UNREADABLE}")));
        assert_eq!(kept.unwrap(), b"{\"schema\":1,");
        assert!(!owed.join("6162.json").exists());
    }
}
