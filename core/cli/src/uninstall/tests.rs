use super::*;

#[test]
fn listing_parts_preserves_the_modules_coordination_paths() {
    let dir = link_test_kit::TempDir::new("parts-coordination");
    let marker = dir.join("safe/agents/credentials/.lock");
    let answer = serde_json::json!({"parts": [{
        "name": "agents", "about": "agents", "paths": [dir.join("safe/agents")],
        "coordination": [marker]
    }]})
    .to_string();
    std::fs::write(dir.join("answer.json"), answer).unwrap();
    link_test_kit::write_program(
        &dir.join("lnk-agent"),
        "#!/bin/sh\n[ \"$*\" = 'uninstall --parts --json' ] || exit 2\ncat \"$(dirname \"$0\")/answer.json\"\n",
    ).unwrap();
    let listed = parts_in(&dir);
    assert_eq!(listed.parts.len(), 1);
    assert_eq!(listed.parts[0].coordination, [marker]);
    let round_trip: link_core::uninstall::Kept =
        serde_json::from_value(serde_json::to_value(listed).unwrap()).unwrap();
    assert_eq!(round_trip.parts[0].coordination.len(), 1);
}

/// Each switch between builds the docs give to paste keeps every part a
/// module declares and `rest`, since a part it left out would be deleted.
#[test]
fn a_switch_the_docs_give_keeps_every_part() {
    let page = include_str!("../../../../scripts/docs/more/developing/staging.md");
    let kept: Vec<std::collections::BTreeSet<&str>> = page
        .lines()
        .filter(|line| line.contains("lnk uninstall "))
        .map(|line| {
            let (_, parts) = line
                .split_once("lnk uninstall --yes --keep ")
                .unwrap_or_else(|| panic!("{line} keeps nothing"));
            parts.trim_end_matches("; fi &&").split(',').collect()
        })
        .collect();
    assert_eq!(kept.len(), 3, "one for each build to go to");
    for parts in kept {
        assert_eq!(parts, known_parts());
    }
}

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
    let parts = parts_of(&keepers(), &[Path::new("/s"), Path::new("/f")]);
    let names: Vec<&str> = parts.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, ["agents", "drive", "buckets", "clouds", "rest"]);
    // Merged, and never a path outside Link's folders, nor one of them,
    // nor one with `..`, nor a relative one.
    assert_eq!(parts[3].paths, [PathBuf::from("/s/cloud"), "/s/aws".into()]);
    assert_eq!(parts[0].first, ["back up first"]);
    // What's kept, `rest` with it where one is unsaid or no module's here.
    let named = |w: &[&str]| {
        let words: Vec<String> = w.iter().map(|s| s.to_string()).collect();
        let (mut keeping, absent) = named(&parts, &words)?;
        let (mut out, _) = Out::capture(false, &["lnk", "uninstall"]);
        let unsaid = std::collections::BTreeSet::from(["clouds"]);
        keep_unsaid(&mut out, &parts, &unsaid, &absent, &mut keeping);
        Ok::<_, Report>(keeping)
    };
    assert_eq!(named(&["agents", "buckets"]).unwrap(), [0, 2]);
    assert_eq!(named(&["agents,drive"]).unwrap(), [0, 1]);
    assert!(named(&["all"]).is_err());
    // A typo is refused.
    assert!(named(&["everything"]).is_err());
    assert!(named(&["agent"]).is_err());
    // A part of Link's no module keeps here, or one of its modules didn't
    // answer for, is kept with everything unclaimed, by name or number.
    assert_eq!(named(&["measures"]).unwrap(), [4]);
    assert_eq!(named(&["clouds", "agents"]).unwrap(), [3, 0, 4]);
    assert_eq!(named(&["4"]).unwrap(), [3, 4]);
    assert_eq!(named(&["rest", "clouds"]).unwrap(), [4, 3]);
    assert!(named(&[]).unwrap().is_empty());
}

