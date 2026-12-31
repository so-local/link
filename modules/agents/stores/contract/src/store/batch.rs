//! A collection's files in one call: [`Request::FilesRead`] reads a
//! folder's files at once, and [`Request::FilesWrite`] writes many, so a
//! caller a region away from its store pays one round trip for a folder,
//! not two a file. A driver kept beside its caller answers them by its
//! own one-file calls ([`answer_by_one`]); one across a network answers
//! each in one trip to what keeps them.

use super::*;

/// The most bytes of files one [`Request::FilesRead`] answers, or one
/// [`Request::FilesWrite`] carries, as they are, not as base64: as base64
/// with its paths, within a bridge's call and answer.
pub const BATCH_MAX: u64 = 32 << 20;

/// A file a [`Request::FilesWrite`] writes: its path, its bytes as
/// base64, and the version it's written over (0: there's none), as
/// [`Request::FileWrite`] names them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Put {
    pub path: String,
    pub data: String,
    pub version: u64,
}

/// A file a [`Reply::Read`] answers: its path, its bytes as base64, and
/// its version.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Named {
    pub path: String,
    pub data: String,
    pub version: u64,
}

/// What one file of a [`Request::FilesWrite`] came to: written, its new
/// version, or not, its version now (0 for none), as
/// [`Reply::Wrote`] and [`Reply::Stale`] say of one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Version {
    pub wrote: bool,
    pub version: u64,
}

impl From<Version> for Written {
    fn from(version: Version) -> Self {
        match version.wrote {
            true => Written::Version(version.version),
            false => Written::Stale(version.version),
        }
    }
}

/// An error unless `files` is a batch a driver takes: at least one, at
/// most [`FILES_MAX`], each path a file's of one collection, no path
/// twice, each within its size, and all of them within [`BATCH_MAX`].
pub fn check_puts(files: &[Put]) -> anyhow::Result<()> {
    anyhow::ensure!(
        !files.is_empty() && files.len() <= FILES_MAX,
        "a batch writes 1 to {FILES_MAX} files, not {}",
        files.len()
    );
    let collection = crate::storage::Collection::of_path(&files[0].path);
    let mut paths = std::collections::BTreeSet::new();
    let mut bytes = 0u64;
    for put in files {
        check_file_path(&put.path, false)?;
        anyhow::ensure!(
            crate::storage::Collection::of_path(&put.path) == collection,
            "a batch's files are of one collection: {} isn't",
            link_format::clean(&put.path)
        );
        anyhow::ensure!(
            paths.insert(put.path.as_str()),
            "a batch writes {} twice",
            link_format::clean(&put.path)
        );
        bytes += file_data(&put.path, &put.data)?.len() as u64;
    }
    anyhow::ensure!(
        bytes <= BATCH_MAX,
        "a batch writes at most {BATCH_MAX} bytes, not {bytes}"
    );
    Ok(())
}

/// `request`, a [`Request::FilesRead`] or [`Request::FilesWrite`],
/// answered by `one`, the driver's own answer to a one-file call:
/// listed, then each file read or written in turn, each written or
/// stale apart from the rest. For a driver kept beside its caller, whose
/// calls cost no trip.
pub fn answer_by_one(
    request: &Request,
    mut one: impl FnMut(&Request) -> anyhow::Result<Reply>,
) -> anyhow::Result<Reply> {
    use base64::Engine as _;
    match request {
        Request::FilesRead {
            agent,
            folder,
            after,
        } => {
            check_file_path(folder, true)?;
            let paths = match one(&Request::FileList {
                agent: agent.clone(),
                folder: folder.clone(),
            })? {
                Reply::Files { files } => files,
                other => return unexpected("driver", &other),
            };
            let mut files = Vec::new();
            let mut bytes = 0u64;
            let mut more = false;
            for path in paths
                .into_iter()
                .filter(|path| after.as_ref().is_none_or(|after| path > after))
            {
                let file = match one(&Request::FileRead {
                    agent: agent.clone(),
                    path: path.clone(),
                })? {
                    Reply::File { file } => file,
                    other => return unexpected("driver", &other),
                };
                let Some(file) = file else { continue };
                let size = base64::engine::general_purpose::STANDARD
                    .decode(&file.data)?
                    .len() as u64;
                if !files.is_empty() && bytes + size > BATCH_MAX {
                    more = true;
                    break;
                }
                bytes += size;
                files.push(Named {
                    path,
                    data: file.data,
                    version: file.version,
                });
            }
            Ok(Reply::Read { files, more })
        }
        Request::FilesWrite { agent, files } => {
            check_puts(files)?;
            let mut versions = Vec::with_capacity(files.len());
            for put in files {
                let version = match one(&Request::FileWrite {
                    agent: agent.clone(),
                    path: put.path.clone(),
                    data: put.data.clone(),
                    version: put.version,
                })? {
                    Reply::Wrote { version } => Version {
                        wrote: true,
                        version,
                    },
                    Reply::Stale { version } => Version {
                        wrote: false,
                        version,
                    },
                    other => return unexpected("driver", &other),
                };
                versions.push(version);
            }
            Ok(Reply::Versions { versions })
        }
        _ => anyhow::bail!("not a batch of files"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn put(path: &str, bytes: &[u8]) -> Put {
        use base64::Engine as _;
        Put {
            path: path.into(),
            data: base64::engine::general_purpose::STANDARD.encode(bytes),
            version: 0,
        }
    }

    /// A batch is of one collection, each path once, within its sizes.
    #[test]
    fn a_batch_is_of_one_collection_each_path_once() {
        check_puts(&[
            put("skills/a/SKILL.md", b"a"),
            put("skills/b/SKILL.md", b"b"),
        ])
        .unwrap();
        for bad in [
            vec![],
            vec![
                put("skills/a/SKILL.md", b"a"),
                put("instructions/a.md", b"a"),
            ],
            vec![
                put("skills/a/SKILL.md", b"a"),
                put("skills/a/SKILL.md", b"b"),
            ],
            vec![put("chats/x", b"a")],
        ] {
            assert!(check_puts(&bad).is_err(), "{bad:?}");
        }
    }
}
