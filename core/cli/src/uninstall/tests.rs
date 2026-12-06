use super::*;

/// Parts as three modules say them: two clouds merged into one part.
fn keepers() -> Vec<Keeper> {
    let kept = |json: serde_json::Value| Keeper {
        program: PathBuf::from("/x"),
        kept: serde_json::from_value(json).unwrap(),
    };
    vec![
        kept(
            serde_json::json!({"parts": [{"name": "agents", "about": "your agents",
            "paths": ["/s/agents", "/f/Agents"], "keys": ["agent/"],
            "first": "back up first"}], "stops": "Your agents stop: main."}),
        ),
        kept(serde_json::json!({"parts": [
            {"name": "drive", "about": "your files", "paths": ["/f/Drive"]},
            {"name": "buckets", "about": "buckets", "paths": ["/s/bucket"], "keys": ["bucket/"]}]})),
        kept(
            serde_json::json!({"parts": [{"name": "clouds", "about": "clouds",
            "paths": ["/s/cloud", "/etc/passwd", "/s", "/s/../etc", "s/y"],
            "keys": ["cloud/"]}]}),
        ),
        kept(
            serde_json::json!({"parts": [{"name": "clouds", "about": "again",
            "paths": ["/s/aws"]}], "stays": "a bot stays"}),
        ),
    ]
}

#[test]
fn parts_by_name_or_number() {
    let (mut out, _) = Out::capture(false, &["lnk", "uninstall"]);
    let parts = parts_of(&keepers(), &[Path::new("/s"), Path::new("/f")]);
    let names: Vec<&str> = parts.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, ["agents", "drive", "buckets", "clouds", "rest"]);
    // Merged, and never a path outside Link's folders, nor one of them,
    // nor one with `..`, nor a relative one.
    assert_eq!(parts[3].paths, [PathBuf::from("/s/cloud"), "/s/aws".into()]);
    assert_eq!(parts[0].first, ["back up first"]);
    let words = |w: &[&str]| w.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    assert_eq!(
        named(&mut out, &parts, &words(&["agents", "buckets"])).unwrap(),
        [0, 2]
    );
    assert_eq!(
        named(&mut out, &parts, &words(&["agents,drive"])).unwrap(),
        [0, 1]
    );
    assert!(named(&mut out, &parts, &words(&["all"])).is_err());
    // A typo is refused; a part of Link's no module keeps here, passed
    // over.
    assert!(named(&mut out, &parts, &words(&["everything"])).is_err());
    assert!(named(&mut out, &parts, &words(&["agent"])).is_err());
    assert!(
        named(&mut out, &parts, &words(&["measures"]))
            .unwrap()
            .is_empty()
    );
    assert!(named(&mut out, &parts, &[]).unwrap().is_empty());
}

#[test]
fn rest_is_what_no_module_claims() {
    let dir = link_test_kit::TempDir::new("uninstall-rest");
    let (settings, files) = (dir.join("s"), dir.join("f"));
    for path in [
        "s/agents",
        "s/installation.toml",
        "s/sandbox",
        "f/Agents",
        "f/Personal",
        "f/Mine",
    ] {
        std::fs::create_dir_all(dir.join(path)).unwrap();
    }
    let json = serde_json::json!({"parts": [{"name": "agents", "about": "a",
        "paths": [settings.join("agents"), files.join("Agents")], "keys": ["agent/"]}]});
    let keepers = vec![Keeper {
        program: PathBuf::from("/x"),
        kept: serde_json::from_value(json).unwrap(),
    }];
    let kept = Kept {
        parts: parts_of(&keepers, &[&settings, &files]),
        settings: settings.clone(),
        files: files.clone(),
        runtime: None,
        keys: Ok(["agent/main/model-key", "relay-token"]
            .map(String::from)
            .to_vec()),
    };
    assert_eq!(kept.paths(0).len(), 2);
    let mut rest = kept.paths(kept.rest());
    rest.sort();
    assert_eq!(
        rest,
        [
            files.join("Mine"),
            files.join("Personal"),
            settings.join("installation.toml"),
            settings.join("sandbox")
        ]
    );
    assert_eq!(kept.keys(0), ["agent/main/model-key"]);
    assert_eq!(kept.keys(kept.rest()), ["relay-token"]);
}

/// A part's path through a link in its middle, out of Link's folders,
/// is neither listed nor removed.
#[test]
fn a_link_in_a_path_leads_nowhere_else() {
    let dir = link_test_kit::TempDir::new("uninstall-link");
    let (settings, files, outside) = (dir.join("s"), dir.join("f"), dir.join("outside"));
    for path in [&settings, &files, &outside.join("victim")] {
        std::fs::create_dir_all(path).unwrap();
    }
    std::fs::create_dir_all(files.join("Agents")).unwrap();
    std::os::unix::fs::symlink(&outside, files.join("away")).unwrap();
    let json = serde_json::json!({"parts": [{"name": "agents", "about": "a",
        "paths": [files.join("away/victim"), files.join("Agents")]}]});
    let keepers = vec![Keeper {
        program: PathBuf::from("/x"),
        kept: serde_json::from_value(json).unwrap(),
    }];
    let kept = Kept {
        parts: parts_of(&keepers, &[&settings, &files]),
        settings,
        files: files.clone(),
        runtime: None,
        keys: Ok(Vec::new()),
    };
    assert_eq!(kept.parts[0].paths.len(), 2);
    assert_eq!(kept.paths(0), [files.join("Agents")]);
}

