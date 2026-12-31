//! Releases are signed by Link's signer: every place that trusts it trusts
//! the same line, only `main` can sign, and no committed file holds a
//! staging or dev build's key.

use std::{path::Path, process::Command};

use link_core::release::LINK_SIGNER;

fn manifest_path(path: &str) -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(path)
}

fn repo(path: &str) -> String {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    std::fs::read_to_string(root.join(path)).unwrap_or_else(|e| panic!("{path}: {e}"))
}

/// `scripts/release/link-signers` is the one source: `install.sh`, which runs
/// before any lnk exists, embeds the same line.
#[test]
fn links_signer_is_the_same_everywhere() {
    let signers = LINK_SIGNER.trim();
    assert_eq!(repo("scripts/release/link-signers").trim(), signers);
    assert!(repo("core/cli/install.sh").contains(&format!("\nRELEASE_SIGNERS='{signers}'\n")));
}

/// A release is never a staging or dev build: no workflow of this
/// repository builds one, has the staging key to sign one or names a dev
/// build's signer, and the staging key is neither Link's (the library's
/// own test) nor a test's. No committed file holds a dev build's key:
/// every release signer in the workspace is Link's, the staging key or a
/// test's. No private key is committed whole (`credentials.toml`).
#[test]
#[expect(clippy::disallowed_methods, reason = "moves onto the testing kit")]
fn no_release_is_a_staging_or_dev_build() {
    let workflows = manifest_path("../../.github/workflows");
    let mut read = 0;
    for entry in std::fs::read_dir(&workflows).unwrap().flatten() {
        let text = std::fs::read_to_string(entry.path()).unwrap();
        let name = entry.file_name();
        assert!(
            !text.contains("LNK_BUILD: staging")
                && !text.contains("LNK_BUILD: \"staging\"")
                && !text.contains("LNK_BUILD=staging")
                && !text.contains("LNK_STAGING_SIGNING")
                && !text.contains("staging-signers"),
            "{name:?} builds a staging build"
        );
        assert!(
            !text.contains("LNK_BUILD: dev")
                && !text.contains("LNK_BUILD: \"dev\"")
                && !text.contains("LNK_BUILD=dev")
                && !text.contains("LNK_DEV_SIGNER")
                && !text.contains("--dev-key"),
            "{name:?} builds a dev build"
        );
        read += 1;
    }
    assert!(read >= 1, "the workflows, in {}", workflows.display());
    let staging = repo("scripts/release/staging-signers");
    for test_key in ["test-release-key.pub", "test-staging-key.pub"] {
        let public = repo(&format!("packages/test-kit/fixtures/{test_key}"));
        let key = public.split_whitespace().nth(1).unwrap();
        assert!(!staging.contains(key), "staging-signers holds {test_key}");
    }

    // Every whole Ed25519 key after `ssh-ed25519 ` on a release signer's
    // line (`namespaces="link-release"`, quoted or escaped).
    let signers = |text: &str| -> Vec<String> {
        text.lines()
            .filter(|l| l.contains("namespaces=") && l.contains("link-release"))
            .flat_map(|l| l.split("ssh-ed25519 ").skip(1))
            .map(|k| {
                k.chars()
                    .take_while(|c| c.is_ascii_alphanumeric() || "+/=".contains(*c))
                    .collect::<String>()
            })
            .filter(|k| k.len() == 68)
            .collect()
    };
    let mut known = signers(LINK_SIGNER);
    known.extend(signers(&staging));
    for test_key in ["test-release-key.pub", "test-staging-key.pub"] {
        let public = repo(&format!("packages/test-kit/fixtures/{test_key}"));
        known.push(public.split_whitespace().nth(1).unwrap().to_string());
    }
    // The library's own test signer.
    known.push("AAAAC3NzaC1lZDI1NTE5AAAAIH9+OiZ/SeNGnTeS94BYhtoALcCIHMNqITeJujSzZeHW".into());
    let files = Command::new("git")
        .args(["ls-files", "-z"])
        .current_dir(manifest_path("../.."))
        .output()
        .unwrap();
    assert!(files.status.success());
    let mut read = 0;
    for path in String::from_utf8(files.stdout).unwrap().split('\0') {
        let Ok(text) = std::fs::read_to_string(manifest_path("../..").join(path)) else {
            continue;
        };
        read += 1;
        for key in signers(&text) {
            assert!(
                known.contains(&key),
                "{path} holds a release signer that's not Link's, staging or a test's: {key}"
            );
        }
    }
    assert!(read > 100, "the workspace's files");
}

