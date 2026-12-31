//! The power cut at any step of a move, then at any step of what recovers
//! it, then at any step of what recovers that: at each point one whole
//! copy of every agent is somewhere, and at most one of its copies runs.
//! Left alone at last, the agent answers in one place and nothing of the
//! move is left.

use std::collections::{BTreeSet, VecDeque};
use std::os::unix::process::CommandExt;
use std::sync::Mutex;

use super::*;

/// How much of it is tried.
#[derive(Clone, Copy, PartialEq)]
enum Tried {
    /// The move cut as it last asks whether the agent answers, both copies
    /// whole, and what recovers it cut at each step of the removal of one,
    /// the box started again after that.
    Removals,
    /// The move cut once a start it asked for is done, what started having
    /// worked and stopped since.
    Starts,
    /// The move cut at each step of an agent being put in place where it
    /// goes, then what recovers it as it ends that copy's removal.
    Arrivals,
    /// The move and what recovers it, each cut at every step, and what
    /// recovers that cut at every step from one in [`THIRDS`] of the points
    /// it's come to.
    Everything,
    /// [`Tried::Everything`], for a team, whose steps are many more: a third
    /// cut from one in [`TEAM_THIRDS`].
    Team,
}

/// Of the points two cuts lead to, the one in how many a third is tried
/// from.
const THIRDS: usize = 8;

/// [`THIRDS`], for a team.
const TEAM_THIRDS: usize = 64;

/// More steps than a removal or an arrival has.
const WITHIN: usize = 200;

/// How many worlds [`Tried::Everything`] is tried in at once.
const WORLDS: usize = 4;

impl Tried {
    /// How many times the power is cut, the move's own cut the first.
    fn cuts(self) -> usize {
        match self {
            Tried::Starts => 1,
            Tried::Removals | Tried::Arrivals => 2,
            Tried::Everything | Tried::Team => 3,
        }
    }

    /// Whether the power is cut again from the `made`th point, which took
    /// `cuts`.
    fn goes_on(self, cuts: usize, made: usize) -> bool {
        let thirds = match self {
            Tried::Team => TEAM_THIRDS,
            _ => THIRDS,
        };
        cuts < self.cuts() && (cuts < 2 || made.is_multiple_of(thirds))
    }

    fn at_every_step(self) -> bool {
        matches!(self, Tried::Everything | Tried::Team)
    }

    /// How many worlds it's tried in.
    fn worlds(self) -> usize {
        match self {
            Tried::Removals | Tried::Starts | Tried::Arrivals => 1,
            Tried::Everything | Tried::Team => WORLDS,
        }
    }

    /// Whether a run that takes `steps` is cut at `cut`, its `nth` cut.
    fn cuts_at(self, nth: usize, cut: Cut, steps: &[String]) -> bool {
        let leaves = |step: &String| step.contains(" left ");
        if self == Tried::Starts {
            return matches!(cut, Cut::After(step) if steps[step - 1].contains(" start "));
        }
        if let Cut::Arrive(_) = cut {
            return self.at_every_step() || self == Tried::Arrivals;
        }
        if self == Tried::Arrivals {
            // Then as its copy's removal ends, its settings gone.
            return nth > 1
                && matches!(cut, Cut::Before(step) if steps[step - 1].contains("storage leave"));
        }
        let asked = steps
            .iter()
            .take_while(|step| !leaves(step))
            .collect::<Vec<_>>()
            .iter()
            .rposition(|step| step.contains("show --json"));
        self.at_every_step()
            || match cut {
                Cut::Before(step) if nth == 1 => asked == Some(step - 1),
                Cut::Before(step) | Cut::After(step) => nth > 1 && leaves(&steps[step - 1]),
                Cut::Leave(_) => nth > 1,
                Cut::Arrive(_) => false,
            }
    }

    /// What happens after the `nth` cut.
    fn between(self, nth: usize) -> &'static [Meanwhile] {
        match self {
            Tried::Removals if nth == 1 => &[Meanwhile::Nothing],
            Tried::Arrivals => &[Meanwhile::Nothing],
            Tried::Removals => &[Meanwhile::BoxRestarted],
            Tried::Starts => &[
                Meanwhile::Worked,
                Meanwhile::BoxRestarted,
                Meanwhile::HereRestarted,
            ],
            Tried::Everything | Tried::Team => &[
                Meanwhile::Worked,
                Meanwhile::BoxRestarted,
                Meanwhile::HereRestarted,
            ],
        }
    }
}

