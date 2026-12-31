//! Building the programs for each target, each workspace's in one Cargo
//! invocation, and packing each in its archive.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;

use anyhow::{Context, bail, ensure};

use crate::cli::Build;
use crate::discover::Found;

/// Has the cryptography library take its random seeds from the operating
/// system, never from timing the processor, which costs every program tens
/// of milliseconds as it starts. A checkout's builds have it from
/// `.cargo/config.toml`, which Cargo reads from the folder it runs in, so
/// a bundle's, run from any folder, is given it here.
const SYSTEM_SEEDS: &str = "AWS_LC_SYS_NO_JITTER_ENTROPY";

/// What a build needs beyond the programs: what its `lnk` is and trusts.
pub struct How<'a> {
    pub build: Build,
    pub version: &'a str,
    /// A dev or prod build's own signer, the one allowed-signers line its
    /// `lnk` trusts.
    pub own_signer: Option<&'a str>,
    /// The same signer's ML-DSA-65 line, which its `lnk` trusts beside it.
    pub own_ml_dsa: Option<&'a str>,
    /// The bundle's download source, embedded beside its build identity.
    pub releases: Option<&'a str>,
    /// The component folders its `lnk` lists beyond its own workspace's,
    /// the spec's `components`, and no others.
    pub components: &'a [PathBuf],
    /// The workspace built at the bundle's version: another keeps its own.
    pub versioned: &'a Path,
}

/// Builds every one of `programs` for `target`, each workspace's in one
/// Cargo invocation, and returns each built file by its program. One
/// invocation unifies features as a workspace build does, so a crate the
/// programs share compiles once instead of once per program.
pub fn build(
    programs: &[String],
    found: &BTreeMap<String, Found>,
    target: &str,
    how: &How,
) -> anyhow::Result<BTreeMap<String, PathBuf>> {
    let mut built = BTreeMap::new();
    for group in groups(programs, found) {
        cargo(&group, found, target, how)?;
        for program in group {
            let f = &found[program];
            let file = f.target_dir.join(target).join("release").join(program);
            ensure!(file.is_file(), "cargo built no {}", file.display());
            entitle(program, f, target, &file)?;
            if link_core::release::target().ok() == Some(target) && f.source == how.versioned {
                check(program, &file, how)?;
            }
            built.insert(program.clone(), file);
        }
    }
    Ok(built)
}

/// Refuses, before anything is built, a target the Rust toolchain a
/// source pins hasn't installed, naming the `rustup target add` that
/// installs it: Cargo would say so only after building the rest. A
/// toolchain rustup doesn't manage is left to Cargo.
pub fn check_targets(
    programs: &[String],
    found: &BTreeMap<String, Found>,
    targets: &[String],
) -> anyhow::Result<()> {
    let mut sources: Vec<&Path> = Vec::new();
    for program in programs {
        let source = found[program].source.as_path();
        if !sources.contains(&source) {
            sources.push(source);
        }
    }
    for source in sources {
        let listed = link_secretive::process::command("rustup")
            .args(["target", "list", "--installed"])
            .current_dir(source)
            .stdin(Stdio::null())
            .output();
        let listed = match listed {
            Ok(listed) => listed,
            Err(err) => {
                link_format::aside_failed("ask rustup which targets are installed", &err);
                return Ok(());
            }
        };
        if !listed.status.success() {
            link_format::aside_failed(
                "ask rustup which targets are installed",
                &String::from_utf8_lossy(&listed.stderr).trim().to_string(),
            );
            continue;
        }
        let missing = missing_targets(&String::from_utf8_lossy(&listed.stdout), targets);
        ensure!(
            missing.is_empty(),
            "the Rust toolchain {} builds with has no {}: rustup target add {}, run there, installs it",
            source.display(),
            missing.join(" or "),
            missing.join(" ")
        );
    }
    Ok(())
}

/// Those of `targets` that `installed`, what `rustup target list
/// --installed` printed, leaves out.
fn missing_targets(installed: &str, targets: &[String]) -> Vec<String> {
    targets
        .iter()
        .filter(|target| !installed.lines().any(|line| line.trim() == target.as_str()))
        .cloned()
        .collect()
}

