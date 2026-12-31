//! `lnk upgrade` run whole, from a signed release on this machine whose
//! programs are stand-ins: what it stops, keeps, changes, puts back and
//! says when a step fails.

use std::path::{Path, PathBuf};
use std::process::{Child, Output, Stdio};

use link_core::release::{self, archive};
use link_test_kit::{TempDir, write_program};

/// The newer release's version.
const NEWER: &str = "9.9.9";

/// The `lnk` the tests upgrade, as built.
fn built() -> PathBuf {
    use link_test_kit::programs::{BUILD, require};
    require(&link_test_kit::programs().join("lnk"), BUILD).to_path_buf()
}

/// A home with this `lnk` installed, and the releases it installs from.
struct Machine {
    home: TempDir,
}

/// What a release's stand-in core does: shell run by each stage of an
/// upgrade, and the registry it answers with.
#[derive(Default)]
struct Core<'a> {
    /// What it plans, as JSON changes.
    plan: String,
    /// Run as it converts, after which it answers it made the plan.
    convert: &'a str,
    /// What its history says besides this one's.
    history: Option<serde_json::Value>,
    /// Its registry's modules this one lacks.
    lacks: &'a [&'a str],
}

impl Machine {
    /// None, and the test skips, where `ssh-keygen` isn't installed.
    fn new(name: &str) -> Option<Machine> {
        if !link_test_kit::gate::installed("ssh-keygen") {
            return None;
        }
        let home = TempDir::new(name);
        let machine = Machine { home };
        std::fs::create_dir_all(machine.bin()).unwrap();
        link_files::copy_program(&built(), &machine.bin().join("lnk")).unwrap();
        std::fs::write(
            machine.home.join("signers"),
            link_test_kit::release::signers(),
        )
        .unwrap();
        Some(machine)
    }

    fn bin(&self) -> PathBuf {
        self.home.join("bin")
    }

