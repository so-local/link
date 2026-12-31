//! A Mac's real developer tools, Xcode's or the Command Line Tools'.
//! `/usr/bin/cc`, `git` and their like are launchers that ask xcrun which
//! tools this Mac chose. xcrun keeps the answer in the user's shared
//! temporary folder, which a sandbox closes, since programs outside trust
//! what's there. So the tools and their SDK are found outside the sandbox,
//! and its program is told where they are.

use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use crate::constants::{
    COMMAND_LINE_SDK, COMMAND_LINE_TOOLS, DEVELOPER_BIN, LAUNCHERS, XCODE_SDK, XCODE_TOOLCHAIN_BIN,
    XCODES,
};

/// The tools this Mac chose.
#[derive(Clone, Debug, PartialEq)]
pub struct DeveloperTools {
    /// Its developer folder, as `xcode-select -p` prints it.
    folder: PathBuf,
    /// Where its programs are, the compilers' folder first, as xcrun looks.
    programs: Vec<PathBuf>,
    sdk: PathBuf,
}

impl DeveloperTools {
    /// This Mac's, asked once per process; none where it has none in a place
    /// a sandbox reads, or on another OS.
    pub fn here() -> Option<&'static Self> {
        if !cfg!(target_os = "macos") {
            return None;
        }
        static HERE: OnceLock<Option<DeveloperTools>> = OnceLock::new();
        HERE.get_or_init(|| {
            let asked = link_secretive::process::command("/usr/bin/xcode-select")
                .arg("-p")
                .output();
            let folder = match asked {
                Ok(said) => selected(&said)?,
                Err(err) => {
                    link_format::aside_failed("find this Mac's developer tools", &err);
                    return None;
                }
            };
            let real = folder.canonicalize().unwrap_or(folder); // not there: none, below
            Self::at(&real).filter(|_| opened(&real))
        })
        .as_ref()
    }

    /// Those in `folder`, laid out as Xcode's or as the Command Line Tools';
    /// none where its compiler or its SDK isn't there.
    fn at(folder: &Path) -> Option<Self> {
        let bin = folder.join(DEVELOPER_BIN);
        let toolchain = folder.join(XCODE_TOOLCHAIN_BIN);
        let (programs, sdk) = match toolchain.is_dir() {
            true => (vec![toolchain, bin], folder.join(XCODE_SDK)),
            false => (vec![bin], folder.join(COMMAND_LINE_SDK)),
        };
        (programs[0].join("clang").is_file() && sdk.is_dir()).then(|| Self {
            folder: folder.to_path_buf(),
            programs,
            sdk,
        })
    }

    /// The folders its programs are in, in the order they're looked in.
    pub fn programs(&self) -> &[PathBuf] {
        &self.programs
    }

    /// `path`, a `PATH`, with these tools just before the launchers of them:
    /// what came before the launchers still does.
    pub fn on_path(&self, path: &OsStr) -> OsString {
        let mut folders: Vec<PathBuf> = std::env::split_paths(path).collect();
        let Some(launchers) = folders.iter().position(|at| at == Path::new(LAUNCHERS)) else {
            return path.to_os_string();
        };
        let missing: Vec<PathBuf> = self
            .programs
            .iter()
            .filter(|at| !folders[..launchers].contains(at))
            .cloned()
            .collect();
        folders.splice(launchers..launchers, missing);
        // One with a `:` in its name can't be on a PATH.
        std::env::join_paths(folders).unwrap_or_else(|_| path.to_os_string())
    }

    /// The variables that tell its programs which tools and SDK to use, so
    /// none asks xcrun.
    pub fn variables(&self) -> BTreeMap<String, String> {
        [(DEVELOPER_DIR, &self.folder), (SDKROOT, &self.sdk)]
            .map(|(name, at)| (name.to_string(), at.display().to_string()))
            .into()
    }
}

const DEVELOPER_DIR: &str = "DEVELOPER_DIR";
const SDKROOT: &str = "SDKROOT";

/// `wrapped`, the variables a sandbox sets over those `given` to its
/// program, without the developer tools' that `given` names: which tools
/// and SDK to use is the person's choice, where they made it.
pub fn without_given_tools(
    mut wrapped: BTreeMap<String, String>,
    given: &BTreeMap<String, String>,
) -> BTreeMap<String, String> {
    for name in [DEVELOPER_DIR, SDKROOT] {
        if given.contains_key(name) {
            wrapped.remove(name);
        }
    }
    wrapped
}

/// The folder `xcode-select -p` said; none where it failed, as it does on a
/// Mac with no developer tools, which is no fault to warn of.
fn selected(said: &std::process::Output) -> Option<PathBuf> {
    let folder = String::from_utf8_lossy(&said.stdout);
    said.status.success().then(|| PathBuf::from(folder.trim()))
}

