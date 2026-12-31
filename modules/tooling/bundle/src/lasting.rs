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
    post_quantum: String,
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
    assert_eq!(
        link_core::release::ml_dsa_message(b"<SHA256SUMS>"),
        reader.post_quantum.as_bytes()
    );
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
    // Every released lnk is built to require both signatures.
    for file in [release::advisories::ASSET, release::ML_DSA_SIG] {
        assert!(reader.files.iter().any(|f| f == file), "no {file}");
    }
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

/// A release sealed with the tests' keys, laid out as Link's releases are.
struct Sealed {
    root: link_test_kit::TempDir,
    /// The release's own folder.
    dist: std::path::PathBuf,
    /// The programs' archives.
    archives: Vec<String>,
}

/// The version of a [`Sealed`] release.
const SEALED: &str = "1.2.3";

/// A release's files besides the programs' archives, which go to the
/// agents' repository.
const AGENTS: [&str; 3] = [
    "link-vibe-coder.tar.gz",
    "link-vibe-coder.svg",
    "agents.json",
];

impl Sealed {
    /// None, and the test skips, where `ssh-keygen` isn't installed.
    fn new(name: &str, reader: &Reader) -> Option<Sealed> {
        // ssh-keygen has no flag that only answers, so it's found by name.
        if !link_test_kit::gate::program("sh", &["-c", "command -v ssh-keygen"]) {
            return None;
        }
        let root = link_test_kit::TempDir::new(name);
        let fixtures = public().join("packages/test-kit/fixtures");
        let [secret, ml_dsa_secret] =
            ["test-release-key", "test-release-ml-dsa-secret"].map(|key| {
                let kept = root.join(key);
                std::fs::copy(fixtures.join(key), &kept).unwrap();
                std::fs::set_permissions(
                    &kept,
                    std::os::unix::fs::PermissionsExt::from_mode(0o600),
                )
                .unwrap();
                kept
            });
        let public_line = std::fs::read_to_string(fixtures.join("test-release-key.pub")).unwrap();
        let signer = super::seal::Signer {
            name: "test".into(),
            lines: format!(
                "{0} namespaces=\"{0}\" {1}\n",
                reader.namespace,
                public_line.trim()
            ),
            ml_dsa: std::fs::read_to_string(fixtures.join("test-release-ml-dsa")).unwrap(),
            secret: None,
            ml_dsa_secret: None,
            made: false,
        };
        let dist = root.join(reader.folders[0].replace("<version>", SEALED));
        std::fs::create_dir_all(&dist).unwrap();
        let archives: Vec<String> = reader
            .targets
            .iter()
            .flat_map(|target| ["lnk", "lnk-agent"].map(|program| super::asset(program, target)))
            .collect();
        for name in archives.iter().map(String::as_str).chain(AGENTS) {
            std::fs::write(dist.join(name), format!("{name}\n")).unwrap();
        }
        super::seal::seal(
            &dist,
            &super::seal::Seal {
                version: SEALED,
                releases: Some("github://example/builds"),
                commit: "0123456789ab",
                public: &public(),
                signer: &signer,
                secret: &secret,
                ml_dsa_secret: &ml_dsa_secret,
                files: &[],
            },
        )
        .unwrap();
        Some(Sealed {
            root,
            dist,
            archives,
        })
    }
}

/// The release in `folder`, opened as a released `lnk` opens it: trusting
/// a signer by both its keys. With it, the version it says it is.
fn opened(
    at: &link_core::release::Source,
) -> anyhow::Result<(link_core::release::Release, Option<String>)> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(async {
            let signers = link_test_kit::release::signers();
            let release = link_core::release::Release::open(at, &signers).await?;
            let said = release.version().await?.map(|version| version.to_string());
            Ok((release, said))
        })
}

