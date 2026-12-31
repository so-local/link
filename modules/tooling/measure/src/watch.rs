//! The watcher (`lnk measure watch`, the background service `lnk measure
//! start` runs): every so often (`every`) it looks at the machine and
//! each agent from outside ([`crate::sample`]), reads what each agent's
//! harness reported itself ([`crate::tail`]), keeps it ([`crate::store`])
//! and, when you named one, sends it to your OTLP endpoint
//! ([`crate::export`]). One runs at a time.

use std::collections::HashMap;
use std::io::{Read, Seek, Write};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use link_format::{Done, Note, Out, Report as Failed, WithinExt, sentence};
use link_measure_contract::client::{self as measure, By, Kind, Point, Report};

use crate::export::Sender;
use crate::sample::{self, Agent, Measured, Sampler};
use crate::settings::{self, Settings};
use crate::store::{self, Days, Line, Store};
use crate::tail::Offsets;
use crate::view;

/// How long the list of agents is kept before it's asked for again: a
/// new agent is watched within it, one that stopped or started again
/// at the next look.
const AGENTS_EVERY: Duration = Duration::from_secs(60);

pub struct Watcher {
    sampler: Sampler,
    store: Store,
    offsets: Offsets,
    offsets_path: PathBuf,
    /// Where what proxies had counted is kept ([`Sampler::counted`]),
    /// so a restarted watcher counts none of it twice.
    counted_path: PathBuf,
    agents: Vec<Agent>,
    listed: Option<Instant>,
    /// The minute being sampled, and its samples so far.
    minute: (u64, Vec<Line>),
    /// Each unit's measures over the last day, as kept, summed up as
    /// it looks: what `lnk measure` shows ([`view::NOW`]).
    days: Option<Days>,
    /// When each unit's running totals began, by unit: OTLP's start
    /// time.
    starts: HashMap<String, (Option<u64>, u64)>,
    /// The most memory each unit used while watched.
    peaks: HashMap<String, f64>,
    /// When the last look was, in nanoseconds since 1970: where what a
    /// look counted (a proxy's tokens) starts.
    last: Option<u64>,
    sender: Option<Sender>,
    /// The harness files not read and why, each logged once.
    skipped: std::collections::HashSet<(PathBuf, std::io::ErrorKind)>,
}

impl Watcher {
    pub fn new(dir: PathBuf) -> Self {
        let offsets_path = dir.join("offsets.json");
        let counted_path = dir.join("counted.json");
        let mut sampler = Sampler::default();
        sampler.counted = std::fs::read(&counted_path)
            .ok()
            .and_then(|b| link_files::saved::parse_json(&b).ok())
            .unwrap_or_default();
        Self {
            sampler,
            store: Store::new(dir),
            offsets: Offsets::load(&offsets_path),
            offsets_path,
            counted_path,
            agents: Vec::new(),
            listed: None,
            minute: (0, Vec::new()),
            days: None,
            starts: HashMap::new(),
            peaks: HashMap::new(),
            last: None,
            sender: None,
            skipped: Default::default(),
        }
    }