    /// A file of a harness's state, which an agent writes, holding `text`.
    fn state(&self, text: &str) -> PathBuf {
        let file = self.home.join(".lnk/data/agents/files/main/state.json");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, text).unwrap();
        file
    }

    /// The JSON of a change converting `file`.
    fn converts(file: &Path) -> String {
        serde_json::json!({
            "change": "convert", "file": file, "kind": "stand-in state", "from": 1, "to": 2
        })
        .to_string()
    }

    /// A stand-in `lnk-<module>` in the bin folder.
    fn module(&self, module: &str, uninstall: &str) {
        write_program(
            &self.bin().join(format!("lnk-{module}")),
            format!("#!/bin/sh\ncase \"$*\" in\n--version) echo 'lnk-{module} 0.0.0' ;;\n{uninstall}\nesac\n"),
        )
        .unwrap();
    }

    /// Signs a release of `version` whose core does as `core` says, with
    /// `modules`, each a name and what its program does.
    fn release(&self, version: &str, core: &Core, modules: &[(&str, &str)]) {
        let work = self.home.join(format!("release-{version}"));
        std::fs::create_dir_all(&work).unwrap();
        let asked = |flag: &str| {
            let asked = self.command(&[flag]).output().unwrap();
            assert!(asked.status.success(), "{}", said(&asked));
            asked.stdout
        };
        let mut registry: serde_json::Value =
            serde_json::from_slice(&asked("--link-registry")).unwrap();
        for lacks in core.lacks {
            registry.as_object_mut().unwrap().remove(*lacks).unwrap();
        }
        std::fs::write(work.join("registry"), registry.to_string()).unwrap();
        let mut history: serde_json::Value =
            serde_json::from_slice(&asked("--link-history")).unwrap();
        for (key, said) in core
            .history
            .iter()
            .flat_map(|said| said.as_object().unwrap())
        {
            history[key] = said.clone();
        }
        std::fs::write(work.join("history"), history.to_string()).unwrap();
        let answers = "--link-upgrade) cat >/dev/null; echo '{\"protocol\":1,\"changes\":[]}' ;;";
        write_program(
            &work.join("lnk"),
            format!(
                "#!/bin/sh\nset -e\ncase \"$1\" in\n--version) echo 'lnk {version}' ;;\n\
                 --link-registry) cat '{work}/registry' ;;\n\
                 --link-history) cat '{work}/history' ;;\n\
                 --link-upgrade) cat >/dev/null\n\
                 case \"$2\" in transfer) plan='' ;; convert) plan='{plan}'\n{convert}\n;; *) plan='{plan}' ;; esac\n\
                 echo \"{{\\\"protocol\\\":1,\\\"changes\\\":[$plan]}}\" ;;\nesac\n",
                work = work.display(),
                plan = core.plan,
                convert = core.convert,
            ),
        )
        .unwrap();
        let to = self.home.join(format!("releases/download/v{version}"));
        std::fs::create_dir_all(&to).unwrap();
        let mut assets = vec!["VERSION".to_string()];
        std::fs::write(to.join("VERSION"), format!("{version}\n")).unwrap();
        let mut pack = |program: &str, asset: String, packing| {
            archive::pack(&work.join(program), packing, &to.join(&asset)).unwrap();
            assets.push(asset);
        };
        let core = release::program_asset("core").unwrap();
        pack(
            "lnk",
            core.clone(),
            archive::Packing::of_asset(&core).unwrap(),
        );
        for (module, does) in modules {
            let program = format!("lnk-{module}");
            write_program(
                &work.join(&program),
                format!("#!/bin/sh\ncase \"$1\" in\n--version) echo '{program} {version}' ;;\n{does}\n{answers}\nesac\n"),
            )
            .unwrap();
            let asset = release::program_asset(module).unwrap();
            pack(
                &program,
                asset.clone(),
                archive::Packing::of_asset(&asset).unwrap(),
            );
        }
        let sums: String = assets
            .iter()
            .map(|asset| {
                let bytes = std::fs::read(to.join(asset)).unwrap();
                format!("{}  {asset}\n", link_digest::sha256(&bytes))
            })
            .collect();
        std::fs::write(to.join("SHA256SUMS"), sums).unwrap();
        link_test_kit::release::sign(&to);
    }

    fn command(&self, args: &[&str]) -> std::process::Command {
        self.command_of(&self.home, args)
    }

    /// [`Machine::command`] of the user whose home is `home`.
    fn command_of(&self, home: &Path, args: &[&str]) -> std::process::Command {
        let mut command = link_test_kit::env::command(self.bin().join("lnk"), home);
        command
            .args(args)
            .env(
                "LNK_RELEASES_URL",
                format!("file://{}", self.home.join("releases").display()),
            )
            .env("LNK_TEST_RELEASE_SIGNERS", self.home.join("signers"))
            .stdin(Stdio::null());
        command
    }

    /// `lnk upgrade <version> --yes`.
    fn upgrade(&self, version: &str) -> Output {
        self.command(&["upgrade", version, "--yes"])
            .output()
            .unwrap()
    }

    /// `lnk upgrade` to [`NEWER`] started in `home`.
    fn start(&self, home: &Path) -> Child {
        self.command_of(home, &["upgrade", NEWER, "--yes"])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap()
    }

    /// Where an upgrade keeps the copies of what it changes.
    fn kept(&self) -> PathBuf {
        self.home.join(".lnk/safe/link/upgrades/kept")
    }

    /// The names in the bin folder an upgrade made for itself.
    fn left(&self) -> Vec<String> {
        let mut left: Vec<String> = std::fs::read_dir(self.bin())
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .filter(|name| {
                ["lnk-upgrade-", "lnk-install-", "lnk-add-", "lnk-kept-"]
                    .iter()
                    .any(|made| name.starts_with(made))
            })
            .collect();
        left.sort();
        left
    }
}

/// Every file in `dir`, through its folders.
fn files(dir: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        match path.is_dir() {
            true => found.extend(files(&path)),
            false => found.push(path),
        }
    }
    found
}

