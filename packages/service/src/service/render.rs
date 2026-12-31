//! Rendering a job as a launchd property list or a systemd unit, and the
//! quoting each format needs.

use std::collections::BTreeMap;

use super::{Job, handed_on};

/// The LaunchAgent `label` for `job`.
pub fn plist(label: &str, job: &Job) -> String {
    plist_for(label, job, None, 10)
}

pub(crate) fn plist_for(
    label: &str,
    job: &Job,
    user: Option<&str>,
    restart_seconds: u64,
) -> String {
    let string = |s: &str| format!("<string>{}</string>", xml(s));
    let args: String = job
        .argv
        .iter()
        .map(|a| format!("\n\t\t{}", string(a)))
        .collect();
    let env: String = job
        .env
        .iter()
        .map(|(k, v)| format!("\n\t\t<key>{}</key>\n\t\t{}", xml(k), string(v)))
        .collect();
    let log = job.log.display().to_string();
    let authority = user.map(|user| format!("\t<key>UserName</key>\n\t<string>{}</string>\n\t<key>LimitLoadToSessionType</key>\n\t<string>System</string>\n", xml(user))).unwrap_or_default();
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<!-- Written by lnk; the lnk command that stops it removes it. -->
<plist version="1.0">
<dict>
{authority}
	<key>Label</key>
	<string>{label}</string>
	<key>ProgramArguments</key>
	<array>{args}
	</array>
	<key>EnvironmentVariables</key>
	<dict>{env}
	</dict>
	<key>WorkingDirectory</key>
	{workdir}
	<key>StandardOutPath</key>
	{log}
	<key>StandardErrorPath</key>
	{log}
	<key>RunAtLoad</key>
	<true/>
	<key>KeepAlive</key>
	<true/>
	<key>ThrottleInterval</key>
	<integer>{restart_seconds}</integer>
	<key>ExitTimeOut</key>
	<integer>{ends}</integer>
	<key>ProcessType</key>
	<string>Background</string>
</dict>
</plist>
"#,
        ends = super::ENDS.as_secs(),
        workdir = string(&job.workdir.display().to_string()),
        log = string(&log),
    )
}

fn xml(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// The systemd user unit for `job`.
pub fn unit(job: &Job) -> String {
    unit_for(job, None, 10)
}

pub(crate) fn unit_for(job: &Job, user: Option<&str>, restart_seconds: u64) -> String {
    let exec: Vec<String> = job.argv.iter().map(|a| systemd_quote(a)).collect();
    let env: String = job
        .env
        .iter()
        .map(|(k, v)| format!("Environment={}\n", env_quote(&format!("{k}={v}"))))
        .collect();
    let log = specifiers(&job.log.display().to_string());
    let (ordering, authority, target) = match user {
        Some(user) => (
            "After=network-online.target\nWants=network-online.target\n",
            format!("User={}\n", env_quote(user)),
            "multi-user.target",
        ),
        None => ("", String::new(), "default.target"),
    };
    format!(
        "# Written by lnk; the lnk command that stops it removes it.\n\
         [Unit]\n\
         Description=Link: a background service of lnk\n\
         {ordering}\
         \n\
         [Service]\n\
         {authority}\
         ExecStart={exec}\n\
         {env}\
         WorkingDirectory={workdir}\n\
         StandardOutput=append:{log}\n\
         StandardError=append:{log}\n\
         Restart=always\n\
         RestartSec={restart_seconds}\n\
         TimeoutStopSec={ends}\n\
         \n\
         [Install]\n\
         WantedBy={target}\n",
        exec = exec.join(" "),
        ends = super::ENDS.as_secs(),
        workdir = specifiers(&job.workdir.display().to_string()),
    )
}

/// The systemd user unit running `job` once each time the user's
/// systemd starts ([`start_at_boot`]).
pub fn unit_once(job: &Job) -> String {
    let exec: Vec<String> = job.argv.iter().map(|a| systemd_quote(a)).collect();
    let env: String = job
        .env
        .iter()
        .map(|(k, v)| format!("Environment={}\n", env_quote(&format!("{k}={v}"))))
        .collect();
    let log = specifiers(&job.log.display().to_string());
    format!(
        "# Written by lnk; the lnk command that stops it removes it.\n\
         [Unit]\n\
         Description=Link: a start of lnk's each time this user's systemd starts\n\
         \n\
         [Service]\n\
         Type=oneshot\n\
         RemainAfterExit=yes\n\
         KillMode=process\n\
         ExecStart={exec}\n\
         {env}\
         WorkingDirectory={workdir}\n\
         StandardOutput=append:{log}\n\
         StandardError=append:{log}\n\
         \n\
         [Install]\n\
         WantedBy=default.target\n",
        exec = exec.join(" "),
        workdir = specifiers(&job.workdir.display().to_string()),
    )
}

/// The variables of this process a unit of Link's is handed, with their
/// values ([`setenv_args`] names the same).
pub fn handed_env() -> BTreeMap<String, String> {
    // Names first: a value is read only for a variable handed on.
    std::env::vars_os()
        .filter_map(|(key, _)| key.into_string().ok())
        .filter(|key| handed_on(key))
        .filter_map(|key| Some((std::env::var(&key).ok()?, key)))
        .map(|(value, key)| (key, value))
        .collect()
}

/// An argument of `ExecStart=`, where systemd expands `$` and `%`.
fn systemd_quote(text: &str) -> String {
    let escaped = specifiers(&text.replace('\\', "\\\\").replace('"', "\\\"")).replace('$', "$$");
    format!("\"{escaped}\"")
}

/// An `Environment=` assignment: quoted, `%` escaped, and `$` as it is,
/// since systemd expands no variables there (`$$` would stay doubled).
fn env_quote(text: &str) -> String {
    let escaped = specifiers(&text.replace('\\', "\\\\").replace('"', "\\\""));
    format!("\"{escaped}\"")
}

/// A path setting (`WorkingDirectory=`, `append:`): never quoted, which
/// systemd refuses there, with only its specifiers (`%`) escaped.
fn specifiers(text: &str) -> String {
    text.replace('%', "%%")
}

#[cfg(test)]
#[test]
fn a_service_is_not_told_who_called_the_run_that_wrote_it() {
    assert!(super::handed_on("LNK_SERVICES"));
    for key in [
        "LNK_SANDBOX_CALLER_ID",
        "LNK_SANDBOX_CALLER",
        "LNK_SANDBOX_TOOL",
    ] {
        assert!(!super::handed_on(key), "{key}");
    }
}