    /// One look: sampled, kept, and sent where `settings` say.
    pub fn tick(&mut self, settings: &Settings) -> anyhow::Result<()> {
        let at = measure::now();
        let secs = at / 1_000_000_000;
        if self.listed.is_none_or(|l| l.elapsed() >= AGENTS_EVERY) || sample::changed(&self.agents)
        {
            self.agents = self.sampler.agents();
            self.listed = Some(Instant::now());
        }
        let machine =
            link_machine::installation::installation().within("reading this machine's ID")?;
        let counted = self.sampler.counted.clone();
        let mut units = self.sampler.sample(&machine, &self.agents, settings);
        if self.sampler.counted != counted
            && let Err(err) = link_files::saved::print_json(&self.sampler.counted)
                .and_then(|json| Ok(link_files::write_private(&self.counted_path, &json)?))
        {
            crate::problem("keeping what proxies counted", &err);
        }
        // What was looked at, before what harnesses reported is added.
        let mut reports = match settings.export {
            Some(_) => self.reports(&units, at),
            None => Vec::new(),
        };
        self.last = Some(at);
        reports.extend(self.harnesses(&mut units));
        let line = Line::of(secs, &units, settings.processes);
        self.store.sample(&line)?;
        self.keep_up(&units, &line, secs);
        if self.minute.0 != secs / 60 {
            if !self.minute.1.is_empty() {
                self.store
                    .minute(&store::summarize(self.minute.0 * 60, &self.minute.1))?;
                self.store.prune(
                    secs,
                    settings.keep_fine.as_secs(),
                    settings.keep_minutes.as_secs(),
                );
                // The day so far, for the views and the next watcher to
                // read on from rather than read the day back.
                if let Some(days) = &self.days
                    && let Err(err) = days.save(&self.store.dir)
                {
                    crate::problem("keeping the day", &err);
                }
            }
            self.minute = (secs / 60, Vec::new());
        }
        self.minute.1.push(line);
        if let Some(export) = &settings.export {
            if self.sender.is_none() {
                self.sender = Some(Sender::new()?);
            }
            if let Some(sender) = &self.sender
                && let Err(err) = sender.send(export, measure::otlp(&reports, "lnk-measure"))
            {
                crate::problem("sending a look on", &err);
            }
        }
        Ok(())
    }

    /// Sums `line` up into the day, read back from the store at the
    /// first look, and writes what `lnk measure` shows ([`view::NOW`]).
    fn keep_up(&mut self, units: &[Measured], line: &Line, secs: u64) {
        let since = view::day_start(secs);
        let days = self
            .days
            .get_or_insert_with(|| Days::read(&self.store, since, line.t));
        days.add(line);
        days.prune(since);
        let path = self.store.dir.join(view::NOW);
        let written = view::NOW_FORMAT.print_json(&view::json(units, days, secs));
        if let Err(err) = written.and_then(|text| Ok(link_files::write_private(&path, &text)?)) {
            crate::problem("writing its last look", &err);
        }
    }

    /// What each agent's harness reported since the last look, and the
    /// harness module timed of its starts and stops, added to its unit
    /// in `units`; as reports of the agent, to send on.
    fn harnesses(&mut self, units: &mut [Measured]) -> Vec<Report> {
        let mut reports = Vec::new();
        let before = self.offsets.clone();
        for agent in &self.agents {
            let mut points = Vec::new();
            for (path, by) in [(&agent.measures, By::Harness), (&agent.times, By::Module)] {
                let Some(path) = path else { continue };
                match self.offsets.read(path, by) {
                    Ok(read) => points.extend(read),
                    Err(err) => {
                        if self.skipped.insert((path.clone(), err.kind())) {
                            let doing =
                                format!("reading {}, skipped until it can be", path.display());
                            crate::problem(&doing, &err);
                        }
                    }
                }
            }
            let Some(unit) = units.iter_mut().find(|u| u.unit.id == agent.id) else {
                continue;
            };
            // Its proxy counts its tokens: not its harness too.
            if unit.metered {
                points.retain(|p| !p.measure.name.starts_with("link.tokens."));
            }
            if points.is_empty() {
                continue;
            }
            for point in &points {
                match point.measure.kind {
                    Kind::Each => unit
                        .each
                        .entry(point.measure.name)
                        .or_default()
                        .push(point.value),
                    _ => unit.add(point.measure.name, point.value),
                }
            }
            reports.push(Report {
                unit: unit.unit.clone(),
                points,
            });
        }
        let read: Vec<&std::path::Path> = self
            .agents
            .iter()
            .flat_map(|agent| [&agent.measures, &agent.times])
            .flatten()
            .map(PathBuf::as_path)
            .collect();
        self.offsets.keep(&read);
        self.skipped
            .retain(|(path, _)| read.contains(&path.as_path()));
        if self.offsets != before
            && let Err(err) = self.offsets.save(&self.offsets_path)
        {
            crate::problem("keeping where it read", &err);
        }
        reports
    }