/// Over the world's `lnk`: each call that asks a machine for something of
/// an agent is a step, numbered in `step`. The one `cut` names ends every
/// process of this run at once, as a power cut does, before it or
/// (`after 3`) once it's done; `leave 3` ends it before the third step of
/// the first `lnk agent left` to get that far, and `arrive 3` before the
/// third of the first agent put in place.
///
/// No service runs in tests, so what would run is marked, by machine and
/// agent: a start that got as far as its sandbox marks it, a stop and a
/// pause take the mark away, what runs says so, and can't have left. A
/// command on the box that asks its own `lnk` asks the box's.
const OVER: &str = r#"#!/bin/sh
root='@root@'
[ "$HOME_NAME" = there ] && [ "$1" = agent ] && set -- box run b1 -- "$@"
at=here
[ "$1 $2 $3" = "box run b1" ] && at=there
name='' last=''
for arg in "$@"; do
  case "$last" in -a|--agent) name=$arg ;; esac
  last=$arg
done
name=${name%@here}
case "$name" in
  *a1b2c3d4e5f6) name=main ;;
  *k3m4n5p6q7r8) name=cfo ;;
  *c9m8o7x6y5z4) name=cmo ;;
esac
runs="$root/runs/$at-$name"
verb=''
case " $* " in
  *" agent"*" show --json "*) verb=show ;;
  *" agent"*" start "*) verb=start ;;
  *" agent"*" stop "*) verb=stop ;;
  *" agent"*" pause "*) verb=pause ;;
  *" agent"*" left "*) verb=left ;;
  *" agent receive "*" --phase switch "*) verb=arrive ;;
esac
stopped() {
  how=$1; shift
  LNK_TEST_MOVE_STOP=${how#* } "$root/bin/lnk.world" "$@"; ended=$?
  [ $ended = 137 ] && { echo "$how: $*" > "$root/was-cut"; kill -KILL 0; }
  return $ended
}
do_it() {
  case "$verb" in
    show)
      if [ -e "$runs" ]; then
        said=$("$root/bin/lnk.world" "$@"); ended=$?
        printf '%s\n' "$said" | sed 's/"running": *false/"running":true/'
        return $ended
      fi ;;
    start)
      said=$(STARTS="$runs" "$root/bin/lnk.world" "$@" 2>&1); ended=$?
      [ -e "$runs" ] && return 0
      printf '%s\n' "$said"
      return $ended ;;
    pause)
      # What runs is paused as what sleeps is: marked, then stopped.
      if [ -e "$runs" ]; then
        id=$(sed -n 's/^id = "\(.*\)"/\1/p' "$root/$at/.lnk/safe/agents/$name/identity.toml")
        mkdir -p "$root/$at/.lnk/safe/agents/bridges/asleep"
        : > "$root/$at/.lnk/safe/agents/bridges/asleep/$id"
      fi ;;
    left)
      [ -e "$runs" ] && { echo "$name runs here" >&2; return 1; }
      [ -n "$leave" ] && { stopped "leave $leave" "$@"; return $?; } ;;
    arrive) [ -n "$arrive" ] && { stopped "arrive $arrive" "$@"; return $?; } ;;
  esac
  "$root/bin/lnk.world" "$@"; ended=$?
  case "$verb" in stop|pause) [ $ended = 0 ] && rm -f "$runs" ;; esac
  return $ended
}
cut=$(cat "$root/cut" 2>/dev/null)
leave='' arrive='' when=''
case "$cut" in
  "leave "*) leave=${cut#leave } ;;
  "arrive "*) arrive=${cut#arrive } ;;
  "after "*) when=after cut=${cut#after } ;;
  ?*) when=before ;;
esac
case "$1 $2" in
  # Nothing holds it, so it starts: what follows is its sandbox's alone.
  "sandbox check") [ -n "$STARTS" ] && { : > "$STARTS"; exit 1; } ;;
  "sandbox tool") exit 0 ;;
