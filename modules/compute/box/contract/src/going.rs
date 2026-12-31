//! A box's hold: what takes something to or from a box shares it for as long
//! as it runs, and a deletion of the box holds it alone, so neither begins
//! while the other is under way. It ends with the process that has it,
//! however that ends. A deletion its cloud was asked for goes on without
//! that process, so it's written in the hold's file before the asking, by
//! the machine's ID there, and stays until it's known to be over.
//!
//! The files are this computer's (`~/.lnk/safe/boxes/holds`): what another
//! computer of yours does to a box holds nothing here.

use std::fs::{File, TryLockError};
use std::io::{Read, Write};

/// Box `name` held, until this is dropped.
#[derive(Debug)]
pub struct Hold {
    file: File,
    name: String,
    path: std::path::PathBuf,
}

impl Hold {
    /// Its cloud is about to be asked to delete machine `id`.
    pub fn begin(&self, id: &str) -> std::io::Result<()> {
        self.end()?;
        (&self.file).write_all(id.as_bytes())?;
        self.file.sync_all()
    }

    /// No deletion of it is under way any more: it's done, or its cloud
    /// says it never began.
    pub fn end(&self) -> std::io::Result<()> {
        use std::io::Seek;
        self.file.set_len(0)?;
        (&self.file).rewind()
    }

    /// The machine whose deletion was begun and isn't known to be over.
    pub fn begun(&self) -> anyhow::Result<Option<String>> {
        let mut id = String::new();
        (&self.file).read_to_string(&mut id).map_err(|err| {
            link_format::refused(anyhow::anyhow!(
                "whether a deletion of your box {name} is under way can't be read from {}: {err}; \
                 lnk box delete {name} or lnk box start {name} writes it again",
                self.path.display(),
                name = self.name
            ))
        })?;
        Ok((!id.is_empty()).then_some(id))
    }
}

/// Box `name` held by something taken to or from it, beside any other that
/// is; none while a deletion of it holds it. One begun and cut off is the
/// caller's to look for ([`Hold::begun`]).
pub fn stays(name: &str) -> anyhow::Result<Option<Hold>> {
    hold(name, File::try_lock_shared)
}

/// Box `name` held by its deletion; none while a move or another deletion
/// holds it.
pub fn goes(name: &str) -> anyhow::Result<Option<Hold>> {
    hold(name, File::try_lock)
}

fn hold(name: &str, lock: fn(&File) -> Result<(), TryLockError>) -> anyhow::Result<Option<Hold>> {
    link_machine::machine::check_name(name)?;
    let dir = link_files::layout::Hidden::Boxes.try_path()?.join("holds");
    link_files::create_private_dir(&dir)?;
    let path = dir.join(format!("{name}.lock"));
    let file = File::options()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(&path)?;
    match lock(&file) {
        Ok(()) => Ok(Some(Hold {
            file,
            name: name.into(),
            path,
        })),
        Err(TryLockError::WouldBlock) => Ok(None),
        Err(TryLockError::Error(err)) => Err(err.into()),
    }
}