/// What a program printed, its lines joined, so a sentence is found
/// however it's wrapped.
fn said(output: &Output) -> String {
    let all = [&output.stdout[..], &output.stderr[..]].concat();
    String::from_utf8_lossy(&all)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// A module's `uninstall` that says it runs nothing and runs `stop`.
fn stops(stop: &str) -> String {
    format!("'uninstall --parts --json') echo '{{\"parts\": []}}' ;;\nuninstall) {stop} ;;")
}

/// A file that can't be put back keeps its copy, by a path the upgrade
/// names, and nobody is told it's as it was: a copy of its own, whatever
/// an earlier failure left, private to its user, and said again by the
/// next upgrade.
#[test]
fn a_file_that_cannot_be_put_back_keeps_its_copy_and_is_named() {
    let Some(machine) = Machine::new("upgrade-put-back") else {
        return;
    };
    let file = machine.state("the only copy");
    let earlier = machine.kept().join("1/earlier");
    std::fs::create_dir_all(&earlier).unwrap();
    let convert = format!(
        "rm '{0}'; mkdir -p '{0}/in-the-way'; echo 'another file changed' >&2; exit 1",
        file.display()
    );
    let core = Core {
        plan: Machine::converts(&file),
        convert: &convert,
        ..Core::default()
    };
    machine.release(NEWER, &core, &[]);
    let failed = machine.upgrade(NEWER);
    let said = said(&failed);
    assert!(!failed.status.success(), "{said}");
    assert!(!said.contains("your files are as they were"), "{said}");
    // Beside the programs, a home read grant would show an agent a copy
    // of a file the safe keeps from it.
    assert!(machine.left().is_empty(), "{:?}: {said}", machine.left());
    let kept = machine.kept().join("2");
    let copies = files(&kept);
    let [copy] = &copies[..] else {
        panic!("{copies:?}");
    };
    assert_eq!(std::fs::read_to_string(copy).unwrap(), "the only copy");
    assert!(said.contains(copy.to_str().unwrap()), "{said}");
    let mode = std::os::unix::fs::PermissionsExt::mode(&kept.metadata().unwrap().permissions());
    assert_eq!(mode & 0o777, 0o700);
    std::fs::remove_dir_all(&file).unwrap();
    machine.release(NEWER, &Core::default(), &[]);
    let next = machine.upgrade(NEWER);
    let told = self::said(&next);
    assert!(next.status.success(), "{told}");
    assert!(told.contains(".lnk/safe/link/upgrades/kept/2"), "{told}");
    assert!(copy.is_file());
    assert_eq!(files(&machine.kept()), copies, "its own copies stayed");
}

/// What runs stops before a file is kept, so what's put back is what it
/// last wrote, and never through a link standing where the file did.
#[test]
fn files_are_kept_once_what_runs_has_stopped_and_put_back_through_no_link() {
    let Some(machine) = Machine::new("upgrade-order") else {
        return;
    };
    let file = machine.state("early");
    let beside = file.with_file_name("state.json.lnk-before");
    let secret = machine.home.join("secret");
    std::fs::write(&secret, "a secret").unwrap();
    std::os::unix::fs::symlink(&secret, &beside).unwrap();
    machine.module(
        "storage",
        &stops(&format!("printf 'its last words' > '{}'", file.display())),
    );
    let convert = format!("printf new > '{}'; exit 1", file.display());
    let core = Core {
        plan: Machine::converts(&file),
        convert: &convert,
        ..Core::default()
    };
    machine.release(NEWER, &core, &[("storage", "")]);
    let failed = machine.upgrade(NEWER);
    assert!(!failed.status.success());
    let said = said(&failed);
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        "its last words",
        "{said}"
    );
    assert_eq!(std::fs::read_to_string(&secret).unwrap(), "a secret");
    assert!(said.contains("your files are as they were"), "{said}");
    assert!(machine.left().is_empty(), "{:?}", machine.left());
}

