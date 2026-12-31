//! A command an agent's harness left running: one it started for the
//! agent in the background, or a terminal it holds open for it. A harness
//! starts each in a session of its own, so it outlives the turn, and one
//! whose shell has ended is taken in by the sandbox or the proxy around
//! the harness. What the harness itself is made of (Link's adapter, and
//! the programs the adapter starts) is never one, nor what Link's proxy
//! starts beside it, a tool's server, nor the helpers either keeps for
//! itself ([`Helpers`]), nor what outlives the agent. Link's own background commands say so
//! themselves ([`super::reaching`]), whichever process they're under.

use std::collections::{BTreeMap, BTreeSet};

use link_service::apart::Apart;

/// One process of this machine.
#[derive(Clone, Debug)]
struct Process {
    parent: u32,
    /// Whether it leads a session of its own.
    leads: bool,
    /// Its process group and session; none where they aren't read, on a
    /// Mac, where nothing takes in a program whose parent ended but
    /// launchd.
    place: Option<Place>,
    name: String,
}

/// Where a process stands among others.
#[derive(Clone, Copy, Debug)]
struct Place {
    group: u32,
    session: u32,
}

/// A command left running under process `root`, by name, if there is
/// one: none of `helpers`, the harness's own.
pub(super) fn left(root: Option<u32>, helpers: &Helpers) -> anyhow::Result<Option<String>> {
    let Some(root) = root else {
        return Ok(None);
    };
    let processes = ended_with(root)?;
    let left = walk(root, &processes, |pid, parent| helpers.know(pid, parent));
    Ok(left.map(|pid| processes[&pid].name.clone()))
}

/// Process `root` and every process it started.
pub(super) fn tree(root: u32) -> anyhow::Result<BTreeSet<u32>> {
    let processes = processes()?;
    let mut tree = BTreeSet::from([root]);
    let mut todo = vec![root];
    while let Some(at) = todo.pop() {
        for (pid, process) in &processes {
            if process.parent == at && tree.insert(*pid) {
                todo.push(*pid);
            }
        }
    }
    Ok(tree)
}

/// Every process of this machine but the leaders of sessions kept apart
/// from process `root`'s run ([`Apart`]), and so nothing under one: a
/// tool's bridge or server that several agents share, though a call of
/// this one started it. Sleeping ends none of it.
fn ended_with(root: u32) -> anyhow::Result<BTreeMap<u32, Process>> {
    let mut processes = processes()?;
    // Read after: one listed was written down before it ran.
    let apart = Apart::here()?;
    processes.retain(|pid, process| {
        let apart = process.leads
            && apart.from(root, *pid).unwrap_or_else(|err| {
                link_format::daemon::warn!("taking process {pid} for this agent's: {err:#}");
                false
            });
        !apart
    });
    Ok(processes)
}

/// The helpers a harness and its tools' servers keep for themselves, by
/// what each runs: what stood in a session of its own, or under one that
/// did, while the harness didn't listen yet, or the gateway behind it
/// hadn't opened. Nobody could have asked it anything by then, nor had it
/// begun its own schedule, so none of it is work. A helper that first starts later isn't known, and keeps the
/// agent awake while it runs, as work does.
#[derive(Debug, Default)]
pub(super) struct Helpers(BTreeSet<Vec<String>>);

impl Helpers {
    /// The helpers standing under process `root` now, for one whose
    /// harness is found not to have opened yet after this.
    pub(super) fn standing(root: Option<u32>) -> anyhow::Result<Self> {
        let mut found = Self::default();
        if let Some(root) = root {
            let processes = ended_with(root)?;
            walk(root, &processes, |pid, parent| {
                let runs = runs(pid, parent);
                // One not running its own program yet looks like its parent.
                if runs.is_some() && runs != self::runs(parent, parent) {
                    found.0.extend(runs);
                }
                true
            });
        }
        Ok(found)
    }

    /// These, and `more`.
    pub(super) fn learn(&mut self, more: Self) {
        self.0.extend(more.0);
    }

    /// Whether none is known.
    #[cfg(all(test, target_os = "linux"))]
    pub(super) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Whether process `pid`, started by `parent`, runs what one does.
    fn know(&self, pid: u32, parent: u32) -> bool {
        !self.0.is_empty() && runs(pid, parent).is_some_and(|runs| self.0.contains(&runs))
    }
}