/// `programs` by the workspace and target folder that build them, in the
/// order each workspace is first named.
fn groups<'a>(programs: &'a [String], found: &BTreeMap<String, Found>) -> Vec<Vec<&'a String>> {
    let mut groups: Vec<((&Path, &Path), Vec<&String>)> = Vec::new();
    for program in programs {
        let f = &found[program];
        let key = (f.source.as_path(), f.target_dir.as_path());
        match groups.iter_mut().find(|(k, _)| *k == key) {
            Some((_, group)) => group.push(program),
            None => groups.push((key, vec![program])),
        }
    }
    groups.into_iter().map(|(_, group)| group).collect()
}

/// Sets [`SYSTEM_SEEDS`] on `command`, under `target`'s own name for it
/// too, which the library reads first: whatever the caller's environment
/// says of either, a bundle's programs are built alike.
fn seeded(command: &mut std::process::Command, target: &str) {
    command
        .env(SYSTEM_SEEDS, "1")
        .env(format!("{SYSTEM_SEEDS}_{}", target.replace('-', "_")), "1");
}

/// One `cargo build` (or `zigbuild`) of `group`, programs of one
/// workspace, for `target`.
fn cargo(
    group: &[&String],
    found: &BTreeMap<String, Found>,
    target: &str,
    how: &How,
) -> anyhow::Result<()> {
    let first = &found[group[0]];
    let here = link_core::release::target().ok();
    // Cargo builds for this machine's target, and a Mac for either Mac's;
    // any other target needs zig's cross linker.
    let apple = |t: &str| t.ends_with("-apple-darwin");
    let native = here == Some(target) || (apple(target) && here.is_some_and(apple));
    let cargo_verb = if native { "build" } else { "zigbuild" };
    let mut command = link_secretive::process::command("cargo");
    command
        .arg(cargo_verb)
        .arg("--manifest-path")
        .arg(first.source.join("Cargo.toml"))
        .args(["--release", "--locked"]);
    let mut packages: Vec<&str> = Vec::new();
    for program in group {
        let package = found[*program].package.as_str();
        if !packages.contains(&package) {
            packages.push(package);
        }
    }
    for package in packages {
        command.args(["-p", package]);
    }
    for program in group {
        command.args(["--bin", program]);
    }
    command
        .args(["--target", target])
        .arg("--target-dir")
        .arg(&first.target_dir)
        .env("LNK_BUILD", how.build.word())
        .env_remove("LNK_DEV_SIGNER")
        .env_remove("LNK_PROD_SIGNER")
        .env_remove("LNK_DEV_ML_DSA")
        .env_remove("LNK_PROD_ML_DSA")
        .env_remove("LNK_BUNDLE_RELEASES")
        .env_remove("LNK_COMPONENTS")
        .stdin(Stdio::null());
    if let Some(source) = how.releases {
        command.env("LNK_BUNDLE_RELEASES", source);
    }
    if !how.components.is_empty() {
        command.env(
            "LNK_COMPONENTS",
            std::env::join_paths(how.components).context("a component folder's path")?,
        );
    }
    if let Some(signer) = how.own_signer {
        let variable = match how.build {
            Build::Prod => "LNK_PROD_SIGNER",
            _ => "LNK_DEV_SIGNER",
        };
        command.env(variable, signer);
    }
    if let Some(line) = how.own_ml_dsa {
        let variable = match how.build {
            Build::Prod => "LNK_PROD_ML_DSA",
            _ => "LNK_DEV_ML_DSA",
        };
        command.env(variable, line);
    }
    seeded(&mut command, target);
    let names = group
        .iter()
        .map(|p| p.as_str())
        .collect::<Vec<_>>()
        .join(", ");
    let status = command
        .status()
        .with_context(|| format!("running cargo {cargo_verb} for {names}"))?;
    if !status.success() {
        if cargo_verb == "zigbuild" && !zigbuild_installed() {
            bail!(
                "building {names} for {target} failed: building for another machine's target needs cargo zigbuild (pip install ziglang; cargo install cargo-zigbuild)"
            );
        }
        bail!("building {names} for {target} failed (above)");
    }
    Ok(())
}

/// A macOS program that needs an Apple entitlement keeps it beside its
/// manifest (`entitlements.plist`), and is signed with it here.
fn entitle(program: &str, found: &Found, target: &str, built: &Path) -> anyhow::Result<()> {
    if !target.ends_with("-apple-darwin") {
        return Ok(());
    }
    let Some(dir) = found.manifest.parent() else {
        return Ok(());
    };
    let entitlements = dir.join("entitlements.plist");
    if !entitlements.is_file() {
        return Ok(());
    }
    crate::run(
        "codesign",
        &[
            "--force",
            "--sign",
            "-",
            "--entitlements",
            &entitlements.to_string_lossy(),
            &built.to_string_lossy(),
        ],
        dir,
    )
    .with_context(|| format!("{program} needs codesign, so {target} is built on a Mac"))?;
    Ok(())
}