/// Once a newer release converted a file this `lnk` reads as it starts,
/// `lnk upgrade` still installs the newer release: the way out every
/// refusal of that file names.
#[test]
fn an_older_lnk_upgrades_past_files_a_newer_release_converted() {
    use link_files::layout::{Hidden, Home};
    for file in [
        Path::new(".lnk").join(Hidden::Settings.relative()),
        Path::new(".lnk").join(Hidden::Map.relative()),
        Path::new("Link").join(Home::Settings.relative()),
        Path::new("Link").join(Home::Marker.relative()),
    ] {
        let Some(machine) = Machine::new("upgrade-newer-files") else {
            return;
        };
        machine.release(NEWER, &Core::default(), &[]);
        let made = machine.command(&["location", "create"]).output().unwrap();
        assert!(made.status.success(), "{}", said(&made));
        let converted = machine.home.join(&file);
        std::fs::create_dir_all(converted.parent().unwrap()).unwrap();
        write_newer(&converted);
        let refused = machine.command(&["module", "list"]).output().unwrap();
        assert!(
            said(&refused).contains("run lnk upgrade"),
            "{}: {}",
            file.display(),
            said(&refused)
        );
        let upgraded = machine.upgrade(NEWER);
        assert!(
            upgraded.status.success(),
            "{}: {}",
            file.display(),
            said(&upgraded)
        );
        let version = machine.command(&["--version"]).output().unwrap();
        assert_eq!(said(&version), format!("lnk {NEWER}"));
    }
}

/// `file` as a newer release writes it.
fn write_newer(file: &Path) {
    link_files::write_private(file, b"schema = 99\nsomething-new = true\n").unwrap();
}

/// Two upgrades at once take turns: the second waits, says so, and
/// changes nothing once the first has replaced the program it runs. One
/// of another home that shares the program folder leaves the first's
/// download alone.
#[test]
fn a_second_upgrade_waits_for_the_first_and_leaves_what_it_installed() {
    let Some(machine) = Machine::new("upgrade-turns") else {
        return;
    };
    let file = machine.state("old");
    let (there, go) = (machine.home.join("there"), machine.home.join("go"));
    let convert = format!(
        "echo once >> '{0}'; i=0; while [ ! -e '{1}' ] && [ $i -lt 400 ]; do i=$((i+1)); sleep 0.05; done",
        there.display(),
        go.display()
    );
    let core = Core {
        plan: Machine::converts(&file),
        convert: &convert,
        ..Core::default()
    };
    machine.release(NEWER, &core, &[]);
    let first = machine.start(&machine.home);
    link_test_kit::wait::appears(
        "the first converts",
        &there,
        std::time::Duration::from_secs(30),
    );
    let other = machine.home.join("other-home");
    std::fs::create_dir(&other).unwrap();
    let work = machine.left();
    let swept = machine
        .command_of(&other, &["upgrade", "9.9.7", "--yes"])
        .output()
        .unwrap();
    assert!(!swept.status.success(), "no such release");
    assert_eq!(machine.left(), work, "{}", self::said(&swept));
    let mut second = machine.start(&machine.home);
    let mut lines = std::io::BufRead::lines(std::io::BufReader::new(second.stderr.take().unwrap()));
    let waiting = lines.find_map(|line| line.ok().filter(|line| line.contains("another lnk")));
    let converted = std::fs::read_to_string(&there).unwrap();
    std::fs::write(&go, "").unwrap();
    let first = first.wait_with_output().unwrap();
    let rest: Vec<String> = lines.map(Result::unwrap).collect();
    let second = second.wait_with_output().unwrap();
    assert!(first.status.success(), "{}", said(&first));
    assert!(waiting.is_some(), "the second never waited: {rest:?}");
    assert_eq!(converted, "once\n");
    assert!(!second.status.success(), "{}", said(&second));
    assert!(rest.join(" ").contains("lnk upgrade"), "{rest:?}");
    assert_eq!(std::fs::read_to_string(&there).unwrap(), "once\n");
}

