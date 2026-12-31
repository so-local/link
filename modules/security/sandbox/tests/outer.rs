//! The programs of a wrapped command that run outside its walls (its
//! proxy, its placeholders, its relay to this machine's ports), run with
//! the `HOME` of the program they wrap, which that program writes: what
//! it puts there never turns them on the owner's own files.

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Output;
use std::time::Duration;

use link_files::nofollow::Dir;
use link_test_kit::{TempDir, deadline::Deadline};

/// More files than the records Link keeps, so writing one would remove
/// some of them.
const NOTES: usize = 25;

/// An owner's folder, and a home whose records folder is a link to it.
struct Planted {
    root: TempDir,
    home: PathBuf,
    notes: PathBuf,
}

impl Planted {
    fn new() -> Self {
        let root = TempDir::short("outer");
        let (home, notes) = (root.join("home"), root.join("notes"));
        std::fs::create_dir(&notes).unwrap();
        Dir::open_unlinked(&notes).unwrap().set_mode(0o755).unwrap();
        for n in 0..NOTES {
            std::fs::write(notes.join(format!("note-{n:02}.json")), "{}").unwrap();
        }
        let logs = link_files::layout::Hidden::Logs.in_home(&home);
        std::fs::create_dir_all(logs.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(&notes, &logs).unwrap();
        Self { root, home, notes }
    }

    /// A private folder of this test's.
    fn folder(&self, name: &str) -> PathBuf {
        let folder = self.root.join(name);
        link_files::create_private_dir(&folder).unwrap();
        folder
    }

    /// Runs `lnk-sandbox` with `args`, a folder named for its process in
    /// the owner's `inner/` first, as an agent that guessed it would.
    fn run(&self, args: &[&str]) -> Output {
        let mut command = link_test_kit::env::command("/bin/sh", &self.home);
        command
            .args([
                "-c",
                r#"mkdir -p "$0/inner/$$/kept" && exec "$@""#,
                self.notes.to_str().unwrap(),
                env!("CARGO_BIN_EXE_lnk-sandbox"),
            ])
            .args(args);
        Deadline::new("an outer program", Duration::from_secs(30)).output(&mut command)
    }

    /// The owner's folder as it was, after `runs` of [`Planted::run`].
    #[track_caller]
    fn unchanged(&self, runs: usize, after: &str) {
        let count = |dir: &Path| std::fs::read_dir(dir).unwrap().count();
        let mode = std::fs::metadata(&self.notes).unwrap().permissions().mode() & 0o777;
        assert_eq!(
            (count(&self.notes), count(&self.notes.join("inner")), mode),
            (NOTES + 1, runs, 0o755),
            "the owner's files, folders and mode after {after}"
        );
    }
}

/// A proxy in front of `true`, its sockets in `dir`.
fn proxy<'a>(dir: &'a str, kept: &'a str) -> [&'a str; 13] {
    [
        "proxy",
        "--name",
        "outer",
        "--wire",
        kept,
        "--traffic",
        kept,
        "--upstream",
        "direct",
        "--dir",
        dir,
        "--",
        "/bin/true",
    ]
}

/// A program that writes its proxy's folder can't stop the next start by
/// leaving a folder at a socket's name: it goes, and what a link in it
/// names stays.
#[test]
fn a_folder_left_at_a_sockets_name_never_stops_a_start() {
    let planted = Planted::new();
    let (net, kept) = (planted.folder("net"), planted.folder("kept"));
    for socket in ["out.sock", "local.sock"] {
        std::fs::create_dir_all(net.join(socket).join("deep")).unwrap();
        std::fs::write(net.join(socket).join("deep/file"), "left").unwrap();
        std::os::unix::fs::symlink(&planted.notes, net.join(socket).join("notes")).unwrap();
    }
    let output = planted.run(&proxy(net.to_str().unwrap(), kept.to_str().unwrap()));
    let said = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{said}");
    planted.unchanged(1, "a folder at a socket's name");
}

/// Each one, whether it ends well or fails, leaves the owner's folder as
/// it was, and one that fails still says why.
#[test]
fn an_agents_home_never_turns_them_on_the_owners_files() {
    let planted = Planted::new();
    let (net, taken, relay, kept) = (
        planted.folder("net"),
        planted.folder("taken"),
        planted.folder("relay"),
        planted.folder("kept"),
    );
    // A port it's to serve is another's, so the proxy can't listen.
    let held = link_test_kit::net::Held::loopback();
    let port = held.port().to_string();
    let [net, taken, relay, kept] =
        [&net, &taken, &relay, &kept].map(|folder| folder.to_str().unwrap());
    let serving = [
        &proxy(taken, kept)[..11],
        &["--serve", &port, "--", "/bin/true"],
    ]
    .concat();
    let cases: [(&[&str], Option<&str>); 7] = [
        (&proxy(net, kept), None),
        (&serving, Some("listening on 127.0.0.1")),
        (
            &["placeholders", "--dir", kept, "--", "/bin/true", "--"],
            None,
        ),
        (
            &["placeholders", "--dir", kept, "--", "/nowhere/bwrap", "--"],
            Some("/nowhere/bwrap"),
        ),
        (
            &["loopback", "--dir", relay, "--", "/nowhere/bwrap"],
            Some("/nowhere/bwrap"),
        ),
        (
            &["dns-socket", "--pid", "1", "--fd", "9999"],
            Some("network"),
        ),
        (
            &["worker", "--plan", "/nowhere/plan", "--", "/bin/true"],
            Some("box"),
        ),
    ];
    for (runs, (args, fails)) in cases.into_iter().enumerate() {
        let output = planted.run(args);
        let said = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.success(), fails.is_none(), "{args:?}: {said}");
        if let Some(why) = fails {
            assert!(said.contains(why), "{args:?} says why it failed: {said}");
        }
        planted.unchanged(runs + 1, args[0]);
    }
}
