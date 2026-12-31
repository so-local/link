//! Link Code's own units: its files, places, and answers.

use super::places::chars_of;
use super::*;
use crate::lsp::capped;

/// A deadline no test reaches.
fn soon() -> Instant {
    Instant::now() + std::time::Duration::from_secs(60)
}

/// Each declared call says the languages served and names what it
/// works on in its title.
#[test]
fn the_declared_tools_say_what_they_serve() {
    let files = link_test_kit::TempDir::new("code-declared");
    let tools = offered(&code(files.path())).unwrap();
    let names: Vec<&str> = tools
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["definition", "diagnostics", "references"]);
    assert!(!tools.to_string().contains("{languages}"), "{tools}");
    assert_eq!(
        tools[0]["_meta"]["link.local/summary"],
        json!(["file_path", "line", "symbol"])
    );
}

/// A server gets the variables `--var` names, set inside its sandbox,
/// which clears the environment, so it sees what `run` fetched;
/// with none, its line is as before.
#[test]
fn a_servers_variables_are_set_inside_its_sandbox() {
    let mut config = Config {
        files: PathBuf::from("/files"),
        yours: Vec::new(),
        path: "/usr/bin".into(),
        sandbox: vec!["lnk".into(), "sandbox".into(), "run".into()],
        servers: BTreeMap::new(),
        unavailable: BTreeMap::new(),
        timeout: Duration::from_secs(1),
        env: Vec::new(),
    };
    let program = Path::new("/usr/bin/rust-analyzer");
    assert_eq!(
        server_argv(&config, program, &[]),
        ["lnk", "sandbox", "run", "--", "/usr/bin/rust-analyzer"]
    );
    config.env = vec![("CARGO_HOME".into(), "/caches/cargo".into())];
    assert_eq!(
        server_argv(&config, program, &["--stdio".into()]),
        [
            "lnk",
            "sandbox",
            "run",
            "--",
            env_program(),
            "CARGO_HOME=/caches/cargo",
            "/usr/bin/rust-analyzer",
            "--stdio"
        ]
    );
}

#[test]
fn columns_count_characters_and_servers_utf16_units() {
    let text = "fn main() {\n    let é = \"😀x\";\n}\n";
    assert_eq!(
        position_of(text, 1, 4).unwrap(),
        json!({"line": 0, "character": 3})
    );
    // `x` is the 15th character of line 2, after a two-unit emoji.
    assert_eq!(
        position_of(text, 2, 15).unwrap(),
        json!({"line": 1, "character": 15})
    );
    assert_eq!(chars_of("    let é = \"😀x\";", 15), 14);
    assert!(position_of(text, 4, 1).is_err());
    assert!(position_of(text, 0, 1).is_err());
    // Just past a line's end names it; further is refused, never
    // clamped.
    assert!(position_of(text, 1, 12).is_ok());
    let past = format!("{:#}", position_of(text, 1, 13).unwrap_err());
    assert!(past.contains("line 1 has 11 characters, not 13"), "{past}");
}

fn code(files: &Path) -> Code {
    granted(files, &[])
}

/// [`code`], the owner's folders `yours` granted.
fn granted(files: &Path, yours: &[PathBuf]) -> Code {
    let server = |command: &str, files: &[&str], roots: &[&str]| CodeServer {
        command: Some(vec![command.into()]),
        files: Some(files.iter().map(|f| f.to_string()).collect()),
        roots: Some(roots.iter().map(|f| f.to_string()).collect()),
        settings: Default::default(),
    };
    Code::new(Config {
        env: Vec::new(),
        files: files.to_path_buf(),
        yours: yours.to_vec(),
        path: "/usr/bin:/bin".into(),
        sandbox: Vec::new(),
        servers: BTreeMap::from([
            (
                "rust".into(),
                server("rust-analyzer", &["rs"], &["Cargo.toml"]),
            ),
            ("go".into(), server("gopls", &["go"], &["go.mod"])),
        ]),
        unavailable: BTreeMap::from([("go".into(), "this machine doesn't have it".into())]),
        timeout: Duration::from_secs(5),
    })
    .unwrap()
}

