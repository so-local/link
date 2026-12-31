//! What a stream carries through the agent's stores, kept aside on disk
//! as it's read: the stream's manifest comes first and names every path,
//! so none can be sent before all are read.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;

use link_agent_contract::moving::{self as stream, Have, collections};
use link_files::nofollow;

/// Where one entry's bytes are in the file, and their hash.
struct Kept {
    at: u64,
    len: u64,
    hash: String,
}

/// Each entry read, one in memory at a time.
pub(super) struct Aside {
    file: File,
    end: u64,
    /// By its path in the stream; none for one the other end holds the
    /// same, which isn't sent.
    entries: BTreeMap<String, Option<Kept>>,
}

impl Aside {
    /// Reads what `kept` holds, with its jobs in a switch (`with_jobs`),
    /// into an unnamed file in the folder `spool`, gone when it's dropped.
    pub(super) fn read(
        kept: &collections::Kept,
        with_jobs: bool,
        have: &Have,
        spool: &Path,
    ) -> anyhow::Result<Self> {
        let mut aside = Self {
            file: nofollow::temporary(spool)?,
            end: 0,
            entries: BTreeMap::new(),
        };
        collections::read(kept, with_jobs, |path, bytes| {
            let hash = link_digest::sha256(bytes);
            let kept = match have.get(path) == Some(&hash) {
                true => None,
                false => {
                    aside.file.write_all(bytes)?;
                    let (at, len) = (aside.end, bytes.len() as u64);
                    aside.end += len;
                    Some(Kept { at, len, hash })
                }
            };
            aside.entries.insert(path.to_string(), kept);
            Ok(())
        })?;
        Ok(aside)
    }

    /// Every path read, sent or not.
    pub(super) fn paths(&self) -> impl Iterator<Item = &String> {
        self.entries.keys()
    }

    /// Appends each entry the other end lacks to `tar`, its hash before it.
    pub(super) fn append<W: Write>(mut self, tar: &mut tar::Builder<W>) -> anyhow::Result<()> {
        for (path, kept) in &self.entries {
            let Some(Kept { at, len, hash }) = kept else {
                continue;
            };
            let mut header = tar::Header::new_gnu();
            header.set_size(*len);
            header.set_mode(0o600);
            tar.append_pax_extensions([(stream::SHA256, hash.as_bytes())])?;
            self.file.seek(SeekFrom::Start(*at))?;
            tar.append_data(&mut header, path, (&self.file).take(*len))?;
        }
        Ok(())
    }
}
