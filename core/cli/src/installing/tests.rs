use super::*;

/// A module installed as another release, as installing a newer `lnk`
/// over an older install leaves it, is installed again, as is one
/// whose version can't be read; a build from source, whose versions
/// aren't compared, keeps what it has.
#[test]
fn a_module_of_another_release_is_installed_again() {
    let current: link_version::Version = "0.0.2".parse().unwrap();
    let installed = |module: &str| {
        (module != "absent").then(|| std::path::PathBuf::from(format!("lnk-{module}")))
    };
    let versions = |path: &Path| {
        Some(match path.to_str() {
            Some("lnk-older") => Some("0.0.1".parse().unwrap()),
            Some("lnk-current") => Some("0.0.2".parse().unwrap()),
            _ => None,
        })
    };
    let modules = vec!["absent", "older", "current", "unreadable"];
    assert_eq!(
        stale(modules.clone(), installed, versions, &current),
        ["absent", "older", "unreadable"]
    );
    assert_eq!(stale(modules, installed, |_| None, &current), ["absent"]);
}

/// With no terminal to ask in, `lnk up` naming nothing says so, and
/// what to name: each use, and the command that takes one.
#[test]
fn up_with_no_terminal_says_what_to_name() {
    let (mut out, _) = Out::capture(false, &["lnk", "up"]);
    let refused = format!("{:?}", wait(up(&mut out, &[])).err().unwrap());
    assert!(refused.contains("no terminal"), "{refused}");
    assert!(refused.contains("say what to set up"), "{refused}");
    assert!(refused.contains("uses after lnk up"), "{refused}");
    for (name, ..) in USES.iter() {
        assert!(refused.contains(&format!("{name:?}")), "{name}: {refused}");
    }
}

/// Each use's Next says why in its own words, as its menu declares
/// them: a menu naming its command names its why, and no two uses
/// give the same one.
#[test]
fn each_use_says_its_own_why() {
    for d in registry::REGISTRY.values() {
        if let Some(menu) = &d.menu {
            assert_eq!(
                menu.next.is_some(),
                menu.why.is_some(),
                "{}'s menu names its next and its why together",
                d.component.id
            );
        }
    }
    let whys: Vec<&str> = USES.iter().map(|(_, _, _, (_, why))| *why).collect();
    let mut distinct = whys.clone();
    distinct.sort();
    distinct.dedup();
    assert_eq!(distinct.len(), whys.len(), "{whys:?}");
    assert!(whys.contains(&"start your first agent"), "{whys:?}");
}

/// The install page's table of choices is every use `lnk up` takes,
/// by the name it takes, so a choice the page lists is never refused.
#[test]
fn the_install_page_lists_every_use_by_its_name() {
    let page = include_str!("../../../../docs/more/modules/install.md");
    let listed: Vec<&str> = page
        .lines()
        .filter_map(|line| line.strip_prefix("| ["))
        .filter_map(|row| row.split(']').next())
        .collect();
    let uses: Vec<&str> = USES.iter().map(|(name, ..)| *name).collect();
    for name in &listed {
        picks(&[name]).unwrap_or_else(|_| panic!("lnk up {name} is refused: {uses:?}"));
    }
    for name in &uses {
        assert!(
            listed.contains(name),
            "the install page lacks {name}: {listed:?}"
        );
    }
}

#[test]
fn a_use_takes_what_goes_with_its_modules() {
    for (_, _, selected, _) in USES.iter() {
        assert_eq!(with_goes_with(selected), *selected);
        with_needs(selected).unwrap();
    }
}

/// A `lnk` built from source installs from the checkout it was built
/// from, through `lnk up --source`'s own install, the modules asked.
#[test]
fn a_source_build_installs_from_its_checkout() {
    let checkout = link_test_kit::TempDir::new("source-checkout");
    std::fs::write(checkout.join("Cargo.toml"), "[workspace]\n").unwrap();
    let up = from_checkout(&checkout, &["storage", "sandbox"]).unwrap();
    assert_eq!(up.source, [checkout.to_path_buf()]);
    assert_eq!(up.module, ["storage", "sandbox"]);
    assert!(!up.stale && up.uses.is_empty());
}

