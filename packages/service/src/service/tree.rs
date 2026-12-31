//! A process and all it started, told apart by when each started, whatever
//! group or session each is in: what a launchd job or a terminal's start
//! may leave running once its own process is gone.

use std::{collections::BTreeMap, path::PathBuf, time::Duration};

use anyhow::Context;

/// How long what was killed is waited for.
const KILLED: Duration = Duration::from_secs(10);

/// Processes by number, each with its start stamp ([`crate::started`]),
/// and the first of them.
#[derive(Debug, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tree {
    each: BTreeMap<u32, u64>,
    first: u32,
}

impl Tree {
    /// Process `pid` and all it started, as they are now; none where it's
    /// gone.
    pub fn of(pid: u32) -> anyhow::Result<Option<Tree>> {
        let Some(start) = crate::started(pid) else {
            return Ok(None);
        };
        Tree::from(pid, start).map(Some)
    }

    /// The process `pid` that started at `start` and all it started.
    pub fn from(pid: u32, start: u64) -> anyhow::Result<Tree> {
        let mut tree = Tree {
            each: BTreeMap::from([(pid, start)]),
            first: pid,
        };
        tree.grow()?;
        Ok(tree)
    }

    /// Adds those `before`, an earlier one, still has.
    pub(super) fn join(&mut self, before: Tree) {
        for (pid, start) in before.each {
            self.each.entry(pid).or_insert(start);
        }
    }

    /// Those of it that still run.
    fn live(&self) -> anyhow::Result<Vec<u32>> {
        let mut live = Vec::new();
        for (&pid, &start) in &self.each {
            if crate::live(pid, start)? {
                live.push(pid);
            }
        }
        Ok(live)
    }

    /// Adds what those of it that still run have started since, but for
    /// what's kept apart from the first ([`crate::apart`]). One that can't
    /// be told is added, never what it started.
    pub fn grow(&mut self) -> anyhow::Result<()> {
        let each = processes()?;
        let apart = crate::apart::Apart::here()?;
        let mut from = self.live()?;
        from.retain(|pid| apart.from(self.first, *pid).is_ok());
        while let Some(parent) = from.pop() {
            for (pid, _) in each.iter().filter(|(_, of)| *of == parent) {
                let kept = apart.from(self.first, *pid);
                if !self.each.contains_key(pid)
                    && !matches!(kept, Ok(true))
                    && let Some(start) = crate::started(*pid)
                {
                    self.each.insert(*pid, start);
                    if kept.is_ok() {
                        from.push(*pid);
                    }
                }
            }
        }
        Ok(())
    }

