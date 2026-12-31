use super::*;
mod homecoming;
mod states;
mod streams;
mod switches;
use super::archiving::{add, add_paths};
use super::indexes::index_from;
use super::landing::seed_files;
use super::receiving::{
    described_here, merge, put_connections, read_manifest, receive_in, remove_staging,
    service_after,
};
use super::restoring::{move_paths, remove_stale_restores};
use streams::signal;

/// Counts what each test's thread holds, for the tests of what streams.
#[global_allocator]
static COUNTED: link_test_kit::allocated::Counted = link_test_kit::allocated::Counted;

/// A folder of the test's own, removed when it's dropped, the test
/// failed or not.
fn temp(name: &str) -> link_test_kit::TempDir {
    link_test_kit::TempDir::new(&format!("transfer-{name}"))
}

/// A workspace in this machine's home (`[run] files`) travels by its
/// place in a home, read in the home of the machine it lands on; one
/// elsewhere stays as it is.
#[test]
fn a_workspace_in_this_home_travels_by_its_place_in_a_home() {
    let home = link_files::home_dir();
    let with = |files: std::path::PathBuf| link_agent_spec::Spec {
        run: Some(link_agent_spec::Run {
            files: Some(files),
            ..Default::default()
        }),
        ..Default::default()
    };
    let sent = portable(with(home.join("work/g")));
    let files = sent.run.unwrap().files.unwrap();
    assert_eq!(files, std::path::Path::new("~/work/g"));
    assert_eq!(workspace_here(&files), home.join("work/g"));
    let elsewhere = std::path::PathBuf::from("/srv/shared/work");
    let kept = portable(with(elsewhere.clone()));
    assert_eq!(kept.run.unwrap().files.unwrap(), elsewhere);
    assert_eq!(workspace_here(&elsewhere), elsewhere);
}
