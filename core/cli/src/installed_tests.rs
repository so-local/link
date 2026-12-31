//! `lnk` run whole, installed in a home of its own beside stand-in
//! modules: what an uninstall keeps, and what adding a module trusts.

use std::path::{Path, PathBuf};
use std::process::{Child, Output, Stdio};
use std::time::Duration;

use link_core::release::{self, archive};
use link_test_kit::{TempDir, wait, write_program};

/// A home with this `lnk` installed in `bin`, and GitHub's releases in
/// `github`.
struct Installed {
    home: TempDir,
}

impl Installed {
    fn new(name: &str) -> Installed {
        use link_test_kit::programs::{BUILD, require};
        let installed = Installed {
            home: TempDir::new(name),
        };
        std::fs::create_dir_all(installed.bin("")).unwrap();
        let built = require(&link_test_kit::programs().join("lnk"), BUILD).to_path_buf();
        link_files::copy_program(&built, &installed.bin("lnk")).unwrap();
        installed
    }

    fn bin(&self, program: &str) -> PathBuf {
        self.home.join("bin").join(program)
    }

    /// Writes a file of the home holding `text`: its path.
    fn file(&self, path: &str, text: &str) -> PathBuf {
        let path = self.home.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, text).unwrap();
        path
    }

    /// A stand-in `lnk-<module>` whose shell `case` on its words is
    /// `answers`.
    fn module(&self, module: &str, answers: &str) {
        write_program(
            &self.bin(&format!("lnk-{module}")),
            format!("#!/bin/sh\ncase \"$*\" in\n{answers}\nesac\n"),
        )
        .unwrap();
    }

    fn command(&self, args: &[&str]) -> std::process::Command {
        let mut command = link_test_kit::env::command(self.bin("lnk"), &self.home);
        command
            .args(args)
            .env(
                "LNK_GITHUB_URL",
                format!("file://{}", self.home.join("github").display()),
            )
            .stdin(Stdio::null());
        command
    }

    fn run(&self, args: &[&str]) -> Output {
        self.command(args).output().unwrap()
    }

    /// `lnk` run before a person who types `lines`, then no more: how it
    /// ended, what they saw as its stdout.
    fn answered(&self, lines: &[&str], args: &[&str]) -> Output {
        let mut terminal = link_test_kit::terminal::Terminal::open().unwrap();
        terminal.types(lines).unwrap();
        terminal.types(&["\u{4}"]).unwrap();
        let status = self
            .command(args)
            .stdin(terminal.stdio().unwrap())
            .stdout(terminal.stdio().unwrap())
            .stderr(terminal.stdio().unwrap())
            .status()
            .unwrap();
        Output {
            status,
            stdout: terminal.said(Duration::from_secs(30)).into_bytes(),
            stderr: Vec::new(),
        }
    }

    fn start(&self, args: &[&str]) -> Child {
        self.command(args)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap()
    }

    /// The latest release of the module `name` from outside Link, of
    /// `version`, on `github.com/example/<name>`; describing itself runs
    /// `describing` first. The program it holds.
    fn repository(&self, name: &str, version: &str, describing: &str) -> String {
        let at = self
            .home
            .join(format!("github/example/{name}/releases/latest/download"));
        std::fs::create_dir_all(&at).unwrap();
        // One of Link's own descriptions, under this name.
        let registry = self.run(&["--link-registry"]);
        let mut registry: serde_json::Value = serde_json::from_slice(&registry.stdout).unwrap();
        let mut described = registry["measure"].take();
        described["component"]["id"] = name.into();
        described["component"]["program"] = format!("lnk-{name}").into();
        let program = format!(
            "#!/bin/sh\ncase \"$1\" in\n--version) echo 'lnk-{name} {version}' ;;\n\
             --link-describe) {describing}\ncat <<'END'\n{described}\nEND\n;;\nesac\n"
        );
        let work = self.home.join(format!("work-{name}"));
        std::fs::create_dir_all(&work).unwrap();
        write_program(&work.join(format!("lnk-{name}")), &program).unwrap();
        let asset = release::program_asset(name).unwrap();
        archive::pack(
            &work.join(format!("lnk-{name}")),
            archive::Packing::of_asset(&asset).unwrap(),
            &at.join(&asset),
        )
        .unwrap();
        std::fs::write(at.join("VERSION"), format!("{version}\n")).unwrap();
        let signers = link_test_kit::release::signers();
        let key = signers.lines().next().unwrap();
        std::fs::write(at.join(release::KEY_ASSET), format!("{key}\n")).unwrap();
        let sums: String = ["VERSION", &asset]
            .iter()
            .map(|file| {
                let bytes = std::fs::read(at.join(file)).unwrap();
                format!("{}  {file}\n", link_digest::sha256(&bytes))
            })
            .collect();
        std::fs::write(at.join("SHA256SUMS"), sums).unwrap();
        link_test_kit::release::sign(&at);
        program
    }

    /// The modules from outside Link whose keys are kept.
    fn trusted(&self) -> Vec<String> {
        let listed = self.run(&["module", "list", "--json"]);
        assert!(listed.status.success(), "{}", said(&listed));
        let listed: Vec<link_core::modules::Listed> =
            serde_json::from_slice(&listed.stdout).unwrap();
        listed
            .into_iter()
            .filter(|module| module.signer.is_some())
            .map(|module| module.name)
            .collect()
    }
}

