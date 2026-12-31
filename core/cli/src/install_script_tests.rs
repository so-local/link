//! `install.sh` against a release on this machine: stand-ins for `curl`,
//! `ssh-keygen` and `uname` answer as theirs do, so each refusal and hint
//! is the script's own.

use std::path::{Path, PathBuf};
use std::process::Output;

use link_test_kit::TempDir;

/// The version the stand-in release says it is.
const VERSION: &str = "0.0.1";

/// A home, a release of `lnk` [`VERSION`] for Linux x86_64, and stand-ins
/// on the PATH: `curl` copies from the release (exit 22 for a file it
/// lacks, 6 for the one `CURL_UNREACHABLE` names, and a SIGINT to the
/// script for the one `CURL_INTERRUPT` names), logging each file asked.
struct Installing {
    home: TempDir,
    release: PathBuf,
    bin: PathBuf,
}

impl Installing {
    fn new(name: &str) -> Installing {
        let home = TempDir::new(name);
        let release = home.join("release");
        let bin = home.join("stand-ins");
        std::fs::create_dir_all(&release).unwrap();
        std::fs::create_dir_all(&bin).unwrap();
        link_test_kit::write_program(
            &bin.join("curl"),
            r#"#!/bin/sh
for a; do case "$a" in http*) url=$a ;; esac; done
prev=''
for a; do [ "$prev" = -o ] && out=$a; prev=$a; done
name=${url##*/}
echo "$name" >> "$CURL_LOG"
if [ "$name" = "${CURL_UNREACHABLE:-}" ]; then echo "curl: (6) Could not resolve host: releases" >&2; exit 6; fi
if [ "$name" = "${CURL_INTERRUPT:-}" ]; then kill -INT "$PPID"; fi
[ -f "$RELEASE/$name" ] || { echo "curl: (22) The requested URL returned error: 404" >&2; exit 22; }
cp "$RELEASE/$name" "$out"
"#,
        )
        .unwrap();
        link_test_kit::write_program(&bin.join("ssh-keygen"), "#!/bin/sh\nexit 0\n").unwrap();
        link_test_kit::write_program(
            &bin.join("uname"),
            "#!/bin/sh\ncase \"$1\" in -s) echo \"${UNAME_S:-Linux}\" ;; -m) echo x86_64 ;; esac\n",
        )
        .unwrap();
        let installing = Installing { home, release, bin };
        installing.releases(&format!("#!/bin/sh\necho 'lnk {VERSION}'\n"));
        installing
    }

    /// Makes the release's `lnk` the program `text`.
    fn releases(&self, text: &str) {
        let (home, release) = (&self.home, &self.release);
        let program = home.join("program");
        std::fs::create_dir_all(&program).unwrap();
        link_test_kit::write_program(&program.join("lnk"), text).unwrap();
        // Linux's, and a Mac's for the line a Mac's bash is given.
        let assets = [
            "lnk-core-x86_64-unknown-linux-musl.tar.gz",
            "lnk-core-x86_64-apple-darwin.tar.gz",
        ];
        // Packed as `lnk bundle` packs it, which `install.sh` unpacks with
        // the machine's tar.
        for asset in assets {
            use link_core::release::archive;
            archive::pack(
                &program.join("lnk"),
                archive::Packing::of(archive::CORE),
                &release.join(asset),
            )
            .unwrap();
        }
        std::fs::write(release.join("VERSION"), format!("{VERSION}\n")).unwrap();
        let sums: String = ["VERSION", assets[0], assets[1]]
            .iter()
            .map(|file| {
                let bytes = std::fs::read(release.join(file)).unwrap();
                format!("{}  {file}\n", link_digest::sha256(&bytes))
            })
            .collect();
        // One of Link's modules, which the script never downloads.
        let module = format!(
            "{}  lnk-example-x86_64-unknown-linux-musl.tar.zst\n",
            link_digest::sha256(b"")
        );
        std::fs::write(release.join("SHA256SUMS"), sums + &module).unwrap();
        std::fs::write(release.join("SHA256SUMS.sig"), "signed\n").unwrap();
    }

