//! An environment carried between machines, and where it was prepared.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, bail, ensure};
use link_format::WithinExt;
use serde::{Deserialize, Serialize};

use crate::file::Read;
use crate::held;

/// The environment hand-off, as `environment/protocol.toml` declares it:
/// what an environment carried to another machine states it's written in.
pub static PROTOCOL: std::sync::LazyLock<link_version::Protocol> = std::sync::LazyLock::new(|| {
    link_version::Protocol::shipped(include_str!("environment/protocol.toml"))
});

/// An environment as it is carried to another machine: the hand-off's
/// version ([`PROTOCOL`]), its file and every file the file names, by
/// their paths from its folder, and its image's hash (`lnk env check`).
/// Never a secret's value: those stay on the computer they were set on.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Packed {
    /// The hand-off's version it's written in.
    pub protocol: u32,
    /// The file's name, among `files`.
    pub file: String,
    pub hash: String,
    pub files: BTreeMap<String, String>,
}

/// `read`'s environment, packed with `hash`: the file and every file it
/// names, each as text. No secret's value.
pub fn pack(read: &Read, hash: &str) -> anyhow::Result<Packed> {
    let file = read
        .path
        .file_name()
        .within("the file's name")?
        .to_string_lossy()
        .into_owned();
    let mut files = BTreeMap::from([(file.clone(), read.text.clone())]);
    let origin = link_files::nofollow::Dir::open_unlinked(&read.dir)?;
    for path in read.file.named_files() {
        let (text, _) = input(&origin, &path).within(format!("reading {}", path.display()))?;
        let Ok(text) = String::from_utf8(text) else {
            bail!(
                "{} isn't text: an environment carried to another machine brings its files as \
                 text",
                path.display()
            );
        };
        files.insert(path.display().to_string(), text);
    }
    Ok(Packed {
        protocol: PROTOCOL.current,
        file,
        hash: hash.to_string(),
        files,
    })
}

/// An environment another machine sent, as `bytes`: its version read
/// before anything else of it, so one written by another release is
/// refused by name, naming the upgrade, never a bare error of its shape.
pub fn unpack(bytes: &[u8]) -> anyhow::Result<Packed> {
    let value: serde_json::Value =
        serde_json::from_slice(bytes).within("reading the environment's files")?;
    let version = value
        .get("protocol")
        .and_then(serde_json::Value::as_u64)
        .and_then(|v| u32::try_from(v).ok())
        .within("the environment sent names no hand-off version: the machine that sent it runs another release")?;
    PROTOCOL.read("the machine that sent this environment", version)?;
    serde_json::from_value(value).within("reading the environment's files")
}

/// Capture a declared file through held directories, with the same no-link
/// boundary as copies: its bytes, read once, and how it may be used, both
/// from the file as it was opened.
pub(crate) fn input(
    origin: &link_files::nofollow::Dir,
    path: &std::path::Path,
) -> anyhow::Result<(Vec<u8>, std::fs::Permissions)> {
    use std::io::Read as _;
    let (mut file, mode) = opened_input(origin, path)?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)?;
    Ok((bytes, mode))
}

/// [`input`]'s file, open to be read, and how it may be used.
pub(crate) fn opened_input(
    origin: &link_files::nofollow::Dir,
    path: &std::path::Path,
) -> anyhow::Result<(std::fs::File, std::fs::Permissions)> {
    use std::os::unix::fs::PermissionsExt as _;
    use std::path::Component;
    let mut parts = path
        .components()
        .map(|part| match part {
            Component::Normal(name) => Ok(name.to_owned()),
            _ => anyhow::bail!("an environment input must stay beneath its authoring origin"),
        })
        .collect::<anyhow::Result<Vec<_>>>()?;
    let name = parts.pop().within("the input's filename")?;
    let mut folder = origin.try_clone()?;
    for part in parts {
        folder = folder.folder(&part).map_err(unlinked)?;
    }
    let file = folder.open_entry(&name).map_err(unlinked)?;
    let meta = file.metadata()?;
    anyhow::ensure!(
        meta.is_file(),
        "an environment's input is a file, never a folder, a pipe or a device"
    );
    let mode = std::fs::Permissions::from_mode(meta.permissions().mode() & 0o777);
    Ok((file, mode))
}

/// `err`, saying what to do where a link was in the way.
fn unlinked(err: std::io::Error) -> anyhow::Error {
    match link_files::nofollow::is_link(&err) {
        true => anyhow::anyhow!("it goes through a link: {}", crate::file::NO_LINKS),
        false => err.into(),
    }
}