/// The work folder of an upgrade killed partway goes with the next, but
/// for the copies it kept of files it had changed, which are named.
#[test]
fn a_killed_upgrades_work_folder_goes_with_the_next() {
    let Some(machine) = Machine::new("upgrade-killed") else {
        return;
    };
    let file = machine.state("old");
    let killed = machine.home.join("killed");
    let convert = format!(
        "if [ ! -e '{0}' ]; then touch '{0}'; printf half > '{1}'; kill -9 $PPID; exit 1; fi",
        killed.display(),
        file.display()
    );
    let core = Core {
        plan: Machine::converts(&file),
        convert: &convert,
        ..Core::default()
    };
    machine.release(NEWER, &core, &[("storage", &stops("true"))]);
    // A module's program that reads like one stays.
    machine.module("upgrade-helper", "");
    // What a module runs stops once: the next upgrade finds nothing to stop.
    let ran = machine.home.join("ran");
    std::fs::write(&ran, "Your workers stop: main.").unwrap();
    machine.module(
        "storage",
        &format!(
            "'uninstall --parts --json') printf '{{\"parts\": [], \"stops\": \"%s\"}}' \
             \"$(cat '{0}')\" ;;\nuninstall) : > '{0}' ;;",
            ran.display()
        ),
    );
    assert!(!machine.upgrade(NEWER).status.success());
    assert_eq!(machine.left().len(), 2, "{:?}", machine.left());
    let again = machine.upgrade(NEWER);
    assert!(again.status.success(), "{}", said(&again));
    assert_eq!(machine.left(), ["lnk-upgrade-helper"]);
    let copy = files(&machine.kept())
        .into_iter()
        .find(|copy| copy.ends_with(file.strip_prefix("/").unwrap()));
    assert_eq!(std::fs::read_to_string(copy.unwrap()).unwrap(), "old");
    assert!(said(&again).contains("upgrades/kept/1"), "{}", said(&again));
    assert!(
        said(&again).contains("Your workers stop: main."),
        "{}",
        said(&again)
    );
    // And with an uninstall, as does what a failed upgrade kept.
    link_files::copy_program(&built(), &machine.bin().join("lnk")).unwrap();
    for left in ["lnk-upgrade-123", "lnk-add-123"] {
        std::fs::create_dir(machine.bin().join(left)).unwrap();
    }
    let gone = machine.command(&["uninstall", "--yes"]).output().unwrap();
    assert!(gone.status.success(), "{}", said(&gone));
    assert!(machine.left().is_empty(), "{:?}", machine.left());
    assert!(!machine.kept().exists());
}

/// Local Link's own programs are in its hidden folder, which goes with
/// all it holds: an uninstall that removed them says nothing went wrong.
#[test]
fn an_uninstall_of_programs_in_links_folder_ends_cleanly() {
    let home = TempDir::new("uninstall-own-folder");
    let bin = home.join(".lnk/exec/bin");
    std::fs::create_dir_all(&bin).unwrap();
    link_files::copy_program(&built(), &bin.join("lnk")).unwrap();
    let gone = link_test_kit::env::command(bin.join("lnk"), &home)
        .args(["uninstall", "--yes"])
        .output()
        .unwrap();
    assert!(gone.status.success(), "{}", said(&gone));
    assert!(!home.join(".lnk").exists(), "{}", said(&gone));
    assert!(!said(&gone).contains("Couldn't"), "{}", said(&gone));
}

/// Holding the programs' folder open, as anyone who can read it may, stops
/// no `lnk` from changing them.
#[test]
fn a_reader_of_the_programs_folder_blocks_no_upgrade() {
    let Some(machine) = Machine::new("upgrade-reader") else {
        return;
    };
    let folder = std::fs::File::open(machine.bin()).unwrap();
    assert!(link_files::fs::try_lock(&folder).unwrap());
    machine.release(NEWER, &Core::default(), &[]);
    let upgraded = machine.upgrade(NEWER);
    assert!(upgraded.status.success(), "{}", said(&upgraded));
}

