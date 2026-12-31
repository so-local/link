//! `lnk-gcp connect`: a Google Cloud account that gcloud, rclone and
//! Google's libraries all act as. It is one credential file, a service
//! account's key (`--credential-file`) or your own login's application
//! default credentials (`gcloud auth application-default login`, once, in
//! a gcloud folder of Link's, so your own stay as they are, and only in a
//! terminal), kept in Link's settings (`gcp/credentials/<name>.json`,
//! only yours), so
//! every part of Link using the account is the same identity. Or it is
//! this Compute Engine machine's own service account (`--machine`), which
//! each of them gets from the machine's metadata server, and no file at
//! all. Questions and gcloud's own output go to stderr: stdout is the
//! account, as JSON.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;

use anyhow::{Context, anyhow, bail, ensure};
use link_cloud_contract::{Account, Reply};
use link_format::{
    Command, Exit, Foreign, Note, Out, Progress, Question, Report, WithinExt, phrase, prose,
    sentence,
};
use link_gcp::flags::GcpConnectArgs as Connect;
use link_secretive::Secret;

use crate::metadata::{self, Metadata, Reading};

/// The variable naming an account's credential file, for rclone and
/// Google's libraries.
pub const CREDENTIALS: &str = "GOOGLE_APPLICATION_CREDENTIALS";

/// gcloud's variable for acting as the saved credential file instead of
/// its independently configured login, for service and personal accounts.
pub(crate) const OVERRIDE: &str = "CLOUDSDK_AUTH_CREDENTIAL_FILE_OVERRIDE";

/// The folder in the credentials' own that gcloud signs in to buckets in,
/// gone once it has.
const SIGN_IN: &str = "sign-in";

/// Who an account acts as, and where its credentials are.
enum Who {
    /// A service account, by its email, with its key's project and the
    /// key itself.
    Service {
        email: String,
        project: Option<String>,
        key: Secret,
    },
    /// A person's login (application default credentials), by gcloud's
    /// account when it's known.
    Person {
        account: Option<String>,
        credentials: Secret,
    },
    /// This machine's attached service account, by its email, with the
    /// machine's project and zone where the flags don't name them. Its
    /// credentials stay with the metadata server.
    Machine {
        email: String,
        project: Option<String>,
        zone: Option<String>,
    },
}

/// Where a connected account's credentials come from, as its settings
/// name it: a credential file ([`CREDENTIALS`]), or this machine's
/// metadata server (`GCE_METADATA_HOST`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Credential {
    File,
    Machine,
}

/// The kind of credential settings name, where `has` says which settings
/// there are; none when they name neither, or both.
pub(crate) fn credential(has: impl Fn(&str) -> bool) -> Option<Credential> {
    match (has(CREDENTIALS), has(&metadata::settings().host_variable)) {
        (true, false) => Some(Credential::File),
        (false, true) => Some(Credential::Machine),
        _ => None,
    }
}