#[test]
fn a_file_is_asked_about_only_in_the_files_folder_with_a_server() {
    let dir = link_test_kit::TempDir::new("code-asked");
    let files = dir.join("files");
    std::fs::create_dir_all(files.join("work/app/src")).unwrap();
    std::fs::write(files.join("work/app/Cargo.toml"), "").unwrap();
    std::fs::write(files.join("work/app/src/main.rs"), "fn main() {}\n").unwrap();
    std::fs::write(files.join("main.go"), "package main\n").unwrap();
    std::fs::write(files.join("notes.txt"), "").unwrap();
    std::fs::write(dir.join("outside.rs"), "").unwrap();
    std::os::unix::fs::symlink(dir.join("outside.rs"), files.join("link.rs")).unwrap();
    let code = code(&files);
    let main = asked(&code, "work/app/src/main.rs").unwrap();
    assert_eq!(main.language, "rust");
    assert_eq!(
        root_of(&code, &main.path, &main.server),
        code.files.join("work/app")
    );
    let refused = |name: &str| format!("{:#}", asked(&code, name).err().unwrap());
    // One outside is refused as one that isn't there, in the same words:
    // which files are there isn't the agent's to know.
    std::os::unix::fs::symlink(dir.join("not-there.rs"), files.join("dangling.rs")).unwrap();
    for name in [
        "../outside.rs",
        "../not-there.rs",
        "link.rs",
        "dangling.rs",
        "nowhere.rs",
    ] {
        assert_eq!(
            refused(name),
            format!(
                "no file {name} in your files folder or a folder of your owner's you're granted"
            )
        );
    }
    assert!(refused("notes.txt").contains("no language server serves .txt"));
    let go = refused("main.go");
    assert!(
        go.contains("would run gopls") && go.contains("doesn't have it"),
        "{go}"
    );
    // A file with no root above it: the files folder.
    std::fs::write(files.join("loose.rs"), "").unwrap();
    let loose = asked(&code, "loose.rs").unwrap();
    assert_eq!(root_of(&code, &loose.path, &loose.server), code.files);
}

/// A folder of the owner's the agent is granted is asked about as the
/// files folder is, by its path, whole or from `~/`: its project's root
/// found within it, its files read through no link, and a file beside it
/// refused.
#[test]
fn a_granted_folder_is_asked_about_as_the_files_folder_is() {
    let dir = link_test_kit::TempDir::new("code-granted");
    let files = dir.join("files");
    let documents = dir.join("Documents");
    std::fs::create_dir_all(&files).unwrap();
    std::fs::create_dir_all(documents.join("test-symbols/src")).unwrap();
    std::fs::write(documents.join("test-symbols/Cargo.toml"), "").unwrap();
    std::fs::write(
        documents.join("test-symbols/src/lib.rs"),
        "pub fn test_helper() -> u32 { 1 }\n",
    )
    .unwrap();
    std::fs::write(dir.join("beside.rs"), "").unwrap();
    let mut code = granted(&files, &[documents.clone(), dir.join("not-there")]);
    let documents = documents.canonicalize().unwrap();
    code.home = Some(dir.canonicalize().unwrap());
    for name in [
        documents
            .join("test-symbols/src/lib.rs")
            .display()
            .to_string(),
        "~/Documents/test-symbols/src/lib.rs".into(),
    ] {
        let lib = asked(&code, &name).unwrap();
        assert_eq!(lib.text, "pub fn test_helper() -> u32 { 1 }\n");
        assert_eq!(
            root_of(&code, &lib.path, &lib.server),
            documents.join("test-symbols")
        );
    }
    let beside = dir.join("beside.rs").display().to_string();
    let refused = format!("{:#}", asked(&code, &beside).err().unwrap());
    assert!(refused.contains("in your files folder"), "{refused}");
    // Each folder granted is said to the model, as it gives a path in it.
    let said = offered(&code).unwrap().to_string();
    assert!(
        said.contains("'~/Documents/src/lib.rs': ~/Documents"),
        "{said}"
    );
}