esac
step=''
# What the run was typed as isn't a step, nor what only readies a box.
[ -n "$HOME_NAME" ] && case " $* " in
  *" agent route "*) ;;
  *" agent "*|" storage leave "*)
    until mkdir "$root/counting" 2>/dev/null; do :; done
    step=$(($(cat "$root/step" 2>/dev/null || echo 0) + 1))
    echo $step > "$root/step"
    echo "$*" >> "$root/steps"
    rmdir "$root/counting" ;;
esac
if [ -n "$when" ] && [ "$step" = "$cut" ]; then
  echo "$when $step: $*" > "$root/was-cut"
  [ $when = after ] && do_it "$@"
  kill -KILL 0
fi
do_it "$@"
"#;

/// Where a run is cut.
#[derive(Clone, Copy, Debug)]
enum Cut {
    Before(usize),
    After(usize),
    Leave(usize),
    Arrive(usize),
}

/// What happens between a cut and what's typed next.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Meanwhile {
    Nothing,
    /// What runs worked, and runs on: its files and its memory are newer.
    Worked,
    /// The same, and then the box started again, or its agents were
    /// stopped: nothing on it runs.
    BoxRestarted,
    /// The same, of this computer.
    HereRestarted,
}

/// How a point was come to, to say where it goes wrong.
type Path = Vec<String>;

/// The agents that move, and the files of each that make a copy whole.
struct Moves {
    agents: &'static [&'static str],
    /// What moves them, and what's typed after a cut.
    first: &'static [&'static str],
    next: &'static [&'static [&'static str]],
}

struct Cutting<'a> {
    world: World,
    moves: &'a Moves,
}

