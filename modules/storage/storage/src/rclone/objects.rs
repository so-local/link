//! Many objects of one folder at once: read in one run of the engine,
//! which starts once and fetches them side by side, where a run each
//! would cost a process, and a sign-in, an object. And one put whole on
//! a drive, whose files a program stopped midway would leave half
//! written.

use std::collections::{BTreeMap, HashSet};
use std::ffi::OsStr;
use std::io::{ErrorKind, Read as _};
use std::path::Path;

use anyhow::ensure;
use link_files::nofollow::Dir;
use link_format::WithinExt;

use super::{Rclone, said};
use crate::clouds::There;
use crate::constants::FETCHED_AT_ONCE;

/// The longest name of a file or folder a disk here holds, in bytes.
const NAME_MAX: usize = 255;

/// What an object named in a list (`--files-from-raw`) is asked for with:
/// nothing beside it is listed, and nothing is asked about it first. Only
/// with a list. Of one named in the path, the second flag has rclone take
/// the path for a folder, and say that an object that's there isn't.
pub(super) const NAMED: [&str; 2] = ["--no-traverse", "--s3-no-head-object"];

/// Where in a bucket on a drive an object is written before it has its
/// name.
const ASIDE: &str = ".link/aside/";

/// What a read of many objects brought.
#[derive(Default)]
pub struct Fetched {
    /// Each that was read, by name.
    pub found: BTreeMap<String, Vec<u8>>,
    /// The names of those that couldn't be.
    pub unread: Vec<String>,
    /// Why the first of those couldn't.
    pub why: Option<anyhow::Error>,
}

impl Rclone {
    /// The objects `names` of folder `path` (ending `/`), each at most
    /// `max` bytes, by name: one that isn't there is left out, and one that
    /// can't be read is an error.
    pub fn object_get_many(
        &self,
        path: &str,
        names: &[String],
        max: u64,
    ) -> anyhow::Result<BTreeMap<String, Vec<u8>>> {
        let read = self.object_get_some(path, names, max)?;
        match read.why {
            Some(why) => Err(why),
            None => Ok(read.found),
        }
    }

    /// [`Self::object_get_many`], where one that can't be read fails no
    /// other. They pass through a private folder beside the config file,
    /// removed before this returns, or at the next start when it's killed
    /// meanwhile.
    pub fn object_get_some(
        &self,
        path: &str,
        names: &[String],
        max: u64,
    ) -> anyhow::Result<Fetched> {
        let (together, mut alone) = split(names);
        let mut read = Fetched::default();
        match together.as_slice() {
            // A run either way, and this one leaves nothing on the disk.
            [] | [_] => alone.extend(together),
            _ => {
                let at = self.gathering()?;
                let copied = self.copied(path, &together, max, &at);
                crate::gathered::remove(&at);
                read = copied?;
                // One that reads as empty is asked about, as one read alone
                // is: it may hold more than was read of it.
                let empty = read.found.extract_if(.., |_, bytes| bytes.is_empty());
                alone.extend(empty.map(|(name, _)| name));
            }
        }
        for name in alone {
            match self.object_get(&format!("{path}{name}"), max) {
                Ok(Some(bytes)) => drop(read.found.insert(name, bytes)),
                Ok(None) => {}
                Err(why) => {
                    read.unread.push(name);
                    read.why.get_or_insert(why);
                }
            }
        }
        Ok(read)
    }

    /// `names` of `path` copied into the new folder `at`, then read.
    fn copied(&self, path: &str, names: &[String], max: u64, at: &Path) -> anyhow::Result<Fetched> {
        crate::gathered::remove(at);
        link_files::create_private_dir(at).within(format!("making {}", at.display()))?;
        let into = at.display().to_string();
        let together = FETCHED_AT_ONCE.to_string();
        let copy = |names: &[String], more: &[&str]| {
            let list = self.file_list(names)?;
            let listed = list.path.display().to_string();
            let mut args = vec!["copy", "--files-from-raw", &listed];
            args.extend(["--transfers", &together, "--checkers", &together]);
            args.extend(more);
            args.extend([path, &into]);
            self.output(&args)
        };
        // Those with no copy yet: one has its name only once it's whole.
        let missing = || -> anyhow::Result<Vec<String>> {
            let mut missing = Vec::new();
            for name in names {
                match at.join(name).symlink_metadata() {
                    Ok(_) => {}
                    Err(err) if err.kind() == ErrorKind::NotFound => missing.push(name.clone()),
                    Err(err) => return Err(err).within(format!("reading {name}")),
                }
            }
            Ok(missing)
        };
        // Each object asked for once, its time left unread: no copy's is
        // kept. One that isn't there fails that, so what's missing is asked
        // for the other way then, which looks for each first and passes over
        // what isn't there, its folder too: any failure is of one that is.
        let mut once = NAMED.to_vec();
        once.extend(["--use-server-modtime", "--retries", "1"]);
        let mut read = Fetched::default();
        if !copy(names, &once)?.status.success() {
            let left = missing()?;
            if !left.is_empty() {
                let output = copy(&left, &["--no-traverse"])?;
                if !output.status.success() {
                    read.unread = missing()?;
                    read.why = Some(anyhow::anyhow!("{}", said(&output)));
                }
            }
        }
        for name in names {
            let file = match std::fs::File::open(at.join(name)) {
                Ok(file) => file,
                Err(err) if err.kind() == ErrorKind::NotFound => continue,
                Err(err) => return Err(err).within(format!("reading {name}")),
            };
            let mut bytes = Vec::new();
            file.take(max.saturating_add(1))
                .read_to_end(&mut bytes)
                .within(format!("reading {name}"))?;
            ensure!(
                bytes.len() as u64 <= max,
                "{} is larger than {max} bytes",
                link_format::clean(name)
            );
            read.found.insert(name.clone(), bytes);
        }
        Ok(read)
    }