/// A module added from outside Link stays when a release's history says a
/// module of Link's by its name was removed, or is another now; Link's own
/// go.
#[test]
fn a_retired_name_an_outside_module_has_stays() {
    let Some(machine) = Machine::new("upgrade-retired-name") else {
        return;
    };
    let settings = machine
        .home
        .join("Link")
        .join(link_files::layout::Home::Settings.relative());
    let made = machine.command(&["location", "create"]).output().unwrap();
    assert!(made.status.success(), "{}", said(&made));
    let signer = std::fs::read_to_string(machine.home.join("signers")).unwrap();
    let key = signer[signer.find("ssh-ed25519").unwrap()..].split_whitespace();
    let signer = key.take(2).collect::<Vec<_>>().join(" ");
    let pinned = |name: &str| {
        format!(
            "[modules.{name}]\nsource = \"https://github.com/someone/{name}\"\nsigner = \"{signer}\"\n"
        )
    };
    let text = format!("schema = 1\n{}{}", pinned("gone"), pinned("was"));
    link_files::write_private(&settings, text.as_bytes()).unwrap();
    for module in ["gone", "was", "link-gone", "link-was"] {
        machine.module(module, &stops("true"));
    }
    let removed =
        |module: &str| serde_json::json!({"module": module, "why": "Unused.", "since": NEWER});
    let renamed =
        |module: &str| serde_json::json!({"module": module, "now": "storage", "since": NEWER});
    let history = serde_json::json!({
        "removed": [removed("gone"), removed("link-gone")],
        "renamed": [renamed("was"), renamed("link-was")],
    });
    let core = Core {
        history: Some(history),
        ..Core::default()
    };
    machine.release(NEWER, &core, &[("storage", "")]);
    let upgraded = machine.upgrade(NEWER);
    let there = |module: &str| machine.bin().join(format!("lnk-{module}")).exists();
    assert!(there("storage"), "{}", said(&upgraded));
    assert!(
        !there("link-gone") && !there("link-was"),
        "{}",
        said(&upgraded)
    );
    assert!(there("gone") && there("was"), "{}", said(&upgraded));
}

/// Asking the version writes nothing, and a `lnk` run where Cargo built it
/// leaves what the installed one saw of releases alone, whatever it ran.
#[test]
fn asking_the_version_or_running_a_build_leaves_the_update_cache_alone() {
    let Some(machine) = Machine::new("upgrade-asked") else {
        return;
    };
    let cache = machine
        .home
        .join(".lnk")
        .join(link_files::layout::Hidden::Update.relative());
    let older = "{\"schema\": 1, \"latest\": \"0.0.9\"}";
    let leaves = |mut command: std::process::Command| {
        for held in [None, Some(older)] {
            match held {
                Some(text) => link_files::write_private(&cache, text.as_bytes()).unwrap(),
                None => assert!(!cache.exists()),
            }
            let ran = command.output().unwrap();
            assert!(ran.status.success(), "{}", said(&ran));
            assert!(!said(&ran).contains("update.json"), "{}", said(&ran));
            let now = cache
                .exists()
                .then(|| std::fs::read_to_string(&cache).unwrap());
            assert_eq!(now.as_deref(), held);
        }
        std::fs::remove_file(&cache).unwrap();
    };
    leaves(machine.command(&["--version"]));
    // Its own target folder, as Cargo marks one.
    let build = machine.home.join("target");
    std::fs::create_dir_all(build.join("debug")).unwrap();
    std::fs::write(build.join("CACHEDIR.TAG"), "").unwrap();
    link_files::copy_program(&built(), &build.join("debug/lnk")).unwrap();
    let mut listed = link_test_kit::env::command(build.join("debug/lnk"), &machine.home);
    listed.args(["module", "list"]);
    leaves(listed);
}

/// What a machine saw of releases is a cache: one no `lnk` here can read
/// is said once, and written anew by the next check.
#[test]
fn an_unreadable_update_cache_is_said_once_and_made_again() {
    let Some(machine) = Machine::new("upgrade-cache") else {
        return;
    };
    let cache = machine
        .home
        .join(".lnk")
        .join(link_files::layout::Hidden::Update.relative());
    let long = format!("{{\"schema\": 1, \"checked\": 5{}}}", " ".repeat(70 << 10));
    for torn in [
        "{\"schema\": 1, \"latest\": \"0.0.9\"}",
        "{\"schema\": 1, ",
        &long,
    ] {
        link_files::write_private(&cache, torn.as_bytes()).unwrap();
        let list = || said(&machine.command(&["module", "list"]).output().unwrap());
        let told = [list(), list()].map(|said| said.contains("update.json"));
        assert_eq!(told, [true, false], "{torn:.60}");
        let checked = machine.command(&["upgrade", "--check"]).output().unwrap();
        assert!(
            !said(&checked).contains("update.json"),
            "{}",
            said(&checked)
        );
        let made = std::fs::read_to_string(&cache).unwrap();
        assert!(made.contains("\"checked\""), "{made}");
    }
}