pub fn connect(out: &mut Out, options: Connect) -> Result<Account, Report> {
    let name = options.name.clone();
    if name.is_empty()
        || !name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    {
        return Err(
            Report::error(sentence!("{} can't name an account.", Foreign::new(&name)))
                .why(prose!("Use lowercase letters, digits and dashes."))
                .exit(Exit::Usage),
        );
    }
    // A service account's key that gcloud's own login may be, used only
    // when gcloud is signed in as that service account.
    let named =
        link_secretive::Secret::from_env(CREDENTIALS).map(|path| PathBuf::from(path.expose()));
    // Your login is signed in to in a browser, its code typed back here:
    // with no one at a terminal, no sign-in starts. A named key may need
    // none, which `your_login` sees once it knows who gcloud is.
    if options.credential_file.is_none() && !options.machine && named.is_none() && !out.can_ask() {
        return Err(no_terminal(out));
    }
    let gcloud = match crate::cli::find("gcloud") {
        Some(gcloud) => Some(gcloud),
        None => match crate::install::offer(out) {
            Ok(installed) => installed,
            Err(err) => {
                out.block(link_cloud_contract::warned(
                    sentence!("Gcloud didn't install."),
                    err,
                ));
                None
            }
        },
    };
    let get = |key: &str| gcloud.as_deref().and_then(|g| config_value(g, key));
    let who = match (&options.credential_file, options.machine) {
        (Some(_), true) => {
            return Err(Report::error(sentence!(
                "An account is a credential file or this machine's service account, never both."
            ))
            .next(
                out.typed().without(&[("--credential-file", true)]),
                "act as this machine",
            )
            .exit(Exit::Usage));
        }
        (Some(file), false) => given_credential_file(file)?,
        (None, true) => this_machine(out, &metadata::Server::new()?, &options)?,
        (None, false) => your_login(out, gcloud.as_deref(), &get, named.as_deref())?,
    };
    let found = match &who {
        Who::Service { project, .. } | Who::Machine { project, .. } => project.clone(),
        Who::Person { .. } => None,
    };
    let project = match options.project.clone().or(found) {
        Some(project) => project,
        None => which_project(out, gcloud.as_deref(), get("project"))?,
    };
    if project.is_empty() {
        return Err(Report::error(sentence!("A project is needed."))
            .next(in_project(out), "name its ID")
            .exit(Exit::Usage));
    }
    let found = match &who {
        Who::Machine { zone, .. } => zone.clone(),
        Who::Service { .. } | Who::Person { .. } => None,
    };
    let zone = options
        .zone
        .clone()
        .or(found)
        .or_else(|| get("compute/zone"))
        .unwrap_or_else(|| "us-central1-a".into());
    let mut env = BTreeMap::from([
        ("CLOUDSDK_CORE_PROJECT".to_string(), project.clone()),
        ("CLOUDSDK_COMPUTE_ZONE".to_string(), zone.clone()),
    ]);
    // Checked before it replaces what the name had.
    let mut staged = None;
    let (identity, login) = match &who {
        Who::Service { email, key, .. } => {
            staged = Some(Staged::new(&name, key)?);
            (
                format!("Google Cloud as {email}"),
                format!("the service account {email} (its key)"),
            )
        }
        Who::Person {
            account: Some(email),
            credentials,
        } => {
            staged = Some(Staged::new(&name, credentials)?);
            env.insert("CLOUDSDK_CORE_ACCOUNT".into(), email.clone());
            (
                format!("Google Cloud as {email}"),
                format!("gcloud as {email}"),
            )
        }
        Who::Person {
            account: None,
            credentials,
        } => {
            staged = Some(Staged::new(&name, credentials)?);
            (
                "Google Cloud (a login's credential file)".to_string(),
                "the credential file you gave".to_string(),
            )
        }
        Who::Machine { email, .. } => {
            let settings = metadata::settings();
            env.insert(settings.host_variable.clone(), settings.host.clone());
            env.insert("CLOUDSDK_CORE_ACCOUNT".into(), email.clone());
            (
                format!("Google Cloud as {email}"),
                format!("this machine's service account {email}"),
            )
        }
    };
    let checked = {
        let mut env = env.clone();
        if let Some(staged) = &staged {
            saved(&mut env, &staged.file);
        }
        env.into_iter().map(|(k, v)| (k, v.into())).collect()
    };
    match &gcloud {
        Some(_) => {
            let cli = crate::cli::Cli::new("gcloud", checked)?;
            if let Err(err) = cli.run(&["projects", "describe", &project, "--format", "json"]) {
                return Err(Report::error(sentence!(
                    "Google Cloud refused the project {} for this account.",
                    Foreign::new(&project)
                ))
                .why(link_format::Prose::from(link_format::Sentence::adopt(
                    &format!("It may not exist, or this account can't use it: {err:#}"),
                )))
                .next(in_project(out), "connect with another project")
                .exit(Exit::Usage));
            }
        }
        None => out.block(Note(sentence!(
            "Boxes need gcloud, which isn't installed: lnk box create installs it, or \
             https://cloud.google.com/sdk/docs/install (or brew install --cask \
             google-cloud-sdk). Buckets don't. Without it, whether Google Cloud takes this \
             account and its project wasn't checked."
        ))),
    }
    // Accepted: it's the account's from here. The file the name had stays
    // until `lnk cloud` has saved the account, and goes by `disconnect`.
    if let Some(staged) = staged {
        saved(&mut env, &staged.accept()?);
    }
    Ok(Account {
        name,
        kind: "gcp".into(),
        place: zone,
        identity,
        login,
        region: None,
        profile: None,
        project: Some(project),
        settings: env,
        env: BTreeMap::new(),
        machine: None,
    })
}

