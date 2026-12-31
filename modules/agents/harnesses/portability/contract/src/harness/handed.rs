//! The storage bridge handed to a command of a harness's.

use super::*;
use link_format::WithinExt;

/// The variable set to `stdin` for a harness's command that's handed a
/// storage bridge ([`HandedStorage`]).
pub const STORAGE_ENV: &str = "LNK_STORAGE";

/// The storage bridge a command of a harness's (`conversations list`,
/// `conversation <thread>`) reaches what its agent keeps off this machine
/// through, on its stdin when [`STORAGE_ENV`] says so: Link runs one for
/// the command, which has no network and may run while the agent is
/// stopped. It stands for [`Settings::storage`] and
/// [`Settings::endpoint_key`]. Its `Debug` never shows the key.
#[derive(Duplicate, Serialize, Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct HandedStorage {
    pub storage: crate::storage::StorageAt,
    /// The key made for this command alone.
    #[serde(with = "link_secretive::bare")]
    #[duplicate]
    pub key: Secret,
}

impl HandedStorage {
    /// What this command was handed: none unless its environment says so.
    pub fn taken() -> anyhow::Result<Option<Self>> {
        match std::env::var_os(STORAGE_ENV) {
            None => Ok(None),
            Some(_) => serde_json::from_reader(std::io::stdin().lock())
                .within("reading the storage bridge it was handed on stdin")
                .map(Some),
        }
    }
}