    /// The default folder `lnk` goes in.
    fn dir(&self) -> PathBuf {
        self.home.join(".lnk/exec/bin")
    }

    /// The files `curl` was asked for, in order.
    fn asked(&self) -> String {
        std::fs::read_to_string(self.home.join("curl.log")).unwrap_or_default()
    }

    /// `install.sh` run with `envs`, its stand-ins first on the PATH.
    fn run(&self, envs: &[(&str, &str)]) -> Output {
        self.run_under(None, envs)
    }

    /// [`Installing::run`], from a shell whose umask is `umask`, where
    /// one is given.
    fn run_under(&self, umask: Option<&str>, envs: &[(&str, &str)]) -> Output {
        let path =
            std::env::join_paths([self.bin.as_path(), Path::new("/usr/bin"), Path::new("/bin")])
                .unwrap();
        let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("install.sh");
        let mut command = link_test_kit::env::command("sh", &self.home);
        if let Some(umask) = umask {
            command.args(["-c", &format!("umask {umask} && exec sh \"$@\""), "sh"]);
        }
        command
            .arg(script)
            .env("PATH", path)
            .env("SHELL", "/bin/zsh")
            .env("LNK_RELEASES_URL", "https://releases.invalid")
            .env("LNK_VERSION", VERSION)
            .env("RELEASE", &self.release)
            .env("CURL_LOG", self.home.join("curl.log"))
            .env_remove("LNK_INSTALL_DIR");
        command.envs(envs.iter().copied());
        command.output().unwrap()
    }
}

fn said(output: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

#[test]
fn a_private_github_release_installs_with_the_existing_login() {
    let installing = Installing::new("install-private-github");
    link_test_kit::write_program(
        &installing.bin.join("gh"),
        r#"#!/bin/sh
[ "$1" = release ] && [ "$2" = download ] && [ "$3" = v0.0.1 ] || exit 2
shift 3
while [ "$#" -gt 0 ]; do
    case "$1" in
        --repo) repository=$2; shift 2 ;;
        --pattern) asset=$2; shift 2 ;;
        --output) output=$2; shift 2 ;;
        *) exit 2 ;;
    esac
done
[ "$repository" = example/builds ] || exit 2
printf '%s\n' "$asset" >> "$RELEASE/gh.log"
cp "$RELEASE/$asset" "$output"
"#,
    )
    .unwrap();
    let output = installing.run(&[("LNK_RELEASES_URL", "github://example/builds")]);
    assert!(output.status.success(), "{}", said(&output));
    assert!(installing.dir().join("lnk").is_file());
    let asked = std::fs::read_to_string(installing.release.join("gh.log")).unwrap();
    for asset in [
        "SHA256SUMS",
        "SHA256SUMS.sig",
        "VERSION",
        "lnk-core-x86_64-unknown-linux-musl.tar.gz",
    ] {
        assert!(asked.lines().any(|line| line == asset), "{asked}");
    }
    assert!(
        installing.asked().is_empty(),
        "authenticated downloads never fall back to curl"
    );
}

/// It installs `lnk` beside where it ran it, leaves nothing of its own
/// there, and gives each shell its own PATH line.
#[test]
fn it_installs_and_gives_each_shell_its_own_path_line() {
    let installing = Installing::new("install-script-shells");
    let fish = installing.run(&[("SHELL", "/usr/bin/fish")]);
    assert!(fish.status.success(), "{}", said(&fish));
    let dir = installing.dir();
    assert!(dir.join("lnk").is_file());
    let left: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    assert_eq!(left, ["lnk"], "only lnk is left in its folder");
    assert!(said(&fish).contains("fish_add_path"), "{}", said(&fish));
    assert!(
        said(&fish).contains("  Next\n    lnk up   "),
        "{}",
        said(&fish)
    );
    let mac_bash = installing.run(&[("SHELL", "/bin/bash"), ("UNAME_S", "Darwin")]);
    assert!(
        said(&mac_bash).contains("~/.bash_profile"),
        "{}",
        said(&mac_bash)
    );
    let linux_bash = installing.run(&[("SHELL", "/bin/bash")]);
    assert!(
        said(&linux_bash).contains("~/.bashrc"),
        "{}",
        said(&linux_bash)
    );
    let other = installing.run(&[("SHELL", "/bin/dash")]);
    assert!(said(&other).contains("~/.profile"), "{}", said(&other));
}