/// The first process under `root` that's left running, among `processes`:
/// a program in a session of its own that what's around the harness
/// didn't start, or one taken in ([`taken_in`]), or any under one of the
/// harness's own helpers, which may start work in its own session. One
/// that's `own`, told its ID and its parent's, isn't.
fn walk(
    root: u32,
    processes: &BTreeMap<u32, Process>,
    mut own: impl FnMut(u32, u32) -> bool,
) -> Option<u32> {
    let mut children: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
    for (pid, process) in processes {
        children.entry(process.parent).or_default().push(*pid);
    }
    // Each with whether it's a helper's.
    let mut todo = vec![(root, false)];
    while let Some((at, helped)) = todo.pop() {
        let parent = processes.get(&at);
        let ours = parent.is_none_or(|p| links(&p.name));
        for child in children.get(&at).into_iter().flatten() {
            let process = &processes[child];
            let program = !links(&process.name) && !sandbox(&process.name);
            let left = helped
                || process.leads && !ours
                || parent.is_some_and(|parent| taken_in(parent, *child, process));
            if program && left && !own(*child, at) {
                return Some(*child);
            }
            todo.push((*child, helped || program && left));
        }
    }
    None
}

/// Whether process `pid` came to `parent`, the sandbox's proxy or
/// bubblewrap, when its own parent ended. What those start themselves
/// stays in their session, in their group or leading one.
fn taken_in(parent: &Process, pid: u32, process: &Process) -> bool {
    let (Some(around), Some(place)) = (parent.place, process.place) else {
        return false;
    };
    let takes = sandbox(&parent.name) || parent.name.starts_with("lnk-sandbox");
    let started =
        place.session == around.session && (place.group == pid || place.group == around.group);
    takes && !started
}

/// Whether a program by this name is Link's own.
fn links(name: &str) -> bool {
    name.starts_with("lnk-") || name == "lnk"
}

/// Whether it's the sandbox's, which holds a session of its own.
fn sandbox(name: &str) -> bool {
    name == "bwrap"
}

/// What process `pid`, started by `parent`, runs: its command line, its
/// parent's ID left out, which each start changes. None once it ended, or
/// where it says nothing.
fn runs(pid: u32, parent: u32) -> Option<Vec<String>> {
    let parents = ids(parent);
    let line = command_line(pid)?;
    let line: Vec<String> = line
        .into_iter()
        .filter(|word| !parents.contains(word))
        .collect();
    (!line.is_empty()).then_some(line)
}

/// Process `pid`'s command line; none once it ended.
#[cfg(target_os = "linux")]
fn command_line(pid: u32) -> Option<Vec<String>> {
    let line = std::fs::read(format!("/proc/{pid}/cmdline")).ok()?; // It ended.
    Some(
        line.split(|byte| *byte == 0)
            .filter(|word| !word.is_empty())
            .map(|word| String::from_utf8_lossy(word).into_owned())
            .collect(),
    )
}

/// Process `pid`'s command line; none once it ended.
#[cfg(not(target_os = "linux"))]
fn command_line(pid: u32) -> Option<Vec<String>> {
    let output = link_secretive::process::command("ps")
        .args(["-ww", "-o", "args=", "-p", &pid.to_string()])
        .output()
        .ok()?; // Unknown is no helper, which keeps the agent awake.
    let line = String::from_utf8_lossy(&output.stdout).into_owned();
    Some(line.split_whitespace().map(str::to_string).collect())
}

/// Process `pid`'s ID as it and what it starts may know it: here, and in
/// each sandbox around it.
#[cfg(target_os = "linux")]
fn ids(pid: u32) -> Vec<String> {
    // One that ended names nothing.
    let status = std::fs::read_to_string(format!("/proc/{pid}/status")).unwrap_or_default();
    status
        .lines()
        .find_map(|line| line.strip_prefix("NSpid:"))
        .map(|ids| ids.split_whitespace().map(str::to_string).collect())
        .unwrap_or_default()
}

/// Process `pid`'s ID, as what it starts knows it.
#[cfg(not(target_os = "linux"))]
fn ids(pid: u32) -> Vec<String> {
    vec![pid.to_string()]
}