/// Whether `folder`, a real path, is among those `developer_tools` lets a
/// sandbox read and run (the Seatbelt rules' `DEVELOPER_TOOLS`).
fn opened(folder: &Path) -> bool {
    let xcode = || {
        let app = folder.strip_prefix(XCODES).ok()?.iter().next()?.to_str()?;
        Some(app.starts_with("Xcode") && app.ends_with(".app"))
    };
    folder.starts_with(COMMAND_LINE_TOOLS) || xcode().unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A developer folder with `files` in it.
    fn laid_out(name: &str, files: &[&str]) -> link_test_kit::TempDir {
        let root = link_test_kit::TempDir::new(name);
        for file in files {
            let file = root.join(file);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, "").unwrap();
        }
        root
    }

    /// Xcode keeps its compilers and its SDK in folders of their own, and git
    /// and make in another; the Command Line Tools keep every program in one.
    #[test]
    fn xcodes_tools_and_the_command_line_tools_are_each_found() {
        let xcode = laid_out(
            "developer-xcode",
            &[
                "Toolchains/XcodeDefault.xctoolchain/usr/bin/clang",
                "usr/bin/git",
                "Platforms/MacOSX.platform/Developer/SDKs/MacOSX.sdk/SDKSettings.json",
            ],
        );
        let alone = laid_out(
            "developer-alone",
            &["usr/bin/clang", "SDKs/MacOSX.sdk/SDKSettings.json"],
        );
        let toolchain = "Toolchains/XcodeDefault.xctoolchain/usr/bin";
        let platform = "Platforms/MacOSX.platform/Developer/SDKs/MacOSX.sdk";
        for (root, programs, sdk) in [
            (&xcode, vec![toolchain, "usr/bin"], platform),
            (&alone, vec!["usr/bin"], "SDKs/MacOSX.sdk"),
        ] {
            let tools = DeveloperTools::at(root).unwrap();
            let programs: Vec<PathBuf> = programs.iter().map(|at| root.join(at)).collect();
            assert_eq!(tools.programs, programs);
            let said = tools.variables();
            assert_eq!(said["SDKROOT"], root.join(sdk).display().to_string());
            assert_eq!(said["DEVELOPER_DIR"], root.path().display().to_string());
        }
        let no_sdk = laid_out("developer-no-sdk", &["usr/bin/clang"]);
        assert_eq!(DeveloperTools::at(&no_sdk), None);
    }

    /// `cc` is the real one, never the launcher, and a program of yours that
    /// came before the launcher still does.
    #[test]
    fn the_real_tools_come_just_before_their_launchers() {
        let tools = DeveloperTools {
            folder: "/Library/Developer/CommandLineTools".into(),
            programs: vec!["/tools/compilers".into(), "/tools/bin".into()],
            sdk: "/tools/sdk".into(),
        };
        let real = "/brew/bin:/tools/compilers:/tools/bin:/usr/bin:/bin";
        for (given, wanted) in [
            ("/brew/bin:/usr/bin:/bin", real),
            (real, real),
            ("/brew/bin:/bin", "/brew/bin:/bin"),
        ] {
            assert_eq!(tools.on_path(given.as_ref()), wanted, "{given}");
        }
    }

    /// A Mac with no developer tools has none, and nothing's said of it: its
    /// `xcode-select -p` ends with 2 and names no folder.
    #[cfg(unix)]
    #[test]
    fn a_mac_with_no_tools_selected_has_none() {
        let said = |code: i32, folder: &str| {
            selected(&std::process::Output {
                status: std::os::unix::process::ExitStatusExt::from_raw(code << 8),
                stdout: folder.into(),
                stderr: Vec::new(),
            })
        };
        assert_eq!(said(2, ""), None);
        let tools = "/Library/Developer/CommandLineTools";
        assert_eq!(said(0, &format!("{tools}\n")), Some(tools.into()));
    }

    /// The tools and SDK a person chose are kept, each on its own; every
    /// other variable of the sandbox's goes over what was given.
    #[test]
    fn a_given_choice_of_tools_is_kept() {
        let of = |pairs: &[(&str, &str)]| -> BTreeMap<String, String> {
            pairs
                .iter()
                .map(|(name, value)| (name.to_string(), value.to_string()))
                .collect()
        };
        let proxy = ("HTTPS_PROXY", "http://127.0.0.1:1");
        let wrapped = || of(&[("DEVELOPER_DIR", "/tools"), ("SDKROOT", "/sdk"), proxy]);
        let given = of(&[("SDKROOT", "/mine"), ("HTTPS_PROXY", "http://other")]);
        assert_eq!(
            without_given_tools(wrapped(), &given),
            of(&[("DEVELOPER_DIR", "/tools"), proxy])
        );
        assert_eq!(without_given_tools(wrapped(), &of(&[])), wrapped());
    }

    /// Tools in a place the sandbox doesn't open are never named to it.
    #[test]
    fn only_tools_a_sandbox_reads_are_named() {
        for folder in [
            "/Library/Developer/CommandLineTools",
            "/Applications/Xcode.app/Contents/Developer",
            "/Applications/Xcode-beta.app/Contents/Developer",
        ] {
            assert!(opened(Path::new(folder)), "{folder}");
        }
        for folder in [
            "/Library/DeveloperOther",
            "/Applications/Other.app/Contents/Developer",
            "/Volumes/disk/Xcode.app/Contents/Developer",
        ] {
            assert!(!opened(Path::new(folder)), "{folder}");
        }
    }
}