/// What was typed, by a service account's key instead.
fn by_key(out: &Out) -> Command {
    let typed = out
        .typed()
        .without(&[("--credential-file", true), ("--machine", false)]);
    typed.and("--credential-file key.json")
}

/// What was typed, in another project.
fn in_project(out: &Out) -> Command {
    let typed = out.typed().without(&[("--project", true)]);
    typed.and("--project <id>")
}

/// A login connected with no terminal: refused before anything starts,
/// naming the ways that need no sign-in.
fn no_terminal(out: &Out) -> Report {
    Report::error(sentence!("Signing in to Google Cloud needs a terminal."))
        .why(prose!(
            "Gcloud's sign-in opens a page to approve it and reads its code back from your \
             terminal, and there's none here. A service account's key needs no sign-in."
        ))
        .next(by_key(out), "connect a service account by its key")
        .next(
            out.typed().and("--machine"),
            "act as this Compute Engine machine's own service account",
        )
        .exit(Exit::Usage)
}

/// The project new things go in, when neither `--project` nor the
/// credentials name one. In a terminal, a choice of the projects your
/// gcloud login can see, gcloud's own project first picked, else typed;
/// without one, gcloud's project, said, so `--project` is seen to change
/// it.
fn which_project(
    out: &mut Out,
    gcloud: Option<&Path>,
    gcloud_project: Option<String>,
) -> Result<String, Report> {
    if !out.can_ask()
        && let Some(project) = gcloud_project
    {
        out.block(Note(sentence!(
            "New things go in the project {}, gcloud's: --project picks another.",
            Foreign::new(&project)
        )));
        return Ok(project);
    }
    let projects = gcloud.map(projects).unwrap_or_default();
    if projects.is_empty() {
        let mut question =
            Question::text(sentence!("What is the ID of your Google Cloud project?"))
                .flag("--project");
        if let Some(project) = gcloud_project {
            question = question.default(project);
        }
        return Ok(out.ask(question)?.trim().to_string());
    }
    let first = gcloud_project
        .as_ref()
        .and_then(|p| projects.iter().position(|q| q == p))
        .unwrap_or(0);
    let options = projects
        .iter()
        .map(|id| {
            let about = match Some(id) == gcloud_project.as_ref() {
                true => phrase!("gcloud's project"),
                false => phrase!("a project you can use"),
            };
            (link_format::Value::from(id.clone()), about)
        })
        .collect();
    let chosen = out.ask(
        Question::choose(
            sentence!("Which Google Cloud project should new things go in?"),
            options,
        )
        .default(first)
        .flag("--project"),
    )?;
    Ok(projects[chosen].clone())
}

/// The IDs of the projects your gcloud login can see, none when gcloud
/// can't say.
fn projects(gcloud: &Path) -> Vec<String> {
    let output = link_secretive::process::command(gcloud)
        .args([
            "projects",
            "list",
            "--format=value(projectId)",
            "--sort-by=projectId",
        ])
        .stdin(Stdio::null())
        .output();
    match output {
        Ok(output) if output.status.success() => String::from_utf8_lossy(&output.stdout)
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .map(str::to_string)
            .collect(),
        Ok(output) => {
            link_format::aside_failed(
                "list your Google Cloud projects",
                &String::from_utf8_lossy(&output.stderr).trim().to_string(),
            );
            Vec::new()
        }
        Err(err) => {
            link_format::aside_failed("list your Google Cloud projects", &err);
            Vec::new()
        }
    }
}