/// Under a umask that lets a group write, as Debian's 0002 does, the
/// folders it makes are written by their owner alone, so `lnk` trusts
/// what it later keeps in them.
#[test]
fn its_folders_are_written_by_their_owner_alone_whatever_the_umask() {
    use std::os::unix::fs::PermissionsExt;
    let installing = Installing::new("install-script-umask");
    let output = installing.run_under(Some("0002"), &[]);
    assert!(output.status.success(), "{}", said(&output));
    for folder in [".lnk", ".lnk/exec", ".lnk/exec/bin"] {
        let mode = std::fs::metadata(installing.home.join(folder))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o022, 0, "{folder} is {mode:o}");
    }
}

/// Installed over an older install, it says its modules are another
/// release's, and that `lnk upgrade` brings them up.
#[test]
fn over_an_older_install_it_names_the_upgrade() {
    let installing = Installing::new("install-script-older");
    let dir = installing.dir();
    std::fs::create_dir_all(&dir).unwrap();
    link_test_kit::write_program(
        &dir.join("lnk-example"),
        "#!/bin/sh\necho 'lnk-example 0.0.0'\n",
    )
    .unwrap();
    let output = installing.run(&[]);
    assert!(output.status.success(), "{}", said(&output));
    let text = said(&output);
    assert!(text.contains("another release's: lnk-example"), "{text}");
    assert!(
        text.contains(&format!("  Next\n    lnk upgrade {VERSION}   ")),
        "{text}"
    );
}

/// A module Link renamed or removed since is in no list of the release's,
/// yet it's an earlier release's, which the upgrade named takes away.
#[test]
fn a_module_link_retired_is_another_releases() {
    let installing = Installing::new("install-script-retired");
    let dir = installing.dir();
    std::fs::create_dir_all(&dir).unwrap();
    for module in ["older", "gone", "otter"] {
        link_test_kit::write_program(
            &dir.join(format!("lnk-{module}")),
            format!("#!/bin/sh\necho 'lnk-{module} 0.0.0'\n"),
        )
        .unwrap();
    }
    let history: link_cli::history::Wire = serde_json::from_value(serde_json::json!({
        "protocol": 1,
        "renamed": [{"module": "older", "now": "example", "since": "0.0.1"}],
        "removed": [{"module": "gone", "why": "otter's work, now", "since": "0.0.1"}],
    }))
    .unwrap();
    installing.releases(&format!(
        "#!/bin/sh\n[ \"$1\" = --link-history ] && {{ echo '{}'; exit; }}\necho 'lnk {VERSION}'\n",
        serde_json::to_string(&history)
            .unwrap()
            .replace('\'', "'\\''")
    ));
    let output = installing.run(&[]);
    let text = said(&output);
    assert!(output.status.success(), "{text}");
    assert!(
        text.contains("another release's: lnk-gone lnk-older."),
        "{text}"
    );
}

/// A module from outside Link has releases of its own, which `lnk upgrade
/// <version>` never installs, so the script says nothing of its version.
#[test]
fn a_module_from_outside_link_is_not_called_another_releases() {
    let installing = Installing::new("install-script-outside");
    let dir = installing.dir();
    std::fs::create_dir_all(&dir).unwrap();
    link_test_kit::write_program(
        &dir.join("lnk-otter"),
        "#!/bin/sh\necho 'lnk-otter 0.0.1'\n",
    )
    .unwrap();
    let output = installing.run(&[]);
    assert!(output.status.success(), "{}", said(&output));
    let text = said(&output);
    assert!(!text.contains("lnk-otter"), "{text}");
    assert!(text.contains("  Next\n    lnk up   "), "{text}");
}