/// A program built for this machine runs here: `lnk` and each module say
/// the bundle's version, and `lnk` says it's the build it was made as.
fn check(program: &str, built: &Path, how: &How) -> anyhow::Result<()> {
    if program != "lnk" && !program.starts_with("lnk-") {
        return Ok(());
    }
    let said = crate::run(
        &built.to_string_lossy(),
        &["--version"],
        built.parent().unwrap_or(Path::new("/")),
    )?;
    let first = said.lines().next().unwrap_or_default();
    ensure!(
        first.split_whitespace().last() == Some(how.version),
        "its {program} says {first:?}, not version {}",
        how.version
    );
    if program == "lnk" {
        ensure!(
            says_its_build(how.build, &said),
            "its lnk isn't a {} build: it says {said:?}",
            how.build.word()
        );
    }
    Ok(())
}

/// Whether `said`, an `lnk --version`, names `build` on its second line,
/// indented as `lnk` prints it: each stage says what [`link_core::Build`]
/// says it trusts, and a build from source says none.
fn says_its_build(build: Build, said: &str) -> bool {
    let core = match build {
        Build::Dev => link_core::Build::Dev,
        Build::Staging => link_core::Build::Staging,
        Build::Prod => link_core::Build::Prod,
    };
    let line = said.lines().nth(1).unwrap_or_default();
    core.trusts().is_some_and(|trusts| line.trim() == trusts)
}

/// `built` packed alone in its archive in `dist`, under its own name:
/// `lnk` gzip's, every other program zstd's ([`crate::asset`]).
pub fn pack(built: &Path, program: &str, target: &str, dist: &Path) -> anyhow::Result<String> {
    use link_core::release::archive;
    let asset = crate::asset(program, target);
    archive::pack(
        built,
        archive::Packing::of(crate::id(program)),
        &dist.join(&asset),
    )
    .with_context(|| format!("packing {asset}"))?;
    Ok(asset)
}

/// Each of `built` (a program's file and its name) packed as [`pack`]
/// packs it, on as many threads as this computer has processors, since
/// zstd's level takes seconds a program. Their assets, in order.
pub fn pack_all(built: &[(&Path, &str)], target: &str, dist: &Path) -> anyhow::Result<Vec<String>> {
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get());
    let next = std::sync::atomic::AtomicUsize::new(0);
    let mut packed: Vec<Option<anyhow::Result<String>>> = built.iter().map(|_| None).collect();
    std::thread::scope(|scope| {
        let workers: Vec<_> = (0..threads.min(built.len()))
            .map(|_| {
                scope.spawn(|| {
                    let mut done = Vec::new();
                    loop {
                        let at = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        let Some((file, program)) = built.get(at) else {
                            return done;
                        };
                        done.push((at, pack(file, program, target, dist)));
                    }
                })
            })
            .collect();
        for worker in workers {
            for (at, result) in worker.join().expect("a packing thread panicked") {
                packed[at] = Some(result);
            }
        }
    });
    packed
        .into_iter()
        .map(|result| result.expect("every program is packed"))
        .collect()
}