/// A workflow of the repository and what each of its jobs says, comments
/// left out, with what the workflow says before them.
struct Workflow {
    name: String,
    whole: String,
    jobs: Vec<String>,
}

fn workflows() -> Vec<Workflow> {
    let folder = manifest_path("../../.github/workflows");
    let mut workflows = Vec::new();
    for entry in std::fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        let text: String = std::fs::read_to_string(&path)
            .unwrap()
            .lines()
            .filter(|line| !line.trim_start().starts_with('#'))
            .map(|line| format!("{line}\n"))
            .collect();
        let (whole, rest) = text.split_once("\njobs:\n").unwrap();
        let mut jobs: Vec<String> = Vec::new();
        for line in rest.lines() {
            // A job's name is the one thing two spaces in.
            if line.starts_with("  ") && !line.starts_with("   ") {
                jobs.push(String::new());
            }
            jobs.last_mut().unwrap().push_str(&format!("{line}\n"));
        }
        workflows.push(Workflow {
            name: path.file_name().unwrap().to_string_lossy().into_owned(),
            whole: whole.to_string(),
            jobs,
        });
    }
    workflows
}

/// A package's build script runs whatever its maker wrote, so no job of a
/// workflow that can write to the repository, by its own permissions or
/// its workflow's, runs Cargo.
#[test]
fn no_job_that_can_write_builds_a_package() {
    let mut writers = 0;
    for workflow in workflows() {
        for job in &workflow.jobs {
            let granted = match job.contains("\n    permissions:") {
                true => job,
                false => &workflow.whole,
            };
            if granted.contains(": write") {
                writers += 1;
                assert!(!job.contains("cargo "), "{}: {job}", workflow.name);
            }
        }
    }
    assert!(writers > 0, "a job that writes, as models.yml's");
}

/// Nor does a job given a signer's secrets, but the one that seals a
/// bundle, which builds `lnk bundle` before it's given them.
#[test]
fn only_the_sealing_job_builds_a_package_beside_a_signers_secrets() {
    let building: Vec<String> = workflows()
        .into_iter()
        .filter(|workflow| {
            workflow
                .jobs
                .iter()
                .any(|job| job.contains("secrets.SIGNING_SECRET") && job.contains("cargo "))
        })
        .map(|workflow| workflow.name)
        .collect();
    assert_eq!(building, ["bundle.yml"]);
}

/// The shell a workflow's step runs, whose first line is `step`.
fn script(text: &str, step: &str) -> String {
    let step = &text[text.find(step).unwrap()..];
    let (_, script) = step.split_once("run: |\n").unwrap();
    let indent = script.len() - script.trim_start_matches(' ').len();
    script
        .lines()
        .take_while(|line| line.is_empty() || line.starts_with(&" ".repeat(indent)))
        .map(|line| format!("{}\n", line.get(indent..).unwrap_or_default()))
        .collect()
}

/// GitHub puts an expression into a shell line as it is, quotes and all,
/// before the shell reads it, so a step's shell takes each as a variable.
#[test]
fn no_workflow_puts_an_expression_in_its_shell() {
    let mut read = 0;
    for workflow in workflows() {
        for job in &workflow.jobs {
            let mut shell: Option<usize> = None;
            for line in job.lines().filter(|line| !line.trim().is_empty()) {
                let indent = line.len() - line.trim_start().len();
                if shell.is_some_and(|step| indent <= step) {
                    shell = None;
                }
                let begins = line.trim_start().trim_start_matches("- ");
                if let Some(run) = begins.strip_prefix("run:") {
                    read += 1;
                    shell = Some(line.len() - begins.len());
                    assert!(!run.contains("${{"), "{}: {line}", workflow.name);
                }
                assert!(
                    shell.is_none() || !line.contains("${{"),
                    "{}: {line}",
                    workflow.name
                );
            }
        }
    }
    assert!(read > 10, "the workflows' steps");
}