/// The settings naming a saved credential file, for Google's libraries
/// and for gcloud.
fn saved(env: &mut BTreeMap<String, String>, file: &Path) {
    let path = file.display().to_string();
    env.insert(CREDENTIALS.to_string(), path.clone());
    env.insert(OVERRIDE.to_string(), path);
}

/// This machine's attached service account, and its project and zone
/// where the flags don't name them, as its metadata server says.
fn this_machine(out: &Out, metadata: &dyn Metadata, options: &Connect) -> Result<Who, Report> {
    let read = |path: &str| -> Result<Option<String>, Report> {
        match metadata.read(path)? {
            Reading::Found(value) if !value.is_empty() => Ok(Some(value)),
            Reading::Found(_) | Reading::Missing => Ok(None),
            Reading::NoServer => Err(Report::error(sentence!(
                "This machine has no Google metadata server, so it isn't a Compute Engine machine."
            ))
            .why(prose!(
                "Only a Compute Engine machine has its own service account. \
                 Elsewhere, connect with a service account's key or your gcloud login."
            ))
            .next(by_key(out), "act as a service account")
            .exit(Exit::Usage)),
        }
    };
    let settings = metadata::settings();
    let Some(email) = read(&settings.email)? else {
        return Err(
            Report::error(sentence!("This machine has no service account attached."))
                .why(prose!(
                    "Attach one to the machine in Google Cloud, then connect again."
                ))
                .exit(Exit::Usage),
        );
    };
    let project = match &options.project {
        Some(_) => None,
        None => read(&settings.project)?,
    };
    // `projects/<number>/zones/<zone>`: its last part.
    let zone = match &options.zone {
        Some(_) => None,
        None => read(&settings.zone)?
            .and_then(|zone| zone.rsplit('/').next().map(str::to_string))
            .filter(|zone| !zone.is_empty()),
    };
    Ok(Who::Machine {
        email,
        project,
        zone,
    })
}

/// The file `--credential-file` names, any refusal of it saying so.
fn given_credential_file(file: &Path) -> anyhow::Result<Who> {
    credential_file(file).within(format!(
        "--credential-file {} can't be used",
        file.display()
    ))
}

/// A credential file you gave: a service account's key, or a login's
/// application default credentials.
fn credential_file(file: &Path) -> anyhow::Result<Who> {
    let text = std::fs::read_to_string(file).within(format!("reading {}", file.display()))?;
    let key: serde_json::Value = serde_json::from_str(&text)
        .within(format!("{} isn't a Google credential file", file.display()))?;
    let who = match key["type"].as_str() {
        Some("service_account") if key["private_key"].as_str().is_none_or(str::is_empty) => {
            bail!("the service account's file holds no private_key, so it isn't its key")
        }
        Some("service_account") => Who::Service {
            email: key["client_email"]
                .as_str()
                .within("the key has no client_email")?
                .to_string(),
            project: key["project_id"].as_str().map(str::to_string),
            key: Secret::new(text),
        },
        Some("authorized_user") => Who::Person {
            account: None,
            credentials: Secret::new(text),
        },
        _ => bail!(
            "{} isn't a service account's key (a JSON file from the Google Cloud console, \
             IAM, Service accounts, Keys)",
            file.display()
        ),
    };
    Ok(who)
}