    /// Removes the objects `names` of `cloud`'s folder `path` (ending `/`)
    /// in one run, side by side in no order: nothing for one that isn't there.
    pub fn object_delete_many(
        &self,
        cloud: &There,
        path: &str,
        names: &[String],
    ) -> anyhow::Result<()> {
        if names.is_empty() {
            return Ok(());
        }
        let list = self.file_list(names)?;
        let listed = list.path.display().to_string();
        let together = FETCHED_AT_ONCE.to_string();
        let mut args = vec!["delete", "--files-from-raw", &listed];
        args.extend(["--transfers", &together, "--checkers", &together]);
        args.extend(NAMED);
        args.push(path);
        let output = self.output_writing(cloud, &args)?;
        ensure!(output.status.success(), "{}", said(&output));
        Ok(())
    }

    /// Writes object `name` of `cloud`, an encrypted bucket on a drive,
    /// whole and flushed: written aside, then given its name, so nothing
    /// that stops it, its disk going away too, leaves half of one. Its
    /// caller holds what keeps other writers out. Each folder on the way
    /// is opened from the bucket's own, never through a link.
    pub fn object_put_on_drive(
        &self,
        cloud: &There,
        name: &str,
        data: &[u8],
    ) -> anyhow::Result<()> {
        let kept = cloud
            .folder()?
            .within(format!("{} is on no drive", cloud.name))?;
        let remote = cloud.remote();
        let aside = format!("{ASIDE}{}", std::process::id());
        let output = self.run(&["cryptdecode", "--reverse", &remote, &aside, name])?;
        let said = String::from_utf8_lossy(&output.stdout);
        let places: Vec<&str> = said
            .lines()
            .filter_map(|line| Some(line.rsplit_once('\t')?.1.trim()))
            .collect();
        let [from, to] = places.as_slice() else {
            anyhow::bail!("rclone named {} of 2 files on the drive", places.len());
        };
        let (Some((asides, from)), Some((folder, to))) =
            (from.rsplit_once('/'), to.rsplit_once('/'))
        else {
            anyhow::bail!("{} is in no folder", link_format::clean(name));
        };
        let written = || format!("writing {} on the drive", link_format::clean(name));
        // Whatever a writer that was stopped left: none is writing now.
        let (above, last) = asides.rsplit_once('/').unwrap_or(("", asides));
        let way = passing(&kept, above).within(written())?;
        let above = way.last().unwrap_or(&kept);
        match above.remove_all(OsStr::new(last)) {
            Err(err) if err.kind() != ErrorKind::NotFound => return Err(err).within(written()),
            _ => {}
        }
        self.object_put(cloud, &format!("{remote}{aside}"), data)?;
        let asides = above
            .passing(OsStr::new(last), false, 0o700)
            .within(written())?;
        asides
            .open_entry(OsStr::new(from))
            .and_then(|file| file.sync_all())
            .within(written())?;
        let way = passing(&kept, folder).within(written())?;
        asides
            .rename_to(
                OsStr::new(from),
                way.last().unwrap_or(&kept),
                OsStr::new(to),
            )
            .within(written())?;
        // Each folder that may be new, up to the bucket's own.
        for at in way.iter().rev().chain([&kept]) {
            match at.readable().and_then(|folder| folder.sync_all()) {
                // A disk that keeps no such promise of a folder.
                Err(err) if err.kind() == ErrorKind::InvalidInput => break,
                synced => synced.within(written())?,
            }
        }
        Ok(())
    }

    /// The folders in folder `path` (ending `/`), by name: only those
    /// directly in it, nothing in them listed.
    pub fn object_folders(&self, path: &str) -> anyhow::Result<Vec<String>> {
        let listed = self.listed(&["--dirs-only", "--no-mimetype", path])?;
        Ok(listed.into_iter().map(|(name, _)| name).collect())
    }
}

