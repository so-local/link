//! `lnk-check`: a workspace's checks as one command, `full` or `session`.

use link_test_timing::checks::{self, Checks, Verdict};
use link_test_timing::{Context, Metadata, Phase, PhaseMeasurements};
use std::path::{Path, PathBuf};
use std::time::Instant;

#[derive(clap::Parser)]
#[command(about = "Run the workspace's checks, as its .cargo/checks.toml says")]
struct Cli {
    #[command(subcommand)]
    check: Check,
}

#[derive(clap::Subcommand)]
enum Check {
    /// Every check over the whole workspace: once per initiative, before
    /// it merges.
    Full,
    /// The quick checks, then the named packages' Clippy and tests.
    Session {
        /// A package the change touched; given once per package.
        #[arg(long = "package", short = 'p')]
        packages: Vec<String>,
    },
    /// Whether a release of this commit would pass: what it runs, soonest
    /// failure first, stopping at the first stage that isn't green.
    Green,
    /// One test run as many copies at once, to find a flake again or
    /// prove its fix.
    Copies {
        /// The test's package.
        #[arg(long, short = 'p')]
        package: String,
        /// The test's whole name, as libtest names it.
        test: String,
        /// How many copies, past checks.toml's `copies`.
        #[arg(long)]
        copies: Option<usize>,
    },
    /// What a check started again as an ordinary account runs first.
    #[cfg(target_os = "linux")]
    #[command(hide = true)]
    Enter(link_test_timing::ordinary::Enter),
}

fn main() -> std::process::ExitCode {
    match run() {
        Ok(true) => std::process::ExitCode::SUCCESS,
        Ok(false) => std::process::ExitCode::FAILURE,
        Err(error) => {
            eprintln!("{error}");
            std::process::ExitCode::FAILURE
        }
    }
}

fn run() -> Result<bool, Box<dyn std::error::Error>> {
    let given: Cli = link_spec::entry::plain();
    #[cfg(target_os = "linux")]
    if let Check::Enter(enter) = &given.check {
        match link_test_timing::ordinary::enter(enter)? {}
    }
    let root = workspace()?;
    #[cfg(target_os = "linux")]
    if let Some(passed) = as_ordinary(&root)? {
        return Ok(passed);
    }
    let checks = Checks::parse(&std::fs::read_to_string(root.join(".cargo/checks.toml"))?)?;
    let (name, steps, packages) = match given.check {
        Check::Full => ("full", &checks.full, Vec::new()),
        Check::Session { packages } => ("session", &checks.session, packages),
        Check::Green if checks.green.is_empty() => {
            return Err(format!(
                "{} declares no green steps in .cargo/checks.toml: run it in the workspace that does",
                root.display()
            )
            .into());
        }
        Check::Green => ("green", &checks.green, Vec::new()),
        Check::Copies {
            package,
            test,
            copies,
        } => return copies_of(&root, &package, &test, copies.unwrap_or(checks.copies)),
        #[cfg(target_os = "linux")]
        Check::Enter(_) => return Err("enter runs before a check's workspace is read".into()),
    };
    let green = name == "green";
    // A green check is of a commit, so nothing uncommitted may stand in it.
    let commit = if green { Some(committed(&root)?) } else { None };
    println!("{name} check of {}", root.display());
    if let Some(commit) = &commit {
        println!("commit {commit}");
    }
    let started = Instant::now();
    let before = link_test_timing::left::status(&root);
    let mut done = if green {
        checks::staged(steps, |stage| checks::run(&root, stage, &packages))
    } else {
        checks::run(&root, steps, &packages)
    };
    done.push(left(&root, before));
    let elapsed = started.elapsed().as_secs_f64();
    let failed = done
        .iter()
        .filter(|(_, v, _)| matches!(v, Verdict::Failed(_)))
        .count();
    let skipped = done
        .iter()
        .filter(|(_, v, _)| matches!(v, Verdict::Skipped(_)))
        .count();
    if let Some((step, verdict, seconds)) = steps
        .iter()
        .zip(&done)
        .find(|(step, _)| step.tests)
        .map(|(step, (_, verdict, seconds))| (step, verdict, *seconds))
        .filter(|(_, verdict, _)| !matches!(verdict, Verdict::Skipped(_)))
    {
        let phases = PhaseMeasurements {
            schema: 1,
            elapsed_seconds: Some(elapsed),
            cache_state: None,
            phases: done
                .iter()
                .map(|(name, verdict, seconds)| Phase {
                    name: name.clone(),
                    wall_seconds: (!matches!(verdict, Verdict::Skipped(_))).then_some(*seconds),
                    status: match verdict {
                        Verdict::Passed => Some(0),
                        Verdict::Failed(code) => Some(*code),
                        Verdict::Skipped(_) => None,
                    },
                })
                .collect(),
        };
        let status = match verdict {
            Verdict::Failed(code) => *code,
            _ => 0,
        };
        // A release runs its flakes too, so a green check excuses none.
        let flakes = checks.flakes.as_deref().filter(|_| !green);
        timing(&root, step, status, seconds, phases, flakes)?;
    }
    println!(
        "\n{name} check: {} passed, {failed} failed, {skipped} skipped, in {:.0}s",
        done.len() - failed - skipped,
        elapsed
    );
    let Some(commit) = commit else {
        return Ok(failed == 0);
    };
    let now = committed(&root)?;
    if now != commit {
        println!("NOT GREEN: the checkout moved to {now} during the run");
        return Ok(false);
    }
    // The run's own last step, `git-status`, is no declared step.
    let unrun = steps.len() + 1 - done.len();
    if failed + skipped + unrun > 0 {
        println!("NOT GREEN: {commit}, with {unrun} steps not started");
        return Ok(false);
    }
    println!("GREEN: {commit}, but for what only the release can prove:");
    for unproven in &checks.unproven {
        println!("  {unproven}");
    }
    Ok(true)
}