/// A download sent on from the releases' address follows HTTPS alone, so
/// nothing arrives over a connection anyone on the way could change.
#[test]
fn a_download_is_never_sent_on_to_plain_http() {
    if !link_test_kit::gate::installed("curl") {
        return;
    }
    let installing = Installing::new("install-script-redirect");
    std::fs::remove_file(installing.bin.join("curl")).unwrap();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let to = url.clone();
    let release = installing.release.clone();
    // Sends each request on to `/there`, which holds the release.
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            use std::io::{BufRead, Write};
            let mut lines = std::io::BufReader::new(stream.try_clone().unwrap()).lines();
            let asked = lines.next().unwrap().unwrap();
            assert!(lines.any(|line| line.unwrap().is_empty()));
            let path = asked.split_whitespace().nth(1).unwrap();
            let (status, body) = match path.strip_prefix("/there/") {
                Some(name) => (
                    "200 OK".to_string(),
                    std::fs::read(release.join(name)).unwrap(),
                ),
                None => {
                    let name = path.rsplit('/').next().unwrap();
                    (
                        format!("302 Found\r\nLocation: {to}/there/{name}"),
                        Vec::new(),
                    )
                }
            };
            let head = format!(
                "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            stream
                .write_all(&[head.into_bytes(), body].concat())
                .unwrap();
        }
    });
    let output = installing.run(&[("LNK_RELEASES_URL", &url), ("NO_PROXY", "127.0.0.1")]);
    assert_eq!(output.status.code(), Some(1), "{}", said(&output));
    assert!(
        said(&output).contains("Couldn't download SHA256SUMS"),
        "{}",
        said(&output)
    );
    assert!(!installing.dir().join("lnk").exists());
}

/// A folder it can't write is refused before anything is downloaded.
#[test]
fn a_folder_it_cant_write_is_refused_before_downloading() {
    let installing = Installing::new("install-script-unwritable");
    let file = installing.home.join("a-file");
    std::fs::write(&file, "").unwrap();
    let inside = file.join("bin");
    let output = installing.run(&[("LNK_INSTALL_DIR", inside.to_str().unwrap())]);
    assert!(!output.status.success());
    assert!(
        said(&output).contains("can't write to"),
        "{}",
        said(&output)
    );
    assert_eq!(installing.asked(), "", "nothing was downloaded");
}

/// A download that fails says which, and whether the release lacks it
/// or the network didn't answer: a signature the release lacks is "not
/// signed", one the network lost isn't.
#[test]
fn a_failed_download_says_which_and_why() {
    let installing = Installing::new("install-script-downloads");
    let unreachable = installing.run(&[("CURL_UNREACHABLE", "SHA256SUMS.sig")]);
    assert!(!unreachable.status.success());
    let text = said(&unreachable);
    assert!(text.contains("Couldn't download SHA256SUMS.sig"), "{text}");
    assert!(!text.contains("not signed"), "{text}");
    std::fs::remove_file(installing.release.join("SHA256SUMS.sig")).unwrap();
    let unsigned = installing.run(&[]);
    assert!(
        said(&unsigned).contains("not signed"),
        "{}",
        said(&unsigned)
    );
    std::fs::remove_file(installing.release.join("SHA256SUMS")).unwrap();
    let missing = installing.run(&[]);
    assert!(
        said(&missing).contains("has no SHA256SUMS"),
        "{}",
        said(&missing)
    );
}

/// Interrupted, it stops, removing what it downloaded and installing
/// nothing.
#[test]
fn interrupting_it_stops_it() {
    let installing = Installing::new("install-script-interrupt");
    let output = installing.run(&[("CURL_INTERRUPT", "VERSION")]);
    assert_eq!(output.status.code(), Some(130), "{}", said(&output));
    assert!(
        !installing.asked().contains("lnk-core"),
        "{}",
        installing.asked()
    );
    let dir = installing.dir();
    let left: Vec<_> = std::fs::read_dir(&dir).unwrap().collect();
    assert!(left.is_empty(), "{left:?}");
}