/// Rest is every file no part claims, however deep: a part claiming
/// `safe/agents` leaves `safe/link` to rest. Seen Dec 15 2026: keeping
/// agents left `~/.lnk/safe/link`'s installation and update files after
/// rest was deleted.
#[test]
fn rest_is_what_no_module_claims() {
    let dir = link_test_kit::TempDir::new("uninstall-rest");
    let (settings, files) = (dir.join("s"), dir.join("f"));
    for path in [
        "s/agents",
        "s/safe/agents/main",
        "s/safe/link/installation.toml",
        "s/sandbox",
        "f/Agents",
        "f/Personal",
        "f/Mine",
    ] {
        std::fs::create_dir_all(dir.join(path)).unwrap();
    }
    let json = serde_json::json!({"parts": [{"name": "agents", "about": "a",
        "paths": [settings.join("agents"), settings.join("safe/agents"), files.join("Agents")],
        "keys": ["agent/"]}]});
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
    assert_eq!(kept.paths(0).len(), 3);
    let mut rest = kept.paths(kept.rest());
    rest.sort();
    assert_eq!(
        rest,
        [
            files.join("Mine"),
            files.join("Personal"),
            settings.join("safe/link"),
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
        ".lnk/safe/boxes/holds/h1.lock",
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

/// Every part picked one by one, as a person answering yes to each
/// does, leaves nothing either: `rest` takes what no part claims inside
/// the folders that hold a part's paths (the installation's own safe
/// beside the agents'), and those folders go once they're empty.
#[test]
fn every_part_picked_leaves_nothing() {
    let dir = link_test_kit::TempDir::new("uninstall-every-part");
    let (settings, files) = (dir.join(".lnk"), dir.join("Link"));
    for file in [
        ".lnk/safe/agents/link-up/agent.toml",
        ".lnk/safe/link/installation.toml",
        ".lnk/safe/sandboxes/placeholders.json",
        ".lnk/data/agents/link-up/state.json",
        ".lnk/data/archives/link-up.tar.gz",
        "Link/Agents/link-up/home/notes.txt",
        "Link/Teams/shared.txt",
    ] {
        let path = dir.join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, "x").unwrap();
    }
    let json = serde_json::json!({"parts": [{"name": "agents", "about": "a",
        "paths": [settings.join("safe/agents"), settings.join("data/agents"),
                  files.join("Agents")]}]});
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
    let mut rest = kept.paths(kept.rest());
    rest.sort();
    assert_eq!(
        rest,
        [
            settings.join("data/archives"),
            settings.join("safe/link"),
            settings.join("safe/sandboxes"),
            files.join("Teams"),
        ]
    );
    let chosen: Vec<usize> = (0..kept.parts.len()).collect();
    let (mut out, _) = Out::capture(false, &["lnk", "uninstall"]);
    delete_chosen(&mut out, &kept, &chosen, false);
    assert!(!settings.exists(), "{settings:?} stayed");
    assert!(!files.exists(), "{files:?} stayed");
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

/// A module is told to delete only a part the person was shown and didn't
/// keep. Seen Dec 15 2026: a person kept agents, the only part shown, and
/// the model module was still told `--delete models`, a part with nothing
/// on disk that was never offered, so it started Ollama to delete every
/// model and failed after half a minute.
#[test]
fn a_module_deletes_only_what_was_shown_and_not_kept() {
    let dir = link_test_kit::TempDir::new("uninstall-told");
    let (settings, files) = (dir.join(".lnk"), dir.join("Link"));
    std::fs::create_dir_all(files.join("Agents/link-up")).unwrap();
    let keeper = |json: serde_json::Value| Keeper {
        program: PathBuf::from("/x"),
        kept: serde_json::from_value(json).unwrap(),
    };
    let keepers = vec![
        keeper(
            serde_json::json!({"parts": [{"name": "agents", "about": "a",
            "paths": [files.join("Agents")]}]}),
        ),
        keeper(
            serde_json::json!({"parts": [{"name": "models", "about": "m",
            "paths": [settings.join("safe/models/runtimes.toml")]}]}),
        ),
    ];
    let kept = Kept {
        parts: parts_of(&keepers, &[&settings, &files]),
        settings: settings.clone(),
        files: files.clone(),
        runtime: None,
        keys: Ok(Vec::new()),
    };
    let agents = kept.parts.iter().position(|p| p.name == "agents").unwrap();
    let models = kept.parts.iter().position(|p| p.name == "models").unwrap();
    assert!(kept.exists(agents) && !kept.exists(models));
    let model = &keepers[1].kept.parts;
    let agent = &keepers[0].kept.parts;
    // Agents kept, so nothing chosen: neither module deletes anything.
    assert_eq!(told(model, &kept, &[]), ["uninstall"]);
    assert_eq!(told(agent, &kept, &[]), ["uninstall"]);
    // Nothing kept, so agents, the one part there, is chosen: it goes,
    // and models, never shown, stays.
    assert_eq!(told(model, &kept, &[agents]), ["uninstall"]);
    assert_eq!(
        told(agent, &kept, &[agents]),
        ["uninstall", "--delete", "agents"]
    );
}

/// A module deletes before those whose parts it needs, the rest in the
/// order they come, and ones that need each other's all go.
#[test]
fn a_part_another_needs_goes_after_it() {
    let keeper = |program: &str, part: &str, needs: &[&str]| Keeper {
        program: PathBuf::from(program),
        kept: serde_json::from_value(serde_json::json!({"parts": [
            {"name": part, "about": part, "needs": needs}]}))
        .unwrap(),
    };
    let order = |keepers: &[Keeper]| -> Vec<String> {
        let ordered = deleting(keepers);
        ordered.iter().map(|k| program_name(&k.program)).collect()
    };
    let keepers = [
        keeper("agent", "agents", &[]),
        keeper("box", "clouds", &[]),
        keeper("cloud", "clouds", &[]),
        keeper("secret", "secrets", &["clouds"]),
        keeper("storage", "drive", &[]),
    ];
    assert_eq!(
        order(&keepers),
        ["agent", "secret", "box", "cloud", "storage"]
    );
    let round = [keeper("a", "a", &["b"]), keeper("b", "b", &["a"])];
    assert_eq!(order(&round), ["a", "b"]);
}

/// A module's failure shows what it printed line by line, by the
/// program's name. Seen Dec 15 2026: the model module's report was
/// joined into one paragraph under its full path, its log and
/// `Report it` glued between its words.
#[test]
fn a_failed_module_says_its_own_lines() {
    let said = "✗ removing what the models module installed.\n  Ollama didn't start, so its models weren't deleted.\n  Report it: lnk issue create\n";
    let (mut out, captured) = Out::capture(false, &["lnk", "uninstall"]);
    out.block(module_failed(
        Path::new("/Users/me/.cargo/bin/lnk-model"),
        &["uninstall".into(), "--delete".into(), "models".into()],
        said,
    ));
    let shown = format!("{}{}", captured.stdout(), captured.stderr());
    assert!(!shown.contains("/Users/me"), "{shown}");
    assert!(
        shown.contains("lnk-model uninstall --delete models failed"),
        "{shown}"
    );
    for line in said.lines() {
        assert!(
            shown.lines().any(|l| l
                .trim_start_matches(|c: char| !c.is_alphanumeric() && c != '✗')
                .trim()
                == line.trim()),
            "{line:?} isn't a line of its own: {shown}"
        );
    }
}

#[test]
fn repeated_channel_notices_are_shown_once() {
    let keepers: Vec<_> = [
        "The bridge stops.",
        "The bridge stops.",
        "Other services stop.",
        "",
    ]
    .into_iter()
    .map(|stops| Keeper {
        program: PathBuf::new(),
        kept: link_core::uninstall::Kept {
            stops: stops.into(),
            ..Default::default()
        },
    })
    .collect();
    let list = notices(&keepers, |kept| &kept.stops).unwrap();
    assert_eq!(
        link_format::render::block(&list.into(), &link_format::render::Ctx::plain()),
        "- The bridge stops.\n- Other services stop.\n"
    );
    assert!(notices(&keepers, |kept| &kept.stays).is_none());
}

#[test]
fn folders_alone_are_nothing_to_ask_about() {
    let dir = link_test_kit::TempDir::new("uninstall-empty");
    std::fs::create_dir_all(dir.join("part/a/b")).unwrap();
    assert!(!super::holds::holds_a_file(&dir.join("part")));
    std::fs::write(dir.join("part/a/b/key"), "k").unwrap();
    assert!(super::holds::holds_a_file(&dir.join("part")));
}
