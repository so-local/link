//! The placeholder stage: what it's given, and the command line that runs
//! it (`lnk-sandbox placeholders`), which the sandbox program reads with
//! its generated parser.
use super::Paths;
use anyhow::Context;
use std::path::{Path, PathBuf};

/// What the placeholder stage is given: where it records what it holds, what
/// the sandbox's policy says of each path ([`Paths`], as JSON; None where
/// it's to mount nothing of a policy's), and the command it runs meanwhile.
pub struct Placeholders {
    pub dir: PathBuf,
    pub paths: Option<String>,
    pub command: Vec<String>,
}

/// What [`Placeholders`] holds, read.
pub(super) struct Parts {
    pub(super) dir: PathBuf,
    pub(super) paths: Option<Paths>,
    pub(super) command: Vec<String>,
}

impl Placeholders {
    pub(super) fn parts(self) -> anyhow::Result<Parts> {
        let paths = self.paths.map(|text| Paths::read(&text)).transpose();
        Ok(Parts {
            dir: self.dir,
            paths: paths.context("reading sandbox placeholders --paths")?,
            command: self.command,
        })
    }
}

/// The command line that runs `command` behind the placeholder stage, which
/// mounts what `paths` says as each run of it starts.
pub(crate) fn wrapping(
    exe: &Path,
    dir: &Path,
    paths: &Paths,
    command: Vec<String>,
) -> anyhow::Result<Vec<String>> {
    let mut outer = vec![exe.display().to_string(), "placeholders".into()];
    outer.extend(["--dir".into(), dir.display().to_string()]);
    let paths = serde_json::to_string(paths).context("writing the sandbox's paths")?;
    outer.extend(["--paths".into(), paths, "--".into()]);
    outer.extend(command);
    Ok(outer)
}
