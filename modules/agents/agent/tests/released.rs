//! `lnk agent create <name> --from <agent>` here: the agent's archive read
//! from a release of Local Link's agents, served on this machine and signed
//! with the tests' release key, and checked before anything of it is read.

use std::path::Path;
use std::process::Output;

use link_test_kit::{TempDir, env, release};

/// The agents' archives a test release holds: Vibe Coder, an agent, and
/// Executive Suite, a team, each packed from its folder as a release
/// packs it.
fn archives(dir: &Path) -> Vec<(String, Vec<u8>)> {
    let agents = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../agents/readymade");
    ["vibe-coder", "executive-suite"]
        .iter()
        .map(|folder| {
            let name = format!("link-{folder}.tar.gz");
            let archive = dir.join(&name);
            link_archive::pack(&agents.join(folder), &archive).unwrap();
            (name, std::fs::read(&archive).unwrap())
        })
        .collect()
}

/// A home, and a release of the agents served for it; none, and the test
/// skips, where `ssh-keygen`, which signs the release, isn't installed.
fn serving(test: &str) -> Option<(TempDir, release::Releases)> {
    let home = TempDir::new(&format!("released-{test}"));
    std::fs::create_dir_all(home.join(".lnk")).unwrap();
    let packed = archives(&home);
    let assets: Vec<(&str, &[u8])> = packed
        .iter()
        .map(|(name, bytes)| (name.as_str(), bytes.as_slice()))
        .collect();
    let releases = release::serve_with(test, &[], &assets)?;
    Some((home, releases))
}

/// `lnk agent <args>` in `home`, reading the agents from `releases`.
fn lnk(home: &Path, releases: &release::Releases, args: &[&str]) -> Output {
    env::command(env!("CARGO_BIN_EXE_lnk-agent"), home)
        .envs(releases.env())
        .args(args)
        .stdin(std::process::Stdio::null())
        .output()
        .unwrap()
}

fn refused(output: &Output) -> String {
    let said = String::from_utf8_lossy(&output.stdout).into_owned()
        + &String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success(), "{said}");
    said
}

/// A name the release doesn't hold is refused before anything is read,
/// and the refusal names every agent the signed release holds.
#[test]
fn a_name_the_release_lacks_lists_the_agents_it_holds() {
    let Some((home, releases)) = serving("lacks") else {
        return;
    };
    let said = refused(&lnk(
        &home,
        &releases,
        &["create", "work", "--from", "writer"],
    ));
    assert!(
        said.contains("Local Link makes no agent named writer"),
        "{said}"
    );
    assert!(said.contains("executive-suite, vibe-coder"), "{said}");
    assert!(!home.join("Link/Safe/Agents/work").exists());
}

/// A team's archive, read and checked, is never imported as one agent:
/// the refusal names the import that brings the team in whole.
#[test]
fn a_team_is_refused_with_the_import_that_brings_it_whole() {
    let Some((home, releases)) = serving("team") else {
        return;
    };
    let said = refused(&lnk(
        &home,
        &releases,
        &["create", "work", "--from", "executive-suite"],
    ));
    assert!(said.contains("is a team of agents"), "{said}");
    assert!(
        said.contains("lnk archive import link-executive-suite.tar.gz"),
        "{said}"
    );
    assert!(!home.join("Link/Safe/Agents/work").exists());
}

/// An archive whose bytes aren't the ones the signed checksum list names
/// is refused, and nothing of it is imported.
#[test]
fn an_archive_unlike_its_signed_checksum_is_refused() {
    let Some((home, releases)) = serving("tampered") else {
        return;
    };
    std::fs::write(
        releases.root.join("latest/download/link-vibe-coder.tar.gz"),
        b"not the archive the release signed",
    )
    .unwrap();
    let said = refused(&lnk(
        &home,
        &releases,
        &["create", "work", "--from", "vibe-coder"],
    ));
    assert!(
        said.contains("checksum mismatch for link-vibe-coder.tar.gz"),
        "{said}"
    );
    assert!(!home.join("Link/Safe/Agents/work").exists());
    assert!(!home.join("Link/Agents/work").exists());
}
