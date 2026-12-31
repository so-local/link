//! Which programs a sandbox may start, each resolved to the file it runs.

use std::path::{Path, PathBuf};

use link_format::WithinExt;
use link_sandbox_client::{Confinement, Programs};

/// `c`'s programs resolved through links. One in a folder it may write,
/// or in `temp` ([`link_sandbox_confine::programs::temp_folders`]), is refused: the program would write
/// the program it runs. So is a folder holding one of those. A
/// build folder is the one exception ([`Confinement::builds`]): what a
/// build makes there (build scripts, tests), or an install unpacks, runs
/// by design. None: any program.
pub fn programs(c: &Confinement, temp: &[PathBuf]) -> anyhow::Result<Programs> {
    let Programs::Only(allowed) = &c.commands else {
        return Ok(Programs::Any);
    };
    let mut programs = Vec::new();
    for entry in allowed {
        let program = link_sandbox_confine::resolve(entry);
        // In one of them it runs whether it's listed or not.
        let built = |build: &PathBuf| program.starts_with(link_sandbox_confine::resolve(build));
        if c.builds.iter().any(built) {
            programs.push(program);
            continue;
        }
        others_link(entry)?;
        // A folder, or what may become one: only a file is judged as one.
        let folder = !program.is_file();
        for written in c
            .write
            .iter()
            .flat_map(|w| [w.clone(), link_sandbox_confine::resolve(w)])
            .chain(temp.iter().cloned())
        {
            let why = if folder && program == written {
                format!(
                    "is a folder the sandbox may write, so it could put a program there: {}",
                    link_sandbox_confine::programs::BUILD_INSTEAD
                )
            } else if program.starts_with(&written) {
                format!(
                    "is in {}, which the sandbox may write, so it could replace it: {}",
                    written.display(),
                    link_sandbox_confine::programs::BUILD_INSTEAD
                )
            } else if folder && written.starts_with(&program) {
                format!(
                    "holds {}, which the sandbox may write, so it could put a program there: \
                     name each program instead",
                    written.display()
                )
            } else {
                continue;
            };
            return Err(link_format::refused(anyhow::anyhow!(
                "[commands] {} {why}",
                named(entry, &program)
            )));
        }
        programs.push(program);
    }
    Ok(Programs::Only(programs))
}

/// `entry` as it's written, and the `program` it leads to where that's
/// another path.
fn named(entry: &Path, program: &Path) -> String {
    match entry == program {
        true => entry.display().to_string(),
        false => format!("{} ({})", entry.display(), program.display()),
    }
}

/// An error if another user's link is on the way to `program`: they could
/// lead it to any other. The user's own are followed, as the system's and
/// Homebrew's are, and each link one leads on to is judged alike.
fn others_link(program: &Path) -> anyhow::Result<()> {
    use std::os::unix::fs::MetadataExt;
    use std::path::Component;
    // SAFETY: geteuid has no preconditions.
    let own = unsafe { libc::geteuid() };
    let mut real = PathBuf::from("/");
    let mut rest = program.to_path_buf();
    // One that leads round to itself is left to `resolve`.
    for _ in 0..crate::constants::LINKS_FOLLOWED {
        let mut parts = rest.components();
        let link = loop {
            match parts.next() {
                None => return Ok(()),
                Some(Component::RootDir) => real = PathBuf::from("/"),
                Some(Component::ParentDir) => {
                    real.pop();
                }
                Some(Component::Normal(part)) => {
                    let next = real.join(part);
                    if let Ok(meta) = std::fs::symlink_metadata(&next) // none there: no link
                        && meta.is_symlink()
                    {
                        break (next, meta.uid());
                    }
                    real = next;
                }
                Some(Component::CurDir | Component::Prefix(_)) => {}
            }
        };
        let (at, owner) = link;
        if owner != own
            && owner != 0
            && let Err(refused) = link_sandbox_confine::resolve_grant(&at)
            && refused.at == at
        {
            return Err(link_sandbox_confine::GrantRefused {
                grant: program.to_path_buf(),
                real: Some(link_sandbox_confine::resolve(program)),
                ..refused
            }
            .into());
        }
        let target = std::fs::read_link(&at).within(format!("reading {}", at.display()))?;
        rest = target.join(parts.as_path());
    }
    Ok(())
}