/// Your own login: gcloud's (signing in if there's none), and its
/// application default credentials, which rclone and Google's libraries
/// act as, made once now. When gcloud is signed in as a service account,
/// it is that account's key `named` (`GOOGLE_APPLICATION_CREDENTIALS`).
fn your_login(
    out: &mut Out,
    gcloud: Option<&Path>,
    get: &dyn Fn(&str) -> Option<String>,
    named: Option<&Path>,
) -> Result<Who, Report> {
    let Some(gcloud) = gcloud else {
        return Err(link_format::refused(anyhow!(
            "signing in to Google Cloud needs gcloud (https://cloud.google.com/sdk/docs/install), \
             or a service account's key: {}",
            by_key(out).text()
        ))
        .into());
    };
    let mut signed_in = get("account");
    if signed_in.is_none() {
        if !out.can_ask() {
            return Err(no_terminal(out));
        }
        out.block(Note(sentence!("Sign in to Google Cloud with gcloud.")));
        gcloud_shown(out, gcloud, &["auth", "login"], None)?;
        signed_in = get("account");
    }
    let who = signed_in.within("gcloud has no account signed in")?;
    if who.ends_with(".gserviceaccount.com") {
        let key = service_key(&who, named, &by_key(out))?;
        if let Some(path) = named {
            out.block(Note(sentence!(
                "Connecting as the service account {}, which gcloud is signed in as, by its \
                 key {} (GOOGLE_APPLICATION_CREDENTIALS).",
                Foreign::new(&who),
                Foreign::new(&path.display().to_string())
            )));
        }
        return Ok(key);
    }
    if !out.can_ask() {
        return Err(no_terminal(out));
    }
    out.block(Progress::new(phrase!(
        "Signing in {} once more, for your buckets (application default credentials)",
        Foreign::new(&who)
    )));
    // In a gcloud folder of Link's own, so your own application default
    // credentials stay as they are; what it saves is kept as the
    // account's file, and the folder goes.
    let own = credentials_dir()?.join(SIGN_IN);
    link_format::aside_unless_missing(&own, std::fs::remove_dir_all(&own));
    link_files::create_private_dir(&own).map_err(anyhow::Error::from)?;
    let signed = gcloud_shown(
        out,
        gcloud,
        &["auth", "application-default", "login"],
        Some(&own),
    )
    .map_err(|err| {
        link_format::refused(anyhow!(
            "the sign-in for buckets didn't finish: in a terminal, {}; or a service account's \
             key: {}: {err:#}",
            out.typed().text(),
            by_key(out).text()
        ))
    })
    .and_then(|()| {
        let adc = own.join("application_default_credentials.json");
        std::fs::read_to_string(&adc)
            .within(format!("reading what gcloud saved ({})", adc.display()))
    });
    link_format::aside_unless_missing(&own, std::fs::remove_dir_all(&own));
    let text = signed?;
    Ok(Who::Person {
        account: Some(who),
        credentials: Secret::new(text),
    })
}

/// The service account `who`, which gcloud is signed in as, by its key
/// `named` (`GOOGLE_APPLICATION_CREDENTIALS`), since gcloud doesn't hand
/// a service account's key out itself. Refused when no key is named, or
/// the one named isn't `who`'s.
fn service_key(who: &str, named: Option<&Path>, by_key: &Command) -> anyhow::Result<Who> {
    const WHY: &str =
        "Link acts as a service account through its key, which gcloud doesn't hand out";
    let who = link_format::clean(who);
    let theirs = by_key.text();
    let Some(path) = named else {
        return Err(link_format::refused(anyhow!(
            "gcloud is signed in as the service account {who}: {WHY}: \
             {theirs}"
        )));
    };
    let given = theirs.replace("key.json", &format!("\"${CREDENTIALS}\""));
    let shown = link_format::clean(&path.display().to_string());
    match credential_file(path) {
        Ok(Who::Service { email, .. }) if email != who => {
            let other = link_format::clean(&email);
            Err(link_format::refused(anyhow!(
                "gcloud is signed in as the service account {who}, and {CREDENTIALS} names the \
                 key of another, {other}: {WHY}: {given} connects as {other}, or \
                 {theirs} with {who}'s key"
            )))
        }
        Ok(key @ Who::Service { .. }) => Ok(key),
        Ok(_) => Err(link_format::refused(anyhow!(
            "gcloud is signed in as the service account {who}, and {CREDENTIALS} names {shown}, \
             a login's credentials, not its key: {WHY}: {given} connects as that login, or \
             {theirs} with {who}'s key"
        ))),
        Err(err) => Err(link_format::refused(anyhow!(
            "gcloud is signed in as the service account {who}, and {CREDENTIALS} names {shown}, \
             which isn't its key ({err:#}): {WHY}: \
             {theirs}"
        ))),
    }
}