/// Its checkout moved or deleted: nothing is installed, and the
/// source command is named with where the checkout was.
#[test]
fn a_source_build_without_its_checkout_names_the_command() {
    let home = link_test_kit::TempDir::new("source-checkout");
    let gone = home.join("link-public");
    let Err(report) = from_checkout(&gone, &["storage", "sandbox"]) else {
        panic!("a missing checkout installs nothing");
    };
    let text = serde_json::to_string(&*report).unwrap();
    let command = format!(
        "lnk up --source {} --module storage,sandbox",
        gone.display()
    );
    assert!(
        report.next.0.iter().any(|n| n.command.text() == command),
        "{text}"
    );
    assert!(text.contains(&gone.display().to_string()), "{text}");
    assert_eq!(report.exit, Exit::NotInstalled);
}

/// A module of the same name elsewhere on the PATH, such as a build
/// from source in a checkout's `target/debug`, isn't installed: `lnk
/// module add` still installs its own, beside `lnk`.
#[cfg(unix)]
#[test]
fn a_module_elsewhere_on_the_path_is_not_installed() {
    let home = link_test_kit::TempDir::new("module-add-path");
    let (own, elsewhere) = (home.join("own"), home.join("elsewhere"));
    for dir in [&own, &elsewhere] {
        std::fs::create_dir_all(dir).unwrap();
    }
    let lnk = own.join("lnk");
    link_test_kit::link_program(&link_test_kit::programs().join("lnk"), &lnk).unwrap();
    link_test_kit::write_program(&elsewhere.join("lnk-measure"), "#!/bin/sh\nexit 0\n").unwrap();
    let path = std::env::join_paths(std::iter::once(elsewhere.to_path_buf()).chain(
        std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()),
    ))
    .unwrap();
    let mut dry = link_test_kit::env::command(&lnk, &home);
    let output = dry
        .args(["module", "add", "--dry", "measure"])
        .env("PATH", path)
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success(),
        "{said}{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(said.lines().any(|line| line == "measure"), "{said}");
}

/// The groups of each `lnk <group> ...` in `code` whose group is a
/// string: `lnk().args(["box", ...])`, `lnk().arg("bucket")`, or a
/// command made by `lnk()` and given its group in a later line.
fn groups_run(code: &str) -> Vec<String> {
    // Tests run what they like.
    let code = code.split("#[cfg(test)]").next().unwrap_or_default();
    let group_at = |rest: &str| -> Option<String> {
        let rest = rest.trim_start();
        let rest = rest
            .strip_prefix(".args(")
            .or_else(|| rest.strip_prefix(".arg("))?
            .trim_start();
        let rest = rest.strip_prefix('[').unwrap_or(rest).trim_start();
        let word: String = rest
            .strip_prefix('"')?
            .chars()
            .take_while(|c| c.is_ascii_lowercase() || *c == '-')
            .collect();
        (!word.is_empty()).then_some(word)
    };
    // What link_core runs for a module that calls it.
    let mut found: Vec<String> = code
        .matches("cloud::account(")
        .map(|_| "cloud".to_string())
        .collect();
    for (at, _) in code.match_indices("::lnk()") {
        let after = &code[at + "::lnk()".len()..];
        if let Some(group) = group_at(after) {
            found.push(group);
            continue;
        }
        // `let mut start = link_core::lnk();`, then `start.args([...])`.
        let line = code[..at].rsplit('\n').next().unwrap_or_default();
        let Some(name) = line
            .trim_start()
            .strip_prefix("let ")
            .map(|l| l.trim_start_matches("mut "))
            .and_then(|l| l.split([' ', '=', ':']).next())
            .filter(|n| !n.is_empty())
        else {
            continue;
        };
        let window: String = after.chars().take(1500).collect();
        if let Some(group) = window
            .match_indices(name)
            .find_map(|(i, _)| group_at(&window[i + name.len()..]))
        {
            found.push(group);
        }
    }
    found
}

