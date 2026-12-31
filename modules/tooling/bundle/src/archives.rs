//! The archives a bundle seals with its programs, the readymade agents
//! among them, each packed by the bundle's own `lnk`.

use std::path::Path;

use anyhow::{Context, ensure};

use crate::run;

/// Packs each archive in `folder`, a folder with its `archive.toml`, into
/// `dist` as `link-<name>.tar.gz`, by `lnk archive export` of the
/// bundle's own programs for `host`, every one of them unpacked into a
/// folder of `out`'s, so an archive is checked by the modules it names:
/// the archives are sealed and checked with the programs, never packed
/// after. The names of the archives made, in order.
pub(crate) fn pack_archives(
    folder: &Path,
    dist: &Path,
    host: &str,
    out: &Path,
    version: &str,
) -> anyhow::Result<Vec<String>> {
    let bin = out.join(format!("packing-{}", std::process::id()));
    let packed = (|| {
        std::fs::create_dir_all(&bin)?;
        let core = crate::asset("lnk", host);
        ensure!(
            dist.join(&core).is_file(),
            "the bundle has no {core}, so this computer can't pack its archives"
        );
        let ending = format!("-{host}");
        let mut programs: Vec<_> = std::fs::read_dir(dist)?
            .map(|entry| Ok(entry?.file_name().to_string_lossy().into_owned()))
            .collect::<std::io::Result<_>>()?;
        programs.retain(|name| {
            crate::archive_stem(name).is_some_and(|(stem, _)| stem.ends_with(&ending))
        });
        programs.sort();
        for asset in programs {
            crate::unpack(dist, &asset, &bin)?;
        }
        let mut names = Vec::new();
        for entry in std::fs::read_dir(folder)
            .with_context(|| format!("reading the archives in {}", folder.display()))?
        {
            let name = entry?.file_name().to_string_lossy().into_owned();
            if folder.join(&name).join("archive.toml").is_file() {
                names.push(name);
            }
        }
        names.sort();
        ensure!(!names.is_empty(), "{} holds no archive", folder.display());
        let mut made = Vec::new();
        for name in &names {
            let packed = format!("link-{name}.tar.gz");
            ensure!(
                !dist.join(&packed).exists(),
                "the bundle holds {packed} already"
            );
            run(
                &bin.join("lnk").to_string_lossy(),
                &[
                    "archive",
                    "export",
                    "--from",
                    &folder.join(name).to_string_lossy(),
                    "--to",
                    &dist.join(&packed).to_string_lossy(),
                ],
                folder,
            )?;
            made.push(packed);
        }
        crate::index::write(folder, &names, dist, version)?;
        anyhow::Ok(made)
    })();
    link_format::aside_unless_missing(&bin, std::fs::remove_dir_all(&bin));
    packed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn archives_are_packed_into_the_bundle_before_its_seal() {
        let dir = link_test_kit::temp::TempDir::new("bundle-archives");
        let root = dir.path();
        let (dist, archives, programs) = (root.join("dist"), root.join("archives"), root.join("p"));
        for folder in [
            &dist,
            &programs,
            &archives.join("fitness-coach"),
            &archives.join("notes"),
        ] {
            std::fs::create_dir_all(folder).unwrap();
        }
        std::fs::create_dir_all(archives.join("fitness-coach/Agents/fitness-coach/agent")).unwrap();
        std::fs::write(
            archives.join("fitness-coach/Agents/fitness-coach/agent/picture.svg"),
            "<svg/>",
        )
        .unwrap();
        std::fs::write(
            archives.join("fitness-coach/archive.toml"),
            "schema = 1\ntitle = \"Fitness Coach\"\njob = \"Health\"\n\
             picture = \"Agents/fitness-coach/agent/picture.svg\"\n\
             [map]\n\"link.agents\" = \"Agents\"\n\"link.agent-settings\" = \"Safe/Agents\"\n[\"agent.fitness-coach\"]\n",
        )
        .unwrap();
        std::fs::write(
            archives.join(crate::constants::JOBS),
            "jobs = [\"Health\"]\n",
        )
        .unwrap();
        let host = "x86_64-unknown-linux-musl";
        // A stand-in lnk that writes what `archive export --to` names, if
        // the bundle's other program for this host is beside it.
        link_test_kit::write_program(
            &programs.join("lnk"),
            "#!/bin/sh\n[ -f \"$(dirname \"$0\")/lnk-archive\" ] || exit 1\n\
             while [ $# -gt 0 ]; do [ \"$1\" = --to ] && echo packed > \"$2\"; shift; done\n",
        )
        .unwrap();
        std::fs::write(programs.join("lnk-archive"), "").unwrap();
        for program in ["lnk", "lnk-archive"] {
            crate::compile::pack(&programs.join(program), program, host, &dist).unwrap();
        }
        let packed = pack_archives(&archives, &dist, host, root, "0.4.0").unwrap();
        assert_eq!(packed, ["link-fitness-coach.tar.gz"]);
        assert!(dist.join("link-fitness-coach.tar.gz").is_file());
        assert!(
            dist.join(crate::constants::INDEX).is_file(),
            "the index is beside it"
        );
        assert!(
            dist.join("link-fitness-coach.svg").is_file(),
            "and its picture"
        );
        assert!(
            !dist.join("link-notes.tar.gz").exists(),
            "no archive.toml, no archive"
        );
        let left: Vec<_> = std::fs::read_dir(root)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .filter(|n| n.starts_with("packing"))
            .collect();
        assert!(left.is_empty(), "{left:?}");
        // One the bundle lacks the programs for is refused, packing nothing.
        let refused =
            pack_archives(&archives, &dist, "aarch64-apple-darwin", root, "0.4.0").unwrap_err();
        assert!(refused.to_string().contains("can't pack"), "{refused}");
    }
}