impl Cutting<'_> {
    fn new<'a>(test: &str, moves: &'a Moves, set_up: impl Fn(&World)) -> Cutting<'a> {
        let world = World::new(test);
        set_up(&world);
        std::fs::rename(world.bin.join("lnk"), world.bin.join("lnk.world")).unwrap();
        executable(
            &world.bin.join("lnk"),
            &OVER.replace("@root@", &world.root.display().to_string()),
        );
        std::fs::create_dir_all(world.root.join("runs")).unwrap();
        // Each machine knows itself, as it would by now.
        ok(&world.lnk_agent(&["list", "--here"]));
        ok(&world.lnk_agent_there(&["list", "--here"]));
        Cutting { world, moves }
    }

    /// `lnk agent <args>` here, cut at `cut`: what it said, and whether it
    /// was cut.
    fn run(&self, args: &[&str], cut: Option<Cut>) -> (String, bool) {
        let root = &self.world.root;
        for left in ["cut", "step", "steps", "was-cut"] {
            if root.join(left).exists() {
                std::fs::remove_file(root.join(left)).unwrap();
            }
        }
        if root.join("counting").exists() {
            std::fs::remove_dir(root.join("counting")).unwrap();
        }
        if let Some(cut) = cut {
            let cut = match cut {
                Cut::Before(step) => format!("{step}"),
                Cut::After(step) => format!("after {step}"),
                Cut::Leave(step) => format!("leave {step}"),
                Cut::Arrive(step) => format!("arrive {step}"),
            };
            write(&root.join("cut"), &cut);
        }
        let mut command = self
            .world
            .command_by(&self.world.bin.join("lnk"), &[&["agent"], args].concat());
        // A run is a group of its own: a cut ends all of it.
        let output = command.process_group(0).output().unwrap();
        (text(&output), root.join("was-cut").exists())
    }

    /// The steps the last run took.
    fn steps(&self) -> Vec<String> {
        let steps = std::fs::read_to_string(self.world.root.join("steps"));
        steps.map_or(Vec::new(), |steps| {
            steps.lines().map(str::to_string).collect()
        })
    }

    /// Where agent `name` has a whole copy, by its files, and where it runs.
    fn copies(&self, name: &str) -> (Vec<&'static str>, Vec<&'static str>) {
        let places = [("here", &self.world.here), ("there", &self.world.there)];
        let worked = std::fs::read_to_string(self.world.root.join(format!("runs/worked-{name}")));
        // The copy that worked last is the only whole one.
        let last = worked.unwrap_or_else(|_| name.to_string());
        let whole = places.iter().filter(|(_, home)| {
            let has = |path: &str, text: &str| {
                std::fs::read_to_string(home.join(path)).is_ok_and(|had| had.contains(text))
            };
            has(&format!("Link/Safe/Agents/{name}/agent.toml"), "fake")
                && has(&format!("Link/Agents/{name}/home/notes.txt"), &last)
                && has(
                    &format!(".lnk/data/agents/{name}/harnesses/fake/.fake/memory/first"),
                    &last,
                )
        });
        let runs = places.iter().filter(|(place, _)| {
            self.world
                .root
                .join(format!("runs/{place}-{name}"))
                .exists()
        });
        (
            whole.map(|(place, _)| *place).collect(),
            runs.map(|(place, _)| *place).collect(),
        )
    }

    /// Each agent whole somewhere, and running in one place at most.
    fn check(&self, path: &Path, said: &str) -> Result<(), String> {
        for name in self.moves.agents {
            let (whole, runs) = self.copies(name);
            let wrong = match (whole.len(), runs.len()) {
                (0, _) => format!("no whole copy of {name} is left"),
                (_, 2) => format!("{name} runs in both places"),
                _ => continue,
            };
            return Err(format!("{wrong}:\n  {}\n{said}", path.join("\n  ")));
        }
        Ok(())
    }

    /// The journals of moves this computer still has to end.
    fn unfinished(&self) -> Vec<PathBuf> {
        let moving = self.world.here.join(".lnk/safe/agents/transfers/moving");
        [moving.join("teams"), moving]
            .iter()
            .filter_map(|folder| std::fs::read_dir(folder).ok())
            .flatten()
            .map(|entry| entry.unwrap().path())
            .filter(|path| path.extension().is_some_and(|ext| ext == "toml"))
            .collect()
    }

    /// Whether agent `name` runs nowhere, and nothing but a start of its own
    /// is to run it: its move is over, or hadn't come to the switch of one
    /// that never ran.
    fn rests(&self, name: &str) -> bool {
        let runs = self.world.root.join("runs");
        let ran = runs.join(format!("worked-{name}")).exists();
        let to_run = |journal: PathBuf| {
            let journal = std::fs::read_to_string(journal).unwrap();
            let early = ["\"copy\"", "\"paused\""];
            ran || !early
                .iter()
                .any(|step| journal.contains(&format!("step = {step}")))
        };
        self.copies(name).1.is_empty() && !self.unfinished().into_iter().any(to_run)
    }

    /// The machines as they are, kept in `to`.
    fn keep(&self, to: &std::path::Path) {
        copy_all(&self.world.root, to);
    }

    /// The machines as [`Self::keep`] kept them in `from`.
    fn put(&self, from: &std::path::Path) {
        for part in PARTS {
            let at = self.world.root.join(part);
            if at.exists() {
                std::fs::remove_dir_all(at).unwrap();
            }
        }
        copy_all(from, &self.world.root);
    }

    /// Whether anything came of it.
    fn meanwhile(&self, meanwhile: Meanwhile) -> bool {
        let stops = match meanwhile {
            Meanwhile::Nothing => return true,
            Meanwhile::Worked => "",
            Meanwhile::BoxRestarted => "there",
            Meanwhile::HereRestarted => "here",
        };
        let runs = self.world.root.join("runs");
        let mut came = meanwhile == Meanwhile::Worked;
        for name in self.moves.agents {
            for (place, home) in [("here", &self.world.here), ("there", &self.world.there)] {
                let mark = runs.join(format!("{place}-{name}"));
                if !mark.exists() {
                    continue;
                }
                let worked = runs.join(format!("worked-{name}"));
                let before = std::fs::read_to_string(&worked).unwrap_or_default();
                let now = format!("{before}{name} worked. ");
                for at in made_of(name) {
                    write(&home.join(at), &now);
                }
                write(&worked, &now);
                if place == stops {
                    std::fs::remove_file(mark).unwrap();
                    came = true;
                }
            }
        }
        came
    }
}

/// What agent `name` changes as it works: a file of its own, and its memory.
fn made_of(name: &str) -> [String; 2] {
    [
        format!("Link/Agents/{name}/home/notes.txt"),
        format!(".lnk/data/agents/{name}/harnesses/fake/.fake/memory/first"),
    ]
}

/// What of a world a run changes.
const PARTS: [&str; 3] = ["here", "there", "runs"];

