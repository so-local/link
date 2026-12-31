//! Every Next the bundle module's commands give is one its
//! `actions.toml` declares, which a debug build checks as it runs.

use link_format::Command as Typed;

/// Its declared `next` or `fail` for `typed`, from the Next graph the
/// program itself reads.
fn declared(typed: &str, failed: bool) -> Vec<String> {
    let (_, next, fail) = link_bundle::cli::NEXTS
        .iter()
        .find(|(command, _, _)| *command == typed)
        .unwrap_or_else(|| panic!("{typed} declares no Nexts"));
    let list = if failed { fail } else { next };
    list.iter().map(|c| c.to_string()).collect()
}

fn assert_declared(next: &link_format::Next, templates: &[String], typed: &Typed) {
    assert!(!next.0.is_empty());
    for suggestion in &next.0 {
        assert!(
            link_format::nexts::declares(templates, &suggestion.command, typed),
            "{} gives {}, not among {templates:?}",
            typed.text(),
            suggestion.command.text()
        );
    }
}

fn made(bin: Option<std::path::PathBuf>) -> link_bundle::make::Made {
    link_bundle::make::Made {
        name: "link-0.1.0-dev".to_string(),
        out: std::path::PathBuf::from("bundle"),
        version: "0.1.0-dev".to_string(),
        assets: Vec::new(),
        signed: true,
        bin,
    }
}

#[test]
fn a_made_bundle_gives_only_nexts_create_declares() {
    let typed = link_format::cmd!("lnk bundle create");
    let templates = declared("lnk bundle create", false);
    // A bundle holding this computer's programs, and one without.
    for bin in [Some(std::path::PathBuf::from("bundle/bin")), None] {
        assert_declared(&super::made_done(&made(bin)).next, &templates, &typed);
    }
}

/// A signer's name is one a person chose and its files are in their
/// folders: each is typed, so what leaves the machine stands in for it.
#[test]
fn a_shown_signer_is_a_name_and_its_folders_are_paths() {
    let shown = link_bundle::cli::Signer {
        name: "acme".into(),
        folder: "/srv/acme".into(),
        signers: "/srv/acme/signers".into(),
        line: "a line".into(),
        ml_dsa: "/srv/acme/ml-dsa.pub".into(),
        ml_dsa_line: "another".into(),
    };
    let block = link_format::Block::from(super::signer_fields(&shown));
    let mut shown = serde_json::to_value(&block).unwrap();
    link_format::scrub::Scrub::new(None, None, None).json(&mut shown);
    let shown = shown.to_string();
    assert!(!shown.contains("acme"), "{shown}");
    assert!(shown.contains("<signer 1>"), "{shown}");
    assert_eq!(shown.matches("<path>").count(), 3, "{shown}");
}

#[test]
fn a_bundle_named_twice_gives_only_nexts_create_declares() {
    let typed = link_format::cmd!("lnk bundle create");
    let templates = declared("lnk bundle create", true);
    assert_declared(&super::named_twice().next, &templates, &typed);
}

#[test]
fn the_shelf_gives_only_nexts_list_declares() {
    let typed = link_format::cmd!("lnk bundle list");
    let templates = declared("lnk bundle list", false);
    assert_declared(&super::listed_done().next, &templates, &typed);
}

/// The release's workflow, as the bundle crate's checkout holds it.
fn workflow(name: &str) -> String {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../.github/workflows")
        .join(name);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("reading {}: {e}", path.display()))
}

/// The seal job once ran `lnk-bundle create` with only `--from`, naming no
/// bundle, so the `link` bundle's `archives` were never read and the
/// release held no `link-<agent>.tar.gz`. Each `create` of the workflow
/// names the bundle (`given`, the built-in bundle or its spec file).
#[test]
fn every_create_of_the_bundle_workflow_names_its_bundle() {
    let text = workflow("bundle.yml");
    let mut seen = 0;
    for (at, _) in text.match_indices("lnk-bundle create") {
        seen += 1;
        let rest = &text[at..];
        let mut command = String::new();
        for line in rest.lines() {
            command.push_str(line);
            if !line.trim_end().ends_with('\\') {
                break;
            }
        }
        assert!(
            command.contains("\"${given[@]}\""),
            "this create names no bundle, so its `archives` are never packed: {command}"
        );
        let before = &text[..at];
        let step = &before[before.rfind("run: |").expect("a create runs in a step")..];
        assert!(
            step.contains("given="),
            "this create's step never sets `given`: {command}"
        );
    }
    assert!(seen >= 2, "the part and the seal each run create");
}

/// Each folder of `agents/readymade/` is an archive of the `link` bundle:
/// it names the folder, and each one packs as `link-<name>.tar.gz`.
#[test]
fn the_link_bundle_packs_every_readymade_folder() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let spec = std::fs::read_to_string("bundles/link.toml").unwrap();
    let spec: toml::Table = spec.parse().unwrap();
    let archives: Vec<_> = spec["archives"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a.as_str().unwrap().to_string())
        .collect();
    assert_eq!(archives, ["agents/readymade"]);
    let mut packed: Vec<String> = std::fs::read_dir(root.join(&archives[0]))
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|n| {
            root.join(&archives[0])
                .join(n)
                .join("archive.toml")
                .is_file()
        })
        .map(|n| format!("link-{n}.tar.gz"))
        .collect();
    packed.sort();
    for folder in std::fs::read_dir(root.join(&archives[0])).unwrap() {
        let folder = folder.unwrap();
        let name = folder.file_name().to_string_lossy().into_owned();
        if name == link_bundle::constants::JOBS {
            continue;
        }
        assert!(
            packed.contains(&format!("link-{name}.tar.gz")),
            "{name} has no archive.toml, so the release never packs it"
        );
    }
    assert!(packed.len() >= 6, "{packed:?}");
}

/// Readymade agents are released on their own repository, apart from
/// Link's programs: the publish job sends every `link-<agent>.tar.gz` to
/// `so-local/link-agents`, with the signed sums that prove them, and the
/// rest to Link's releases; every page naming an agent's download names
/// that repository's latest release.
#[test]
fn readymade_agents_are_published_on_their_own_repository() {
    let text = workflow("release.yml");
    assert!(
        text.contains("AGENTS_REPO: so-local/link-agents"),
        "release.yml names no agents repository"
    );
    let publish = &text[text.find("  publish:").expect("a publish job")..];
    assert!(
        publish.contains("-R \"$AGENTS_REPO\""),
        "the publish job never releases on the agents repository"
    );
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let mut pages = vec![root.join("README.md")];
    let readymade = root.join("agents");
    let mut stack = vec![readymade];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            match path.is_dir() {
                true => stack.push(path),
                false if path.extension().is_some_and(|e| e == "md") => pages.push(path),
                false => {}
            }
        }
    }
    for page in pages {
        let text = std::fs::read_to_string(&page).unwrap();
        assert!(
            !text.contains("so-local/link-releases"),
            "{} sends people to Link's releases for an agent",
            page.display()
        );
    }
}
