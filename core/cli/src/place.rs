//! Where this `lnk` is: a Cargo target folder or installation, which
//! decides where a source build's modules go and whether the checkout it
//! was built from is still the one it installs from.

use std::path::{Path, PathBuf};

use anyhow::{Context, anyhow};
use serde::Deserialize;

#[derive(Deserialize)]
pub struct Config {
    pub cargo: String,
    /// The program that chooses which Cargo a checkout is built with,
    /// where there is one.
    pub rustup: String,
    pub binary: String,
    pub fixtures: String,
    pub bin_directory: String,
    /// The file Cargo marks its target folder with.
    pub target_tag: String,
    /// The file Cargo keeps in an installation's root.
    pub install_record: String,
    /// The target folder's subfolder of the profile named `debug_profile`,
    /// the one profile whose subfolder isn't its name.
    pub debug_directory: String,
    pub debug_profile: String,
    /// The profile `cargo install` builds with.
    pub install_profile: String,
    /// The file beside a module's `Cargo.toml` that declares it.
    pub declaration: String,
    /// The Cargo configuration file a workspace's folder, or one above
    /// it, may hold.
    pub cargo_configuration: String,
    /// The build variable naming the component folders outside `lnk`'s
    /// own workspace whose modules a build of `lnk` lists.
    pub components: String,
}

impl Config {
    /// The source installer's settings, `source.toml`.
    pub fn read() -> anyhow::Result<Config> {
        toml::from_str(include_str!("../source.toml")).context("reading source.toml")
    }
}

/// Where a source build's modules go: where `lnk` itself is, so it finds
/// them beside it and no second install mixes versions with it.
#[derive(Debug, PartialEq)]
pub enum Where {
    /// `<dir>/<profile's folder>/lnk`, a Cargo target folder: modules are
    /// built into it with `profile`, beside `lnk`.
    Target {
        dir: PathBuf,
        profile: String,
        bin: PathBuf,
    },
    /// `<root>/bin/lnk`, a Cargo installation: modules are installed into
    /// `root`.
    Installed { root: PathBuf },
}

impl Where {
    /// Where `lnk`, at `exe`, is: else why its modules have nowhere to go.
    pub fn of(config: &Config, exe: &Path) -> anyhow::Result<Where> {
        let exe = exe.canonicalize().unwrap_or_else(|_| exe.to_path_buf());
        let bin = exe.parent().context("finding lnk's folder")?;
        let above = bin.parent().context("finding lnk's folder")?;
        if above.join(&config.target_tag).is_file() {
            let folder = bin
                .file_name()
                .and_then(|n| n.to_str())
                .context("reading lnk's profile folder")?;
            let profile = match folder == config.debug_directory {
                true => config.debug_profile.clone(),
                false => folder.to_string(),
            };
            return Ok(Where::Target {
                dir: above.to_path_buf(),
                profile,
                bin: bin.to_path_buf(),
            });
        }
        if bin
            .file_name()
            .is_some_and(|n| n == config.bin_directory.as_str())
            && above.join(&config.install_record).is_file()
        {
            return Ok(Where::Installed {
                root: above.to_path_buf(),
            });
        }
        Err(link_format::refused(anyhow!(
            "this lnk is at {}, neither in a Cargo target folder nor a Cargo installation, so its modules have nowhere to go beside it. Run the lnk your checkout builds (cargo build -p link-cli, then target/debug/lnk up --source .), or install it with sh core/cli/install.sh --source",
            exe.display()
        )))
    }

    /// The folder its modules land in, beside `lnk`.
    pub fn bin(&self, config: &Config) -> PathBuf {
        match self {
            Where::Target { bin, .. } => bin.clone(),
            Where::Installed { root } => root.join(&config.bin_directory),
        }
    }
}

/// Whether this `lnk` runs from the Cargo target folder it was built in,
/// so isn't one a person installed. A release build never looks.
pub fn in_build_folder() -> bool {
    link_core::CHECKOUT.is_some()
        && match (Config::read(), link_secretive::process::program()) {
            (Ok(config), Ok(exe)) => matches!(Where::of(&config, &exe), Ok(Where::Target { .. })),
            // Not known to be one: it's taken for installed.
            _ => false,
        }
}

/// The checkout this `lnk` installs from without `--source`: the one it
/// was built from, while it's still where that checkout put it. A release,
/// or a source build copied anywhere else, has none.
pub fn own_checkout() -> Option<PathBuf> {
    let root = link_core::CHECKOUT?.root();
    let exe = link_secretive::process::program().ok()?;
    from_checkout(&Config::read().ok()?, &exe, &root).then_some(root)
}

/// Whether `lnk`, at `exe`, is where the checkout at `root` put it: in a
/// target folder inside that checkout, or in a Cargo installation whose
/// record says it was installed from there.
pub fn from_checkout(config: &Config, exe: &Path, root: &Path) -> bool {
    let Ok(root) = root.canonicalize() else {
        return false;
    };
    match Where::of(config, exe) {
        Ok(Where::Target { dir, .. }) => dir.starts_with(&root),
        Ok(Where::Installed { root: installed }) => {
            std::fs::read_to_string(installed.join(&config.install_record))
                .is_ok_and(|record| record.contains(&format!("(path+file://{}/", root.display())))
        }
        Err(_) => false,
    }
}