/// Each of Link's built modules answers `uninstall --parts --json`
/// exactly when its `module.toml` declares `[removal]`, with parts it
/// declares: what lets `lnk uninstall --parts` ask only those.
#[test]
fn modules_answer_uninstall_as_they_declare() {
    let home = link_test_kit::TempDir::new("uninstall-declared");
    let programs = link_test_kit::programs();
    let answered: Vec<(&str, Option<link_core::uninstall::Kept>)> = std::thread::scope(|s| {
        let asking: Vec<_> = MODULES
            .iter()
            .map(|(module, _)| {
                let program = programs.join(format!("lnk-{module}"));
                link_test_kit::programs::require(&program, link_test_kit::programs::BUILD);
                let home = &home;
                s.spawn(move || {
                    let output = link_test_kit::env::command(&program, home)
                        .args(["uninstall", "--parts", "--json"])
                        .stdin(Stdio::null())
                        .output()
                        .unwrap();
                    let kept = output
                        .status
                        .success()
                        .then(|| serde_json::from_slice(&output.stdout).unwrap());
                    (*module, kept)
                })
            })
            .collect();
        asking.into_iter().map(|a| a.join().unwrap()).collect()
    });
    for (module, kept) in answered {
        let declared = crate::registry::REGISTRY[module].removal.as_ref();
        match (declared, kept) {
            (Some(declared), Some(kept)) => {
                for part in kept.parts {
                    assert!(
                        declared.parts.contains(&part.name),
                        "lnk-{module} keeps {}, which its [removal] doesn't list",
                        part.name
                    );
                }
            }
            (None, None) => {}
            (Some(_), None) => panic!("lnk-{module} declares [removal] but doesn't answer"),
            (None, Some(_)) => panic!("lnk-{module} answers uninstall without [removal]"),
        }
    }
}

/// `--all` leaves no file under Link's two folders: not under a folder
/// above a claimed path (the safe holding an agent's secrets), nor one
/// written after the modules answered (an update note, a log).
#[test]
fn all_leaves_nothing_in_either_folder() {
    let dir = link_test_kit::TempDir::new("uninstall-all");
    let (settings, files) = (dir.join(".lnk"), dir.join("Link"));
    for file in [
        ".lnk/safe/agents/main/secrets.toml",
        ".lnk/safe/link/installation.toml",
        ".lnk/safe/link/settings.toml",
        ".lnk/safe/sandboxes/box/policy.toml",
        ".lnk/update.json",
        ".lnk/logs/lnk.log",
        "Link/Agents/main/home/notes.txt",
        "Link/Safe/Agents/main/settings.toml",
        "Link/Mine/photo.png",
    ] {
        let path = dir.join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, "x").unwrap();
    }
    let json = serde_json::json!({"parts": [{"name": "agents", "about": "a",
        "paths": [settings.join("safe/agents/main"), files.join("Agents")]}]});
    let keepers = vec![Keeper {
        program: PathBuf::from("/x"),
        kept: serde_json::from_value(json).unwrap(),
    }];
    let kept = Kept {
        parts: parts_of(&keepers, &[&settings, &files]),
        settings: settings.clone(),
        files: files.clone(),
        runtime: None,
        keys: Ok(Vec::new()),
    };
    let chosen: Vec<usize> = (0..kept.parts.len()).collect();
    let (mut out, _) = Out::capture(false, &["lnk", "uninstall"]);
    delete_chosen(&mut out, &kept, &chosen, true);
    let left: Vec<PathBuf> = [&settings, &files]
        .into_iter()
        .filter(|root| root.exists())
        .flat_map(|root| {
            let mut found = Vec::new();
            let mut todo = vec![root.clone()];
            while let Some(d) = todo.pop() {
                for e in std::fs::read_dir(&d).unwrap().flatten() {
                    match e.path().is_dir() {
                        true => todo.push(e.path()),
                        false => found.push(e.path()),
                    }
                }
            }
            found
        })
        .collect();
    assert!(left.is_empty(), "left behind: {left:#?}");
}

/// `--all` takes Link's runtime folder too: its sockets and locks,
/// which no part claims, being outside Link's two folders.
#[test]
fn all_removes_the_runtime_folder() {
    let dir = link_test_kit::TempDir::new("uninstall-runtime");
    let (settings, files, runtime) = (dir.join(".lnk"), dir.join("Link"), dir.join("run/lnk"));
    for file in [
        ".lnk/safe/link/settings.toml",
        "run/lnk/agent/network/main.sock",
        "run/lnk/locks/0123456789abcdef-settings.toml",
    ] {
        let path = dir.join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, "x").unwrap();
    }
    let kept = Kept {
        parts: parts_of(&[], &[&settings, &files]),
        settings,
        files,
        runtime: Some(runtime.clone()),
        keys: Ok(Vec::new()),
    };
    let chosen: Vec<usize> = (0..kept.parts.len()).collect();
    let (mut out, _) = Out::capture(false, &["lnk", "uninstall"]);
    delete_chosen(&mut out, &kept, &chosen, true);
    assert!(!runtime.exists(), "the runtime folder {runtime:?} stayed");
    // Its parent is the system's, never Link's to remove.
    assert!(dir.join("run").is_dir());
}

#[test]
fn cargo_names_what_it_installed() {
    let listed = "link-cli v0.11.0 (/src/local/cli):\n    lnk\n\
                  link-example v0.11.0 (/src/local/modules/harness):\n    lnk-example\n\
                  ripgrep v14.1.0:\n    rg\n";
    let programs = ["lnk", "lnk-example", "lnk-widget"].map(String::from);
    let (crates, untracked) = cargo_crates(listed, &programs);
    assert_eq!(crates, ["link-cli", "link-example"]);
    assert_eq!(untracked, ["lnk-widget"]);
    // Nothing tracked: everything goes by hand.
    let (crates, untracked) = cargo_crates("", &programs);
    assert!(crates.is_empty());
    assert_eq!(untracked, programs);
}