/// A sealed release, laid out as Link's releases are, is opened by the
/// updater: both its signatures verify, it says its version, and it lists
/// each file and archive 0.0.1 reads, each line of its sums in the
/// recorded shape.
#[test]
fn a_sealed_release_is_what_the_oldest_reads() {
    let reader = reader();
    let Some(sealed) = Sealed::new("bundle-lasting", &reader) else {
        return;
    };
    let (root, dist) = (&sealed.root, &sealed.dist);
    for file in &reader.files {
        assert!(dist.join(file).is_file(), "the seal writes no {file}");
    }
    let installer = std::fs::read_to_string(dist.join("install.sh")).unwrap();
    assert!(installer.contains("RELEASES='github://example/builds'"));
    assert!(installer.contains(&format!("version=${{LNK_VERSION:-{SEALED}}}")));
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
    std::os::unix::fs::symlink(dist, &latest).unwrap();
    let source: link_core::release::Source = format!("file://{}", root.display()).parse().unwrap();
    let asked: link_version::Version = SEALED.parse().unwrap();
    for asking in [Some(&asked), None] {
        let at = link_core::release::base(&source, asking).unwrap();
        let (release, said) = opened(&at).unwrap();
        assert_eq!(said.as_deref(), Some(SEALED));
        for name in reader.files.iter().filter(|f| !f.starts_with("SHA256SUMS")) {
            assert!(release.has(name), "the sealed release lists no {name}");
        }
        for archive in &sealed.archives {
            assert!(
                release.has(archive),
                "the sealed release lists no {archive}"
            );
        }
    }
}

/// The script the release workflow publishes a sealed bundle with.
fn publishing() -> String {
    let text = workflow();
    let step = &text[text.find("- name: Publish v").expect("the publish step")..];
    let (_, script) = step.split_once("run: |\n").expect("the step's script");
    script
        .lines()
        .take_while(|line| line.trim().is_empty() || line.starts_with("          "))
        .map(|line| format!("{}\n", line.get(10..).unwrap_or_default()))
        .collect()
}

/// A `gh` that keeps each release in a folder, `<repository>/<tag>`, and
/// refuses one that exists, as GitHub does. It makes one as a draft first,
/// in `<repository>/drafts`, and is cut off there on the repository
/// `$CUT` names; it refuses the one `$REFUSES` names outright.
const GH: &str = r#"#!/bin/sh
[ "$1" = release ] || exit 2
does=$2
if [ "$does" = list ]; then
    [ "$3" = -R ] || exit 2
    case "$*" in *--json*tagName,isDraft*) ;; *) exit 2 ;; esac
    for at in "$PUBLISHED/$4/drafts/"*; do [ ! -d "$at" ] || echo true; done
    [ ! -d "$PUBLISHED/$4/v$VERSION" ] || echo false
    exit
fi
[ "$4" = -R ] || exit 2
at=$PUBLISHED/$5/$3 drafts=$PUBLISHED/$5/drafts
case $does in
download)
    [ "$6 $7 $8" = "-p SHA256SUMS -O" ] || exit 2
    cp "$at/SHA256SUMS" "$9" ;;
