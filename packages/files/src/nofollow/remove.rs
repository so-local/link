//! A folder removed with all it holds, each name from its folder's handle.

use super::*;

impl Dir {
    /// Removes `name` in this folder and all it holds: each name reached
    /// from its folder's handle, a link removed itself, never followed.
    /// Each folder of this user's that its owner may not list, write or
    /// search (a Go module cache's, `0555`) is given them first, so its
    /// names can go. A folder past [`DEEPEST`] deep is never walked
    /// into there (each level a handle) but raised, renamed into `name`
    /// itself, and removed on the next walk, of [`DEEPEST`] more at most:
    /// whoever deepens it meanwhile can't hold the caller. What can go
    /// goes, past a name that can't: the error names the first left, by
    /// its path from `name`, with the kind of its cause.
    pub fn remove_all(&self, name: &OsStr) -> io::Result<()> {
        let mut raised = 0;
        for _ in 0..DEEPEST {
            let before = raised;
            let done = self.remove_under(name, 1, None, Some(&mut raised));
            if done.is_ok() || raised == before {
                return done;
            }
        }
        self.remove_under(name, 1, None, None)
    }

    /// [`Dir::remove_all`]'s walk, `depth` folders down in `top`, the
    /// folder removed: a folder too deep goes there, counted in `raised`;
    /// none, it's refused.
    fn remove_under(
        &self,
        name: &OsStr,
        depth: usize,
        top: Option<&Dir>,
        mut raised: Option<&mut usize>,
    ) -> io::Result<()> {
        let at = |err: io::Error| left_at(name, err);
        if self.kind(name).map_err(at)? != Kind::Folder {
            return self.remove_file(name).map_err(at);
        }
        let inside = match self.folder(name) {
            // Closed to its owner too: given back before it's opened.
            Err(err) if err.kind() == io::ErrorKind::PermissionDenied => {
                self.owner_rights(name, 0o700, true).map_err(at)?;
                self.folder(name)
            }
            opened => opened,
        }
        .map_err(at)?;
        inside.owner_may_empty().map_err(at)?;
        if depth > DEEPEST {
            let (Some(top), Some(raised)) = (top, raised) else {
                return Err(at(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "folders too deep to remove at once: remove it again to go on",
                )));
            };
            return self.raise(name, top, raised).map_err(at);
        }
        let mut first = None;
        for entry in inside.names().map_err(at)? {
            // A name gone meanwhile is as good as removed.
            if let Err(err) = inside.remove_under(
                &entry,
                depth + 1,
                Some(top.unwrap_or(&inside)),
                raised.as_deref_mut(),
            ) && err.kind() != io::ErrorKind::NotFound
            {
                first.get_or_insert(io::Error::new(
                    err.kind(),
                    format!("{}/{err}", Path::new(name).display()),
                ));
            }
        }
        match first {
            Some(err) => Err(err),
            None => self.remove_folder(name).map_err(at),
        }
    }

    /// Moves folder `name` into `top` under a name nothing there has,
    /// counted in `raised` once it's there: one that can't go isn't.
    pub(super) fn raise(&self, name: &OsStr, top: &Dir, raised: &mut usize) -> io::Result<()> {
        for n in *raised + 1.. {
            let free = OsString::from(format!("lnk-raised-{n}"));
            match self.rename_new_to(name, top, &free) {
                Ok(()) => {
                    *raised = n;
                    break;
                }
                Err(err) if err.kind() == io::ErrorKind::AlreadyExists => {}
                Err(err) => return Err(err),
            }
        }
        Ok(())
    }

    /// Whether this user owns the folder `name` in this one and lacks one
    /// of `rights` to it (`0o500`: to list and search it), which `give`
    /// gives them: false for a link, and for what isn't a folder. On Linux
    /// it's judged and given on the same folder. macOS has no such handle to
    /// a folder closed to its owner, so there it's by its name both times,
    /// and what's given may be another put there between, never a link's.
    pub fn owner_rights(&self, name: &OsStr, rights: u32, give: bool) -> io::Result<bool> {
        #[cfg(target_os = "linux")]
        let (held, folder, uid, mode) = {
            use std::os::unix::fs::MetadataExt;
            let held =
                File::from(self.open_at(name, libc::O_PATH | libc::O_NOFOLLOW | libc::O_CLOEXEC)?);
            let meta = held.metadata()?;
            (held, meta.is_dir(), meta.uid(), meta.mode())
        };
        #[cfg(not(target_os = "linux"))]
        let (folder, uid, mode) = {
            let stat = self.stat(name)?;
            (stat.kind == Kind::Folder, stat.uid as u32, stat.mode)
        };
        // SAFETY: geteuid has no failure.
        if !folder || uid != unsafe { libc::geteuid() } || mode & rights == rights {
            return Ok(false);
        }
        if give {
            let mode = (mode | rights) & 0o7777;
            // A handle that only passes takes no `fchmod`; its own name
            // leads to the very folder it holds.
            #[cfg(target_os = "linux")]
            std::fs::set_permissions(
                format!("/proc/self/fd/{}", held.as_raw_fd()),
                std::os::unix::fs::PermissionsExt::from_mode(mode),
            )?;
            #[cfg(not(target_os = "linux"))]
            {
                let c = c_name(name)?;
                // SAFETY: a valid folder handle and C string.
                check(unsafe {
                    libc::fchmodat(
                        self.fd(),
                        c.as_ptr(),
                        mode as libc::mode_t,
                        libc::AT_SYMLINK_NOFOLLOW,
                    )
                })?;
            }
        }
        Ok(true)
    }

    /// Gives this folder's owner the right to list, search and write it
    /// (`u+rwx`, on the handle), where this user owns it and lacks one:
    /// the folder is going, and its names with it.
    fn owner_may_empty(&self) -> io::Result<()> {
        use std::os::unix::fs::MetadataExt;
        let metadata = self.metadata()?;
        // SAFETY: geteuid has no failure.
        if metadata.uid() == unsafe { libc::geteuid() } && metadata.mode() & 0o700 != 0o700 {
            self.set_mode((metadata.mode() | 0o700) & 0o7777)?;
        }
        Ok(())
    }
}
