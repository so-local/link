//! `lnk bundle`'s constants.

/// How many of a commit's hash characters a build ID carries.
pub const HASH_CHARS: usize = 12;

/// Link's signer: the signer Link's public release is compiled to trust
/// and sealed by, its public line in the public source's
/// `scripts/release/link-signers`.
pub const LINK: &str = "link";

/// Link's staging signer, its public line in the public source's
/// `scripts/release/staging-signers`.
pub const STAGING: &str = "staging";

/// The file beside a bundle's archives, in the folder `--archives`
/// names, that lists their jobs in order (`index::write`).
pub const JOBS: &str = "agents.toml";

/// The index of a bundle's archives the bundle writes beside them, under
/// its seal (`index::write`).
pub const INDEX: &str = "agents.json";

/// The command that imports a downloaded archive, before its file name.
pub const IMPORT: &str = "lnk archive import";

/// The file, relative to a folder, that marks it as the root of Link's
/// public source: the installer every bundle's seal reads.
pub const INSTALLER: &str = "core/cli/install.sh";

/// The command that starts talking to an imported agent, given its name.
pub const CHAT: &str = "lnk agent chat --agent";

/// The command that starts an imported team, given the team's name.
pub const START_TEAM: &str = "lnk agent team start";
