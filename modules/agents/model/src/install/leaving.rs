//! What uninstalling Link deletes of what this module keeps.

use std::ffi::OsStr;
use std::path::Path;

use super::ollama_installed;

/// The part of [`kept`] that is the runtimes a person added.
pub const RUNTIMES_PART: &str = "runtimes";

/// What `lnk uninstall` may delete of this module's: the list of the
/// runtimes a person added (`runtimes`). Ollama isn't Link's, whoever
/// installed it: it stays with its models, a few GB each to download
/// again, and `stays` says how to delete one without Link.
pub fn kept() -> link_core::uninstall::Kept {
    use link_core::uninstall::{Kept, Part};
    Kept {
        parts: vec![Part {
            name: RUNTIMES_PART.into(),
            about: "the model runtimes you added, by their addresses".into(),
            paths: vec![crate::added::path()],
            secrets: Some(Vec::new()),
            ..Part::default()
        }],
        stays: match ollama_installed() {
            Some(installed) => stays(&command_of(&installed, std::env::var_os("PATH").as_deref())),
            None => String::new(),
        },
        ..Kept::default()
    }
}

/// What an uninstall says stays, `ollama` being what runs Ollama's commands.
fn stays(ollama: &str) -> String {
    format!(
        "Ollama and its models: {ollama} list names each model, and {ollama} rm <model> deletes one"
    )
}

/// What runs the commands of Ollama `installed`: `ollama`, but where that is
/// the Mac app. The app puts `ollama` on the PATH only once a person opens
/// it and agrees, and always holds the program itself.
fn command_of(installed: &Path, path: Option<&OsStr>) -> String {
    let program = installed.join("Contents/Resources/ollama");
    let on_path = path.is_some_and(|path| {
        std::env::split_paths(path).any(|folder| folder.join("ollama").is_file())
    });
    match program.is_file() && !on_path {
        true => program.display().to_string(),
        false => "ollama".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A command Link tells a person to run is one there is: the app's own
    /// program where the app never put `ollama` on the PATH.
    #[test]
    fn the_apps_own_program_is_named_where_ollama_is_no_command() {
        let dir = link_test_kit::TempDir::new("ollama-app");
        let app = dir.join("Ollama.app");
        let program = app.join("Contents/Resources/ollama");
        std::fs::create_dir_all(program.parent().unwrap()).unwrap();
        link_test_kit::write_program(&program, "#!/bin/sh\n").unwrap();
        let bin = dir.join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        assert_eq!(
            command_of(&app, Some(bin.as_os_str())),
            program.to_str().unwrap()
        );
        link_test_kit::write_program(&bin.join("ollama"), "#!/bin/sh\n").unwrap();
        assert_eq!(command_of(&app, Some(bin.as_os_str())), "ollama");
        assert_eq!(command_of(&bin.join("ollama"), None), "ollama");
    }
}