/// `lnk env prepare` and `import`'s answer: paths on the machine that
/// prepared it, never paths from the machine it came from.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Prepared {
    pub env: PathBuf,
    pub workdir: PathBuf,
}

/// A captured environment's files, written to a private folder and read
/// back as the environment they were captured from: nothing is read from
/// its source again. The folder goes when the returned guard does.
pub fn staged(
    input: &link_box_contract::EnvironmentInput,
) -> anyhow::Result<(Staged, crate::file::Read)> {
    ensure!(
        input.provenance.digest == link_digest::content_digest(&input.files)?,
        "environment content differs from its captured identity"
    );
    let staged = Staged::new("guest-environment")?;
    for (relative, text) in &input.files {
        let path = Path::new(relative);
        ensure!(
            path.components()
                .all(|part| matches!(part, std::path::Component::Normal(_))),
            "captured environment path is not relative"
        );
        let path = staged.0.join(path);
        std::fs::create_dir_all(path.parent().context("environment file folder")?)?;
        link_files::write_private(&path, text.as_bytes())?;
    }
    let mut read = crate::file::read(&staged.0.join(&input.file))?;
    // Secret authorization retains the source's provenance, not the staging path.
    read.path = input.provenance.reference.clone().into();
    Ok((staged, read))
}

/// `read`'s file and every file it names, copied to a private folder and
/// read from there from now on, so what's said, agreed to and run is one
/// copy, whatever changes where they were. It keeps the path it was read
/// at, which its secrets' grants name. The folder goes when the returned
/// guard does.
pub fn captured(read: &Read) -> anyhow::Result<(Staged, Read)> {
    let staged = Staged::new("env-asked")?;
    let origin = link_files::nofollow::Dir::open_unlinked(&read.dir)?;
    for path in read.file.named_files() {
        let to = staged.0.join(&path);
        link_files::create_private_dir(to.parent().context("environment file folder")?)?;
        let (bytes, mode) =
            input(&origin, &path).within(format!("reading {}", read.dir.join(&path).display()))?;
        std::fs::write(&to, bytes)
            .and_then(|()| std::fs::set_permissions(&to, mode))
            .within(format!("writing {}", to.display()))?;
    }
    let read = Read {
        dir: staged.0.clone(),
        ..read.clone()
    };
    Ok((staged, read))
}

/// The box file at `path`, copied as [`captured`] copies an environment's:
/// what's agreed to is what the box is made from. A path in it is written
/// in full, since it's read from where the file was.
pub fn captured_box(path: &Path) -> anyhow::Result<(Staged, PathBuf)> {
    let reading = || format!("reading {}", path.display());
    let mut text = std::fs::read_to_string(path).within(reading())?;
    let mut table: toml::Table = text.parse().within(reading())?;
    let (dir, home) = (std::path::absolute(path)?, link_files::try_home_dir()?);
    let dir = dir.parent().within("the box file's folder")?;
    let mut moved = false;
    let mut in_full = |table: &mut toml::Table, keys: &[&str]| -> anyhow::Result<()> {
        for key in keys {
            if let Some(toml::Value::String(named)) = table.get_mut(*key) {
                let full = link_spec::path(Path::new(named), dir, &home).within(reading())?;
                *named = full.display().to_string();
                moved = true;
            }
        }
        Ok(())
    };
    in_full(&mut table, &["env"])?;
    if let Some(toml::Value::Table(isolation)) = table.get_mut("isolation") {
        in_full(isolation, &["vm", "sandbox"])?;
    }
    if moved {
        text = toml::to_string(&table)?;
    }
    let staged = Staged::new("box-asked")?;
    let copy = staged
        .0
        .join(path.file_name().within("the box file's name")?);
    link_files::write_private(&copy, text.as_bytes())?;
    Ok((staged, copy))
}

/// The private folder [`staged`], [`captured`] or [`captured_box`] wrote,
/// removed when dropped. It's locked until then, so one a run stopped at
/// its question left is removed by the next.
pub struct Staged(
    std::path::PathBuf,
    #[expect(dead_code, reason = "held until it's dropped")] std::fs::File,
);

/// How new a folder may be that its run hasn't locked yet.
const UNLOCKED: std::time::Duration = std::time::Duration::from_secs(60);