fn copy_all(from: &std::path::Path, to: &std::path::Path) {
    std::fs::create_dir_all(to).unwrap();
    for part in PARTS {
        let copied = link_test_kit::env::command("cp", to)
            .arg("-a")
            .arg(from.join(part))
            .arg(to)
            .status()
            .unwrap();
        assert!(copied.success());
    }
}

/// What a kept world holds, but for when things happened: two cuts that
/// leave the same are one.
fn told_apart(kept: &std::path::Path) -> BTreeSet<String> {
    fn plain(text: &str) -> String {
        // A time, a date or a move's ID.
        let mut plain = String::new();
        for word in text.split_inclusive(|c: char| !(c.is_ascii_alphanumeric() || c == '-')) {
            let told = word.trim_end_matches(|c: char| !c.is_ascii_alphanumeric());
            let digits = told.chars().filter(char::is_ascii_digit).count();
            let varies = told.len() >= 10 && digits >= 6 && !told.starts_with(ID);
            plain.push_str(if varies { "_" } else { word });
        }
        plain
    }
    let mut found = BTreeSet::new();
    let mut folders = vec![kept.to_path_buf()];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(&folder).unwrap() {
            let path = entry.unwrap().path();
            let at = path.strip_prefix(kept).unwrap().display().to_string();
            // What it logged, and what a machine makes up anew each time.
            let same = [
                "data/logs",
                "installation.toml",
                "secrets.toml",
                "here.toml",
            ];
            if same.iter().any(|same| at.ends_with(same)) {
                continue;
            }
            if path.is_dir() && !path.is_symlink() {
                folders.push(path);
            } else {
                let held = std::fs::read(&path).unwrap_or_default();
                found.insert(format!(
                    "{} {}",
                    plain(&at),
                    plain(&String::from_utf8_lossy(&held))
                ));
            }
        }
    }
    found
}

/// A point a cut left the machines at: how it was come to, and how many
/// cuts that took.
struct Point {
    kept: PathBuf,
    path: Path,
    cuts: usize,
    /// Which of its world's points it is.
    made: usize,
}

/// `moves` cut as `tried` says: none of it wrong.
fn cut(test: &str, tried: Tried, moves: &Moves, set_up: impl Fn(&World) + Sync) {
    let seen = Mutex::new(BTreeSet::new());
    let worlds = tried.worlds();
    let found: Vec<(usize, Vec<String>)> = std::thread::scope(|scope| {
        let (seen, set_up) = (&seen, &set_up);
        let parts: Vec<_> = (0..worlds)
            .map(|part| scope.spawn(move || cut_in(test, tried, moves, set_up, seen, part)))
            .collect();
        parts.into_iter().map(|part| part.join().unwrap()).collect()
    });
    let made: usize = found.iter().map(|(made, _)| made).sum();
    let wrong: Vec<_> = found.into_iter().flat_map(|(_, wrong)| wrong).collect();
    eprintln!("{test}: {made} cuts, {} points", seen.lock().unwrap().len());
    assert!(made > 0, "nothing was cut");
    assert!(
        wrong.is_empty(),
        "{} wrong:\n{}",
        wrong.len(),
        wrong.join("\n\n")
    );
}

