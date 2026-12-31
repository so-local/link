//! The program that opens a page in your browser.

use anyhow::ensure;
use link_format::WithinExt;
use std::time::Duration;

/// A launcher, given its page.
pub(super) struct Launched {
    program: String,
    /// Its end, once it has: waited for as long as this bridge runs.
    end: tokio::sync::oneshot::Receiver<std::io::Result<std::process::Output>>,
}

/// Opens `url` with `launcher`, found on the system's `PATH`, with your
/// desktop session's variables and none of the program's (its proxy, a
/// harness's HOME).
pub(super) fn spawn(
    launcher: &[String],
    desktop: &[(String, String)],
    url: &str,
) -> anyhow::Result<Launched> {
    let (program, args) = launcher.split_first().within("nothing opens pages here")?;
    let mut command = link_secretive::process::command(program);
    command
        .args(args)
        .arg(url)
        .env_clear()
        .env("PATH", link_sandbox_route::desktop::SYSTEM_PATH)
        .envs(desktop.iter().cloned())
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped());
    // The person's, apart from the run that asked: its end isn't theirs.
    let child = link_service::apart::spawn(&mut command)?;
    let (ended, end) = tokio::sync::oneshot::channel();
    std::thread::spawn(move || {
        if let Err(unheard) = ended.send(child.wait_with_output()) {
            link_format::Reported::reported(unheard, "wait for what opened a page");
        }
    });
    Ok(Launched {
        program: program.clone(),
        end,
    })
}

impl Launched {
    /// Returns once it opened its page, or why it didn't. One still running
    /// after a few seconds is taken to have opened it (a browser started in
    /// its place) and left to run.
    pub(super) async fn opened(self) -> anyhow::Result<()> {
        let Ok(output) = tokio::time::timeout(Duration::from_secs(10), self.end).await else {
            return Ok(());
        };
        let output = output.within(format!("waiting for {}", self.program))??;
        let status = output.status;
        ensure!(
            status.success(),
            "{} failed ({status}): {}",
            self.program,
            link_format::said_as_written(&output.stderr)
        );
        Ok(())
    }
}
