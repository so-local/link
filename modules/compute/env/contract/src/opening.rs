//! What an environment's stages and services open where they run, said
//! before they run and asked about, as `lnk sandbox run` asks about a
//! specification: once, and again when it opens something else.

use std::io::Write;
use std::path::Path;
use std::process::Stdio;

use anyhow::ensure;
use link_format::{
    Foreign, Name, Note, Out, Question, Refuser, Report, Table, Value, WithinExt, sentence,
};
use link_sandbox_contract::opens::{Asked, Described};

use crate::file::{Read, User};
use crate::here::{Owner, files_dir, key};

/// What each specification in `asked` opens on this machine, or on box
/// `machine`, as the sandbox there says it.
pub fn describe(machine: Option<&str>, asked: &Asked) -> anyhow::Result<Described> {
    let mut command = link_core::lnk();
    if let Some(machine) = machine {
        command.args(["box", "run", machine, "--"]);
    }
    let mut child = command
        .args(["sandbox", "describe"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .within("asking the sandbox module what this opens")?;
    // Not a refusal: the pipe was requested above, so it's there.
    let mut input = child.stdin.take().within("no input to it")?;
    let sent = input.write_all(&serde_json::to_vec(asked)?);
    drop(input);
    let output = child
        .wait_with_output()
        .within("waiting for what the sandboxes open")?;
    ensure!(
        output.status.success(),
        "the sandbox module couldn't say what this opens ({})",
        output.status
    );
    sent.within("asking what the sandboxes open")?;
    serde_json::from_slice(&output.stdout).within("reading what the sandboxes open")
}

/// Which of an environment's stages run once it's agreed to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Runs {
    /// Those an image would save, among them what runs as root on a box.
    Setup,
    /// Those of every start alone, which are never root's.
    Start,
}

/// What an environment runs and what each run opens.
#[derive(Default)]
pub struct Opening {
    /// Each run (`stage deps`), and what it opens, a line each.
    runs: Vec<(String, Vec<String>)>,
    /// What's compared to tell whether it opens something else since.
    opens: String,
}

impl Opening {
    /// What `read`'s runs open on this machine, or on box `machine`.
    pub fn of(read: &Read, machine: Option<&str>) -> anyhow::Result<Self> {
        let stages = read
            .file
            .stages()
            .iter()
            .flat_map(|step| step.members())
            .map(|s| (format!("stage {}", s.name), &s.user, &s.sandbox, &s.run));
        let services = read
            .file
            .services()
            .iter()
            .map(|s| (format!("service {}", s.name), &s.user, &s.sandbox, &s.run));
        let each: Vec<_> = stages.chain(services).collect();
        let mut asked = Asked {
            dir: files_dir(&key(&read.file.name, &Owner::Machine)),
            ..Asked::default()
        };
        if machine.is_some() {
            asked.dir = crate::here::files_dir_from_home(&read.file.name).into();
        }
        for path in each
            .iter()
            .filter_map(|(_, _, sandbox, _)| sandbox.as_ref())
        {
            let file = read.dir.join(path);
            let text =
                std::fs::read_to_string(&file).within(format!("reading {}", file.display()))?;
            asked.specs.insert(path.display().to_string(), text);
        }
        let described = match asked.specs.is_empty() {
            true => Described::new(),
            false => describe(machine, &asked)?,
        };
        let mut opening = Self {
            runs: Vec::new(),
            opens: String::new(),
        };
        for (what, user, sandbox, run) in each {
            let (lines, opens) = match (user, sandbox) {
                (Some(user), None) => {
                    // No specification says what it may do: its command is
                    // what's agreed to.
                    let how = as_user(user);
                    let lines = std::iter::once(how.as_str()).chain(run.lines());
                    (lines.map(str::to_string).collect(), format!("{how}\n{run}"))
                }
                (_, Some(path)) => {
                    let opens = described
                        .get(&path.display().to_string())
                        .within(format!("nothing said what {} opens", path.display()))?;
                    (opens.lines.clone(), opens.opens.clone())
                }
                (None, None) => continue,
            };
            opening.opens.push_str(&format!("{what}\n{opens}\n"));
            opening.runs.push((what, lines));
        }
        Ok(opening)
    }

    /// The same, after `what`, which opens `lines`.
    pub fn after(mut self, what: &str, lines: Vec<String>) -> Self {
        self.runs.insert(0, (what.into(), lines));
        self
    }

    /// Each run and what it opens, a line each.
    pub fn table(&self) -> Table {
        let mut table = Table::new(["RUNS", "IT OPENS"], sentence!("It runs nothing."));
        for (what, lines) in &self.runs {
            for (at, line) in lines.iter().enumerate() {
                let what = if at == 0 { what.as_str() } else { "" };
                table.row([Foreign::new(what), Foreign::new(line)]);
            }
        }
        table
    }
}

/// How a run with `user` runs, for a person.
fn as_user(user: &User) -> String {
    match user.named() {
        None => "runs as root, outside any sandbox".into(),
        Some(name) => format!("runs as {name}, in their own sandbox"),
    }
}

/// Says what `read`'s runs open and asks, before they're set up for an
/// agent or a box made here: `yes` (`--yes`) answers for you.
pub fn ask(out: &mut Out, read: &Read, yes: bool) -> Result<(), Report> {
    if yes {
        return Ok(());
    }
    asked(out, read, &Opening::of(read, None)?, false)
}

/// [`ask`], before `read` is set up on this machine or on box `machine`,
/// unless what it opens there is what was agreed to before, for a file in
/// the same folder and that very machine: a box made again under the name
/// is another. What a setup runs as root on a box is asked every time,
/// naming the box, which may hold others' work: on a computer it's refused
/// before it runs.
pub fn ask_once(
    out: &mut Out,
    read: &Read,
    listed: Option<&link_box_contract::Listed>,
    runs: Runs,
    yes: bool,
) -> Result<(), Report> {
    let machine = listed.map(|listed| listed.name.as_str());
    let opening = Opening::of(read, machine)?;
    let agreed_to = serde_json::json!({
        "source": read.path,
        "machine": listed.map(|listed| [&listed.id, &listed.machine_id]),
        "opens": opening.opens,
    })
    .to_string();
    let owner = machine.map_or(Owner::Machine, |name| Owner::Box(name.into()));
    let place = files_dir(&key(&read.file.name, &owner));
    let file = place.join(read.path.file_name().within("the file's name")?);
    let mut seen = link_spec::Seen::load(SEEN)?;
    let known = seen.knows(&file, &agreed_to);
    let on_box = machine.is_some() || link_machine::machine::kind()?.is_box();
    let root: Vec<Value> = match runs == Runs::Setup && on_box {
        true => crate::remote::root_stages(&read.file)
            .map(|stage| Name::new("stage", stage).into())
            .collect(),
        false => Vec::new(),
    };
    if root.is_empty() {
        if known {
            return Ok(());
        }
        asked(out, read, &opening, yes)?;
    } else {
        match (yes, known) {
            (true, _) => {}
            (false, false) => told(out, read, &opening),
            // Asked every time, so what's asked about is shown every time.
            (false, true) => out.now(opening.table()),
        }
        let root = Value::List(root);
        let question = match machine {
            Some(name) => sentence!(
                "Run {} as root on {}, which may hold other agents?",
                root,
                Name::new("box", name)
            ),
            None => sentence!(
                "Run {} as root on this box, which may hold other agents?",
                root
            ),
        };
        agreed(out, Question::confirm(question, false).yes(yes))?;
    }
    Ok(seen.remember(Path::new(&file), &agreed_to)?)
}

/// The owner's folder the answers are kept in.
const SEEN: &str = "envs";

fn asked(out: &mut Out, read: &Read, opening: &Opening, yes: bool) -> Result<(), Report> {
    if !yes {
        told(out, read, opening);
    }
    agreed(out, Question::confirm(sentence!("Run it?"), true).yes(yes))
}

/// Says what `read`'s runs open.
fn told(out: &mut Out, read: &Read, opening: &Opening) {
    out.block(Note(sentence!(
        "The environment {} hasn't run here before, or opens something else now.",
        Name::new("environment", &read.file.name)
    )));
    out.now(opening.table());
}

fn agreed(out: &mut Out, question: Question<bool>) -> Result<(), Report> {
    if out.ask(question)? {
        return Ok(());
    }
    Err(Report::refusal(Refuser::Person, sentence!("Not run.")))
}