    /// Ends each of it that still runs: asked, and killed after `grace`. An
    /// error, naming them as `what` left them, when any runs on, as one that
    /// can't be told from what's kept apart does.
    #[expect(
        clippy::disallowed_methods,
        reason = "processes ending are polled: the system has no wait for another's"
    )]
    pub fn end(&mut self, what: &str, grace: Duration) -> anyhow::Result<()> {
        let asked = std::time::Instant::now();
        let mut first = true;
        loop {
            self.grow()?;
            let apart = crate::apart::Apart::here()?;
            let mut unsure = None;
            let mut left = self.live()?;
            left.retain(|pid| match apart.from(self.first, *pid) {
                Ok(_) => true,
                Err(why) => {
                    unsure = Some(why);
                    false
                }
            });
            if left.is_empty() {
                return match unsure {
                    Some(why) => Err(why.context(format!("{what} left a process running"))),
                    None => Ok(()),
                };
            }
            let past = asked.elapsed();
            let named: Vec<String> = left.iter().map(u32::to_string).collect();
            anyhow::ensure!(
                past < grace + KILLED,
                "{what} left processes running: end them with kill -KILL {}, then try again",
                named.join(" ")
            );
            if first || past >= grace {
                let signal = if past >= grace {
                    libc::SIGKILL
                } else {
                    libc::SIGTERM
                };
                for pid in left {
                    // SAFETY: a signal to a process just seen to be the one
                    // recorded, by its start.
                    unsafe { libc::kill(i32::try_from(pid).context("a process number")?, signal) };
                }
            }
            first = false;
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}

/// What a stop that failed or was cut off left of a service, kept in the
/// runtime folder until it's seen gone, so the next one still ends it.
pub(super) struct Left(PathBuf);

impl Left {
    /// That of the service `name`.
    pub(super) fn of(name: &str) -> anyhow::Result<Self> {
        let folder = link_files::layout::Runtime::Left.try_path()?;
        Ok(Self(folder.join(format!("{name}.json"))))
    }

    /// What an earlier stop kept; none where it kept nothing. One that
    /// can't be read is said and none: this stop ends all it sees itself,
    /// and keeps its own in that one's place.
    pub(super) fn known(&self) -> Option<Tree> {
        let read = match std::fs::read(&self.0) {
            Ok(text) => serde_json::from_slice(&text).map_err(anyhow::Error::from),
            Err(why) if why.kind() == std::io::ErrorKind::NotFound => return None,
            Err(why) => Err(why.into()),
        };
        read.map(Some).unwrap_or_else(|why| {
            let what = format!("read what an earlier stop left, {}", self.0.display());
            link_format::aside_failed(&what, &format!("{why:#}"));
            None
        })
    }

    /// Keeps `ran` before it's asked to end, for the next stop where this
    /// one is cut off. Where it can't be kept, as on a full disk, this one
    /// goes on all the same, and [`Left::settle`] says so if any runs on.
    pub(super) fn begin(&self, ran: &Tree) {
        if let Err(why) = self.keep(ran) {
            link_format::daemon::debug!("a stop goes on with nothing kept of it: {why:#}");
        }
    }

    /// Keeps `ran`, until it's seen gone.
    fn keep(&self, ran: &Tree) -> anyhow::Result<()> {
        if let Some(folder) = self.0.parent() {
            link_files::create_private_dir(folder)
                .with_context(|| format!("creating {}", folder.display()))?;
        }
        link_files::write_private(&self.0, &serde_json::to_vec(ran)?)
            .with_context(|| format!("writing {}", self.0.display()))
    }

    /// Lets go of `ran` where the stop was `done`; else keeps it. One that
    /// stays kept names only what has ended, so the next stop passes over
    /// it.
    pub(super) fn settle(&self, done: anyhow::Result<()>, ran: &Tree) -> anyhow::Result<()> {
        match done {
            Ok(()) => match std::fs::remove_file(&self.0) {
                // Another stop of it saw all of it gone too.
                Err(why) if why.kind() == std::io::ErrorKind::NotFound => Ok(()),
                removed => {
                    let what = format!("remove {}", self.0.display());
                    link_format::Reported::reported(removed, &what);
                    Ok(())
                }
            },
            Err(why) => match self.keep(ran) {
                Ok(()) => Err(why),
                Err(unkept) => Err(why.context(format!("{unkept:#}"))),
            },
        }
    }
}

/// Every process here and its parent.
pub(crate) fn processes() -> anyhow::Result<Vec<(u32, u32)>> {
    if !cfg!(target_os = "linux") {
        // Every process, two numbers a line, on any Unix.
        let output = link_secretive::process::command("/bin/ps")
            .args(["-A", "-o", "pid=", "-o", "ppid="])
            .output()
            .context("running ps")?;
        anyhow::ensure!(output.status.success(), "ps ended with {}", output.status);
        return listed(&String::from_utf8_lossy(&output.stdout));
    }
    let mut each = Vec::new();
    for entry in std::fs::read_dir("/proc")? {
        let entry = entry?;
        let Ok(pid) = entry.file_name().to_string_lossy().parse::<u32>() else {
            continue;
        };
        // One that ended meanwhile, or another user's kept from this one,
        // is nothing this process's tree holds.
        let stat = match std::fs::read_to_string(entry.path().join("stat")) {
            Ok(stat) => stat,
            Err(why) => {
                link_format::daemon::debug!("process {pid} passed over: {why}");
                continue;
            }
        };
        let parent = stat
            .rsplit_once(')')
            .and_then(|(_, rest)| rest.split_whitespace().nth(1))
            .context("malformed process record")?;
        each.push((pid, parent.parse()?));
    }
    Ok(each)
}

/// Each line of `ps`: a process's number and its parent's.
fn listed(text: &str) -> anyhow::Result<Vec<(u32, u32)>> {
    text.lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| {
            let mut fields = line.split_whitespace();
            match (fields.next(), fields.next(), fields.next()) {
                (Some(pid), Some(parent), None) => Ok((pid.parse()?, parent.parse()?)),
                _ => anyhow::bail!("ps said {line:?}"),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_list_of_processes_reads() {
        let read = super::listed("    1     0\n  412     1\n").unwrap();
        assert_eq!(read, [(1, 0), (412, 1)]);
        assert!(super::listed("PID PPID\n").is_err());
    }
}