/// Every process of this machine, by its ID.
#[cfg(target_os = "linux")]
fn processes() -> anyhow::Result<BTreeMap<u32, Process>> {
    let mut found = BTreeMap::new();
    for entry in std::fs::read_dir("/proc")?.flatten() {
        let Some(pid) = entry.file_name().to_str().and_then(|p| p.parse().ok()) else {
            continue;
        };
        // One that ended since it was listed isn't running.
        let Ok(stat) = std::fs::read_to_string(entry.path().join("stat")) else {
            continue;
        };
        if let Some(process) = stated(pid, &stat) {
            found.insert(pid, process);
        }
    }
    Ok(found)
}

/// Process `pid`, as its `/proc/<pid>/stat` says: its name in brackets
/// (which may hold any character), then its state, parent, group and
/// session.
#[cfg(target_os = "linux")]
fn stated(pid: u32, stat: &str) -> Option<Process> {
    let (before, after) = stat.rsplit_once(')')?;
    let mut fields = after.split_whitespace();
    // Ended, and not waited for yet.
    if fields.next()? == "Z" {
        return None;
    }
    let parent = fields.next()?.parse().ok()?;
    let group = fields.next()?.parse().ok()?;
    let session = fields.next()?.parse().ok()?;
    Some(Process {
        parent,
        leads: session == pid,
        place: Some(Place { group, session }),
        name: before.split_once('(')?.1.to_string(),
    })
}

/// Every process of this machine, by its ID.
#[cfg(not(target_os = "linux"))]
fn processes() -> anyhow::Result<BTreeMap<u32, Process>> {
    let output = link_secretive::process::command("ps")
        .args(["-axo", "pid=,ppid=,stat=,comm="])
        .output()?;
    anyhow::ensure!(
        output.status.success(),
        "ps didn't list this machine's processes: {}",
        String::from_utf8_lossy(&output.stderr).trim()
    );
    Ok(String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter_map(listed)
        .collect())
}