/// What a program printed, its lines joined.
fn said(output: &Output) -> String {
    let all = [&output.stdout[..], &output.stderr[..]].concat();
    String::from_utf8_lossy(&all)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// How a module answers what it keeps: `part`, in `paths`.
fn keeps(part: &str, paths: &[&Path]) -> String {
    let kept = serde_json::json!({"parts": [{"name": part, "about": part, "paths": paths}]});
    format!("'uninstall --parts --json'*) echo '{kept}' ;;")
}

/// How a module that can't say what it keeps answers.
const SILENT: &str = "'uninstall --parts --json'*) exit 1 ;;";

fn there(path: &Path, output: &Output) {
    assert!(path.exists(), "{path:?} is gone: {}", said(output));
}

/// A part whose module isn't installed is kept all the same, with
/// everything no module claims, which holds it.
#[test]
fn a_part_kept_stays_with_no_module_to_say_where_it_is() {
    let installed = Installed::new("uninstall-no-module");
    let memory = installed.file(".lnk/safe/agents/main/memory.md", "remember");
    let home = installed.file("Link/Agents/main/notes.txt", "mine");
    let output = installed.run(&["uninstall", "--yes", "--keep", "agents"]);
    assert!(output.status.success(), "{}", said(&output));
    there(&memory, &output);
    there(&home, &output);
    assert!(said(&output).contains("Kept: rest"), "{}", said(&output));
    assert!(!installed.bin("lnk").exists());
}

/// Agents kept keep the secrets that hold their models' keys, asked for or
/// not, whether or not the agents' module is here to say what it keeps.
#[test]
fn agents_kept_keep_their_secrets() {
    for here in [true, false] {
        let installed = Installed::new("uninstall-agents-secrets");
        let agent = installed.file(".lnk/safe/agents/main/agent.toml", "main");
        let secrets = installed.file(".lnk/safe/secrets/secrets.toml", "a key");
        let clouds = installed.file(".lnk/safe/clouds/key", "a cloud's key");
        if here {
            installed.module("agent", &keeps("agents", &[agent.parent().unwrap()]));
        }
        installed.module("secret", &keeps("secrets", &[&secrets]));
        installed.module("cloud", &keeps("clouds", &[clouds.parent().unwrap()]));
        let output = installed.run(&["uninstall", "--yes", "--keep", "agents"]);
        let told = said(&output);
        assert!(output.status.success(), "{told}");
        there(&agent, &output);
        there(&secrets, &output);
        assert!(told.contains("secrets is kept too"), "{told}");
        assert!(!clouds.exists(), "{told}");

        // Nothing kept: all of it goes.
        let installed = Installed::new("uninstall-agents-all");
        let secrets = installed.file(".lnk/safe/secrets/secrets.toml", "a key");
        installed.module("secret", &keeps("secrets", &[&secrets]));
        let output = installed.run(&["uninstall", "--yes"]);
        assert!(!secrets.exists(), "{}", said(&output));
    }
}

/// A module that can't say what it keeps loses nothing of a part kept,
/// and is still told to stop what it runs.
#[test]
fn a_part_kept_stays_when_its_module_cannot_say_where_it_is() {
    let installed = Installed::new("uninstall-silent-module");
    let memory = installed.file(".lnk/safe/agents/main/memory.md", "remember");
    let stopped = installed.home.join("stopped");
    installed.module(
        "agent",
        &format!("{SILENT}\nuninstall) touch '{}' ;;", stopped.display()),
    );
    let output = installed.run(&["uninstall", "--yes", "--keep", "agents"]);
    assert!(output.status.success(), "{}", said(&output));
    there(&memory, &output);
    there(&stopped, &output);
}

/// What a module says on stderr as it lists what it keeps, such as a home
/// it can't read, reaches the person: in the uninstall, in the listing
/// `lnk secret list` reads, and as a module is told to stop.
#[test]
fn what_a_module_says_as_it_lists_what_it_keeps_is_said() {
    let installed = Installed::new("uninstall-says");
    let path = installed.file("Link/Drive/photo.png", "x");
    let answers = format!(
        "'uninstall --parts --json'*) echo 'agents/otter/link.env cannot be read' >&2\necho '{}' ;;\nuninstall) ;;",
        serde_json::json!({"parts": [{"name": "agents", "about": "agents", "paths": [path]}]})
    );
    installed.module("claude", &answers);
    for args in [
        &["uninstall", "--parts", "--json"][..],
        &["module", "remove", "claude"],
    ] {
        let output = installed.run(args);
        assert!(output.status.success(), "{args:?}: {}", said(&output));
        let told = String::from_utf8_lossy(&output.stderr).into_owned();
        assert!(
            told.contains("agents/otter/link.env cannot be read"),
            "{args:?}: {told}"
        );
    }
    installed.module("claude", &answers);
    let output = installed.run(&["uninstall", "--yes", "--keep", "agents"]);
    assert!(output.status.success(), "{}", said(&output));
    let told = String::from_utf8_lossy(&output.stderr).into_owned();
    assert!(
        told.contains("agents/otter/link.env cannot be read"),
        "{told}"
    );
}

/// A module that deletes its part but still keeps something it can't take
/// back from here — a box's key left in a cloud — says so on success, and
/// the uninstall shows it under What Stays rather than dropping it with the
/// module's success. It names the bucket and cloud, not `lnk storage
/// revoke`: lnk is gone by the time the person reads it.
#[test]
fn what_a_module_that_succeeded_still_keeps_is_shown_under_what_stays() {
    let installed = Installed::new("uninstall-left-behind");
    let agents = installed.file(".lnk/safe/agents/main/agent.toml", "main");
    let answers = format!(
        "{}\n'uninstall') ;;\n'uninstall '*) echo \"A box's key to this agent's buckets stays in the cloud work: delete lnk-bucket-main there.\" ;;",
        keeps("agents", &[agents.parent().unwrap()])
    );
    installed.module("agent", &answers);
    let output = installed.run(&["uninstall", "--yes"]);
    let told = said(&output);
    assert!(output.status.success(), "{told}");
    assert!(
        told.contains("What Stays"),
        "shown under What Stays: {told}"
    );
    assert!(told.contains("lnk-bucket-main"), "names the bucket: {told}");
    assert!(told.contains("work"), "names the cloud: {told}");
    assert!(
        !told.contains("lnk storage revoke"),
        "lnk is gone, so it doesn't send them to lnk: {told}"
    );
    assert!(!installed.bin("lnk").exists());
}

/// Of a part two modules keep, what the silent one keeps stays too, and
/// a part not named still goes.
#[test]
fn a_part_two_modules_keep_stays_whole_when_one_is_silent() {
    let installed = Installed::new("uninstall-half-silent");
    let told = installed.file(".lnk/safe/boxes/key", "a box's key");
    let untold = installed.file(".lnk/safe/clouds/key", "a cloud's key");
    let gone = installed.file("Link/Drive/photo.png", "x");
    let answers = |name: &str, path: &Path| keeps(name, &[path.parent().unwrap()]);
    installed.module("box", &answers("clouds", &told));
    installed.module("storage", &answers("drive", &gone));
    installed.module("cloud", SILENT);
    let output = installed.run(&["uninstall", "--yes", "--keep", "clouds"]);
    assert!(output.status.success(), "{}", said(&output));
    there(&told, &output);
    there(&untold, &output);
    assert!(!gone.exists(), "{}", said(&output));
}

/// A part kept at its question stays whole when one of its modules can't
/// say where its share is, with no question whose answer would undo it.
#[test]
fn a_part_kept_when_asked_stays_whole_when_a_module_is_silent() {
    let installed = Installed::new("uninstall-asked");
    let memory = installed.file(".lnk/safe/agents/main/memory.md", "remember");
    let notes = installed.file("Link/Agents/main/notes.txt", "mine");
    let gone = installed.file("Link/Drive/photo.png", "x");
    let home = installed.file(".lnk/data/agents/main/harnesses/codex/x", "x");
    installed.module("agent", SILENT);
    installed.module("codex", &keeps("agents", &[home.parent().unwrap()]));
    installed.module("storage", &keeps("drive", &[gone.parent().unwrap()]));
    let output = installed.answered(&["y", "n", "y"], &["uninstall"]);
    let said = said(&output);
    assert!(output.status.success(), "{said}");
    for kept in [&memory, &notes, &home] {
        there(kept, &output);
    }
    assert!(!gone.exists(), "{said}");
    assert!(!said.contains("Keep rest?"), "{said}");
    let told = said.find("is kept too").expect(&said);
    assert!(told < said.find("Deleted for Good").unwrap(), "{said}");
}

/// A harness's own folder is its module's to name, whoever else keeps the
/// agents: with the module gone or silent, keeping the agents keeps it.
#[test]
fn keeping_agents_keeps_a_harness_no_module_answers_for() {
    for silent in [false, true] {
        let installed = Installed::new("uninstall-harness");
        let memory = installed.file(".lnk/safe/agents/main/memory.md", "remember");
        let session = installed.file(".lnk/data/harnesses/codex/codex/sessions/1.jsonl", "x");
        let agents = installed.home.join(".lnk/safe/agents");
        installed.module("agent", &keeps("agents", &[&agents]));
        if silent {
            installed.module("codex", SILENT);
        }
        let output = installed.run(&["uninstall", "--yes", "--keep", "agents"]);
        assert!(output.status.success(), "{}", said(&output));
        there(&memory, &output);
        there(&session, &output);
    }
}

/// A module of Link's that can't stop what it runs stays, with `lnk` and
/// every other module, one from outside Link among them, any of which may
/// be what stops it. That one is told to stop all the same. The rest goes,
/// and the uninstall says it isn't done. The command it prints
/// finishes it once that one can: here an agent whose environment `lnk-env`
/// stops, and whose harness deletes what it kept.
#[test]
fn a_module_that_cannot_stop_stays_until_it_can() {
    let installed = Installed::new("uninstall-running");
    let memory = installed.file(".lnk/safe/agents/main/memory.md", "remember");
    let settings = installed.file(".lnk/safe/link/x", "x");
    let gone = installed.file("Link/Drive/photo.png", "x");
    let (ended, deleted) = (installed.home.join("ended"), installed.home.join("deleted"));
    installed.module(
        "agent",
        &format!(
            "{}\nuninstall*) \"$(dirname \"$0\")/lnk-env\" here down || exit 1; [ -e '{}' ] || {{ echo 'lnk-agent-main.service still runs' >&2; exit 1; }} ;;",
            keeps("agents", &[memory.parent().unwrap()]),
            ended.display()
        ),
    );
    installed.module("env", "'uninstall --parts --json'*) echo '{}' ;;");
    // Asked to delete the same part, before or after.
    installed.module(
        "claude",
        &format!(
            "{}\n'uninstall --delete'*) touch '{}' ;;",
            keeps("agents", &[&installed.home.join(".lnk/claude")]),
            deleted.display()
        ),
    );
    installed.module("storage", &keeps("drive", &[gone.parent().unwrap()]));
    installed.module("secret", "*) ;;");
    let asked = installed.home.join("asked");
    installed.module(
        "otter",
        &format!(
            "{}\nuninstall) touch '{}' ;;",
            keeps("otters", &[]),
            asked.display()
        ),
    );
    let output = installed.run(&["uninstall", "--yes"]);
    let told = said(&output);
    assert!(!output.status.success(), "{told}");
    there(&asked, &output);
    for kept in [&memory, &settings] {
        there(kept, &output);
    }
    for module in ["agent", "env", "claude", "storage", "secret", "otter"] {
        there(&installed.bin(&format!("lnk-{module}")), &output);
    }
    assert!(installed.bin("lnk").exists(), "{told}");
    assert!(!gone.exists(), "{told}");
    assert!(!deleted.exists(), "{told}");
    assert!(told.contains("lnk-agent-main.service still runs"), "{told}");
    assert!(told.contains("lnk uninstall --yes"), "{told}");
    assert!(!told.contains("lnk is uninstalled"), "{told}");

    std::fs::write(&ended, "").unwrap();
    let again = installed.run(&["uninstall", "--yes"]);
    assert!(again.status.success(), "{}", said(&again));
    assert!(deleted.exists(), "{}", said(&again));
    assert!(!installed.home.join(".lnk").exists(), "{}", said(&again));
    for program in [
        "lnk",
        "lnk-agent",
        "lnk-env",
        "lnk-claude",
        "lnk-storage",
        "lnk-otter",
    ] {
        assert!(!installed.bin(program).exists(), "{program} is left");
    }
}

/// One that can't even run is taken away by hand, as the uninstall says.
#[test]
fn a_module_that_cannot_run_is_passed_over_once_its_program_is_gone() {
    let installed = Installed::new("uninstall-broken");
    installed.file(".lnk/safe/clouds/key", "a cloud's key");
    installed.module("cloud", "*) exit 1 ;;");
    let output = installed.run(&["uninstall", "--yes"]);
    let told = said(&output);
    assert!(!output.status.success(), "{told}");
    // It said nothing of what runs, so how to see it is said for it.
    assert!(told.contains("lists what may still run"), "{told}");
    let program = installed.bin("lnk-cloud");
    assert!(
        told.contains("rm ") && told.contains("bin/lnk-cloud"),
        "{told}"
    );
    std::fs::remove_file(&program).unwrap();
    let again = installed.run(&["uninstall", "--yes"]);
    assert!(again.status.success(), "{}", said(&again));
    assert!(!installed.home.join(".lnk").exists(), "{}", said(&again));
}

/// What Link made outside its own folders goes with it: the folders of
/// runs that were killed, and its services' folder, left empty. Another
/// installation's folder, and a person's own unit, stay.
#[test]
fn an_uninstall_leaves_no_folder_link_made() {
    for persons in [false, true] {
        let installed = Installed::new("uninstall-folders");
        installed.file(".lnk/safe/link/x", "");
        let home = installed.home.canonicalize().unwrap();
        let named = link_digest::sha256(home.join(".lnk").as_os_str().as_encoded_bytes());
        let run =
            |named: &str| format!("tmp/lnk-sandbox-{}0123456789abcdef01234567/s", &named[..8]);
        let ours = installed.file(&run(&named), "");
        let another = installed.file(&run("aaaaaaaa"), "");
        let etc = ours.parent().unwrap().with_extension("etc");
        std::fs::create_dir(&etc).unwrap();
        // One that goes on in another terminal, where a path is short enough.
        let going = home.join(format!("tmp/lnk-sandbox-{}{}", &named[..8], "f".repeat(24)));
        std::fs::create_dir(&going).unwrap();
        let _listening = std::os::unix::net::UnixListener::bind(going.join("o.sock")).unwrap();
        let units = installed.home.join(".config/systemd/user");
        std::fs::create_dir_all(units.join("default.target.wants")).unwrap();
        let own = persons.then(|| installed.file(".config/systemd/user/mine.service", ""));
        let output = installed
            .command(&["uninstall", "--yes"])
            .env("TMPDIR", installed.home.join("tmp"))
            .output()
            .unwrap();
        assert!(output.status.success(), "{}", said(&output));
        assert!(!ours.parent().unwrap().exists(), "{}", said(&output));
        assert!(!etc.exists(), "{}", said(&output));
        there(&going, &output);
        let words = said(&output);
        assert!(
            words.contains("A command still runs in a sandbox"),
            "{words}"
        );
        there(&another, &output);
        match &own {
            Some(own) => there(own, &output),
            None => assert!(!home.join(".config").exists(), "{}", said(&output)),
        }
    }
}

/// The modules a copy of a key on a box is reached through.
const COPIED: [&str; 5] = ["agent", "box", "cloud", "sandbox", "secret"];

/// `lnk` with Link's own [`COPIED`], an own secret a move left a copy of
/// on box `aws-1`, and the box's record: the store and the boxes.
fn copied(name: &str) -> (Installed, PathBuf, PathBuf) {
    use link_test_kit::programs::{BUILD, require};
    let installed = Installed::new(name);
    for module in COPIED {
        let program = format!("lnk-{module}");
        let built = link_test_kit::programs().join(&program);
        link_test_kit::link_program(require(&built, BUILD), &installed.bin(&program)).unwrap();
    }
    let store = installed.file(
        ".lnk/safe/secrets/secrets.toml",
        "schema = 1\n[entry.k1m2n3p4q5r6]\nkind = \"own\"\nvalue = \"made-up\"\n\
         to = [{ principal = \"service:s1s2s3s4s5s6\", action = \"secret.secret.read\", \
         resource = \"secret:k1m2n3p4q5r6\", workload = \"agent:m1m2m3m4m5m6\", \
         name = \"main\", as = { kind = \"own\", purpose = \"model\" } }]\n\
         copies = [{ name = \"aws-1\" }]\n",
    );
    // Its account isn't connected here, so nothing outside is ever asked.
    let boxes = installed.file(
        ".lnk/safe/boxes/boxes.toml",
        "schema = 1\n[[box]]\nname = \"aws-1\"\naccount = \"aws\"\nkind = \"aws\"\n\
         place = \"us-east-1\"\nid = \"i-0123\"\nsize = \"t3.small\"\n\
         state = \"running\"\ncreated = 1700000000\n",
    );
    (installed, store, boxes)
}

/// A key a move left on a box is never forgotten, with Link's own modules:
/// the secrets part goes before the clouds the box is reached through, so
/// a box that can't be reached holds the uninstall up, with the note of
/// the key, the box's record and every program kept. The box deleted,
/// the command it names finishes.
#[test]
fn a_key_left_on_a_box_holds_the_uninstall_up() {
    let (installed, store, boxes) = copied("uninstall-copy-on-a-box");
    let output = installed.run(&["uninstall", "--yes"]);
    let told = said(&output);
    assert!(!output.status.success(), "{told}");
    there(&store, &output);
    there(&boxes, &output);
    let kept = std::fs::read_to_string(&store).unwrap();
    assert!(kept.contains("aws-1") && kept.contains("made-up"), "{told}");
    for module in COPIED {
        there(&installed.bin(&format!("lnk-{module}")), &output);
    }
    assert!(
        told.contains("a key on a box is never forgotten: aws-1"),
        "{told}"
    );
    assert!(told.contains("lnk uninstall --yes"), "{told}");
    assert!(!told.contains("lnk is uninstalled"), "{told}");

    // With no record of the box, it still holds: nothing says it's gone.
    let record = std::fs::read_to_string(&boxes).unwrap();
    std::fs::write(&boxes, "schema = 1\n").unwrap();
    let lost = installed.run(&["uninstall", "--yes"]);
    assert!(!lost.status.success(), "{}", said(&lost));
    assert!(
        said(&lost).contains("has no record of it"),
        "{}",
        said(&lost)
    );
    there(&store, &lost);

    // Gone from its cloud since, its copy with it.
    std::fs::write(&boxes, record.replace("running", "gone")).unwrap();
    let again = installed.run(&["uninstall", "--yes"]);
    assert!(again.status.success(), "{}", said(&again));
    assert!(!installed.home.join(".lnk").exists(), "{}", said(&again));
    assert!(!installed.bin("lnk").exists(), "{}", said(&again));
}

/// Secrets kept while the clouds a copy of one is reached through go: said
/// before anything does, with how to keep both, and never without a copy.
#[test]
fn a_part_kept_without_what_it_needs_is_said() {
    let warned = "secrets needs clouds, which goes";
    let (installed, store, boxes) = copied("uninstall-kept-copy");
    let output = installed.run(&["uninstall", "--yes", "--keep", "secrets"]);
    let told = said(&output);
    assert!(output.status.success(), "{told}");
    assert!(told.contains(warned), "{told}");
    assert!(
        told.contains("lnk uninstall --keep secrets --keep clouds"),
        "{told}"
    );
    there(&store, &output);
    assert!(!boxes.exists(), "{told}");

    let (installed, store, _) = copied("uninstall-kept-uncopied");
    let kept = std::fs::read_to_string(&store).unwrap();
    std::fs::write(
        &store,
        kept.replace("copies = [{ name = \"aws-1\" }]\n", ""),
    )
    .unwrap();
    let output = installed.run(&["uninstall", "--yes", "--keep", "secrets"]);
    assert!(output.status.success(), "{}", said(&output));
    assert!(!said(&output).contains(warned), "{}", said(&output));
}

/// A module that can't say what it keeps, declared to need another's part,
/// holds that part and itself: what it keeps may be deleted through it.
/// With no such part here, or its own kept, nothing is held up.
#[test]
fn a_silent_module_holds_what_it_is_declared_to_need() {
    for (clouds, keep, holds) in [
        (true, None, true),
        (false, None, false),
        (true, Some("secrets"), false),
    ] {
        let installed = Installed::new("uninstall-silent-needs");
        let cloud = installed.file(".lnk/safe/clouds/key", "a cloud's key");
        let secrets = installed.file(".lnk/safe/secrets/secrets.toml", "a note");
        if clouds {
            installed.module("cloud", &keeps("clouds", &[cloud.parent().unwrap()]));
        }
        installed.module("secret", SILENT);
        let mut args = vec!["uninstall", "--yes"];
        args.extend(keep.into_iter().flat_map(|part| ["--keep", part]));
        let output = installed.run(&args);
        let told = said(&output);
        assert_eq!(output.status.success(), !holds, "{told}");
        assert_eq!(cloud.exists(), holds, "{told}");
        assert_eq!(secrets.exists(), holds || keep.is_some(), "{told}");
        assert_eq!(installed.bin("lnk-secret").exists(), holds, "{told}");
        let warned = told.contains("secrets needs clouds, which goes");
        assert_eq!(warned, keep.is_some(), "{told}");
        if holds {
            assert!(
                told.contains("lnk-secret can't say what it keeps"),
                "{told}"
            );
            // Its program taken away, as said, the uninstall finishes.
            std::fs::remove_file(installed.bin("lnk-secret")).unwrap();
            let again = installed.run(&["uninstall", "--yes"]);
            assert!(again.status.success(), "{}", said(&again));
            assert!(!installed.home.join(".lnk").exists(), "{}", said(&again));
        }
    }
}

/// Secrets that can't be read hold the uninstall up, since a copy may be
/// on a box, and say the way out: the file mended, or deleted.
#[test]
fn a_damaged_secrets_file_says_the_way_out() {
    let (installed, store, _) = copied("uninstall-torn-secrets");
    std::fs::write(&store, "schema = 1\n[entry.k1m2").unwrap();
    let output = installed.run(&["uninstall", "--yes"]);
    let told = said(&output);
    assert!(!output.status.success(), "{told}");
    there(&store, &output);
    assert!(
        told.contains("or delete it, which forgets any copy on a box"),
        "{told}"
    );
    std::fs::remove_file(&store).unwrap();
    let again = installed.run(&["uninstall", "--yes"]);
    assert!(again.status.success(), "{}", said(&again));
}

/// One of Link's that can't delete a part stays until it can, with that
/// part, those it needs, `rest` and every program, though nothing of the
/// part is in Link's folders (what the secrets' keeper holds). The rest
/// goes.
#[test]
fn a_module_that_cannot_delete_stays_until_it_can() {
    let installed = Installed::new("uninstall-undeleted");
    let cloud = installed.file(".lnk/safe/clouds/key", "a cloud's key");
    let settings = installed.file(".lnk/safe/link/x", "x");
    let gone = installed.file("Link/Drive/photo.png", "x");
    let answers = installed.home.join("answers");
    installed.module("cloud", &keeps("clouds", &[cloud.parent().unwrap()]));
    installed.module("storage", &keeps("drive", &[gone.parent().unwrap()]));
    let kept = serde_json::json!({"parts": [{"name": "secrets", "about": "secrets",
        "needs": ["clouds"], "credentials": [{"what": "a-secret", "kept": "the keeper", "may": "x"}]}]});
    installed.module(
        "secret",
        &format!(
            "'uninstall --parts --json'*) echo '{kept}' ;;\n\
             'uninstall --delete secrets') [ -e '{}' ] || {{ echo 'the keeper did not answer' >&2; exit 1; }} ;;",
            answers.display()
        ),
    );
    let output = installed.run(&["uninstall", "--yes"]);
    let told = said(&output);
    assert!(!output.status.success(), "{told}");
    for path in [&cloud, &settings] {
        there(path, &output);
    }
    for program in ["lnk", "lnk-cloud", "lnk-storage", "lnk-secret"] {
        there(&installed.bin(program), &output);
    }
    assert!(!gone.exists(), "{told}");
    for said in ["the keeper did not answer", "lnk uninstall --yes"] {
        assert!(told.contains(said), "{told}");
    }
    std::fs::write(&answers, "").unwrap();
    let again = installed.run(&["uninstall", "--yes"]);
    assert!(again.status.success(), "{}", said(&again));
    assert!(!installed.home.join(".lnk").exists(), "{}", said(&again));
    assert!(!installed.bin("lnk").exists(), "{}", said(&again));
}

/// A module from outside Link never holds the uninstall up: it's said to
/// have failed, and goes.
#[test]
fn a_module_from_outside_link_that_cannot_stop_goes_all_the_same() {
    let installed = Installed::new("uninstall-outside");
    installed.module("otter", &format!("{}\n*) exit 1 ;;", keeps("otters", &[])));
    let output = installed.run(&["uninstall", "--yes"]);
    let told = said(&output);
    assert!(output.status.success(), "{told}");
    assert!(told.contains("the uninstall went on"), "{told}");
    assert!(!installed.bin("lnk-otter").exists() && !installed.bin("lnk").exists());
}

/// A program put in `lnk`'s folder by hand is never taken for the one a
/// maker signed: adding the module puts the release's in its place.
#[test]
fn adding_a_module_installs_what_its_key_signed() {
    if !link_test_kit::gate::installed("ssh-keygen") {
        return;
    }
    let installed = Installed::new("add-over-a-stray");
    let released = installed.repository("foo", "0.0.1", "");
    installed.module("foo", "--version) echo 'lnk-foo 0.0.5' ;;");
    let url = "https://github.com/example/foo";
    // What it replaces is said before its key is trusted.
    let asked = installed.answered(&["n"], &["module", "add", "--url", url]);
    let told = said(&asked);
    let replaced = told.find("replaces the lnk-foo that's here").expect(&told);
    assert!(
        replaced < told.find("Trust this key").expect(&told),
        "{told}"
    );
    let program = std::fs::read_to_string(installed.bin("lnk-foo")).unwrap();
    assert!(program.contains("0.0.5"), "{told}");
    let output = installed.run(&["module", "add", "--url", url, "--yes"]);
    assert!(output.status.success(), "{}", said(&output));
    let program = std::fs::read_to_string(installed.bin("lnk-foo")).unwrap();
    assert_eq!(program, released, "{}", said(&output));
    assert_eq!(installed.trusted(), ["foo"]);
    // Added again, as a box does on every move, it's as new already.
    let again = installed.run(&["module", "add", "--url", url, "--yes"]);
    assert!(
        said(&again).contains("as new as its latest"),
        "{}",
        said(&again)
    );
}

/// What another `lnk` changes of the trusted modules while one is being
/// added stays changed: a key removed isn't put back, and one added isn't
/// lost.
#[test]
fn adding_a_module_leaves_what_another_changed_meanwhile() {
    if !link_test_kit::gate::installed("ssh-keygen") {
        return;
    }
    let foo = "https://github.com/example/foo";
    let bar = "https://github.com/example/bar";
    for (before, meanwhile, trusted) in [
        (true, &["module", "remove", "foo"][..], &["bar"][..]),
        (
            false,
            &["module", "add", "--url", foo, "--yes"],
            &["bar", "foo"],
        ),
    ] {
        let installed = Installed::new("add-meanwhile");
        let (asked, go) = (installed.home.join("asked"), installed.home.join("go"));
        installed.repository("foo", "0.0.1", "");
        installed.repository(
            "bar",
            "0.0.1",
            &format!(
                "touch '{}'; i=0; while [ ! -e '{}' ] && [ $i -lt 400 ]; do i=$((i+1)); sleep 0.05; done",
                asked.display(),
                go.display()
            ),
        );
        if before {
            let added = installed.run(&["module", "add", "--url", foo, "--yes"]);
            assert!(added.status.success(), "{}", said(&added));
        }
        let adding = installed.start(&["module", "add", "--url", bar, "--yes"]);
        wait::appears("bar is asked what it is", &asked, Duration::from_secs(30));
        let mut other = installed.start(meanwhile);
        // It waits its turn, or ends, its changes made.
        let mut lines =
            std::io::BufRead::lines(std::io::BufReader::new(other.stderr.take().unwrap()))
                .map(|line| line.unwrap());
        let waiting = lines.find(|line| line.contains("Waiting for another lnk"));
        std::fs::write(&go, "").unwrap();
        let adding = adding.wait_with_output().unwrap();
        assert!(adding.status.success(), "{}", said(&adding));
        let rest: Vec<_> = lines.collect();
        let other = other.wait_with_output().unwrap();
        assert!(other.status.success(), "{waiting:?} {rest:?}");
        assert_eq!(installed.trusted(), trusted, "{waiting:?}");
    }
}

/// What a person declined is never written over because it couldn't be
/// read, nor offered as though they never had.
#[test]
fn an_unreadable_offers_file_is_left_as_it_is() {
    let installed = Installed::new("offers-unreadable");
    installed.module("cloud", "*) echo ran ;;");
    let schema = "schema = 999\ndeclined = [\"storage\"]\n";
    for text in ["declined = [\"stor", schema] {
        let offers = installed.file(".lnk/safe/link/modules/offers.toml", text);
        let output = installed.run(&["cloud", "list"]);
        assert!(said(&output).contains("ran"), "{}", said(&output));
        assert_eq!(std::fs::read_to_string(&offers).unwrap(), text);
        assert!(
            said(&output).contains("offers.toml"),
            "nothing named it: {}",
            said(&output)
        );
        assert!(
            !said(&output).contains("lnk module add"),
            "offered again: {}",
            said(&output)
        );
    }
}