delete)
    [ "$6" = --yes ] || exit 2
    if [ -d "$at" ]; then rm -r "$at"; exit; fi
    set -- "$drafts"/*
    rm -r "$1" ;;
create)
    [ "$5" != "${REFUSES:-}" ] || { echo 'HTTP 403' >&2; exit 1; }
    [ ! -d "$at" ] || { echo 'a release with the same tag name already exists' >&2; exit 1; }
    repository=$5 draft=$drafts/$$
    mkdir -p "$draft"
    shift 5
    for file; do
        [ -f "$file" ] || continue
        cp "$file" "$draft/"
        [ "$repository" != "${CUT:-}" ] || { echo 'connection reset' >&2; exit 1; }
    done
    mv "$draft" "$at" ;;
*) exit 2 ;;
esac
"#;

/// Publishes `sealed` as the release workflow does, with [`GH`] failing
/// on a repository as `fails` says, by its variable: whether it finished,
/// and what it said.
fn publish(sealed: &Sealed, fails: Option<(&str, &str)>) -> (bool, String) {
    let root = &sealed.root;
    let bin = root.join("bin");
    if !bin.exists() {
        std::fs::create_dir(&bin).unwrap();
        std::fs::create_dir(root.join("runner")).unwrap();
        link_test_kit::write_program(&bin.join("gh"), GH).unwrap();
        // Where the sealed bundle is downloaded to.
        std::os::unix::fs::symlink(root.join("."), root.join("bundle")).unwrap();
    }
    let output = link_test_kit::env::command("bash", root)
        .args(["-e", "-c", &publishing()])
        .current_dir(root)
        .env("PATH", format!("{}:/usr/bin:/bin", bin.display()))
        .env("PUBLISHED", root.join("published"))
        .envs(fails)
        .env("RUNNER_TEMP", root.join("runner"))
        .env("VERSION", SEALED)
        .env("RELEASES_REPO", "releases")
        .env("AGENTS_REPO", "agents")
        .env("GITHUB_REPOSITORY", "example/link")
        .env("GITHUB_SHA", "0123456789ab")
        .output()
        .unwrap();
    let said = [output.stdout, output.stderr].concat();
    (
        output.status.success(),
        String::from_utf8_lossy(&said).into_owned(),
    )
}

/// What `repository` has published, opened as [`opened`] does.
fn published(
    sealed: &Sealed,
    repository: &str,
) -> anyhow::Result<(link_core::release::Release, Option<String>)> {
    let folder = sealed
        .root
        .join(format!("published/{repository}/v{SEALED}"));
    opened(&format!("file://{}", folder.display()).parse().unwrap())
}

/// Each repository a release is published on holds every file its reader
/// asks for before it takes anything from it: the sums, both signatures
/// and the version, then what it came for.
#[test]
fn each_published_release_holds_what_its_reader_asks_for() {
    if !link_test_kit::gate::installed("bash") {
        return;
    }
    let Some(sealed) = Sealed::new("bundle-published", &reader()) else {
        return;
    };
    let (finished, told) = publish(&sealed, None);
    assert!(finished, "{told}");
    for (repository, holds) in [
        ("releases", sealed.archives.clone()),
        ("agents", AGENTS.map(String::from).to_vec()),
    ] {
        let (release, said) =
            published(&sealed, repository).unwrap_or_else(|err| panic!("{repository}: {err:#}"));
        assert_eq!(said.as_deref(), Some(SEALED), "{repository}");
        for name in holds {
            assert!(release.has(&name), "{repository} lists no {name}");
            let at = format!("published/{repository}/v{SEALED}/{name}");
            assert!(sealed.root.join(at).is_file(), "{repository} has no {name}");
        }
    }
}

/// A publish that failed on either repository is finished by the next run
/// of the same job, and Link's own release, which says the version is
/// out, never comes before the agents'.
#[test]
fn a_failed_publish_is_finished_by_the_next() {
    if !link_test_kit::gate::installed("bash") {
        return;
    }
    let refused = ["agents", "releases"]
        .into_iter()
        .flat_map(|repository| [("REFUSES", repository), ("CUT", repository)]);
    for refused in refused {
        let Some(sealed) = Sealed::new("bundle-resumed", &reader()) else {
            return;
        };
        let (finished, told) = publish(&sealed, Some(refused));
        assert!(!finished, "{refused:?}, yet it finished: {told}");
        assert!(
            published(&sealed, "releases").is_err(),
            "{refused:?}, yet the version is marked released"
        );
        let (finished, told) = publish(&sealed, None);
        assert!(finished, "after {refused:?}: {told}");
        for repository in ["agents", "releases"] {
            published(&sealed, repository)
                .unwrap_or_else(|err| panic!("{refused:?}, {repository}: {err:#}"));
            let drafts = sealed.root.join(format!("published/{repository}/drafts"));
            let left = std::fs::read_dir(drafts).unwrap().count();
            assert_eq!(left, 0, "{refused:?}, {repository}: a draft is left");
        }
        // Again, and nothing changes.
        let (finished, told) = publish(&sealed, None);
        assert!(finished, "{told}");
    }
}

/// A release already out that another build made is never passed over for
/// this one's: the publish stops before anything goes beside it, saying
/// which and how it's taken away.
#[test]
fn another_builds_release_stops_the_publish() {
    if !link_test_kit::gate::installed("bash") {
        return;
    }
    for repository in ["agents", "releases"] {
        let Some(sealed) = Sealed::new("bundle-another", &reader()) else {
            return;
        };
        let another = sealed
            .root
            .join(format!("published/{repository}/v{SEALED}"));
        std::fs::create_dir_all(&another).unwrap();
        std::fs::write(another.join("SHA256SUMS"), "another build's").unwrap();
        let (finished, told) = publish(&sealed, None);
        assert!(!finished, "{told}");
        assert!(
            told.contains(&format!(
                "gh release delete v{SEALED} -R {repository} --cleanup-tag"
            )),
            "{told}"
        );
        let others = ["agents", "releases"]
            .into_iter()
            .filter(|r| *r != repository);
        for other in others {
            assert!(
                published(&sealed, other).is_err(),
                "{other} went out: {told}"
            );
        }
    }
}
