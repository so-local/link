//! Hermes's code and its Python's library, compiled while the payload is
//! still staged. Its installer compiles only the packages it installs, and
//! no sandboxed run may write to the published payload: Python would compile
//! each file a start imports again at every start.

use super::*;

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub(super) struct Config {
    /// Python's own compiler, run by the staged interpreter.
    pub compile: Vec<String>,
    /// The paths no run imports, as the compiler's pattern.
    skip: String,
    /// Where Hermes keeps the checkout its compiled code is of.
    stamp: String,
    /// What it keeps there for a checkout, before its commit.
    stamp_prefix: String,
}

impl Config {
    pub fn validate(&self) -> anyhow::Result<()> {
        link_files::Relative::new(&self.stamp)?;
        ensure!(!self.compile.is_empty(), "a bytecode compiler");
        Ok(())
    }
}

/// The compiler over Hermes's code and the library of the interpreter that
/// `environment` runs, in the staged payload at `root`. The paths are the
/// payload's own, so [`Config::skip`] never matches where it stands.
fn command(root: &Path, environment: &Path) -> anyhow::Result<Command> {
    let root = root.canonicalize()?;
    let python = environment.join(&CONFIG.manager.python).canonicalize()?;
    ensure!(
        python.starts_with(root.join(&CONFIG.store)),
        "Hermes runs its staged store interpreter"
    );
    let library = python
        .ancestors()
        .nth(2)
        .context("a staged interpreter's folder")?
        .join(&CONFIG.manager.libraries);
    let mut command = link_secretive::process::command(&python);
    command
        .current_dir(&root)
        .args(&CONFIG.bytecode.compile)
        .args(["-x", &CONFIG.bytecode.skip])
        .arg(&CONFIG.code)
        .arg(library.strip_prefix(&root)?);
    Ok(command)
}

/// Compiles the staged payload at `root`, and says for which checkout, so
/// Hermes doesn't look for older code to remove at every launch. A file that
/// won't compile is said, and compiled by the run that imports it: the
/// install goes on.
pub(super) fn compile(root: &Path, environment: &Path) -> anyhow::Result<()> {
    crate::harness::note_run_failed(
        "compile all of Hermes's code ahead, so it starts slower",
        crate::harness::run_quiet(&mut command(root, environment)?),
    );
    let stamp = format!("{}{}", CONFIG.bytecode.stamp_prefix, CONFIG.commit);
    link_files::write_private(
        &root.join(&CONFIG.code).join(&CONFIG.bytecode.stamp),
        stamp.as_bytes(),
    )?;
    Ok(())
}
