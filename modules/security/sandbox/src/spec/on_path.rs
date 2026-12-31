//! What your shell finds on `PATH` runs outside the sandbox, as you, so no
//! spec writes a folder there, nor one that holds one unless it's kept read
//! only (`[files] keep`).

use std::path::{Path, PathBuf};

use anyhow::{Context, bail, ensure};
use link_sandbox_confine::{Way, keeps, resolve, way};

/// An error if a spec that keeps `keep` read only, and writes `path` at
/// `places` (as named, and where it really is), writes what's in one of
/// `run_path`.
pub(super) fn refused(
    path: &Path,
    places: &[&Path],
    keep: &[PathBuf],
    run_path: &[PathBuf],
    linked: bool,
) -> anyhow::Result<()> {
    let keep: Vec<PathBuf> = keep.iter().map(|kept| resolve(kept)).collect();
    for named in run_path {
        let dir = resolve(named);
        for at in places {
            ensure!(
                !at.starts_with(&dir),
                "{}: {} is on your PATH, so what's written there runs outside the sandbox; no \
                 spec writes it. Name the folders it needs that neither are nor hold it",
                path.display(),
                dir.display()
            );
            // Kept in this one: another it writes inside is judged by itself.
            let kept: Vec<PathBuf> = keep
                .iter()
                .filter(|kept| kept.starts_with(at) && kept != at)
                .cloned()
                .collect();
            let inside = dir.starts_with(at);
            ensure!(
                !inside || keeps(&kept, &dir),
                "{}: {} in it is on your PATH, so what's written there runs outside the sandbox. \
                 Keep that one read only: [files] keep, or --files.keep {}",
                path.display(),
                dir.display(),
                dir.display()
            );
            let way = way(named).with_context(|| {
                format!(
                    "where {}, on your PATH, leads can't be told",
                    named.display()
                )
            })?;
            if let Some((through, _)) = open_in(&way, at, &kept) {
                bail!(
                    "{}: {} is on your PATH and leads through {}, which would be written, so what \
                     your shell runs could be changed. Name {} itself on your PATH",
                    path.display(),
                    named.display(),
                    through.display(),
                    dir.display()
                );
            }
            // A folder outside what's written may hold a link into it
            // (`npm link`).
            if inside || linked {
                led_out(path, at, &kept, &dir, inside)?;
            }
        }
    }
    Ok(())
}

/// An error if a program in `dir`, a folder on your PATH, is a link that
/// leads through or to what's written in `at`: changed there, it runs from
/// `dir`. A folder that isn't `inside` it and can't be listed is passed over.
fn led_out(
    path: &Path,
    at: &Path,
    kept: &[PathBuf],
    dir: &Path,
    inside: bool,
) -> anyhow::Result<()> {
    let untold = || format!("what's in {}, on your PATH, can't be told", dir.display());
    let programs = match std::fs::read_dir(dir) {
        Ok(programs) => programs,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        // Another user's folder on PATH: nothing here reads what's in it.
        Err(err) if !inside && err.kind() == std::io::ErrorKind::PermissionDenied => return Ok(()),
        Err(err) => return Err(err).with_context(untold),
    };
    for program in programs {
        let program = program.with_context(untold)?;
        if !program.file_type().with_context(untold)?.is_symlink() {
            continue;
        }
        let way = match way(&program.path()) {
            Ok(way) => way,
            // A link in another folder that leads in a circle runs nothing.
            Err(_) if !inside => continue, // Outside what's written, as above.
            Err(err) => return Err(err).with_context(untold),
        };
        if let Some((through, next)) = open_in(&way, at, kept) {
            let program = program.path();
            bail!(
                "{}: {}, on your PATH, is a link that leads through {}, which would be written, \
                 and runs outside the sandbox. {}",
                path.display(),
                program.display(),
                through.display(),
                match next {
                    Next::Keep(folder) => format!(
                        "Keep this folder read only too: --files.keep {}",
                        folder.display()
                    ),
                    Next::Straight => format!(
                        "Replace {} with a link straight to {}",
                        program.display(),
                        way.end.display()
                    ),
                    Next::Move => format!(
                        "Move {} into a folder of its own, link to it there and keep that folder \
                         read only too",
                        way.end.display()
                    ),
                }
            );
        }
    }
    Ok(())
}

/// What closes a place on a way that's written.
enum Next {
    /// This folder kept too.
    Keep(PathBuf),
    /// A link that doesn't pass it.
    Straight,
    /// Its end in another folder.
    Move,
}

