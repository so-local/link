//! Every release keeps what 0.0.1, the oldest release that lasts, reads
//! of it, as `oldest-reader.toml` records: the release workflow publishes
//! it where 0.0.1 looks, the seal writes and signs the files 0.0.1
//! verifies, and each program's archive keeps its name. Until 0.0.1 is
//! out, this build's own reader is held to the record too, so the record
//! is what 0.0.1 really reads.

use std::path::Path;

use serde::Deserialize;

/// What 0.0.1 reads of a later release.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Reader {
    release: String,
    repository: String,
    tag: String,
    folders: Vec<String>,
    files: Vec<String>,
    namespace: String,
    sums: String,
    core: String,
    module: String,
    targets: Vec<String>,
}

fn reader() -> Reader {
    toml::from_str(include_str!("oldest-reader.toml")).expect("oldest-reader.toml")
}

/// The version the workspace is, as three numbers.
fn numbers(version: &str) -> (u64, u64, u64) {
    let core = version.split(['-', '+']).next().unwrap();
    let mut parts = core.split('.').map(|part| part.parse::<u64>().unwrap());
    let mut next = || parts.next().unwrap();
    (next(), next(), next())
}

fn public() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..")
}

/// The public release workflow `release.yml`.
fn workflow() -> String {
    let path = public().join(".github/workflows/release.yml");
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("reading {}: {e}", path.display()))
}

/// The job `name` of a workflow's text, up to the next job.
fn job<'a>(text: &'a str, name: &str) -> &'a str {
    let start = text
        .find(&format!("\n  {name}:\n"))
        .unwrap_or_else(|| panic!("release.yml has no {name} job"));
    let rest = &text[start + 1..];
    let end = rest
        .match_indices("\n  ")
        .map(|(at, _)| at)
        .find(|&at| {
            let line = rest[at + 3..].lines().next().unwrap_or("");
            !line.starts_with([' ', '#']) && line.ends_with(':')
        })
        .unwrap_or(rest.len());
    &rest[..end]
}

/// The release workflow publishes every file of the sealed bundle that
/// isn't a readymade agent's on Link's releases, tagged as 0.0.1 looks
/// for it and marked the latest, for every target 0.0.1 knows.
#[test]
fn the_release_workflow_publishes_what_and_where_the_oldest_reads() {
    let reader = reader();
    let text = workflow();
    assert!(
        text.contains(&format!("RELEASES_REPO: {}\n", reader.repository)),
        "release.yml no longer publishes on {}",
        reader.repository
    );
    let tag = reader.tag.replace("<version>", "$VERSION");
    let publish = job(&text, "publish");
    assert!(
        publish.contains("dist=bundle/download/v$VERSION"),
        "the publish job no longer reads the sealed bundle's release folder"
    );
    let create = format!("gh release create \"{tag}\" -R \"$RELEASES_REPO\" --latest");
    let at = publish
        .find(&create)
        .unwrap_or_else(|| panic!("the publish job never runs {create}"));
    let command: String = publish[at..]
        .lines()
        .take_while(|line| !line.trim().is_empty())
        .scan(true, |going, line| {
            let this = going.then_some(line);
            *going = line.trim_end().ends_with('\\');
            this
        })
        .collect();
    assert!(
        command.trim_end().ends_with("\"${programs[@]}\""),
        "Link's release no longer takes every program and file: {command}"
    );
    // The agents' pattern takes none of what 0.0.1 reads from Link's
    // releases.
    let pattern = "link-*.tar.gz | link-*.svg | link-*.png | agents.json)";
    assert!(
        publish.contains(pattern),
        "the publish job sorts the readymade agents' files by another pattern: hold it here"
    );
    for name in reader.files.iter().chain([&reader.core, &reader.module]) {
        assert!(
            !name.starts_with("link-") && name != "agents.json",
            "{name} would go to the agents' repository"
        );
    }
    let bundle = job(&text, "bundle");
    let targets = bundle
        .lines()
        .find_map(|line| line.trim().strip_prefix("targets: "))
        .expect("the bundle job names its targets");
    let built: Vec<&str> = targets.split_whitespace().collect();
    for target in &reader.targets {
        assert!(
            built.contains(&target.as_str()),
            "the release no longer builds {target}, which 0.0.1 installs on"
        );
    }
}

/// Each program's archive keeps the name 0.0.1 asks for, and the seal
/// signs in its namespace.
#[test]
fn each_archive_keeps_the_name_the_oldest_asks_for() {
    let reader = reader();
    assert_eq!(super::NAMESPACE, reader.namespace);
    for target in &reader.targets {
        assert_eq!(
            super::asset("lnk", target),
            reader.core.replace("<target>", target)
        );
        assert_eq!(
            super::asset("lnk-agent", target),
            reader
                .module
                .replace("<module>", "agent")
                .replace("<target>", target)
        );
    }
}