/// The `part`th world of [`cut`]: the cuts of the move it takes, of every
/// world's, and what each leads to. How many it made, and what was wrong.
fn cut_in(
    test: &str,
    tried: Tried,
    moves: &Moves,
    set_up: impl Fn(&World),
    seen: &Mutex<BTreeSet<BTreeSet<String>>>,
    part: usize,
) -> (usize, Vec<String>) {
    let cutting = Cutting::new(&format!("{test}-{part}"), moves, set_up);
    let points = TempDir::new(&format!("{test}-points-{part}"));
    let start = points.join("0");
    cutting.keep(&start);
    let mut wrong = Vec::new();
    let mut made: usize = 0;
    let mut next = VecDeque::from([Point {
        kept: start,
        path: Vec::new(),
        cuts: 0,
        made: 0,
    }]);
    while let Some(point) = next.pop_front() {
        let typed: Vec<_> = match point.cuts {
            0 => vec![(Meanwhile::Nothing, moves.first)],
            _ => tried
                .between(point.cuts)
                .iter()
                .copied()
                .flat_map(|meanwhile| moves.next.iter().map(move |args| (meanwhile, *args)))
                .collect(),
        };
        for (meanwhile, args) in typed {
            let mut path = point.path.clone();
            if meanwhile != Meanwhile::Nothing {
                path.push(format!("{meanwhile:?}"));
            }
            // Left alone, it ends in one place.
            cutting.put(&point.kept);
            if !cutting.meanwhile(meanwhile) {
                continue;
            }
            let rests: Vec<_> = (moves.agents.iter())
                .filter(|name| !args.contains(name) && cutting.rests(name))
                .collect();
            let (said, _) = cutting.run(args, None);
            let steps = cutting.steps();
            let mut alone = path.clone();
            alone.push(args.join(" "));
            if let Err(err) = cutting.check(&alone, &said) {
                eprintln!("{err}");
                wrong.push(err);
            } else {
                for name in moves.agents {
                    let (whole, runs) = cutting.copies(name);
                    let stays = runs.is_empty() && rests.contains(&name);
                    if whole.len() != 1 || (runs != whole && !stays) {
                        wrong.push(format!(
                            "{name} is left in {whole:?}, and runs in {runs:?}:\n  {}\n{said}",
                            alone.join("\n  ")
                        ));
                    }
                }
                let left = cutting.unfinished();
                if !left.is_empty() {
                    wrong.push(format!(
                        "{left:?} is left of the move:\n  {}\n{said}",
                        alone.join("\n  ")
                    ));
                }
            }
            if !tried.goes_on(point.cuts, point.made) {
                continue;
            }
            let nth = point.cuts + 1;
            let at = |cut: &Cut| tried.cuts_at(nth, *cut, &steps);
            let before = (1..=steps.len()).map(Cut::Before);
            let after = (1..=steps.len()).map(Cut::After);
            let leaves = (0..).map(Cut::Leave).take_while(at);
            let arrives = (0..).map(Cut::Arrive).take_while(at);
            // Whether every step of one's removal, or its arrival, was cut.
            let (mut left, mut arrived) = (false, false);
            let within = leaves.zip(1..=WITHIN).chain(arrives.zip(1..=WITHIN));
            let within = within.map(|(cut, _)| cut);
            for (at, cut) in before.chain(after).filter(at).chain(within).enumerate() {
                match cut {
                    Cut::Leave(_) if left => continue,
                    Cut::Arrive(_) if arrived => continue,
                    _ => {}
                }
                if nth == 1 && at % tried.worlds() != part {
                    continue;
                }
                cutting.put(&point.kept);
                cutting.meanwhile(meanwhile);
                let (said, was_cut) = cutting.run(args, Some(cut));
                if !was_cut {
                    match cut {
                        Cut::Leave(_) => left = true,
                        Cut::Arrive(_) => arrived = true,
                        _ => {}
                    }
                    continue;
                }
                let at = std::fs::read_to_string(cutting.world.root.join("was-cut")).unwrap();
                let mut path = path.clone();
                path.push(format!("{}, cut {}", args.join(" "), at.trim()));
                if let Err(err) = cutting.check(&path, &said) {
                    eprintln!("{err}");
                    wrong.push(err);
                    continue;
                }
                made += 1;
                if made.is_multiple_of(100) {
                    eprintln!(
                        "{test}-{part}: {made} cuts, {nth} deep, {} to go",
                        next.len()
                    );
                }
                let kept = points.join(made.to_string());
                cutting.keep(&kept);
                let told = told_apart(&kept);
                if seen.lock().unwrap().insert(told) {
                    next.push_back(Point {
                        kept,
                        path,
                        cuts: nth,
                        made,
                    });
                } else {
                    std::fs::remove_dir_all(&kept).unwrap();
                }
            }
        }
        std::fs::remove_dir_all(&point.kept).unwrap();
    }
    (made, wrong)
}

/// Agent `name`'s files here: what makes a copy of it whole.
fn whole_here(world: &World, name: &str) {
    for at in made_of(name) {
        write(&world.here.join(at), name);
    }
}

fn one_agent(world: &World) {
    an_agent_here(world);
    whole_here(world, "main");
}

fn a_team(world: &World) {
    super::teams_on_boxes::company_here(world);
    for name in super::teams_on_boxes::MEMBERS {
        whole_here(world, name);
    }
}

