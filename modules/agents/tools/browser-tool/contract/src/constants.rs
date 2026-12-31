//! What marks a file as a script, and where Chromium is found: its names
//! and a Mac's places, and distribution launchers with the engines they
//! start. A launcher reads host preferences that are outside the
//! browser's sandbox.

/// What marks a file as a script: the two bytes a Unix kernel reads to
/// start an interpreter in its place.
pub(crate) const SCRIPT_MARK: &[u8] = b"#!";

/// Distribution launchers, each with the engine it starts.
pub const PACKAGED_CHROMIUMS: &[(&str, &str)] = &[
    ("/usr/bin/chromium", "/usr/lib/chromium/chromium"),
    (
        "/usr/bin/chromium-browser",
        "/usr/lib/chromium-browser/chromium-browser",
    ),
    ("/usr/bin/google-chrome", "/opt/google/chrome/chrome"),
    ("/usr/bin/google-chrome-stable", "/opt/google/chrome/chrome"),
];

/// The names Chromium goes by on a PATH, the commonest first.
pub const CHROMIUMS: &[&str] = &[
    "chromium",
    "chromium-browser",
    "google-chrome",
    "google-chrome-stable",
    "microsoft-edge",
    "brave-browser",
];

/// Where a Mac keeps them.
pub const MAC_CHROMIUMS: &[&str] = &[
    "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
    "/Applications/Chromium.app/Contents/MacOS/Chromium",
    "/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge",
    "/Applications/Brave Browser.app/Contents/MacOS/Brave Browser",
];

/// Playwright's folder of a Chromium build, before the build's number.
pub(crate) const PLAYWRIGHT_BUILD: &str = "chromium-";

/// Where a build's folder keeps the program, on Linux.
pub(crate) const PLAYWRIGHT_PROGRAMS: &[&str] = &["chrome-linux64/chrome", "chrome-linux/chrome"];

/// The folders of the system's programs, on its PATH: a browser's
/// helpers are never allowed by its folder when it is one of these.
pub const PROGRAM_FOLDERS: &[&str] = &[
    "/bin",
    "/sbin",
    "/usr/bin",
    "/usr/sbin",
    "/usr/local/bin",
    "/usr/local/sbin",
    "/snap/bin",
];

/// How many launcher scripts the search follows, one starting the next,
/// to the Chromium program the last one starts.
pub const LAUNCHER_DEPTH: usize = 4;

/// How many links a program's path is followed through, as a kernel
/// follows at most.
pub(crate) const LINKS: usize = 40;

/// The most bytes of a launcher script read for the program it starts.
pub const LAUNCHER_BYTES: u64 = 65536;

/// The roots of the system's own files, which every sandbox reads
/// already: a browser's folder under one is never named to be read.
pub const SYSTEM_ROOTS: &[&str] = &["/usr", "/bin", "/sbin", "/lib", "/lib64"];

/// Where Google Chrome's Debian package is downloaded, for x86-64: the
/// browser a refusal on Linux names, since Ubuntu's Chromium is a snap,
/// which can't start in the browser's sandbox.
pub const CHROME_DEB_URL: &str =
    "https://dl.google.com/linux/direct/google-chrome-stable_current_amd64.deb";