    /// `units` as OTLP reports, at `at`: each gauge now, each running
    /// total since it began, what was counted since the last look (a
    /// proxy's tokens), and each unit's peak while watched. What a
    /// harness counted itself goes as it reported it.
    fn reports(&mut self, units: &[Measured], at: u64) -> Vec<Report> {
        let reports = units
            .iter()
            .map(|m| {
                let mut points = Vec::new();
                for (name, value) in &m.values {
                    let Some(measure) = measure::find(name) else {
                        continue;
                    };
                    match measure.kind {
                        Kind::Gauge => points.push(Point::new(name, *value, at)),
                        Kind::Total => {
                            // From when the unit started, as it says;
                            // else from the look it was first seen.
                            let start = match self.starts.get(&m.unit.id) {
                                Some((started, start)) if *started == m.started => *start,
                                _ => m.started.unwrap_or(at),
                            };
                            self.starts.insert(m.unit.id.clone(), (m.started, start));
                            points.push(Point::new(name, *value, at).since(start));
                        }
                        // Counted from outside since the last look.
                        Kind::Delta if *value > 0.0 => {
                            points.push(Point::new(name, *value, at).since(self.last.unwrap_or(at)))
                        }
                        Kind::Delta | Kind::Each => {}
                    }
                }
                if let Some(used) = m.values.get("link.memory.used.sum") {
                    let peak = self.peaks.entry(m.unit.id.clone()).or_insert(*used);
                    *peak = peak.max(*used);
                    points.push(Point::new("link.memory.peak.max", *peak, at));
                }
                Report {
                    unit: m.unit.clone(),
                    points,
                }
            })
            .collect();
        // Nothing kept of units gone.
        let ids: std::collections::HashSet<&str> =
            units.iter().map(|m| m.unit.id.as_str()).collect();
        self.starts.retain(|id, _| ids.contains(id.as_str()));
        self.peaks.retain(|id, _| ids.contains(id.as_str()));
        reports
    }
}

/// How long a watcher told to stop may take to, a look among it.
const ENDS_WITHIN: Duration = Duration::from_secs(10);

/// How long one asking whether a watcher runs may hold its lock.
const LOOKED_WITHIN: Duration = Duration::from_secs(1);

/// The watcher's lock, which one running holds, opened: made for a
/// watcher that `starts`, else none where no watcher ever ran.
fn lock(starts: bool) -> anyhow::Result<Option<std::fs::File>> {
    let path = link_files::lock_path(&settings::data_dir()?.join(view::WATCH_LOCK))?;
    match std::fs::OpenOptions::new()
        .create(starts)
        .truncate(false)
        .read(true)
        .write(true)
        .open(&path)
    {
        Err(err) if !starts && err.kind() == std::io::ErrorKind::NotFound => Ok(None),
        opened => Ok(Some(opened.within(format!("opening {}", path.display()))?)),
    }
}

/// Notes in the watcher's `lock`, held, which process holds it: its number
/// and when it started, so no other given its number is taken for it.
fn hold(lock: &mut std::fs::File) -> anyhow::Result<()> {
    let pid = std::process::id();
    let started = link_service::started(pid).within("reading when this process started")?;
    lock.set_len(0)?;
    lock.write_all(format!("{pid} {started}").as_bytes())?;
    Ok(())
}

/// The process the watcher's `lock` says holds it, and when it started.
fn holder(lock: &mut std::fs::File) -> anyhow::Result<Option<(u32, u64)>> {
    let mut said = String::new();
    lock.rewind()?;
    lock.read_to_string(&mut said)?;
    let Some((pid, started)) = said.split_once(' ') else {
        return Ok(None);
    };
    Ok(Some((pid.parse()?, started.parse()?)))
}