/// A process, as `ps` lists it: `s` in its state for one leading a
/// session, `Z` for one ended.
#[cfg(any(test, not(target_os = "linux")))]
fn listed(line: &str) -> Option<(u32, Process)> {
    let mut fields = line.split_whitespace();
    let pid = fields.next()?.parse().ok()?;
    let parent = fields.next()?.parse().ok()?;
    let state = fields.next()?;
    let program = fields.collect::<Vec<_>>().join(" ");
    (!state.starts_with('Z')).then(|| {
        let name = program.rsplit('/').next().unwrap_or_default().to_string();
        let leads = state.contains('s');
        (
            pid,
            Process {
                parent,
                leads,
                place: None,
                name,
            },
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What's left under `root` where no helper is known, by name.
    fn left_among(root: u32, processes: &BTreeMap<u32, Process>) -> Option<String> {
        walk(root, processes, |_, _| false).map(|pid| processes[&pid].name.clone())
    }

    /// A sandboxed harness's processes, as `ps` lists them, and `more`.
    fn running(more: &str) -> Option<String> {
        let harness = "\
            10 1 Ss /opt/lnk/lnk-sandbox-proxy\n\
            11 10 S bwrap\n\
            12 11 Ss bwrap\n\
            13 12 S /opt/lnk/lnk-hermes\n\
            14 13 Ssl /opt/hermes/python3\n\
            15 13 Sl node\n\
            16 15 S node\n";
        let processes = format!("{harness}{more}")
            .lines()
            .filter_map(listed)
            .collect();
        left_among(10, &processes)
    }

    /// The programs a harness is made of are no command, even one its
    /// adapter started in a session of its own.
    #[test]
    fn a_harness_at_rest_left_nothing_running() {
        assert_eq!(running(""), None);
        // Another program of this machine's isn't the harness's.
        assert_eq!(running("20 1 Ss sleep\n"), None);
        // One that ended, and isn't waited for yet.
        assert_eq!(running("20 14 Zs sleep\n"), None);
    }

    /// A command its harness started in a session of its own is, and so
    /// is one whose shell ended since, taken in by the sandbox.
    #[test]
    fn a_command_in_the_background_is_left_running() {
        assert_eq!(running("20 14 Ss /bin/bash\n"), Some("bash".into()));
        assert_eq!(running("20 16 Ss sleep\n"), Some("sleep".into()));
        assert_eq!(running("20 12 Ss sleep\n"), Some("sleep".into()));
    }

    /// One whose shell has ended is taken in by the sandbox or the proxy
    /// around the harness, and still counts, in a session of its own or
    /// not. What those started themselves (the harness, a tool's server)
    /// never does.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_command_whose_shell_ended_is_left_running() {
        // Process, name, parent, group, session.
        type Row = (u32, &'static str, u32, u32, u32);
        let left = |rows: &[Row]| {
            let processes = rows
                .iter()
                .filter_map(|(pid, name, parent, group, session)| {
                    let stat = format!("{pid} ({name}) S {parent} {group} {session} 0");
                    Some((*pid, stated(*pid, &stat)?))
                })
                .collect();
            left_among(10, &processes)
        };
        let direct = [
            (10, "lnk-sandbox", 1, 10, 10),
            (30, "python3", 10, 30, 10),
            (31, "lnk-sandbox", 30, 10, 10),
            (32, "node", 10, 32, 10),
        ];
        let boxed = [
            (10, "lnk-sandbox", 1, 10, 10),
            (11, "lnk-sandbox", 10, 11, 10),
            (12, "bwrap", 11, 12, 10),
            (13, "bwrap", 12, 13, 13),
            (14, "lnk-sandbox", 13, 13, 13),
            (15, "python3", 14, 15, 13),
            (16, "lnk-sandbox", 11, 16, 10),
        ];
        // With no proxy in it, the harness is the sandbox's own child.
        let bare = [
            (10, "lnk-sandbox", 1, 10, 10),
            (12, "bwrap", 10, 10, 10),
            (13, "bwrap", 12, 13, 13),
            (15, "python3", 13, 13, 13),
        ];
        for (rows, by, group, session) in [
            (&direct[..], 10, 30, 10),
            (&boxed[..], 14, 15, 13),
            (&boxed[..], 13, 15, 13),
            (&bare[..], 13, 39, 13),
        ] {
            assert_eq!(left(rows), None);
            let taken = |group, session| {
                let taken = (40, "sleep", by, group, session);
                left(&[rows, &[taken]].concat())
            };
            let found = Some("sleep".to_string());
            assert_eq!(taken(40, 40), found, "in a session of its own, by {by}");
            assert_eq!(taken(39, 39), found, "in its shell's, by {by}");
            assert_eq!(taken(group, session), found, "in the harness's, by {by}");
        }
    }

    /// This machine's own processes are read: a session leader under
    /// this test is found.
    #[test]
    fn a_real_session_is_found_until_it_ends() {
        let home = link_test_kit::TempDir::new("idle-commands");
        let mut command = link_test_kit::env::command("sleep", home.path());
        let mut slept = link_test_kit::ChildGroup::spawn_session(command.arg("60")).unwrap();
        let found = || left(Some(std::process::id()), &Helpers::default()).unwrap();
        // Its name is its program's once it runs it.
        link_test_kit::eventually("the command", std::time::Duration::from_secs(10), || {
            processes()
                .unwrap()
                .get(&slept.id())
                .is_some_and(|p| p.leads && p.name == "sleep")
        });
        assert!(found().is_some());
        slept.stop();
        assert!(!processes().unwrap().contains_key(&slept.id()));
    }

    /// Everything a test's harness started, each in a session of its own,
    /// ended with the test however it ends.
    #[cfg(target_os = "linux")]
    struct Tree(link_test_kit::ChildGroup);

    #[cfg(target_os = "linux")]
    impl Drop for Tree {
        fn drop(&mut self) {
            for pid in tree(self.0.id()).unwrap_or_default() {
                // SAFETY: a signal to a process this test started.
                unsafe { libc::kill(pid as i32, libc::SIGKILL) };
            }
        }
    }

    /// A helper its harness kept in a session of its own before it
    /// listened is no command, nor is another it starts since that runs
    /// the same. What the helper starts since is one, in the helper's
    /// session or its own, and so is what the harness starts.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_harnesss_own_helper_is_no_command_and_what_it_runs_is() {
        use std::io::Write;
        // How work starts: by the harness, or by its helper in either.
        for work in ["work", "helped setsid", "helped env"] {
            let home = link_test_kit::TempDir::new("idle-helpers");
            // A helper is told its harness's ID, and the first, once it's
            // asked, runs one thing more. It runs nothing else.
            std::fs::write(
                home.path().join("helper"),
                "if [ -e first ]; then read -r how < never; fi\n: > first\n\
                 read -r how < go\n$how sleep 61 &\nwait\n",
            )
            .unwrap();
            let harness = "mkfifo go never\nwhile read -r what how; do case $what in \
                 helper) setsid sh helper $$ & ;; \
                 work) setsid sleep 61 & ;; \
                 helped) echo \"$how\" > go ;; esac; done";
            let mut command = link_test_kit::env::command("sh", home.path());
            command
                .args(["-c", harness])
                .current_dir(home.path())
                .stdin(std::process::Stdio::piped());
            let mut harness = Tree(link_test_kit::ChildGroup::spawn_session(&mut command).unwrap());
            let mut asks = harness.0.take_stdin().unwrap();
            let id = harness.0.id();
            let root = Some(id);
            // How many under it run `program` for good.
            let running = |program: &str| {
                let all = processes().unwrap();
                let under = tree(id).unwrap();
                under
                    .iter()
                    .filter(|pid| all.get(pid).is_some_and(|p| p.name == program))
                    .filter(|pid| command_line(**pid).is_some_and(|line| line.len() > 1))
                    .count()
            };
            let soon = std::time::Duration::from_secs(20);
            let helpers = |count| {
                link_test_kit::eventually("its helper", soon, || {
                    let all = processes().unwrap();
                    let under = tree(id).unwrap();
                    let stands = |pid: &&u32| {
                        all.get(pid).is_some_and(|p| p.leads)
                            && command_line(**pid).is_some_and(|line| line[1] == "helper")
                    };
                    under.iter().filter(stands).count() == count
                });
            };
            writeln!(asks, "helper").unwrap();
            helpers(1);
            let known = Helpers::standing(root).unwrap();
            assert!(left(root, &Helpers::default()).unwrap().is_some());
            assert_eq!(left(root, &known).unwrap(), None);
            writeln!(asks, "helper").unwrap();
            helpers(2);
            assert_eq!(left(root, &known).unwrap(), None, "another the same");
            writeln!(asks, "{work}").unwrap();
            link_test_kit::eventually("the work", soon, || running("sleep") == 1);
            assert_eq!(left(root, &known).unwrap(), Some("sleep".into()), "{work}");
        }
    }

    /// What a session kept apart runs is no command of the agent that
    /// started it, which its sleep wouldn't end: the sandbox's bridge,
    /// with every agent's tools' servers and what those detach. What isn't
    /// written down as apart, the same otherwise, is.
    #[cfg(target_os = "linux")]
    #[test]
    fn what_a_session_kept_apart_runs_is_not_left_running() {
        if !crate::settings::tests::own_config() {
            return;
        }
        let home = link_test_kit::TempDir::new("idle-apart");
        // Two alike, the first of them written down.
        let shared = "setsid sh -c 'setsid sleep 61 & wait' & ";
        let mut command = link_test_kit::env::command("sh", home.path());
        command.args(["-c", &format!("{shared}{shared}wait")]);
        let agent = Tree(link_test_kit::ChildGroup::spawn_session(&mut command).unwrap());
        let root = agent.0.id();
        let soon = std::time::Duration::from_secs(20);
        let started = link_test_kit::eventually("both, and what they run", soon, || {
            let all = processes().unwrap();
            let named = |parent: u32, name: &str| -> Vec<u32> {
                all.iter()
                    .filter(|(_, p)| p.parent == parent && p.leads && p.name == name)
                    .map(|(pid, _)| *pid)
                    .collect()
            };
            let both = named(root, "sh");
            let run = both.iter().all(|pid| named(*pid, "sleep").len() == 1);
            (both.len() == 2 && run).then_some(both)
        });
        link_service::apart::made(started[0]).unwrap();
        let left = || left(Some(root), &Helpers::default()).unwrap();
        assert!(left().is_some(), "the other's isn't apart");
        link_service::apart::made(started[1]).unwrap();
        assert_eq!(left(), None);
    }
}