/// `gcloud config get-value <key>`; None when unset.
fn config_value(gcloud: &Path, key: &str) -> Option<String> {
    let mut command = link_secretive::process::command(gcloud);
    command.args(["config", "get-value", key]);
    let output = command
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    let value = String::from_utf8_lossy(&output.stdout).trim().to_string();
    (output.status.success() && !value.is_empty() && value != "(unset)").then_some(value)
}

/// Runs gcloud in this terminal, its output on stderr (stdout is the
/// account), a browser left closed where it wouldn't be in front of you,
/// in the gcloud folder `config` when given, else your own.
fn gcloud_shown(
    out: &mut Out,
    gcloud: &Path,
    args: &[&str],
    config: Option<&Path>,
) -> anyhow::Result<()> {
    // gcloud writes to the terminal itself.
    let _ = out.hand_over();
    let mut command = link_secretive::process::command(gcloud);
    command.args(args);
    if let Some(config) = config {
        command.env("CLOUDSDK_CONFIG", config);
    }
    if no_browser() {
        command.arg("--no-launch-browser");
    }
    let status = command
        .stdout(link_format::streams::child_stderr()?)
        .status()
        .within(format!("running gcloud {}", args.join(" ")))?;
    ensure!(status.success(), "gcloud's sign-in didn't finish");
    Ok(())
}

/// The folder of accounts' credential files, only yours.
fn credentials_dir() -> anyhow::Result<PathBuf> {
    Ok(link_files::layout::Hidden::Gcp
        .try_path()?
        .join("credentials"))
}

/// A new credential file for account `name`, never one there already: the
/// one the account has is its own until the account is saved with another.
/// No account's name has a dot.
fn free_file(name: &str) -> anyhow::Result<PathBuf> {
    let dir = credentials_dir()?;
    let mut free = dir.join(format!("{name}.json"));
    let mut others = 1_u32..;
    while free.try_exists()? {
        let next = others.next().unwrap_or_default();
        free = dir.join(format!("{name}.{next}.json"));
    }
    Ok(free)
}

/// A credential given for an account, in a file of its own until Google
/// accepts it ([`Staged::keep`]); it goes when it's never kept.
struct Staged {
    name: String,
    file: PathBuf,
}

impl Staged {
    fn new(name: &str, text: &Secret) -> anyhow::Result<Staged> {
        let dir = credentials_dir()?;
        link_files::create_private_dir(&dir)?;
        let staged = Staged {
            name: name.to_string(),
            file: dir.join(format!("{name}.new")),
        };
        link_files::write_private(&staged.file, text.expose().as_bytes())
            .within(format!("writing {}", staged.file.display()))?;
        Ok(staged)
    }

    /// The account's new credential file, beside one it had.
    fn accept(self) -> anyhow::Result<PathBuf> {
        let kept = free_file(&self.name)?;
        std::fs::rename(&self.file, &kept).within(format!("writing {}", kept.display()))?;
        Ok(kept)
    }
}

impl Drop for Staged {
    fn drop(&mut self) {
        link_format::aside_unless_missing(&self.file, std::fs::remove_file(&self.file));
    }
}

/// Each credential file kept here, by where it is: an account's, and one a
/// connect cut short left.
pub fn held() -> anyhow::Result<Vec<link_core::uninstall::Held>> {
    let dir = credentials_dir()?;
    let mut files = Vec::new();
    for folder in [dir.clone(), dir.join(SIGN_IN)] {
        let entries = match std::fs::read_dir(&folder) {
            Ok(entries) => entries,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => continue,
            Err(err) => return Err(err).within(format!("reading {}", folder.display())),
        };
        for entry in entries {
            let entry = entry?;
            let path = entry.path();
            if entry.file_type()?.is_file()
                && path.extension().is_some_and(|e| e == "json" || e == "new")
            {
                files.push(path);
            }
        }
    }
    files.sort();
    Ok(files
        .into_iter()
        .map(|file| link_core::uninstall::Held {
            what: link_core::uninstall::CredentialKind::CloudAccountKey.into(),
            of: match file.parent() == Some(dir.as_path()) {
                true => format!(
                    "{} (Google Cloud)",
                    file.file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .split('.')
                        .next()
                        .unwrap_or_default()
                ),
                false => "a sign-in to Google Cloud that didn't finish".into(),
            },
            kept: format!("{} (only yours)", file.display()),
            may: "Acts as your Google Cloud account: its boxes and buckets".into(),
        })
        .collect())
}