/// Until 0.0.1 is out, this build's own reader is 0.0.1's: it looks
/// where the record says, for the files it says, by the names it says.
#[test]
fn until_the_oldest_is_out_this_reader_is_the_record() {
    let reader = reader();
    if numbers(env!("CARGO_PKG_VERSION")) > numbers(&reader.release) {
        return;
    }
    use link_core::release;
    assert_eq!(release::NAMESPACE, reader.namespace);
    assert_eq!(
        release::LINK_RELEASES,
        format!("https://github.com/{}/releases", reader.repository)
    );
    let source: release::Source = release::LINK_RELEASES.parse().unwrap();
    let version: link_version::Version = "1.2.3".parse().unwrap();
    let folders = [
        release::base(&source, Some(&version)).unwrap(),
        release::base(&source, None).unwrap(),
    ];
    for (folder, recorded) in folders.iter().zip(&reader.folders) {
        let recorded = recorded.replace("<version>", "1.2.3");
        assert_eq!(
            folder.to_string(),
            format!("{}/{recorded}", release::LINK_RELEASES)
        );
    }
    assert!(reader.files.iter().any(|f| f == release::advisories::ASSET));
    for target in &reader.targets {
        assert_eq!(
            release::archive::asset(release::archive::CORE, target),
            reader.core.replace("<target>", target)
        );
    }
    assert!(
        reader
            .targets
            .iter()
            .any(|t| t == release::target().unwrap())
    );
}

/// A sealed release, laid out as Link's releases are, is opened by the
/// updater: its signature verifies, it says its version, and it lists
/// each file and archive 0.0.1 reads, each line of its sums in the
/// recorded shape.
#[test]
fn a_sealed_release_is_what_the_oldest_reads() {
    // ssh-keygen has no flag that only answers, so it's found by name.
    if !link_test_kit::gate::program("sh", &["-c", "command -v ssh-keygen"]) {
        return;
    }
    let reader = reader();
    let root = link_test_kit::TempDir::new("bundle-lasting");
    let fixtures = public().join("packages/test-kit/fixtures");
    let secret = root.join("secret");
    std::fs::copy(fixtures.join("test-release-key"), &secret).unwrap();
    std::fs::set_permissions(&secret, std::os::unix::fs::PermissionsExt::from_mode(0o600)).unwrap();
    let public_line = std::fs::read_to_string(fixtures.join("test-release-key.pub")).unwrap();
    let lines = format!(
        "{0} namespaces=\"{0}\" {1}\n",
        reader.namespace,
        public_line.trim()
    );
    let ml_dsa_secret = root.join("ml-dsa-secret");
    std::fs::copy(fixtures.join("test-release-ml-dsa-secret"), &ml_dsa_secret).unwrap();
    std::fs::set_permissions(
        &ml_dsa_secret,
        std::os::unix::fs::PermissionsExt::from_mode(0o600),
    )
    .unwrap();
    let signer = super::seal::Signer {
        name: "test".into(),
        lines: lines.clone(),
        ml_dsa: std::fs::read_to_string(fixtures.join("test-release-ml-dsa")).unwrap(),
        secret: None,
        ml_dsa_secret: None,
        made: false,
    };
    let version = "1.2.3";
    let dist = root.join(reader.folders[0].replace("<version>", version));
    std::fs::create_dir_all(&dist).unwrap();
    let mut archives = Vec::new();
    for target in &reader.targets {
        for program in ["lnk", "lnk-agent"] {
            let name = super::asset(program, target);
            std::fs::write(dist.join(&name), format!("{name}\n")).unwrap();
            archives.push(name);
        }
    }
    super::seal::seal(
        &dist,
        &super::seal::Seal {
            version,
            commit: "0123456789ab",
            public: &public(),
            signer: &signer,
            secret: &secret,
            ml_dsa_secret: &ml_dsa_secret,
            files: &[],
        },
    )
    .unwrap();
    let sums = std::fs::read_to_string(dist.join("SHA256SUMS")).unwrap();
    let (hash, name) = reader.sums.split_once("<name>").unwrap();
    let gap = hash.trim_start_matches("<sha256>");
    for line in sums.lines() {
        let (sum, named) = line.split_once(gap).unwrap();
        assert!(
            sum.len() == 64
                && sum
                    .bytes()
                    .all(|b| b.is_ascii_digit() || b.is_ascii_lowercase()),
            "{line}"
        );
        assert!(name.is_empty() && !named.contains(' '), "{line}");
    }
    let latest = root.join(&reader.folders[1]);
    std::fs::create_dir_all(latest.parent().unwrap()).unwrap();
    std::os::unix::fs::symlink(&dist, &latest).unwrap();
    let source: link_core::release::Source = format!("file://{}", root.display()).parse().unwrap();
    let asked: link_version::Version = version.parse().unwrap();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    for asking in [Some(&asked), None] {
        let at = link_core::release::base(&source, asking).unwrap();
        let release = runtime
            .block_on(link_core::release::Release::open(&at, &lines))
            .unwrap();
        let said = runtime.block_on(release.version()).unwrap();
        assert_eq!(said.map(|v| v.to_string()).as_deref(), Some(version));
        for name in reader.files.iter().filter(|f| !f.starts_with("SHA256SUMS")) {
            assert!(release.has(name), "the sealed release lists no {name}");
        }
        for archive in &archives {
            assert!(
                release.has(archive),
                "the sealed release lists no {archive}"
            );
        }
    }
}