/// The commit checked out at `root`, refused while a tracked file differs
/// from it or an untracked one stands beside it.
fn committed(root: &Path) -> Result<String, Box<dyn std::error::Error>> {
    let git = |args: &[&str]| -> Result<String, Box<dyn std::error::Error>> {
        let said = checks::program("git")
            .args(args)
            .current_dir(root)
            .output()?;
        if !said.status.success() {
            return Err(String::from_utf8_lossy(&said.stderr).trim().into());
        }
        Ok(String::from_utf8(said.stdout)?.trim().to_string())
    };
    let changed = git(&["status", "--porcelain"])?;
    if !changed.is_empty() {
        return Err(
            format!("a green check is of a commit, so commit these first:\n{changed}").into(),
        );
    }
    git(&["rev-parse", "HEAD"])
}

/// Where this process is root, the whole command run again as an ordinary
/// account, and whether it passed. A machine that can't goes on as root,
/// saying what that hides.
#[cfg(target_os = "linux")]
fn as_ordinary(root: &Path) -> Result<Option<bool>, Box<dyn std::error::Error>> {
    match link_test_timing::ordinary::Ordinary::here(root) {
        Ok(None) => Ok(None),
        Ok(Some(ordinary)) => {
            println!("running as {}, since root hides failures", ordinary.name());
            Ok(Some(ordinary.again()? == 0))
        }
        Err(why) => {
            println!("running as root, which hides tests that fail for anyone else: {why}");
            Ok(None)
        }
    }
}

/// The last step, `git-status`: whether the run left the checkout as it
/// found it, but for what a `.gitignore` names. A file the run wrote that
/// no `.gitignore` names, or a tracked file it changed, fails it, with the
/// list; what the person had changed before the run never does.
fn left(
    root: &Path,
    before: Result<link_test_timing::left::Status, String>,
) -> (String, Verdict, f64) {
    let name = "git-status".to_string();
    let after = link_test_timing::left::status(root);
    let verdict = match (before, after) {
        (Ok(before), Ok(after)) => {
            let left = link_test_timing::left::left(&before, &after);
            if left.is_empty() {
                Verdict::Passed
            } else {
                println!(
                    "{name:<14} FAILED  the run left what git shows: list each in the nearest \
                     .gitignore, or stop the run writing it"
                );
                for path in &left {
                    println!("  | {path}");
                }
                return (name, Verdict::Failed(1), 0.0);
            }
        }
        (Err(why), _) | (_, Err(why)) => Verdict::Skipped(why),
    };
    match &verdict {
        Verdict::Passed => println!("{name:<14} ok"),
        Verdict::Skipped(why) => println!("{name:<14} skipped           {why}"),
        Verdict::Failed(_) => {}
    }
    (name, verdict, 0.0)
}