/// The bundle's plan gives every target Link builds its runner, and
/// refuses the whole run at a target Link doesn't build, wherever it's
/// named, so none is left out of a bundle that looks whole.
#[test]
fn a_bundle_is_planned_for_links_targets_alone() {
    if !link_test_kit::gate::installed("bash") || !link_test_kit::gate::installed("jq") {
        return;
    }
    let text = repo(".github/workflows/bundle.yml");
    assert!(
        text.contains("\ndefaults:\n  run:\n    shell: bash\n"),
        "a pipe's failure passes where no shell is named"
    );
    let script = script(&text, "- id: plan");
    let plan = |targets: &str| {
        let home = link_test_kit::TempDir::new("bundle-plan");
        let answer = home.join("answer");
        // As GitHub runs a step whose shell is named `bash`.
        let output = link_test_kit::env::command("bash", &home)
            .args(["-eo", "pipefail", "-c", &script])
            .current_dir(&home)
            .env("TARGETS", targets)
            .env("GITHUB_OUTPUT", &answer)
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&output.stderr).into_owned();
        let planned = std::fs::read_to_string(&answer).unwrap_or_default();
        (output.status.success(), planned, said)
    };
    let spec: toml::Table = repo("modules/tooling/bundle/bundles/link.toml")
        .parse()
        .unwrap();
    let targets: Vec<&str> = spec["target"]
        .as_array()
        .unwrap()
        .iter()
        .map(|target| target.as_str().unwrap())
        .collect();
    let (passed, planned, said) = plan(&targets.join(" "));
    assert!(passed, "{said}");
    let matrix: serde_json::Value =
        serde_json::from_str(planned.trim().strip_prefix("matrix=").unwrap()).unwrap();
    let planned: Vec<_> = matrix["include"]
        .as_array()
        .unwrap()
        .iter()
        .map(|part| {
            assert!(part["os"].is_string(), "{part}");
            part["target"].as_str().unwrap()
        })
        .collect();
    assert_eq!(planned, targets);

    let known = targets[0];
    for unknown in [
        "x86_64-unknown-linux-gnu",
        "riscv64-apple-darwin",
        "$(touch${IFS}made)-apple-darwin",
        "x;touch${IFS}made;-apple-darwin",
        "*",
    ] {
        for asked in [
            unknown.to_string(),
            format!("{unknown} {known}"),
            format!("{known} {unknown} {known}"),
        ] {
            let (passed, planned, said) = plan(&asked);
            assert!(!passed && planned.is_empty(), "{asked}: {planned}");
            assert!(said.contains("no runner builds"), "{asked}: {said}");
        }
    }
    let (passed, planned, _) = plan("");
    assert!(!passed && planned.is_empty(), "no target: {planned}");
}

/// The signer's check leaves neither secret on the runner, however it
/// ends: here neither is a key, so its first look at one fails.
#[test]
fn checking_a_signer_leaves_no_secret_behind() {
    if !link_test_kit::gate::installed("bash") {
        return;
    }
    let text = repo(".github/workflows/check-signer.yml");
    let script = script(&text, "- name: Sign and verify");
    let home = link_test_kit::TempDir::new("check-signer");
    let kept = home.join("runner");
    std::fs::create_dir(&kept).unwrap();
    let output = link_test_kit::env::command("bash", &home)
        .args(["-e", "-c", &script])
        .current_dir(manifest_path("../.."))
        .env("RUNNER_TEMP", &kept)
        .env("SIGNER", "link")
        .env("SIGNING_SECRET", "not a key")
        .env("SIGNING_SECRET_ML_DSA", "nor this")
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&output.stdout);
    assert!(!output.status.success(), "{said}");
    assert!(
        said.contains("SIGNING_SECRET_ML_DSA reached this job"),
        "{said}"
    );
    let left: Vec<_> = std::fs::read_dir(&kept).unwrap().flatten().collect();
    assert!(left.is_empty(), "{left:?}");
}