/// A file is read by its handle from the files folder's, never through
/// a link on its way, whatever a check of its path found.
#[test]
fn a_file_is_read_through_no_link() {
    let dir = link_test_kit::TempDir::new("code-beneath");
    let files = dir.join("files");
    std::fs::create_dir_all(files.join("src")).unwrap();
    std::fs::create_dir_all(dir.join("away")).unwrap();
    std::fs::write(files.join("src/a.rs"), "inside\n").unwrap();
    std::fs::write(dir.join("away/a.rs"), "a secret\n").unwrap();
    let code = code(&files);
    assert_eq!(
        read_beneath(&code, &code.files.join("src/a.rs")).unwrap(),
        "inside\n"
    );
    // A folder swapped for a link after its path was checked.
    std::fs::rename(files.join("src"), files.join("was")).unwrap();
    std::os::unix::fs::symlink(dir.join("away"), files.join("src")).unwrap();
    let err = read_beneath(&code, &code.files.join("src/a.rs")).unwrap_err();
    assert!(format!("{err:#}").contains("link"), "{err:#}");
    assert!(
        Texts::new(&code, soon())
            .of(&code.files.join("src/a.rs"))
            .is_none()
    );
    // Outside the files folder, or climbing out of it, never read.
    assert!(read_beneath(&code, &dir.join("away/a.rs")).is_err());
    assert!(read_beneath(&code, &code.files.join("../away/a.rs")).is_err());
}

/// The files a server is told changed are found from the files folder's
/// handle: none through a folder swapped for a link since it was checked.
#[test]
fn the_files_watched_are_found_through_no_link() {
    let dir = link_test_kit::TempDir::new("code-watched");
    let files = dir.join("files");
    std::fs::create_dir_all(files.join("app/src")).unwrap();
    std::fs::create_dir_all(dir.join("away/src")).unwrap();
    std::fs::write(files.join("app/src/a.rs"), "").unwrap();
    std::fs::write(dir.join("away/src/theirs.rs"), "").unwrap();
    let code = code(&files);
    let root = code.files.join("app");
    let server = code.config.servers["rust"].clone();
    let names = || -> Vec<PathBuf> {
        watched(&code, &root, &server, soon())
            .unwrap()
            .into_keys()
            .collect()
    };
    assert_eq!(names(), [root.join("src/a.rs")]);
    std::fs::rename(files.join("app"), files.join("was")).unwrap();
    std::os::unix::fs::symlink(dir.join("away"), files.join("app")).unwrap();
    assert_eq!(names(), Vec::<PathBuf>::new());
}

/// Folders nested past the deepest a walk goes aren't looked in, so none
/// takes the tool's stack or its open files.
#[test]
fn the_files_watched_are_no_deeper_than_a_walk_goes() {
    let dir = link_test_kit::TempDir::new("code-deep");
    let files = dir.join("files");
    let mut deep = files.join("app");
    for n in 0..=link_files::nofollow::DEEPEST {
        std::fs::create_dir_all(&deep).unwrap();
        std::fs::write(deep.join(format!("{n}.rs")), "").unwrap();
        deep.push("d");
    }
    let code = code(&files);
    let server = code.config.servers["rust"].clone();
    let seen = watched(&code, &code.files.join("app"), &server, soon()).unwrap();
    assert_eq!(seen.len(), link_files::nofollow::DEEPEST);
}