/// Every `lnk <group>` a module runs is its own, one it needs, or one
/// a feature of it needs ([`super::needs_when`]): none it runs
/// unsaid, so none is a second command to find. And each feature's
/// need is still run.
#[test]
fn every_group_a_module_runs_is_declared() {
    let own = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let mut directories = vec![own.clone()];
    if let Some(paths) = std::env::var_os("LNK_COMPONENTS") {
        directories.extend(
            std::env::split_paths(&paths)
                .filter(|path| !path.as_os_str().is_empty())
                .map(|path| own.join("../..").join(path)),
        );
    }
    let mut packages = Vec::new();
    for directory in directories {
        let output = link_test_kit::cargo()
            .args([
                "metadata",
                "--offline",
                "--no-deps",
                "--format-version",
                "1",
            ])
            .current_dir(directory)
            .output()
            .unwrap();
        assert!(output.status.success());
        let metadata: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        packages.extend(metadata["packages"].as_array().unwrap().iter().cloned());
    }
    let mut checked = 0;
    for (module, _) in super::MODULES.iter() {
        let package = packages
            .iter()
            .find(|p| {
                p["targets"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|t| t["name"] == format!("lnk-{module}"))
            })
            .unwrap();
        let dir = std::path::Path::new(package["manifest_path"].as_str().unwrap())
            .parent()
            .unwrap()
            .join("src");
        if !dir.is_dir() {
            continue;
        }
        let mut run = Vec::new();
        let mut files = vec![dir];
        while let Some(path) = files.pop() {
            if path.is_dir() {
                files.extend(std::fs::read_dir(&path).unwrap().map(|e| e.unwrap().path()));
            } else if path.extension().is_some_and(|e| e == "rs") {
                run.extend(groups_run(&std::fs::read_to_string(&path).unwrap()));
            }
        }
        let declared = super::with_needs(&[module]).unwrap();
        let mut used = Vec::new();
        for group in run {
            let Some((_, of)) = super::GROUPS.iter().find(|(g, _)| *g == group) else {
                // The core's own: `lnk module`, `lnk upgrade`.
                continue;
            };
            used.push(*of);
            assert!(
                of == module || declared.contains(of) || super::needs_when(module).contains(of),
                "the {module} module runs `lnk {group}`, the {of} module's, which neither \
                 needs() nor needs_when() declares"
            );
        }
        checked += 1;
    }
    assert!(checked > 15, "only {checked} modules read");
}

#[test]
fn a_group_is_read_from_each_way_a_command_is_made() {
    let code = r#"
        link_core::lnk().args(["box", "list"]);
        crate::lnk()
            .arg("bucket")
            .args(args);
        let mut start = link_core::lnk();
        start.args(["sandbox", "run"]);
        link_core::lnk().args(words);
        #[cfg(test)]
        link_core::lnk().arg("storage");
    "#;
    assert_eq!(groups_run(code), ["box", "bucket", "sandbox"]);
}

/// Removal takes required consumers, never optional recommendations.
#[test]
fn removing_a_module_takes_what_needs_it() {
    for (module, _) in MODULES.iter() {
        let removed = with_dependents(&[module]);
        assert_eq!(removed.last(), Some(module));
        for (consumer, _) in MODULES.iter() {
            assert_eq!(
                removed.contains(consumer),
                with_needs(&[consumer]).unwrap().contains(module),
                "removing {module} must take required dependents only: {consumer}"
            );
        }
    }
}

#[test]
fn choices_by_number_or_name() {
    for (i, (name, _, _, _)) in USES.iter().enumerate() {
        assert_eq!(picks(&[name]).unwrap(), vec![i]);
        assert_eq!(picks(&[&(i + 1).to_string()]).unwrap(), vec![i]);
    }
    assert_eq!(picks(&["1,1"]).unwrap(), vec![0]);
    assert!(picks(&["0"]).is_err());
    assert!(picks(&[&(USES.len() + 1).to_string()]).is_err());
    assert!(picks(&["__unknown_choice__"]).is_err());
}

#[test]
fn required_components_precede_their_owner() {
    for (module, _) in MODULES.iter() {
        let closure = with_needs(&[module]).unwrap();
        assert_eq!(closure.last(), Some(module));
        let required = link_component::requirements::required(
            &registry::REGISTRY,
            module,
            None,
            &std::collections::BTreeMap::new(),
            &link_component::requirements::Environment::here(),
        )
        .unwrap();
        for required in required.modules.iter().filter(|p| *p != module) {
            assert!(closure.iter().position(|p| p == required).unwrap() < closure.len() - 1);
        }
    }
    assert!(with_needs(&["__unknown_component__"]).is_err());
}

/// With Homebrew's `lnk`, the Next changes something: it upgrades it.
#[test]
fn a_homebrew_installs_next_is_one_that_changes_it() {
    let report = homebrews();
    let commands: Vec<String> = report.next.0.iter().map(|n| n.command.text()).collect();
    assert_eq!(commands, ["brew upgrade lnk"]);
}