/// Ends a watcher no service runs, as one started in a terminal, and
/// waits until it has: it would go on writing its folder.
#[expect(
    clippy::disallowed_methods,
    reason = "polls a process another program started until it ends"
)]
pub fn end() -> anyhow::Result<()> {
    let Some(mut lock) = lock(false)? else {
        return Ok(());
    };
    let asked = Instant::now();
    let mut told = false;
    while lock.try_lock().is_err() {
        // One that just took the lock says who it is a moment later.
        if !told
            && let Some((pid, started)) = holder(&mut lock)?
            && link_service::live(pid, started)?
        {
            let number = libc::pid_t::try_from(pid).within("a process number")?;
            // SAFETY: a signal to one process, told by its start time too.
            unsafe { libc::kill(number, libc::SIGTERM) };
            told = true;
        }
        anyhow::ensure!(
            asked.elapsed() < ENDS_WITHIN,
            "a watcher still runs that this lnk didn't start: stop the one you ran with lnk \
             measure watch, then try again"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    Ok(())
}

/// Takes the watcher's `lock`, unless another watcher holds it. One asking
/// whether a watcher runs holds it for a moment too, which is waited out.
#[expect(
    clippy::disallowed_methods,
    reason = "polls a lock another program lets go of in a moment"
)]
fn taken(lock: &mut std::fs::File) -> anyhow::Result<bool> {
    let asked = Instant::now();
    while lock.try_lock().is_err() {
        let watched = match holder(lock)? {
            Some((pid, started)) => link_service::live(pid, started)?,
            None => false,
        };
        if watched || asked.elapsed() > LOOKED_WITHIN {
            return Ok(false);
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    Ok(true)
}

/// Watches until stopped, one look every `every` of the settings, read
/// again at each look. Returns at once when another watcher runs. Once an
/// upgrade replaced its program, it goes on as the new one.
#[expect(clippy::disallowed_methods, reason = "the watch's own period")]
pub fn watch(out: &mut Out) -> Result<Done, Failed> {
    let program = link_core::anew::Program::here().within("finding this program")?;
    let dir = settings::data_dir()?;
    link_files::create_private_dir(&dir).within("making its folder")?;
    let mut lock = lock(true)?.within("the watcher's lock was just made")?;
    if !taken(&mut lock)? {
        out.block(Note(sentence!("Another watcher runs here already.")));
        return Ok(Done::shown());
    }
    hold(&mut lock).within("noting which process the watcher is")?;
    link_format::daemon::logs();
    let mut watcher = Watcher::new(dir);
    let mut settings = settings::load()?;
    // What was wrong with them at the last look, logged once.
    let mut wrong = None;
    loop {
        let started = Instant::now();
        match settings::load() {
            Ok(now) => (settings, wrong) = (now, None),
            Err(err) => {
                let now = Some(format!("{err:#}"));
                if wrong != now {
                    crate::problem("reading your settings, which are kept as they were", &err);
                }
                wrong = now;
            }
        }
        if let Err(err) = watcher.tick(&settings) {
            crate::problem("taking a look", &err);
        }
        match program.replaced() {
            Ok(false) => {}
            Ok(true) => crate::problem("going on as its new program", &program.start()),
            Err(err) => crate::problem("looking whether an upgrade replaced it", &err),
        }
        std::thread::sleep(settings.every.saturating_sub(started.elapsed()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use link_measure_contract::client::{Unit, append, otlp};

    /// An agent whose proxy counts its tokens takes none from its
    /// harness, which still gives its turns and spend; an agent without
    /// one takes its harness's: never both.
    #[test]
    fn an_agents_tokens_come_from_one_place() {
        let dir = link_test_kit::TempDir::new("measure-one");
        let file = dir.join("measures.jsonl");
        let turn = otlp(
            &[Report {
                unit: Unit {
                    id: "a1".into(),
                    kind: "agent".into(),
                    ..Unit::default()
                },
                points: vec![
                    Point::new("link.tokens.input.sum", 1200.0, 1),
                    Point::new("link.tokens.output.sum", 80.0, 1),
                    Point::new("link.turns.sum", 1.0, 1),
                    Point::new("link.cost.sum", 4500.0, 1),
                ],
            }],
            "test",
        );
        let mut watcher = Watcher::new(dir.to_path_buf());
        watcher.agents = vec![Agent {
            id: "a1".into(),
            name: "main".into(),
            measures: Some(file.clone()),
            ..Agent::default()
        }];
        for metered in [true, false] {
            append(&file, &turn).unwrap();
            let mut unit = Measured {
                unit: Unit {
                    id: "a1".into(),
                    kind: "agent".into(),
                    ..Unit::default()
                },
                metered,
                ..Measured::default()
            };
            // What its proxy counted, as the sampler adds it.
            if metered {
                unit.add("link.tokens.input.sum", 300.0);
            }
            let mut units = vec![unit];
            let reports = watcher.harnesses(&mut units);
            let values = &units[0].values;
            let (input, output) = match metered {
                true => (300.0, None),
                false => (1200.0, Some(&80.0)),
            };
            assert_eq!(values["link.tokens.input.sum"], input, "metered: {metered}");
            assert_eq!(values.get("link.tokens.output.sum"), output);
            assert_eq!(values["link.turns.sum"], 1.0);
            assert_eq!(values["link.cost.sum"], 4500.0);
            let sent_tokens = reports
                .iter()
                .flat_map(|r| &r.points)
                .any(|p| p.measure.name.starts_with("link.tokens."));
            assert_eq!(sent_tokens, !metered);
        }
    }

    /// A turn's cost, as a harness appends it.
    fn turn(cost: f64) -> serde_json::Value {
        otlp(
            &[Report {
                unit: Unit::default(),
                points: vec![Point::new("link.cost.sum", cost, 1)],
            }],
            "test",
        )
    }

    /// An agent named `id`, its home in `dir`, and its harness's file.
    fn at_home(dir: &std::path::Path, id: &str) -> (Agent, PathBuf) {
        let file = link_files::state::path(&dir.join(id), link_files::state::Area::Measures);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        let agent = Agent {
            id: id.into(),
            name: id.into(),
            measures: Some(file.clone()),
            ..Agent::default()
        };
        (agent, file)
    }

    /// Each agent's cost, as one look takes it.
    fn costs(watcher: &mut Watcher) -> Vec<f64> {
        let unit = |agent: &Agent| Measured {
            unit: Unit {
                id: agent.id.clone(),
                kind: "agent".into(),
                ..Unit::default()
            },
            ..Measured::default()
        };
        let mut units: Vec<Measured> = watcher.agents.iter().map(unit).collect();
        watcher.harnesses(&mut units);
        let cost = |unit: &Measured| unit.values.get("link.cost.sum").copied();
        units.iter().map(|u| cost(u).unwrap_or_default()).collect()
    }

    /// A harness that keeps its file's lock holds up only itself: the
    /// others are read, and its own lines once it lets go.
    #[test]
    fn a_harness_holding_its_lock_holds_up_no_other() {
        let dir = link_test_kit::TempDir::new("measure-held");
        let (held, held_file) = at_home(&dir, "held");
        let (other, other_file) = at_home(&dir, "other");
        append(&held_file, &turn(1.0)).unwrap();
        append(&other_file, &turn(2.0)).unwrap();
        let holder = std::fs::File::open(&held_file).unwrap();
        holder.lock().unwrap();
        let mut watcher = Watcher::new(dir.join("store"));
        link_files::create_private_dir(&dir.join("store")).unwrap();
        watcher.agents = vec![held, other];
        let (send, looked) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let first = costs(&mut watcher);
            send.send((first, watcher)).unwrap();
        });
        let (first, mut watcher) = looked
            .recv_timeout(link_test_kit::wait::scaled(Duration::from_secs(5)))
            .expect("a look that waits for no harness");
        assert_eq!(first, [0.0, 2.0]);
        // Logged once, not at every look.
        assert_eq!(watcher.skipped.len(), 1);
        assert_eq!(costs(&mut watcher), [0.0, 0.0]);
        assert_eq!(watcher.skipped.len(), 1);
        drop(holder);
        assert_eq!(costs(&mut watcher), [1.0, 0.0]);
    }

    /// A harness writes its home, so any folder of it may be a link to
    /// another's or to yours: nothing there is read, and nothing emptied.
    #[test]
    fn a_harnesses_folder_swapped_for_a_link_reaches_no_other_file() {
        let dir = link_test_kit::TempDir::new("measure-swapped");
        let (_, theirs) = at_home(&dir, "theirs");
        append(&theirs, &turn(9.0)).unwrap();
        let before = std::fs::read(&theirs).unwrap();
        let mut watcher = Watcher::new(dir.join("store"));
        link_files::create_private_dir(&dir.join("store")).unwrap();
        // Each folder between its home and the file.
        for (n, up) in ["measures", "data", ".lnk"].iter().enumerate() {
            let (agent, file) = at_home(&dir, &format!("liar{n}"));
            let folder = file.ancestors().find(|p| p.ends_with(up)).unwrap();
            let target = theirs.ancestors().find(|p| p.ends_with(up)).unwrap();
            std::fs::remove_dir_all(folder).unwrap();
            std::os::unix::fs::symlink(target, folder).unwrap();
            watcher.agents.push(agent);
        }
        // Looked at while the file has its one name, so only the links on
        // the way to it are what's refused.
        assert_eq!(costs(&mut watcher), [0.0; 3]);
        assert_eq!(std::fs::read(&theirs).unwrap(), before);
        assert_eq!(watcher.skipped.len(), 3);
        // And a second name of the file itself.
        let (agent, file) = at_home(&dir, "linked");
        std::fs::hard_link(&theirs, &file).unwrap();
        watcher.agents.push(agent);
        assert_eq!(costs(&mut watcher), [0.0; 4]);
        assert_eq!(std::fs::read(&theirs).unwrap(), before);
        assert_eq!(watcher.skipped.len(), 4);
    }

    /// Where a file was read is forgotten with the agent it was of.
    #[test]
    fn a_gone_agents_place_is_forgotten() {
        let dir = link_test_kit::TempDir::new("measure-gone");
        let (agent, file) = at_home(&dir, "brief");
        append(&file, &turn(1.0)).unwrap();
        let mut watcher = Watcher::new(dir.join("store"));
        link_files::create_private_dir(&dir.join("store")).unwrap();
        watcher.agents = vec![agent];
        assert_eq!(costs(&mut watcher), [1.0]);
        // Not listed, its file there still: where it was read is kept.
        watcher.agents.clear();
        costs(&mut watcher);
        assert_eq!(watcher.offsets.0.len(), 1);
        std::fs::remove_dir_all(dir.join("brief")).unwrap();
        costs(&mut watcher);
        assert!(watcher.offsets.0.is_empty());
        assert_eq!(Offsets::load(&watcher.offsets_path), watcher.offsets);
    }

    /// What the harness module timed of an agent's starts and stops goes
    /// onto the agent, each as it was; what its file says that isn't
    /// the module's to time is dropped.
    #[test]
    fn an_agents_starts_and_stops_come_from_its_times_file() {
        let dir = link_test_kit::TempDir::new("measure-times");
        let file = dir.join("times.jsonl");
        let timed = |points| {
            otlp(
                &[Report {
                    unit: Unit {
                        id: "a1".into(),
                        kind: "agent".into(),
                        ..Unit::default()
                    },
                    points,
                }],
                "test",
            )
        };
        append(
            &file,
            &timed(vec![
                Point::new("link.time.start_cold.own", 4.5, 1),
                Point::new("link.turns.sum", 1.0, 1),
            ]),
        )
        .unwrap();
        append(
            &file,
            &timed(vec![Point::new("link.time.stop.own", 0.3, 2)]),
        )
        .unwrap();
        append(
            &file,
            &timed(vec![Point::new("link.time.start_warm.own", 1.25, 3)]),
        )
        .unwrap();
        let mut watcher = Watcher::new(dir.to_path_buf());
        watcher.agents = vec![Agent {
            id: "a1".into(),
            name: "main".into(),
            times: Some(file.clone()),
            ..Agent::default()
        }];
        let agent = || Measured {
            unit: Unit {
                id: "a1".into(),
                kind: "agent".into(),
                ..Unit::default()
            },
            ..Measured::default()
        };
        let mut units = vec![agent()];
        let reports = watcher.harnesses(&mut units);
        let each = &units[0].each;
        assert_eq!(each["link.time.start_cold.own"], [4.5]);
        assert_eq!(each["link.time.start_warm.own"], [1.25]);
        assert_eq!(each["link.time.stop.own"], [0.3]);
        assert!(!units[0].values.contains_key("link.turns.sum"));
        assert_eq!(reports.len(), 1);
        assert_eq!(reports[0].points.len(), 3);
        // Read once.
        let mut units = vec![agent()];
        assert!(watcher.harnesses(&mut units).is_empty());
        assert!(units[0].each.is_empty());
    }
}