fn away(test: &str, tried: Tried) {
    let moves = Moves {
        agents: &["main"],
        first: &["move", "--on", "b1", "--yes"],
        next: &[&["start", "--agent", "main"]],
    };
    cut(test, tried, &moves, one_agent);
}

fn home(test: &str, tried: Tried) {
    let moves = Moves {
        agents: &["main"],
        first: &["move", "--here", "--agent", "main", "--yes"],
        next: &[&["start", "--agent", "main"]],
    };
    cut(test, tried, &moves, |world| {
        one_agent(world);
        ok(&world.lnk_agent(&["move", "--on", "b1", "--no-start"]));
    });
}

fn team_away(test: &str, tried: Tried) {
    let moves = Moves {
        agents: &super::teams_on_boxes::MEMBERS,
        first: &["team", "move", "company", "--on", "b1", "--yes"],
        next: &[&["start", "--agent", "main"]],
    };
    cut(test, tried, &moves, a_team);
}

fn team_home(test: &str, tried: Tried) {
    let moves = Moves {
        agents: &super::teams_on_boxes::MEMBERS,
        first: &["team", "move", "company", "--here", "--yes"],
        next: &[&["start", "--agent", "main"]],
    };
    cut(test, tried, &moves, |world| {
        a_team(world);
        ok(&world.lnk_agent(&["team", "move", "company", "--on", "b1", "--no-start"]));
    });
}

#[test]
fn a_move_away_cut_as_a_copy_goes_keeps_a_whole_copy() {
    away("cut-away", Tried::Removals);
}

#[test]
fn a_move_home_cut_as_a_copy_goes_keeps_a_whole_copy() {
    home("cut-home", Tried::Removals);
}

#[test]
fn a_teams_move_away_cut_as_a_copy_goes_keeps_whole_copies() {
    team_away("cut-team-away", Tried::Removals);
}

#[test]
fn a_teams_move_home_cut_as_a_copy_goes_keeps_whole_copies() {
    team_home("cut-team-home", Tried::Removals);
}

#[test]
fn a_move_away_cut_after_the_start_keeps_what_was_learned_since() {
    away("starts-away", Tried::Starts);
}

#[test]
fn a_move_home_cut_after_the_start_keeps_what_was_learned_since() {
    home("starts-home", Tried::Starts);
}

#[test]
fn a_teams_move_away_cut_after_a_start_keeps_what_was_learned_since() {
    team_away("starts-team-away", Tried::Starts);
}

#[test]
fn a_teams_move_home_cut_after_a_start_keeps_what_was_learned_since() {
    team_home("starts-team-home", Tried::Starts);
}

#[test]
fn a_move_away_cut_as_a_copy_arrives_keeps_a_whole_copy() {
    away("arrives-away", Tried::Arrivals);
}

#[test]
fn a_move_home_cut_as_a_copy_arrives_keeps_a_whole_copy() {
    home("arrives-home", Tried::Arrivals);
}

#[test]
fn a_teams_move_away_cut_as_a_copy_arrives_keeps_a_whole_copy() {
    team_away("arrives-team-away", Tried::Arrivals);
}

#[test]
fn a_teams_move_home_cut_as_a_copy_arrives_keeps_a_whole_copy() {
    team_home("arrives-team-home", Tried::Arrivals);
}

#[test]
#[ignore = "an hour: run it by name, LNK_TEST_TIME_SCALE=8, after a change to how a move ends or is recovered"]
fn a_move_away_cut_at_every_step_keeps_a_whole_copy() {
    away("cut-away-all", Tried::Everything);
}

#[test]
#[ignore = "an hour: run it by name, LNK_TEST_TIME_SCALE=8, after a change to how a move ends or is recovered"]
fn a_move_home_cut_at_every_step_keeps_a_whole_copy() {
    home("cut-home-all", Tried::Everything);
}

#[test]
#[ignore = "two hours: run it by name, LNK_TEST_TIME_SCALE=23, after a change to how a move ends or is recovered"]
fn a_teams_move_away_cut_at_every_step_keeps_whole_copies() {
    team_away("cut-team-away-all", Tried::Team);
}

#[test]
#[ignore = "two hours: run it by name, LNK_TEST_TIME_SCALE=23, after a change to how a move ends or is recovered"]
fn a_teams_move_home_cut_at_every_step_keeps_whole_copies() {
    team_home("cut-team-home-all", Tried::Team);
}
