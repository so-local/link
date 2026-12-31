//! A release archive: one program in a tar file, compressed. A module's
//! archive is zstd's (`lnk-<module>-<target>.tar.zst`), and `lnk`'s own
//! is gzip's (`lnk-core-<target>.tar.gz`), since `install.sh` unpacks it
//! with the machine's `tar` before Link is there, and plain `tar` on
//! Linux reads no zstd. Both are packed and unpacked here, in Rust, so
//! `lnk` needs no `tar` of the machine's.

use std::io::{Read, Write};
use std::path::{Component, Path};
use std::sync::LazyLock;

use anyhow::{bail, ensure};
use link_format::WithinExt;

/// How a release archive is compressed, which its name's suffix says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Packing {
    /// `.tar.gz`: `lnk` itself, `core`.
    Gzip,
    /// `.tar.zst`: every module.
    Zstd,
}

/// The asset ID of `lnk` itself, whose archive `install.sh` unpacks.
pub const CORE: &str = "core";

impl Packing {
    /// How the archive of `id` is packed: `core` (`lnk` itself) or a
    /// module's ID.
    pub fn of(id: &str) -> Packing {
        if id == CORE {
            Packing::Gzip
        } else {
            Packing::Zstd
        }
    }

    /// The suffix an archive packed this way ends its name with.
    pub fn suffix(self) -> &'static str {
        match self {
            Packing::Gzip => ".tar.gz",
            Packing::Zstd => ".tar.zst",
        }
    }

    /// How the archive named `asset` is packed, by its suffix.
    pub fn of_asset(asset: &str) -> anyhow::Result<Packing> {
        [Packing::Gzip, Packing::Zstd]
            .into_iter()
            .find(|p| asset.ends_with(p.suffix()))
            .within(format!(
                "{} is not a release archive, a .tar.gz or a .tar.zst",
                link_format::clean(asset)
            ))
    }
}

/// The release archive of `id` (`core`, or a module's ID) for `target`:
/// `lnk-<id>-<target>.tar.gz` for `core`, `.tar.zst` for a module.
pub fn asset(id: &str, target: &str) -> String {
    format!("lnk-{id}-{target}{}", Packing::of(id).suffix())
}

/// zstd's settings, as `zstd.toml` holds them.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Zstd {
    level: i32,
    test_level: i32,
    window_log: u32,
}

static ZSTD: LazyLock<Zstd> =
    LazyLock::new(|| toml::from_str(include_str!("zstd.toml")).expect("the built-in zstd.toml"));

/// Writes the regular file `file` alone, by its own name, into a new
/// archive at `to`, packed as `packing` says. A link is followed: the
/// archive holds the file it names, never the link.
pub fn pack(file: &Path, packing: Packing, to: &Path) -> anyhow::Result<()> {
    pack_at(file, packing, ZSTD.level, to)
}

/// [`pack`] for a test's release of real programs: the same archive at
/// zstd's fastest level, since a program at a release's takes minutes.
pub fn pack_for_test(file: &Path, packing: Packing, to: &Path) -> anyhow::Result<()> {
    pack_at(file, packing, ZSTD.test_level, to)
}

fn pack_at(file: &Path, packing: Packing, level: i32, to: &Path) -> anyhow::Result<()> {
    ensure!(file.is_file(), "{} is not a file to pack", file.display());
    let name = file.file_name().within("a packed file has a name")?;
    let out = std::fs::File::create(to).within(format!("writing {}", to.display()))?;
    let out = std::io::BufWriter::new(out);
    let mut out = match packing {
        Packing::Gzip => {
            let gzip = flate2::write::GzEncoder::new(out, flate2::Compression::default());
            one(gzip, file, name)?.finish()?
        }
        Packing::Zstd => {
            let mut zstd = zstd::Encoder::new(out, level)?;
            zstd.include_checksum(true)?;
            zstd.window_log(ZSTD.window_log)?;
            zstd.long_distance_matching(true)?;
            one(zstd, file, name)?.finish()?
        }
    };
    out.flush()?;
    Ok(())
}

