//! The copy of the labels beside Link's programs, which every run reads and
//! none writes: a run never reaches the settings file they come from.

use std::path::Path;

use link_untrusted::Labels;
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Copy {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    page: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    outside: Option<String>,
}

link_files::specification!(Copy, include_str!("labels.schema.toml"));

/// Brings the copy beside `program` in line with the settings, as a run
/// starts outside any sandbox: written where it differs, taken away where
/// no label is set, so a hand edit of the settings file takes too. Gives
/// the keys whose words Link won't use.
pub fn follow(program: &Path) -> anyhow::Result<Vec<&'static str>> {
    // A session with settings of its own has no say over the person's.
    let usual = link_files::try_home_dir()?.join(&link_files::layout::LAYOUT.roots.hidden);
    if link_files::try_installation_dir()? != usual {
        return Ok(Vec::new());
    }
    let labels = crate::folders::Settings::load()?.labels;
    let Some(at) = link_untrusted::copy_beside(program) else {
        return Ok(Vec::new());
    };
    let found = match std::fs::read_to_string(&at) {
        Ok(text) => link_untrusted::parsed(&text).ok(),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Some(Labels::default()),
        Err(err) => return Err(err.into()),
    };
    if found.as_ref() != Some(&labels) {
        let kept = match labels == Labels::default() {
            true => std::fs::remove_file(&at).map_err(anyhow::Error::from),
            false => publish(&labels, program),
        };
        // Inside a sandbox the programs are read only: the run outside,
        // which reads the settings, keeps the copy.
        kept.or_else(|err| match read_only(&err) {
            true => Ok(()),
            false => Err(err),
        })?;
    }
    Ok(refused(&labels))
}

/// The keys of `labels` whose words Link won't use.
pub fn refused(labels: &Labels) -> Vec<&'static str> {
    [("page", &labels.page), ("outside", &labels.outside)]
        .into_iter()
        .filter(|(_, set)| {
            set.as_deref().is_some_and(|set| {
                set != link_untrusted::NONE && link_untrusted::check(set).is_err()
            })
        })
        .map(|(key, _)| key)
        .collect()
}

fn read_only(err: &anyhow::Error) -> bool {
    err.chain()
        .filter_map(|cause| cause.downcast_ref::<std::io::Error>())
        .any(|err| err.kind() == std::io::ErrorKind::ReadOnlyFilesystem)
}

/// Writes `labels` beside `program`, one of Link's, whole or not at all.
pub fn publish(labels: &Labels, program: &Path) -> anyhow::Result<()> {
    use std::os::unix::fs::PermissionsExt as _;
    let at = link_untrusted::copy_beside(program)
        .ok_or_else(|| anyhow::anyhow!("{} has no folder above it", program.display()))?;
    let copy = Copy {
        page: labels.page.clone(),
        outside: labels.outside.clone(),
    };
    link_files::saved::write(&at, &copy)?;
    std::fs::set_permissions(&at, std::fs::Permissions::from_mode(0o644))?;
    Ok(())
}