impl Staged {
    fn new(name: &str) -> anyhow::Result<Self> {
        let folder = link_files::private_temp_dir(name)?;
        let held = held::hold(&folder).within(format!("holding {}", folder.display()))?;
        let staged = Self(folder, held);
        let ours = format!("lnk-{name}-");
        held::sweep(
            &std::env::temp_dir(),
            UNLOCKED,
            |left| {
                let named = left.file_name().unwrap_or_default().to_string_lossy();
                named.starts_with(&ours)
            },
            held::remove,
        );
        Ok(staged)
    }
}

impl Drop for Staged {
    fn drop(&mut self) {
        held::remove(&self.0);
    }
}

#[cfg(test)]
mod tests {
    /// A script named as an input is still one that runs, in the copy.
    #[test]
    fn a_captured_input_keeps_its_mode() {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = link_test_kit::TempDir::new("env-mode");
        link_test_kit::write_program(&dir.join("setup.sh"), "#!/bin/sh\n").unwrap();
        let (_staged, captured) = super::captured(&read(&dir, "setup.sh")).unwrap();
        let mode = |dir: &std::path::Path| {
            let file = std::fs::metadata(dir.join("setup.sh")).unwrap();
            file.permissions().mode() & 0o777
        };
        assert_eq!(mode(&captured.dir), mode(&dir));
        assert_ne!(mode(&captured.dir) & 0o100, 0);
    }

    /// A path in a box file leads where it did, read from its copy.
    #[test]
    fn a_captured_box_files_paths_lead_where_they_did() {
        let dir = link_test_kit::TempDir::new("box-paths");
        let file = dir.join("box.toml");
        let text = "schema = 1\nenv = \"env.toml\"\n[isolation]\nsandbox = \"s.toml\"\n";
        std::fs::write(&file, text).unwrap();
        let (_staged, copy) = super::captured_box(&file).unwrap();
        let table: toml::Table = std::fs::read_to_string(&copy).unwrap().parse().unwrap();
        let named = |value: &toml::Value| std::path::PathBuf::from(value.as_str().unwrap());
        assert_eq!(named(&table["env"]), dir.join("env.toml"));
        assert_eq!(named(&table["isolation"]["sandbox"]), dir.join("s.toml"));
        assert_eq!(table["schema"].as_integer(), Some(1));
    }

    /// A file with a second name, as a package store gives it, is read
    /// once and copied like any other.
    #[test]
    fn an_input_with_a_second_name_is_captured_and_packed() {
        let dir = link_test_kit::TempDir::new("env-second-name");
        std::fs::write(dir.join("stored.txt"), "its own").unwrap();
        std::fs::hard_link(dir.join("stored.txt"), dir.join("asset.txt")).unwrap();
        let read = read(&dir, "asset.txt");
        let (_staged, captured) = super::captured(&read).unwrap();
        let kept = std::fs::read_to_string(captured.dir.join("asset.txt")).unwrap();
        assert_eq!(kept, "its own");
        assert_eq!(
            super::pack(&read, "").unwrap().files["asset.txt"],
            "its own"
        );
    }

    /// What's copied to be agreed to is each named file itself: a link
    /// may show one from elsewhere, and the refusal says what to do.
    #[test]
    fn only_files_of_their_own_are_captured() {
        let dir = link_test_kit::TempDir::new("env-captured");
        let elsewhere = dir.join("elsewhere");
        std::fs::write(&elsewhere, "private").unwrap();
        let project = dir.join("project");
        std::fs::create_dir(&project).unwrap();
        let mut read = read(&dir, "asset.txt");
        read.dir = project.clone();
        let asset = project.join("asset.txt");
        std::os::unix::fs::symlink(&elsewhere, &asset).unwrap();
        let refused = format!("{:#}", super::captured(&read).err().unwrap());
        assert!(refused.contains("asset.txt"), "{refused}");
        assert!(refused.contains("name the file itself"), "{refused}");
        std::fs::remove_file(&asset).unwrap();
        std::fs::write(&asset, "its own").unwrap();
        let (_staged, captured) = super::captured(&read).unwrap();
        let kept = std::fs::read_to_string(captured.dir.join("asset.txt")).unwrap();
        assert_eq!(kept, "its own");
    }

    fn read(dir: &link_test_kit::TempDir, input: &str) -> crate::file::Read {
        let text = format!(
            "schema = 1\nname = \"input\"\nversion = 1\n[[stage]]\nname = \"prepare\"\nrun = \"true\"\nuser = \"root\"\ninputs = [\"{input}\"]\n"
        );
        crate::file::Read {
            file: crate::file::parse(&text).unwrap(),
            path: dir.join("env.toml"),
            dir: dir.to_path_buf(),
            text,
        }
    }