/// Runs `test` as `copies` copies at once and says how many failed.
fn copies_of(
    root: &Path,
    package: &str,
    test: &str,
    copies: usize,
) -> Result<bool, Box<dyn std::error::Error>> {
    let program = link_test_timing::copies::program(root, package, test)?;
    let logs = root
        .join("target/check/copies")
        .join(test.replace("::", "-"));
    let _ = std::fs::remove_dir_all(&logs);
    let how = match link_test_timing::copies::is_system(&program)? {
        true => "through its runner, as wide as the suite",
        false => "at once",
    };
    println!("{test}: {copies} copies, {how}");
    let done = link_test_timing::copies::run(&program, test, copies, &logs)?;
    println!("{} of {} copies failed", done.failed, done.ran);
    if let Some(first) = &done.first {
        println!("the first failure's output: {}", first.display());
    }
    Ok(done.failed == 0)
}

/// Renders the test step's saved log as Test Timings' report, and prints
/// whose each failure is.
fn timing(
    root: &Path,
    step: &checks::Step,
    status: i32,
    seconds: f64,
    phases: PhaseMeasurements,
    flakes: Option<&Path>,
) -> Result<(), Box<dyn std::error::Error>> {
    let log =
        std::fs::read_to_string(root.join("target/check").join(format!("{}.log", step.name)))?;
    let built = step
        .dir
        .as_ref()
        .map_or(root.to_path_buf(), |dir| root.join(dir));
    let metadata = checks::program("cargo")
        .args(["metadata", "--no-deps", "--format-version", "1"])
        .current_dir(built)
        .output()?;
    let metadata: Metadata = serde_json::from_slice(&metadata.stdout)?;
    let revision = checks::program("git")
        .args(["rev-parse", "HEAD"])
        .current_dir(root)
        .output()
        .ok()
        .map(|out| String::from_utf8_lossy(&out.stdout).trim().to_string())
        .filter(|rev| !rev.is_empty());
    let context = Context {
        revision,
        machine: None,
        threads: std::env::var("RUST_TEST_THREADS").ok(),
        status: Some(status),
        wall_seconds: Some(seconds),
        filtered_skip_reason: None,
    };
    let mut report = link_test_timing::report(&log, &metadata, context);
    report.validation = Some(phases);
    let output = root.join("target/check/report");
    std::fs::create_dir_all(&output)?;
    std::fs::write(
        output.join("timings.json"),
        serde_json::to_string_pretty(&report)?,
    )?;
    std::fs::write(
        output.join("index.html"),
        link_test_timing::html(&report, None),
    )?;
    println!("\ntimings: {}", output.join("index.html").display());
    let known = match flakes
        .map(|path| root.join(path))
        .filter(|path| path.exists())
    {
        Some(path) => link_test_timing::check::flakes(&std::fs::read_to_string(path)?)?,
        None => Vec::new(),
    };
    let signatures = link_test_timing::check::signatures();
    let sorted = link_test_timing::check::sort(&report, None, &known, &signatures);
    if !sorted.is_empty() {
        print!("{}", link_test_timing::check::text(&sorted, &signatures));
    }
    Ok(())
}

/// The root of the workspace this runs in, as Cargo finds it.
fn workspace() -> Result<PathBuf, Box<dyn std::error::Error>> {
    let found = checks::program("cargo")
        .args(["locate-project", "--workspace", "--message-format", "plain"])
        .output()?;
    let manifest = PathBuf::from(String::from_utf8(found.stdout)?.trim());
    Ok(manifest
        .parent()
        .ok_or("cargo named no workspace")?
        .to_path_buf())
}