/// The first place on `way` that's written in `at`, and what closes it: one
/// that's in none of `kept` and holds none, since those above one stay.
fn open_in(way: &Way, at: &Path, kept: &[PathBuf]) -> Option<(PathBuf, Next)> {
    let open = |place: &&PathBuf| {
        place.starts_with(at)
            && place.as_path() != at
            && !keeps(kept, place)
            && !kept.iter().any(|kept| kept.starts_with(place))
    };
    let holder = |place: &Path| {
        let holds = place.parent().filter(|holds| *holds != at);
        holds.map(|holds| Next::Keep(holds.to_path_buf()))
    };
    if let Some(link) = way.links.iter().find(open) {
        return Some((link.clone(), holder(link).unwrap_or(Next::Straight)));
    }
    if open(&&way.end) {
        return Some((way.end.clone(), holder(&way.end).unwrap_or(Next::Move)));
    }
    let crossed = way.passed.iter().find(open)?;
    Some((crossed.clone(), Next::Keep(crossed.clone())))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A project that holds a folder on your PATH is written once that one is
    /// kept, with every program a link there leads to.
    #[test]
    fn a_project_is_written_once_its_folder_on_path_is_kept() {
        let root = link_test_kit::TempDir::new("on-path");
        let root = root.canonicalize().unwrap();
        let app = root.join("app");
        let (bin, tool) = (app.join("modules/bin"), app.join("modules/tool"));
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::create_dir_all(&tool).unwrap();
        let judged = |write: &Path, keep: &[&Path]| {
            let keep: Vec<PathBuf> = keep.iter().map(|kept| kept.to_path_buf()).collect();
            refused(write, &[write], &keep, std::slice::from_ref(&bin), false)
        };
        let why = judged(&app, &[]).unwrap_err().to_string();
        assert!(
            why.contains(&format!("--files.keep {}", bin.display())),
            "{why}"
        );
        judged(&app, &[&bin]).unwrap();
        judged(&app, &[&app.join("modules")]).unwrap();
        // The folder itself, one in it, and one kept elsewhere or whole.
        for write in [&bin, &bin.join("more")] {
            assert!(judged(write, &[&bin]).is_err());
        }
        for keep in [&tool, &app, &root] {
            assert!(judged(&app, &[keep]).is_err(), "{}", keep.display());
        }
        // One it writes inside what's kept is judged by itself.
        assert!(judged(&app.join("modules"), &[&app.join("modules")]).is_err());

        std::fs::write(tool.join("run.js"), "x").unwrap();
        std::os::unix::fs::symlink("../tool/run.js", bin.join("run")).unwrap();
        std::os::unix::fs::symlink("/usr/bin/env", bin.join("env")).unwrap();
        let why = judged(&app, &[&bin]).unwrap_err().to_string();
        assert!(
            why.contains(&format!("--files.keep {}", tool.display())),
            "{why}"
        );
        judged(&app, &[&bin, &tool]).unwrap();
    }

    /// What a program's link passes through on its way could be led elsewhere
    /// too: another link, one to a file not there yet, or a folder it leaves.
    #[test]
    fn every_place_a_program_passes_through_is_kept() {
        use std::os::unix::fs::symlink;
        let root = link_test_kit::TempDir::new("on-path-way");
        let root = root.canonicalize().unwrap();
        let app = root.join("app");
        let bin = app.join("modules/.bin");
        for folder in ["app/modules/.bin", "app/packages/foo", "app/through", "opt"] {
            std::fs::create_dir_all(root.join(folder)).unwrap();
        }
        for file in ["app/packages/foo/cli.js", "app/top.js", "opt/tool"] {
            std::fs::write(root.join(file), "x").unwrap();
        }
        symlink("../packages/foo", app.join("modules/foo")).unwrap();
        symlink(root.join("opt"), app.join("out")).unwrap();
        let judged = |keep: &[&str]| {
            let keep: Vec<PathBuf> = keep.iter().map(|kept| app.join(kept)).collect();
            refused(&app, &[&app], &keep, std::slice::from_ref(&bin), false)
        };
        // Where it leads, what's kept with its folder and still refused, what
        // the refusal says, and what's kept once it runs.
        type Kept<'a> = &'a [&'a str];
        let cases: [(&str, Kept, String, Option<Kept>); 5] = [
            (
                "../foo/cli.js",
                &["modules/.bin", "packages/foo"],
                format!("--files.keep {}", app.join("modules").display()),
                Some(&["modules", "packages/foo"]),
            ),
            (
                "../../out/tool",
                &["modules"],
                format!("straight to {}", root.join("opt/tool").display()),
                None,
            ),
            (
                "../../dist/x",
                &["modules"],
                format!("--files.keep {}", app.join("dist").display()),
                Some(&["modules", "dist"]),
            ),
            (
                "../../through/../../opt/tool",
                &["modules"],
                format!("--files.keep {}", app.join("through").display()),
                Some(&["modules", "through"]),
            ),
            (
                "../../top.js",
                &["modules"],
                "a folder of its own".into(),
                None,
            ),
        ];
        for (leads, short, says, enough) in cases {
            let program = bin.join("program");
            symlink(leads, &program).unwrap();
            let why = judged(short).expect_err(leads).to_string();
            assert!(why.contains(&says), "{leads}: {why}");
            if let Some(enough) = enough {
                judged(enough).expect(leads);
            }
            std::fs::remove_file(&program).unwrap();
        }
        // The folder on PATH, named through a link in what's written.
        let through = [app.join("out")];
        let why = refused(&app, &[&app], &[], &through, false)
            .unwrap_err()
            .to_string();
        assert!(
            why.contains(&root.join("opt").display().to_string()),
            "{why}"
        );
    }

    /// `npm link` leaves a command in a folder on your PATH that leads into
    /// the project, outside what's written too.
    #[test]
    fn a_command_on_path_that_leads_into_what_is_written_is_named() {
        let root = link_test_kit::TempDir::new("on-path-linked");
        let root = root.canonicalize().unwrap();
        let (app, bin) = (root.join("app"), root.join("global/bin"));
        std::fs::create_dir_all(&app).unwrap();
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::write(app.join("cli.js"), "x").unwrap();
        std::os::unix::fs::symlink(app.join("cli.js"), bin.join("app")).unwrap();
        let why = refused(&app, &[&app], &[], std::slice::from_ref(&bin), true)
            .unwrap_err()
            .to_string();
        assert!(
            why.contains(&bin.join("app").display().to_string()),
            "{why}"
        );
    }
}
