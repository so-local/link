//! An archive kept as a folder, as Link keeps its own agents in its
//! repository: `archive.toml` at its top and each thing's folders laid
//! out as its map says, written as an archive by the same writer export
//! uses.

use std::path::Path;

use anyhow::{Context, bail, ensure};

use crate::{Writer, limits, reading::Plan};

/// Archive folder `folder`'s `archive.toml`, read and checked as import
/// reads an archive's.
pub fn read_folder_manifest(folder: &Path) -> anyhow::Result<crate::Manifest> {
    let manifest_path = folder.join(&limits().manifest);
    let text = std::fs::read_to_string(&manifest_path)
        .with_context(|| format!("reading {}", manifest_path.display()))?;
    let manifest = link_files::saved::parse(&text)
        .with_context(|| format!("reading {}", manifest_path.display()))?;
    Plan::of(&manifest).with_context(|| format!("in {}", manifest_path.display()))?;
    Ok(manifest)
}

/// Writes archive folder `folder` to a new archive at `out`: its
/// `archive.toml` read and checked as import reads it, then its root
/// files and each thing's folders. A file anywhere else in it is
/// refused, so nothing in the folder is left out unsaid.
pub fn pack(folder: &Path, out: &Path) -> anyhow::Result<()> {
    let limits = limits();
    let manifest_path = folder.join(&limits.manifest);
    let manifest = read_folder_manifest(folder)?;
    let plan = Plan::of(&manifest)?;
    let planned: Vec<(String, crate::Location)> = plan
        .folders()
        .map(|(at, location)| (at.to_string(), location))
        .collect();
    let folders: Vec<String> = planned.iter().map(|(at, _)| at.clone()).collect();
    unsaid(folder, folder, &folders)?;
    if let Some(picture) = &manifest.picture {
        ensure!(
            folder.join(picture).is_file(),
            "{}'s picture {picture} isn't in the folder",
            manifest_path.display()
        );
    }
    if let Some(parent) = out.parent() {
        crate::reading::make_dirs(parent)?;
    }
    if out.symlink_metadata().is_ok() {
        bail!(
            "{} is there already, and an archive never overwrites a file: name another with --to",
            out.display()
        );
    }
    let beside = out.with_file_name(link_files::layout::temporary_name());
    let written = (|| -> anyhow::Result<()> {
        use std::io::Write;
        let file = std::fs::File::create_new(&beside)
            .with_context(|| format!("creating {}", beside.display()))?;
        let mut writer = Writer::new(std::io::BufWriter::new(file));
        let text = std::fs::read_to_string(&manifest_path)
            .with_context(|| format!("reading {}", manifest_path.display()))?;
        writer.file(&limits.manifest, text.as_bytes())?;
        for root in limits.root_files.iter().filter(|f| **f != limits.manifest) {
            let path = folder.join(root);
            if path.is_file() {
                writer.file(root, &std::fs::read(&path)?)?;
            }
        }
        for (at, location) in &planned {
            let from = folder.join(at);
            // A folder its thing may have none of, such as a team's.
            if location.optional && from.symlink_metadata().is_err() {
                continue;
            }
            if location.file {
                ensure!(
                    from.is_file(),
                    "{} names {at}, which isn't a file there",
                    manifest_path.display()
                );
                writer.file_replacing(at, &from, &[])?;
                continue;
            }
            ensure!(
                from.is_dir(),
                "{} names {at}, which isn't a folder there",
                manifest_path.display()
            );
            writer.tree(at, &from)?;
        }
        writer.finish()?.flush()?;
        std::fs::hard_link(&beside, out).with_context(|| format!("writing {}", out.display()))
    })();
    link_format::aside_unless_missing(&beside, std::fs::remove_file(&beside));
    written
}

/// An error for a file under `dir` that's neither a root file nor in one
/// of `folders`, each relative to `top`.
fn unsaid(top: &Path, dir: &Path, folders: &[String]) -> anyhow::Result<()> {
    for entry in std::fs::read_dir(dir).with_context(|| format!("reading {}", dir.display()))? {
        let path = entry?.path();
        let rel = path
            .strip_prefix(top)?
            .to_str()
            .with_context(|| format!("{} isn't UTF-8", path.display()))?
            .to_string();
        let inside = folders
            .iter()
            .any(|f| rel == *f || rel.starts_with(&format!("{f}/")));
        let leads = folders.iter().any(|f| f.starts_with(&format!("{rel}/")));
        let root_file = limits().root_files.contains(&rel);
        if inside || root_file {
            continue;
        }
        if leads && path.is_dir() {
            unsaid(top, &path, folders)?;
            continue;
        }
        bail!(
            "{} is in the archive folder but in no thing archive.toml names",
            path.display()
        );
    }
    Ok(())
}