/// `storage`: the account's own sign-in for its buckets, as rclone's
/// settings (never saved), and what rclone runs with. A service account's
/// key is the bucket's own setting; a person's login goes by the variable,
/// which is one per rclone run; this machine's service account is the
/// one rclone finds itself, at the metadata server.
pub fn storage(account: &Account) -> anyhow::Result<Reply> {
    let reconnect = || {
        format!(
            "{} has no credential file of Link's (connected before Link kept one): \
             lnk cloud connect gcp --name {} again",
            link_format::clean(&account.name),
            link_format::clean(&account.name)
        )
    };
    let mut settings: BTreeMap<String, Secret> = BTreeMap::from([(
        "type".to_string(),
        "google cloud storage".to_string().into(),
    )]);
    match credential(|name| account.setting(name).is_some()) {
        Some(Credential::Machine) => {
            settings.insert("env_auth".into(), "true".to_string().into());
            return Ok(Reply {
                credential: settings,
                ..Reply::default()
            });
        }
        Some(Credential::File) => {}
        None => anyhow::bail!(reconnect()),
    }
    let file = account.setting(CREDENTIALS).with_context(reconnect)?;
    let text = std::fs::read_to_string(file).with_context(reconnect)?;
    let key: serde_json::Value = serde_json::from_str(&text).with_context(reconnect)?;
    let mut env = BTreeMap::new();
    match key["type"].as_str() {
        Some("service_account") => {
            settings.insert("service_account_file".into(), Secret::new(file.to_string()));
        }
        _ => {
            settings.insert("env_auth".into(), "true".to_string().into());
            env.insert(CREDENTIALS.to_string(), Secret::new(file.to_string()));
        }
    }
    Ok(Reply {
        credential: settings,
        env,
        ..Reply::default()
    })
}

/// `disconnect`: the account's credential file, gone (`lnk cloud
/// disconnect`), with what a sign-in cut short left. This machine's
/// service account has none to remove.
pub fn forget(account: &Account) -> anyhow::Result<()> {
    let sign_in = credentials_dir()?.join(SIGN_IN);
    match std::fs::remove_dir_all(&sign_in) {
        Err(err) if err.kind() != std::io::ErrorKind::NotFound => {
            return Err(err).within(format!("removing {}", sign_in.display()));
        }
        _ => {}
    }
    match (
        credential(|name| account.setting(name).is_some()),
        account.setting(CREDENTIALS),
    ) {
        (Some(Credential::File), Some(file)) => remove_kept(Path::new(file)),
        _ => Ok(()),
    }
}

/// Removes `file` when it's Link's own copy of a credential file, never
/// a file it was pointed at elsewhere; nothing when it's gone already.
fn remove_kept(file: &Path) -> anyhow::Result<()> {
    if file.parent() == Some(credentials_dir()?.as_path()) {
        match std::fs::remove_file(file) {
            Err(err) if err.kind() != std::io::ErrorKind::NotFound => return Err(err.into()),
            _ => {}
        }
    }
    Ok(())
}

/// Whether a browser opened here would be in front of the user: not over
/// SSH, and on Linux, not without a display.
fn no_browser() -> bool {
    let var = |name| std::env::var_os(name).is_some_and(|v| !v.is_empty());
    var("SSH_CONNECTION")
        || var("SSH_TTY")
        || (cfg!(target_os = "linux") && !var("DISPLAY") && !var("WAYLAND_DISPLAY"))
}

#[cfg(test)]
mod tests;