/// Each folder on the way down `below` from `top`, made where it's
/// missing, each opened from the one before and never through a link.
fn passing(top: &Dir, below: &str) -> std::io::Result<Vec<Dir>> {
    let mut way: Vec<Dir> = Vec::new();
    for part in below.split('/').filter(|part| !part.is_empty()) {
        let next = way.last().unwrap_or(top);
        let next = next.passing(OsStr::new(part), true, 0o700)?;
        way.push(next);
    }
    Ok(way)
}

/// `names` that can be files side by side on a disk here, and those that
/// can't, each to be read alone: a disk may take two names that differ
/// only in case for one, hold no name so long, spell one its own way, or
/// have a file where another needs a folder.
fn split(names: &[String]) -> (Vec<String>, Vec<String>) {
    let folded: HashSet<String> = names.iter().map(|n| n.to_ascii_lowercase()).collect();
    let mut taken = HashSet::new();
    names.iter().cloned().partition(|name| {
        let lower = name.to_ascii_lowercase();
        let plain = name.bytes().all(|b| b == b' ' || b.is_ascii_graphic());
        let short = name.split('/').all(|part| part.len() <= NAME_MAX);
        let inside = lower
            .match_indices('/')
            .any(|(at, _)| folded.contains(&lower[..at]));
        plain && short && !inside && taken.insert(lower)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_a_disk_would_take_for_one_are_read_alone() {
        let long = "x".repeat(NAME_MAX + 1);
        let names = ["a", "A", "b", "b/c", "d\u{e9}", "line\nbreak", &long, "e/f"];
        let (together, alone) = split(&names.map(str::to_string));
        assert_eq!(together, ["a", "b", "e/f"]);
        assert_eq!(alone, ["A", "b/c", "d\u{e9}", "line\nbreak", &long]);
    }

    /// One of many that can't be read fails no other: those that arrived
    /// are kept, only what's missing is asked for again, and what isn't
    /// there is told from what can't be read.
    #[test]
    fn one_of_many_that_cannot_be_read_fails_no_other() {
        let dir = link_test_kit::TempDir::new("rclone-many-some");
        let program = dir.join("rclone");
        link_test_kit::write_program(
            &program,
            format!(
                "#!/bin/sh\nwhile [ $# -gt 1 ]; do [ \"$1\" = --files-from-raw ] && list=$2; shift; done\n\
                 tr '\\n' ' ' < \"$list\" >> '{0}/asked'; echo >> '{0}/asked'\n\
                 failed=0\nfor name in $(cat \"$list\"); do\n  case $name in\n    \
                 bad) echo 'ERROR : bad: Failed to copy: 503' >&2; failed=1 ;;\n    \
                 gone) [ -e '{0}/once' ] || failed=4 ;;\n    *) printf held > \"$1/$name\" ;;\n  \
                 esac\ndone\n: > '{0}/once'\nexit $failed\n",
                dir.display()
            ),
        )
        .unwrap();
        let rclone = Rclone::with(program, &dir).unwrap();
        let asked = || std::fs::read_to_string(dir.join("asked")).unwrap();
        let some = |names: &[&str]| {
            for left in ["asked", "once"] {
                link_format::aside_unless_missing(
                    &dir.join(left),
                    std::fs::remove_file(dir.join(left)),
                );
            }
            let names: Vec<String> = names.iter().map(|name| name.to_string()).collect();
            rclone.object_get_some("b:x/", &names, 9).unwrap()
        };
        let read = some(&["a", "bad", "c", "gone"]);
        assert_eq!(read.found.keys().collect::<Vec<_>>(), ["a", "c"]);
        assert!(read.unread.contains(&"bad".to_string()));
        assert!(read.why.unwrap().to_string().contains("503"));
        assert_eq!(asked(), "a bad c gone\nbad gone\n");
        let read = some(&["a", "gone"]);
        assert!(read.unread.is_empty() && read.why.is_none());
        assert_eq!(asked(), "a gone\ngone\n");
    }

    /// One of many that was copied as empty, and that its listing says
    /// isn't, is read again.
    #[test]
    fn one_of_many_that_reads_as_empty_is_read_again() {
        let dir = link_test_kit::TempDir::new("rclone-many-empty");
        let program = dir.join("rclone");
        link_test_kit::write_program(
            &program,
            "#!/bin/sh\ncase \"$*\" in\n  \
             *\" copy \"*) for at; do :; done; : > \"$at/a\"; printf b > \"$at/b\" ;;\n  \
             *lsjson*) echo '[{\"Path\": \"a\", \"Size\": 4}]' ;;\n  \
             *\" cat \"*) printf held ;;\nesac\n",
        )
        .unwrap();
        let rclone = Rclone::with(program, &dir).unwrap();
        let names = ["a", "b"].map(str::to_string);
        let read = rclone.object_get_many("b:x/", &names, 9).unwrap();
        assert_eq!(read["a"], b"held");
        assert_eq!(read["b"], b"b");
    }
}