/// A module that can't say what it runs isn't taken for one that runs
/// nothing: its release's own program is asked to stop it, and where
/// that can't either, nothing changes.
#[test]
fn a_module_that_cannot_say_what_it_runs_is_stopped_or_nothing_changes() {
    let Some(machine) = Machine::new("upgrade-unstopped") else {
        return;
    };
    let file = machine.state("old");
    let stuck = "'uninstall --parts --json') echo 'its settings are torn' >&2; exit 1 ;;";
    machine.module("storage", stuck);
    let convert = format!("printf new > '{}'", file.display());
    let core = Core {
        plan: Machine::converts(&file),
        convert: &convert,
        ..Core::default()
    };
    let cannot = "uninstall) exit 1 ;;";
    machine.release(NEWER, &core, &[("storage", cannot)]);
    let refused = machine.upgrade(NEWER);
    let said_no = said(&refused);
    assert!(!refused.status.success(), "{said_no}");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "old");
    assert!(said_no.contains("lnk-storage"), "{said_no}");
    let stopped = machine.home.join("stopped");
    let can = format!(
        "uninstall) case \"$*\" in *--parts*) echo '{{\"parts\": []}}' ;; *) touch '{}' ;; esac ;;",
        stopped.display()
    );
    machine.release(NEWER, &core, &[("storage", &can)]);
    let upgraded = machine.upgrade(NEWER);
    assert!(upgraded.status.success(), "{}", said(&upgraded));
    assert!(stopped.exists(), "its release's program stopped it");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "new");
}

/// An upgrade that can't keep a copy of what it would change stops before
/// anything does: it names the folder, and says all is as it was.
#[test]
fn an_upgrade_that_cannot_keep_copies_names_the_folder_and_changes_nothing() {
    let Some(machine) = Machine::new("upgrade-unwritable") else {
        return;
    };
    let file = machine.state("old");
    let convert = format!("printf new > '{}'", file.display());
    let core = Core {
        plan: Machine::converts(&file),
        convert: &convert,
        ..Core::default()
    };
    machine.release(NEWER, &core, &[]);
    // The map's folder made unwritable, as its owner's run sees it: root's
    // would pass any mode, so there it runs as nobody, who owns the home.
    let map = machine.home.join(".lnk/safe/link");
    std::fs::create_dir_all(&map).unwrap();
    std::fs::set_permissions(&map, std::os::unix::fs::PermissionsExt::from_mode(0o500)).unwrap();
    let was = std::fs::read(machine.bin().join("lnk")).unwrap();
    let mut upgrade = machine.command(&["upgrade", NEWER, "--yes"]);
    if link_test_kit::users::root() {
        const NOBODY: u32 = 65534;
        let mut left = vec![machine.home.path().to_path_buf()];
        while let Some(path) = left.pop() {
            std::os::unix::fs::lchown(&path, Some(NOBODY), Some(NOBODY)).unwrap();
            if path.symlink_metadata().unwrap().is_dir() {
                left.extend(std::fs::read_dir(&path).unwrap().map(|e| e.unwrap().path()));
            }
        }
        std::os::unix::process::CommandExt::uid(&mut upgrade, NOBODY);
        std::os::unix::process::CommandExt::gid(&mut upgrade, NOBODY);
    }
    let refused = upgrade.output().unwrap();
    let said = said(&refused);
    assert!(!refused.status.success(), "{said}");
    assert!(said.contains("your files are as they were"), "{said}");
    let fix = "chmod u+w ~/.lnk/safe/link";
    assert!(said.contains(fix), "{said}");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "old");
    assert_eq!(std::fs::read(machine.bin().join("lnk")).unwrap(), was);
    assert_eq!(machine.left(), Vec::<String>::new());
}

