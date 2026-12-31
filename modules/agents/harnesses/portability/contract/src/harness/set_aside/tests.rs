use std::os::unix::fs::symlink;

use link_test_kit::TempDir;

use super::*;

fn write(root: &Path, path: &str, text: &str) {
    let path = root.join(path);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

fn paths(found: &[Found]) -> Vec<&str> {
    found.iter().map(|f| f.path.to_str().unwrap()).collect()
}

/// Only what's declared data stays, and what Link keeps in any home. The
/// rest goes whole, whatever it is: nothing has to know it.
#[test]
fn everything_in_a_home_but_its_data_goes() {
    let root = TempDir::new("undeclared");
    let (home, into) = (root.join("home"), root.join("into"));
    let declared = Declared::read(
        r#"data = ["~/.agent/chats", "~/.agent/state.db*", "~/.agent/skills/*/SKILL.md"]"#,
    )
    .unwrap();
    assert!(declared.undeclared(&home, &[]).unwrap().is_empty());
    for path in [
        ".agent/chats/2026/one.jsonl",
        ".agent/state.db",
        ".agent/state.db-wal",
        ".agent/skills/one/SKILL.md",
        ".agent/skills/one/setup.yaml",
        ".agent/config.yaml",
        ".agent/home/.bash_profile",
        ".agent/lsp/bin/server",
        ".agent/a-later-release/reads.this",
        ".bashrc",
        ".lnk/data/agents/context/one.json",
        ".lnk/data/measures/measures.jsonl",
        ".lnk/data/harnesses/configured",
        "login/account",
    ] {
        write(&home, path, "text");
    }
    std::fs::create_dir(home.join("tmp")).unwrap();
    let found = declared.undeclared(&home, &["~/login".into()]).unwrap();
    assert_eq!(
        paths(&found),
        [
            ".agent/a-later-release",
            ".agent/config.yaml",
            ".agent/home",
            ".agent/lsp",
            ".agent/skills/one/setup.yaml",
            ".bashrc",
            ".lnk/data/harnesses",
        ]
    );
    for found in &found {
        let kept = take(&home, &found.path, &into).unwrap();
        assert_eq!(kept, into.join(&found.path));
        assert!(kept.exists() && !home.join(&found.path).exists());
    }
    assert!(home.join(".agent/chats/2026/one.jsonl").exists());
    assert!(home.join("login/account").exists());
    assert!(
        declared
            .undeclared(&home, &["~/login".into()])
            .unwrap()
            .is_empty()
    );
}

/// In a folder of data, what the harness would run there by itself goes, at
/// any depth its adapter names, and the agent's own work around it stays.
#[test]
fn what_a_harness_would_run_in_its_data_goes_alone() {
    let root = TempDir::new("undeclared-apart");
    let declared = Declared::read(
        r#"data = ["~/.agent/work"]
           apart = ["~/.agent/work/.*", "~/.agent/work/hooks", "~/.agent/work/**/.env"]"#,
    )
    .unwrap();
    for path in [
        ".agent/work/.git/config",
        ".agent/work/.env",
        ".agent/work/hooks/greet/handler.js",
        ".agent/work/hooks.md",
        ".agent/work/project/.env",
        ".agent/work/project/hooks/x.rs",
        ".agent/work/report.pdf",
    ] {
        write(&root, path, "text");
    }
    symlink("/elsewhere", root.join(".agent/work/way")).unwrap();
    assert_eq!(
        paths(&declared.undeclared(&root, &[]).unwrap()),
        [
            ".agent/work/.env",
            ".agent/work/.git",
            ".agent/work/hooks",
            ".agent/work/project/.env",
            ".agent/work/way",
        ]
    );
}

/// What went goes back to where it was, in place of what's there since, and
/// what else is in its folder stays. No link is followed.
#[test]
fn what_went_goes_back_where_it_was() {
    let root = TempDir::new("put-back");
    let (home, into, outside) = (root.join("home"), root.join("into"), root.join("outside"));
    std::fs::create_dir_all(&outside).unwrap();
    for path in ["a/settings", "a/hooks/one", "gone/deep/file", "way/file"] {
        write(&home, path, "before");
        take(&home, Path::new(path), &into).unwrap();
    }
    std::fs::remove_dir_all(home.join("gone")).unwrap();
    std::fs::remove_dir_all(home.join("way")).unwrap();
    symlink(&outside, home.join("way")).unwrap();
    write(&home, "a/settings", "since");
    write(&home, "a/hooks/two", "since");
    put_back(&into, &home).unwrap();
    let read = |path: &str| std::fs::read_to_string(home.join(path)).unwrap();
    for path in ["a/settings", "a/hooks/one", "gone/deep/file", "way/file"] {
        assert_eq!(read(path), "before", "{path}");
    }
    assert_eq!(read("a/hooks/two"), "since");
    assert!(outside.read_dir().unwrap().next().is_none());
    assert!(into.read_dir().unwrap().next().is_none());
}

/// What Git and a shell run by themselves, in any folder a person looks at,
/// is no data wherever it is: a checkout's `.git`, as a folder or a file.
#[test]
fn what_git_and_a_shell_run_is_never_data() {
    let root = TempDir::new("undeclared-git");
    let home = root.join("home");
    for path in [
        "work/one/.git/config",
        "work/one/main.rs",
        "work/deep/two/.git",
        "work/deep/two/.envrc",
        "work/deep/two/.gitignore",
    ] {
        write(&home, path, "text");
    }
    let declared = Declared::read(r#"data = ["~/work"]"#).unwrap();
    let found = declared.undeclared(&home, &[]).unwrap();
    assert_eq!(
        paths(&found),
        [
            "work/deep/two/.envrc",
            "work/deep/two/.git",
            "work/one/.git"
        ]
    );
}

/// A link is never data: neither data itself, nor in a folder of it, nor on
/// the way to it. What it names is never touched.
#[test]
fn a_link_goes_and_what_it_names_stays() {
    let root = TempDir::new("undeclared-links");
    let home = root.join("home");
    write(&root, "elsewhere/chats/one", "mine");
    write(&home, "real/chats/two", "text");
    symlink(
        root.join("elsewhere/chats/one"),
        home.join("real/chats/one"),
    )
    .unwrap();
    symlink(root.join("elsewhere"), home.join("way")).unwrap();
    symlink(root.join("elsewhere/chats"), home.join("itself")).unwrap();
    let declared = Declared::read(r#"data = ["~/real/chats", "~/way/chats", "~/itself"]"#).unwrap();
    let found = declared.undeclared(&home, &[]).unwrap();
    assert_eq!(paths(&found), ["itself", "real/chats/one", "way"]);
    for found in &found {
        take(&home, &found.path, &root.join("into")).unwrap();
    }
    let kept = root.join("into/way").symlink_metadata().unwrap();
    assert!(kept.file_type().is_symlink());
    let mine = std::fs::read_to_string(root.join("elsewhere/chats/one")).unwrap();
    assert_eq!(mine, "mine");
}

/// In a files folder only what's named is found, each once, and a link on
/// the way stands for all that's through it.
#[test]
fn a_files_folder_is_looked_through_only_by_name() {
    let root = TempDir::new("named");
    let files = root.join("files");
    let declared = Declared::read(
        r#"
        [[files]]
        what = "Settings"
        paths = ["./.agent/hooks", "./.agent/settings*.json", "./.servers.json"]
    "#,
    )
    .unwrap();
    assert!(declared.named(&files).unwrap().is_empty());
    for path in [
        ".agent/hooks/one.sh",
        ".agent/settings.json",
        ".agent/settings.local.json",
        ".agent/notes.md",
        "main.rs",
    ] {
        write(&files, path, "text");
    }
    let found = declared.named(&files).unwrap();
    assert_eq!(
        paths(&found),
        [
            ".agent/hooks",
            ".agent/settings.json",
            ".agent/settings.local.json"
        ]
    );
    assert_eq!(found[0].what.as_deref(), Some("Settings"));
    std::fs::rename(files.join(".agent"), files.join("real")).unwrap();
    symlink("real", files.join(".agent")).unwrap();
    let through = declared.named(&files).unwrap();
    assert_eq!(paths(&through), [".agent"]);
    assert_eq!(through[0].what.as_deref(), Some("Settings, through a link"));
}

/// Changed is what it holds, a name in it or whether it runs; a link's end
/// may change while it doesn't, so it's never known.
#[test]
fn a_digest_tells_what_changed() {
    use std::os::unix::fs::PermissionsExt;
    let root = TempDir::new("digests");
    write(&root, "hooks/one.sh", "run");
    let digest = || super::digest(&root, Path::new("hooks"));
    let first = digest();
    assert!(first.is_some());
    let hook = root.join("hooks/one.sh");
    let mode = |mode| std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(mode));
    mode(0o755).unwrap();
    assert_ne!(digest(), first);
    mode(0o644).unwrap();
    assert_eq!(digest(), first);
    write(&root, "hooks/one.sh", "ran");
    assert_ne!(digest(), first);
    write(&root, "hooks/one.sh", "run");
    write(&root, "hooks/two.sh", "");
    assert_ne!(digest(), first);
    symlink("one.sh", root.join("hooks/three.sh")).unwrap();
    assert_eq!(digest(), None);
}

/// A path that leaves its folder, or names all of it, is refused.
#[test]
fn a_path_out_of_its_folder_is_refused() {
    let root = TempDir::new("undeclared-paths");
    for path in ["~/", "~/../x", "/etc", "./x", "~//etc"] {
        let declared = Declared {
            instructions: Vec::new(),
            apart: Vec::new(),
            data: vec![path.into()],
            files: Vec::new(),
        };
        assert!(declared.undeclared(&root, &[]).is_err(), "{path}");
    }
}

/// Of a name the disk opens by another spelling, the one it's kept by goes;
/// where a disk tells them apart, only the one named.
#[test]
fn a_name_goes_by_the_spelling_the_disk_keeps() {
    let root = TempDir::new("spelled");
    let names = [
        ".MCP.json",
        ".Tool/Settings.json",
        ".tool/Skills/One/AGENTS",
    ];
    for name in names {
        write(&root, name, "text");
    }
    let declared = Declared::read(
        r#"[[files]]
what = "Tools"
paths = ["./.mcp.json", "./.tool/settings.json", "./.tool/skills/*/agents"]"#,
    )
    .unwrap();
    let opens = |name: &str| root.join(name).exists();
    let folds = opens(".mcp.json");
    let found = declared.named(&root).unwrap();
    assert_eq!(
        found.len(),
        if folds { names.len() } else { 0 },
        "{found:?}"
    );
    for found in found {
        take(&root, &found.path, &root.join("into")).unwrap();
    }
    for name in [
        ".mcp.json",
        ".tool/settings.json",
        ".tool/skills/One/agents",
    ] {
        assert!(!opens(name), "{name}");
    }
}

/// A disk that opens a name by a spelling it doesn't list is asked which
/// file that is: here a second name of one file stands for it.
#[test]
fn a_pattern_matches_whatever_its_case_and_a_name_as_it_opens() {
    let root = TempDir::new("spelled-as");
    write(&root, "Kept", "text");
    std::fs::hard_link(root.join("Kept"), root.join("kept")).unwrap();
    let dir = Dir::open(&root).unwrap();
    let of = |pattern: &str, names: &[&str]| {
        let names: Vec<OsString> = names.iter().map(OsString::from).collect();
        spelled(&dir, OsStr::new(pattern), &names).unwrap()
    };
    // Listed as `Kept` alone, `kept` opens it all the same.
    assert_eq!(of("kept", &["Kept"]), ["Kept"]);
    assert_eq!(of("kept", &["Kept", "kept"]), ["kept"]);
    assert_eq!(of("ke*T", &["KEPT", "other"]), ["KEPT"]);
    assert!(of("gone", &["Kept"]).is_empty());
}

/// `**` is any folders, none too, and a link is no way into one.
#[test]
fn folders_at_any_depth_are_found_and_no_link_is_followed() {
    let root = TempDir::new("any-depth");
    for name in [".tool/skills/a", "x/y/.tool/skills/b", "x/other/skills/c"] {
        write(&root, name, "text");
    }
    std::os::unix::fs::symlink(root.join("x"), root.join("linked")).unwrap();
    let declared = Declared::read(
        r#"[[files]]
what = "Skills"
paths = ["./**/.tool/skills"]"#,
    )
    .unwrap();
    let found = declared.named(&root).unwrap();
    let paths: Vec<&Path> = found.iter().map(|found| found.path.as_path()).collect();
    assert_eq!(
        paths,
        [Path::new(".tool/skills"), Path::new("x/y/.tool/skills")]
    );
}

/// On the way to what's named, a link stands for all that's through it, and
/// a file of its person's leads nowhere: it's neither listed nor moved. What
/// goes whole isn't looked in.
#[test]
fn a_plain_file_on_the_way_is_left_alone() {
    let root = TempDir::new("on-the-way");
    for name in [
        ".tool/skills/README.md",
        ".tool/skills/agents/agents/deep.yaml",
        ".tool/skills/one/agents/own.yaml",
    ] {
        write(&root, name, "text");
    }
    symlink("one", root.join(".tool/skills/two")).unwrap();
    let declared = Declared::read(
        r#"[[files]]
what = "Skills"
paths = ["./.tool/skills/agents", "./.tool/skills/*/agents"]"#,
    )
    .unwrap();
    let found = declared.named(&root).unwrap();
    assert_eq!(
        paths(&found),
        [
            ".tool/skills/agents",
            ".tool/skills/one/agents",
            ".tool/skills/two",
        ]
    );
    for found in &found {
        take(&root, &found.path, &root.join("into")).unwrap();
    }
    assert!(root.join(".tool/skills/README.md").exists());
}