/// Installed where a removed install's programs still run, as after
/// `rm -rf ~/.lnk`, it stops them. One whose file is there, as another
/// install's or a container's is, lives on, whatever its command line says.
#[cfg(target_os = "linux")]
#[test]
fn it_stops_what_a_removed_install_left_running() {
    use link_test_kit::{ChildGroup, wait};
    use std::os::unix::process::CommandExt;
    let installing = Installing::new("install-script-left");
    let dir = installing.dir();
    std::fs::create_dir_all(&dir).unwrap();
    let program = dir.join("lnk-left");
    std::fs::copy("/usr/bin/sleep", &program).unwrap();
    let mut command = link_test_kit::env::command(&program, &installing.home);
    let left = ChildGroup::spawn(command.arg("300")).unwrap();
    std::fs::remove_dir_all(installing.home.join(".lnk")).unwrap();
    // Each only names the removed folder: neither runs a file deleted from it.
    let mut named = link_test_kit::env::command("/usr/bin/sleep", &installing.home);
    let named = ChildGroup::spawn(named.arg0(dir.join("lnk-named")).arg("300")).unwrap();
    let mut wall = link_test_kit::env::command("/usr/bin/sleep", &installing.home);
    wall.arg0("bwrap").arg("300");
    let wall = ChildGroup::spawn(&mut wall).unwrap();

    let output = installing.run(&[]);
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
    assert!(said(&output).contains("Stopped"), "{}", said(&output));
    wait::eventually(
        "the left program stops",
        std::time::Duration::from_secs(20),
        || left.try_status().unwrap().is_some(),
    );
    for lives in [&named, &wall] {
        assert!(lives.try_status().unwrap().is_none(), "{}", said(&output));
    }
}

/// A removed install's services are each stopped, removed and named; one
/// that won't stop keeps its file, and one of another install is left.
#[cfg(target_os = "linux")]
#[test]
fn it_names_each_service_of_a_removed_install_it_stops() {
    let installing = Installing::new("install-script-services");
    link_test_kit::write_program(
        &installing.bin.join("systemctl"),
        "#!/bin/sh\ncase \"$*\" in *stuck*) echo 'no bus' >&2; exit 1 ;; esac\n",
    )
    .unwrap();
    let units = installing.home.join(".config/systemd/user");
    std::fs::create_dir_all(&units).unwrap();
    let dir = installing.dir().display().to_string();
    for (unit, from) in [
        ("lnk-agent-a.service", dir.as_str()),
        ("lnk-stuck.service", dir.as_str()),
        ("lnk-other.service", "/opt/other/bin"),
    ] {
        let text = format!("[Service]\nExecStart=\"{from}/lnk\" agent start\n");
        std::fs::write(units.join(unit), text).unwrap();
    }
    let output = installing.run(&[]);
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
    assert!(
        said(&output).contains("Stopped lnk-agent-a.service"),
        "{}",
        said(&output)
    );
    assert!(!units.join("lnk-agent-a.service").exists());
    // Its systemd answers, so it may start the stuck one again.
    assert!(
        said(&output).contains("Couldn't stop lnk-stuck.service"),
        "{}",
        said(&output)
    );
    assert!(units.join("lnk-stuck.service").exists());
    assert!(units.join("lnk-other.service").exists());
}

/// An install that's there keeps what it runs: installing over it is an
/// upgrade, which `lnk upgrade` restarts.
#[cfg(target_os = "linux")]
#[test]
fn over_an_install_what_runs_is_left_alone() {
    use link_test_kit::ChildGroup;
    let installing = Installing::new("install-script-over");
    assert_eq!(installing.run(&[]).status.code(), Some(0));
    let program = installing.dir().join("lnk-kept");
    std::fs::copy("/usr/bin/sleep", &program).unwrap();
    let mut command = link_test_kit::env::command(&program, &installing.home);
    let kept = ChildGroup::spawn(command.arg("300")).unwrap();
    std::fs::remove_file(&program).unwrap();
    assert_eq!(installing.run(&[]).status.code(), Some(0));
    assert!(kept.try_status().unwrap().is_none());
}