/// A path outside the files folder is shown from the home folder, its
/// user's name left out.
#[test]
fn a_path_outside_is_shown_from_home() {
    let dir = link_test_kit::TempDir::new("code-home");
    let mut code = code(dir.path());
    code.home = Some(PathBuf::from("/home/someone"));
    let toolchain = Path::new("/home/someone/.rustup/toolchains/std/lib.rs");
    assert_eq!(shown(&code, toolchain), "~/.rustup/toolchains/std/lib.rs");
    assert_eq!(shown(&code, Path::new("/usr/lib/x.h")), "/usr/lib/x.h");
    assert_eq!(shown(&code, &code.files.join("a.rs")), "a.rs");
}

/// Out of time, no folder is walked on, so its files seen so far aren't
/// taken for all of them, and a place is listed without its line.
#[test]
fn nothing_more_is_read_out_of_time() {
    let dir = link_test_kit::TempDir::new("code-late");
    std::fs::write(dir.join("a.rs"), "one\n").unwrap();
    let code = code(dir.path());
    let server = code.config.servers["rust"].clone();
    let late = Instant::now();
    assert!(watched(&code, &code.files, &server, late).is_none());
    let uri = lsp::uri_of(&code.files.join("a.rs"));
    let spot = Spot::of(&code, &uri, &json!({"line": 0, "character": 0})).unwrap();
    let (text, value) = listing(&mut Texts::new(&code, late), vec![spot], 0).unwrap();
    assert_eq!(value["total"], 1);
    assert!(value["places"][0].get("text").is_none(), "{value}");
    assert!(text.contains("a.rs:1:1"), "{text}");
    assert!(text.contains("without their lines"), "{text}");
}

/// An answer lists places until its bytes run out, counting the rest,
/// and says when its server hadn't settled.
#[test]
fn an_answer_is_bounded_and_says_whether_it_is_all() {
    let dir = link_test_kit::TempDir::new("code-bounded");
    let long = "x".repeat(limits().line_max);
    std::fs::write(
        dir.join("a.rs"),
        format!("{long}\n").repeat(limits().listed_max),
    )
    .unwrap();
    let code = code(dir.path());
    let uri = lsp::uri_of(&code.files.join("a.rs"));
    let spots: Vec<Spot> = (0..limits().listed_max)
        .map(|n| Spot::of(&code, &uri, &json!({"line": n, "character": 0})).unwrap())
        .collect();
    let given = listing(&mut Texts::new(&code, soon()), spots, 0).unwrap();
    let (text, value) = answer_places("references", given, false, None);
    let listed = value["places"].as_array().unwrap().len();
    assert!(listed < limits().listed_max, "{listed}");
    assert_eq!(value["total"], limits().listed_max);
    assert_eq!(value["complete"], false);
    assert!(text.len() < limits().answer_max + 1024, "{}", text.len());
    assert!(
        text.contains(&format!("…and {} more", limits().listed_max - listed)),
        "{text}"
    );
    assert!(text.contains("may not be all"), "{text}");
    // A long message is cut to its most.
    let message = "m".repeat(limits().message_max * 2);
    assert_eq!(
        capped(&message, limits().message_max).chars().count(),
        limits().message_max + 1
    );
}

#[test]
fn a_line_is_shown_only_from_the_files_folder() {
    let dir = link_test_kit::TempDir::new("code-shown");
    let files = dir.join("files");
    std::fs::create_dir_all(&files).unwrap();
    std::fs::write(files.join("a.rs"), "one\n  two  \n").unwrap();
    std::fs::write(dir.join("secret.rs"), "a secret\n").unwrap();
    let code = code(&files);
    let at = json!({"line": 1, "character": 2});
    let mut texts = Texts::new(&code, soon());
    let mut place = |path: PathBuf| {
        let spot = Spot::of(&code, &lsp::uri_of(&path), &at).unwrap();
        spot.place(&mut texts)
    };
    let inside = place(code.files.join("a.rs"));
    assert_eq!(inside.line(), "a.rs:2:3: two");
    let outside = place(dir.join("secret.rs"));
    assert!(outside.text.is_none());
    assert!(!outside.line().contains("secret\n"));
}