/// Going back names each module the older release doesn't have.
#[test]
fn going_back_names_each_module_the_older_release_lacks() {
    let Some(machine) = Machine::new("upgrade-back") else {
        return;
    };
    machine.module("storage", &stops("true"));
    let core = Core {
        lacks: &["storage"],
        ..Core::default()
    };
    let older = "0.0.0-rc.1";
    machine.release(older, &core, &[]);
    let back = machine.upgrade(older);
    let said = said(&back);
    assert!(back.status.success(), "{said}");
    assert!(machine.bin().join("lnk-storage").is_file());
    assert!(said.contains("lnk module remove storage"), "{said}");
}

/// A check offered an older release than before says so and still says
/// what an upgrade would install: a withdrawn release is no failure.
#[test]
fn a_check_offered_an_older_release_says_so() {
    let Some(machine) = Machine::new("upgrade-withdrawn") else {
        return;
    };
    let latest = machine.home.join("releases/latest");
    std::fs::create_dir_all(&latest).unwrap();
    let mut told = Vec::new();
    let older = "9.9.8";
    for version in [NEWER, older] {
        machine.release(version, &Core::default(), &[]);
        let offered = latest.join("download");
        if offered.is_symlink() {
            std::fs::remove_file(&offered).unwrap();
        }
        std::os::unix::fs::symlink(
            machine.home.join(format!("releases/download/v{version}")),
            &offered,
        )
        .unwrap();
        let checked = machine.command(&["upgrade", "--check"]).output().unwrap();
        assert!(checked.status.success(), "{}", said(&checked));
        told.push(said(&checked));
    }
    assert!(!told[0].contains("before"), "{}", told[0]);
    let before = format!("offered {NEWER} before");
    assert!(told[1].contains(&before), "{}", told[1]);
    let out = format!("lnk {older} is out");
    assert!(told[1].contains(&out), "{}", told[1]);
}

/// A check whose time can't be saved would be due again at every command,
/// so none is started, and why it can't be saved is said.
#[test]
fn a_check_that_cannot_be_recorded_is_not_started() {
    let Some(machine) = Machine::new("upgrade-unsaved") else {
        return;
    };
    let cache = machine
        .home
        .join(".lnk")
        .join(link_files::layout::Hidden::Update.relative());
    // A folder with something in it: nothing is saved in its place.
    std::fs::create_dir_all(cache.join("kept")).unwrap();
    let mut terminal = link_test_kit::terminal::Terminal::open().unwrap();
    let listed = machine
        .command(&["module", "list"])
        .stderr(terminal.stdio().unwrap())
        .output()
        .unwrap();
    let told = terminal.said(std::time::Duration::from_secs(30));
    assert!(listed.status.success(), "{told}");
    assert!(told.contains("update.json"), "{told}");
    assert!(
        !cache.with_file_name("update.json.stderr").exists(),
        "{told}"
    );
}

/// Advisories are heeded from the source upgrades come from alone: what
/// another once said of its releases is no word on this one's.
#[test]
fn an_advisory_is_heeded_from_the_source_in_use_alone() {
    let Some(machine) = Machine::new("upgrade-advisories") else {
        return;
    };
    let cache = machine
        .home
        .join(".lnk")
        .join(link_files::layout::Hidden::Update.relative());
    let offered = |id: &str| {
        serde_json::json!({
            "latest": "0.0.0",
            "newest": "0.0.0",
            "advisories": [{
                "id": id,
                "affects": {"from": "0.0.0", "before": NEWER},
                "fixed": NEWER,
                "level": "critical",
                "summary": "A stand-in's fault.",
            }],
        })
    };
    let ours = format!("file://{}", machine.home.join("releases").display());
    let now = std::time::UNIX_EPOCH.elapsed().unwrap().as_secs();
    let seen = serde_json::json!({
        "schema": 1,
        "checked": now,
        "releases": {
            ours: offered("LINK-OURS"),
            "https://releases.example": offered("LINK-THEIRS"),
        },
    });
    link_files::write_private(&cache, seen.to_string().as_bytes()).unwrap();
    let told = said(&machine.command(&["module", "list"]).output().unwrap());
    assert!(told.contains("LINK-OURS"), "{told}");
    assert!(!told.contains("LINK-THEIRS"), "{told}");
}