    /// A hand-off names its version, read first: one of another release
    /// is refused by name, and one naming none is refused too.
    #[test]
    fn a_hand_off_says_its_version_and_another_is_refused_by_name() {
        let packed = super::Packed {
            protocol: super::PROTOCOL.current,
            file: "env.toml".into(),
            ..Default::default()
        };
        let bytes = serde_json::to_vec(&packed).unwrap();
        assert_eq!(super::unpack(&bytes).unwrap(), packed);
        let mut newer = serde_json::to_value(&packed).unwrap();
        newer["protocol"] = (super::PROTOCOL.current + 1).into();
        newer["more"] = "a field a newer release adds".into();
        let refused = super::unpack(&serde_json::to_vec(&newer).unwrap()).unwrap_err();
        assert!(
            format!("{refused:#}").contains("lnk upgrade"),
            "{refused:#}"
        );
        let mut none = serde_json::to_value(&packed).unwrap();
        none.as_object_mut().unwrap().remove("protocol");
        let refused = super::unpack(&serde_json::to_vec(&none).unwrap()).unwrap_err();
        assert!(
            format!("{refused:#}").contains("no hand-off version"),
            "{refused:#}"
        );
    }

    #[test]
    fn captured_environment_inputs_refuse_symbolic_links() {
        let dir = link_test_kit::TempDir::new("captured-environment-links");
        let read = read(&dir, "asset.txt");
        std::fs::write(dir.join("asset.txt"), "captured").unwrap();
        assert_eq!(
            super::pack(&read, "").unwrap().files["asset.txt"],
            "captured"
        );
        std::fs::remove_file(dir.join("asset.txt")).unwrap();
        std::fs::write(dir.join("private.txt"), "never copied").unwrap();
        std::os::unix::fs::symlink(dir.join("private.txt"), dir.join("asset.txt")).unwrap();
        assert!(super::pack(&read, "").is_err());
        assert_eq!(
            std::fs::read_to_string(dir.join("private.txt")).unwrap(),
            "never copied"
        );
    }

    #[test]
    fn captured_environment_inputs_refuse_linked_parent_folders() {
        let dir = link_test_kit::TempDir::new("captured-environment-parent-link");
        let read = read(&dir, "declared/asset.txt");
        std::fs::create_dir(dir.join("private")).unwrap();
        std::fs::write(dir.join("private/asset.txt"), "never copied").unwrap();
        std::os::unix::fs::symlink(dir.join("private"), dir.join("declared")).unwrap();
        assert!(super::pack(&read, "").is_err());
        assert_eq!(
            std::fs::read_to_string(dir.join("private/asset.txt")).unwrap(),
            "never copied"
        );
    }

    #[test]
    fn captured_inputs_keep_opened_identity_across_file_and_origin_replacement() {
        use std::io::Read as _;
        let dir = link_test_kit::TempDir::new("captured-input-replacement");
        std::fs::create_dir(dir.join("origin")).unwrap();
        std::fs::create_dir(dir.join("private")).unwrap();
        std::fs::write(dir.join("origin/asset.txt"), "declared").unwrap();
        std::fs::write(dir.join("private/asset.txt"), "never captured").unwrap();
        let origin = link_files::nofollow::Dir::open_unlinked(&dir.join("origin")).unwrap();
        let (mut opened, _) =
            super::opened_input(&origin, std::path::Path::new("asset.txt")).unwrap();
        std::fs::rename(dir.join("origin/asset.txt"), dir.join("origin/kept.txt")).unwrap();
        std::os::unix::fs::symlink(dir.join("private/asset.txt"), dir.join("origin/asset.txt"))
            .unwrap();
        let mut captured = String::new();
        opened.read_to_string(&mut captured).unwrap();
        assert_eq!(captured, "declared");
        assert!(super::opened_input(&origin, std::path::Path::new("asset.txt")).is_err());
        std::fs::rename(dir.join("origin"), dir.join("kept-origin")).unwrap();
        std::os::unix::fs::symlink(dir.join("private"), dir.join("origin")).unwrap();
        assert_eq!(
            super::input(&origin, std::path::Path::new("kept.txt"))
                .unwrap()
                .0,
            b"declared"
        );
        assert_eq!(
            std::fs::read_to_string(dir.join("private/asset.txt")).unwrap(),
            "never captured"
        );
    }
}