/// Whether `cargo zigbuild` runs here, so a cross build's failure is
/// blamed on it only when it's missing.
fn zigbuild_installed() -> bool {
    link_secretive::process::command("cargo")
        .args(["zigbuild", "--help"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_target_the_toolchain_lacks_is_named() {
        let installed = "x86_64-unknown-linux-gnu\naarch64-apple-darwin\n";
        let targets = [
            "aarch64-apple-darwin".to_string(),
            "x86_64-unknown-linux-musl".to_string(),
        ];
        assert_eq!(
            missing_targets(installed, &targets),
            ["x86_64-unknown-linux-musl"]
        );
        assert!(missing_targets(installed, &targets[..1]).is_empty());
    }

    #[test]
    fn programs_pack_together_in_order() {
        let dir = link_test_kit::temp::TempDir::new("bundle-pack-all");
        let names = ["lnk", "lnk-agent", "lnk-sandbox", "lnk-model", "lnk-mcp"];
        let files: Vec<PathBuf> = names
            .iter()
            .map(|name| {
                let file = dir.path().join(name);
                std::fs::write(&file, format!("the program {name}")).unwrap();
                file
            })
            .collect();
        let built: Vec<(&Path, &str)> = files.iter().map(PathBuf::as_path).zip(names).collect();
        let t = "x86_64-unknown-linux-musl";
        let assets = pack_all(&built, t, dir.path()).unwrap();
        let wanted: Vec<String> = names.iter().map(|n| crate::asset(n, t)).collect();
        assert_eq!(assets, wanted);
        assert!(assets[0].ends_with(".tar.gz") && assets[1].ends_with(".tar.zst"));
        for asset in &assets {
            assert!(dir.path().join(asset).is_file(), "{asset}");
        }
        // One that can't be packed fails the whole set.
        let missing = dir.path().join("lnk-missing");
        assert!(pack_all(&[(missing.as_path(), "lnk-missing")], t, dir.path()).is_err());
    }

    /// Every target's build is told, whatever its caller's environment
    /// says.
    #[test]
    fn every_targets_build_takes_its_seeds_from_the_system() {
        for target in ["aarch64-apple-darwin", "x86_64-unknown-linux-musl"] {
            let mut command = link_secretive::process::command("cargo");
            let own = format!("{SYSTEM_SEEDS}_{}", target.replace('-', "_"));
            command.env(SYSTEM_SEEDS, "0").env(&own, "0");
            seeded(&mut command, target);
            for name in [SYSTEM_SEEDS, own.as_str()] {
                let set = command.get_envs().find(|(set, _)| *set == name);
                assert_eq!(set.unwrap().1.unwrap(), "1", "{name}");
            }
        }
    }

    /// This program, built as every one from a checkout is, holds none of
    /// the library's code that times the processor for a seed.
    #[test]
    fn a_checkouts_programs_take_their_seeds_from_the_system() {
        aws_lc_rs::rand::fill(&mut [0; 32]).unwrap();
        let program = std::fs::read(link_secretive::process::program().unwrap()).unwrap();
        let holds = |name: &str| program.windows(name.len()).any(|at| at == name.as_bytes());
        // Its names are there to be found.
        assert!(holds("CRYPTO_sysrand"));
        // Spelled another way here, or this program would hold it.
        let timing = "jent-entropy-collector-alloc".replace('-', "_");
        assert!(!holds(&timing), "built without {SYSTEM_SEEDS}=1");
    }

    #[test]
    fn each_workspace_builds_its_programs_together_in_order() {
        let found = |source: &str, package: &str| Found {
            package: package.into(),
            manifest: PathBuf::from(format!("/{source}/{package}/Cargo.toml")),
            target_dir: PathBuf::from(format!("/{source}/target")),
            source: PathBuf::from(format!("/{source}")),
            module: true,
            released: true,
        };
        let found = BTreeMap::from([
            ("lnk".to_string(), found("public", "link-cli")),
            ("lnk-env".to_string(), found("public", "link-env")),
            ("lnk-extra".to_string(), found("private", "link-extra")),
            ("lnk-box".to_string(), found("public", "link-box")),
        ]);
        let programs: Vec<String> = ["lnk", "lnk-extra", "lnk-env", "lnk-box"]
            .map(String::from)
            .into();
        let groups: Vec<Vec<&str>> = groups(&programs, &found)
            .into_iter()
            .map(|g| g.into_iter().map(String::as_str).collect())
            .collect();
        assert_eq!(
            groups,
            [vec!["lnk", "lnk-env", "lnk-box"], vec!["lnk-extra"]]
        );
    }

    #[test]
    fn each_stage_says_its_own_and_source_says_none() {
        // As `lnk --version` prints it: each line after the first indented.
        let said = |line: &str| format!("lnk 0.0.4\n  {line}\n  /usr/local/bin/lnk (installed)\n");
        let prod = said("a prod build: it trusts only the signer it was built with");
        let dev = said("a dev build: it trusts the signer it was built with as well as Link's");
        let staging = said("a staging build: it trusts the staging signer as well as Link's");
        let source = "lnk 0.0.4\n  /home/me/link/target/debug/lnk (a build, not installed)\n";
        assert!(says_its_build(Build::Prod, &prod));
        assert!(says_its_build(Build::Dev, &dev));
        assert!(says_its_build(Build::Staging, &staging));
        for build in [Build::Prod, Build::Dev, Build::Staging] {
            assert!(!says_its_build(build, source), "{}", build.word());
        }
        assert!(!says_its_build(Build::Prod, &dev));
        assert!(!says_its_build(Build::Dev, &staging));
    }
}