/// A tar of `file` alone, as `name`, written to `to`.
fn one<W: Write>(to: W, file: &Path, name: &std::ffi::OsStr) -> anyhow::Result<W> {
    let mut tar = tar::Builder::new(to);
    // The same bytes for the same program: no owner, a fixed time.
    tar.mode(tar::HeaderMode::Deterministic);
    tar.follow_symlinks(true);
    // A program with holes is written whole, as a plain file, never as
    // GNU tar's sparse entry, which unpacking refuses.
    tar.sparse(false);
    tar.append_path_with_name(file, name)?;
    Ok(tar.into_inner()?)
}

/// Unpacks `archive`, packed as `packing` says, into `dir`. It holds
/// only folders and regular files, each inside `dir`: a link, a device
/// or a path leaving `dir` is refused before anything of it is written.
pub fn unpack(archive: &[u8], packing: Packing, dir: &Path) -> anyhow::Result<()> {
    entries(archive, packing, |entry, path| {
        ensure!(
            entry.unpack_in(dir)?,
            "the archive's {} leaves its folder",
            path.display()
        );
        Ok(())
    })
    .within("unpacking the archive")
}

/// The path of each file and folder in `archive`, in order.
pub fn list(archive: &[u8], packing: Packing) -> anyhow::Result<Vec<String>> {
    let mut paths = Vec::new();
    entries(archive, packing, |_, path| {
        paths.push(path.display().to_string());
        Ok(())
    })?;
    Ok(paths)
}

/// One entry of an archive being read, decompressed.
type Entry<'a, 'r> = tar::Entry<'a, Box<dyn Read + 'r>>;

/// Checks every entry of `archive` first, then calls `each` with each
/// entry and its path, reading the archive again.
fn entries(
    archive: &[u8],
    packing: Packing,
    mut each: impl FnMut(&mut Entry<'_, '_>, &Path) -> anyhow::Result<()>,
) -> anyhow::Result<()> {
    walk(archive, packing, &mut |entry, path| {
        let kind = entry.header().entry_type();
        ensure!(
            kind.is_file() || kind.is_dir(),
            "the archive's {} is not a file or a folder",
            path.display()
        );
        ensure!(
            !path.as_os_str().is_empty()
                && path
                    .components()
                    .all(|c| matches!(c, Component::Normal(_) | Component::CurDir)),
            "the archive's {} leaves its folder",
            path.display()
        );
        Ok(())
    })?;
    walk(archive, packing, &mut each)
}

/// Reads `archive` decompressed, calling `each` with each entry.
fn walk(
    archive: &[u8],
    packing: Packing,
    each: &mut dyn FnMut(&mut Entry<'_, '_>, &Path) -> anyhow::Result<()>,
) -> anyhow::Result<()> {
    let read: Box<dyn Read> = match packing {
        Packing::Gzip => Box::new(flate2::read::GzDecoder::new(archive)),
        Packing::Zstd => {
            let mut zstd = zstd::Decoder::new(archive)?;
            zstd.window_log_max(ZSTD.window_log)?;
            Box::new(zstd)
        }
    };
    let mut tar = tar::Archive::new(read);
    let mut any = false;
    for entry in tar.entries()? {
        let mut entry = entry?;
        let path = entry.path()?.into_owned();
        each(&mut entry, &path)?;
        any = true;
    }
    if !any {
        bail!("the archive is empty");
    }
    // Read to the end, past tar's last blocks, so the compressed stream's
    // own check (zstd's checksum, gzip's CRC) is read and holds.
    std::io::copy(&mut tar.into_inner(), &mut std::io::sink()).within("the archive is damaged")?;
    Ok(())
}

#[cfg(test)]
mod tests;
