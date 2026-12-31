//! The machines a move goes between: a box made ready and upgraded,
//! the destination chosen, and a box started for it.

use link_format::WithinExt;
use std::process::Stdio;

use anyhow::{anyhow, ensure};
use link_agent::hosted;
use link_box_contract::Listed;
use link_format::{
    Exit, Foreign, Name, Note, Out, Question, Report, cmd, phrase, prose, refused, sentence,
};
use link_workplace::Target;
use serde::Deserialize;

/// The modules a box is given before an agent comes: agent itself, the
/// secret module for `lnk secret delete` to reach its keys there, model,
/// which serves the sandbox's bridge every model call goes through, and
/// storage for its backups when it has a bucket.
fn box_modules(bucket: bool) -> Vec<&'static str> {
    let mut modules = vec!["agent", "secret", "model"];
    if bucket {
        modules.push("storage");
    }
    modules
}

/// Box `name` made ready for an agent: the harness module there and what
/// it needs ([`box_modules`]: agent, which brings the sandbox, secret and
/// model), with `bucket` the storage module for its backups; the sandbox
/// able to run (`lnk sandbox check --ready --yes`: a box's sudo asks nothing); and agents
/// made there behind their proxy from the start (`lnk agent route --direct
/// --default`). A box starts with `lnk` and your login alone; each step
/// leaves what's there as it is. With `harness` one added from outside
/// Link here, the box adds it too, from the same repository, trusting
/// only the key this computer pinned for it. What each step says there (a
/// package manager's lines among it) is kept behind one line of progress,
/// for `who` the box is made ready, and shown only when a step fails.
pub fn ready_box(
    out: &mut Out,
    name: &str,
    bucket: bool,
    harness: Option<&str>,
    who: &Name,
) -> anyhow::Result<()> {
    let _readying = out.activity(phrase!(
        "Getting box {} ready for {}",
        Name::new("box", name),
        who
    ));
    ready_quietly(name, bucket, harness)
}

/// [`ready_box`]'s steps, each kept quiet.
pub(crate) fn ready_quietly(name: &str, bucket: bool, harness: Option<&str>) -> anyhow::Result<()> {
    let mut add = vec!["module", "add"];
    add.extend(box_modules(bucket));
    let outside = harness.and_then(|h| {
        link_core::modules::outside()
            .into_iter()
            .find(|p| p.name == h)
    });
    let mut steps = vec![add];
    if let Some(module) = &outside
        && let (Some(source), Some(key)) = (&module.source, &module.signer)
    {
        steps.push(vec![
            "module",
            "add",
            "--url",
            source.as_str(),
            "--yes",
            "--signer",
            key.as_str(),
        ]);
    }
    steps.push(vec!["sandbox", "check", "--ready", "--yes"]);
    let upstream = crate::machine::guest_upstream(name)?;
    steps.push(
        match link_sandbox_contract::net::Upstream::parse(&upstream)? {
            link_sandbox_contract::net::Upstream::Direct => {
                vec!["agent", "route", "--direct", "--default"]
            }
            link_sandbox_contract::net::Upstream::Http(_) => {
                let address = upstream.trim_start_matches("http://");
                vec!["agent", "route", "--http", address, "--default"]
            }
            _ => vec!["agent", "route", "--socks", upstream.as_str(), "--default"],
        },
    );
    for args in steps {
        // Ctrl-C stopped the move: no step after it.
        ensure!(!link_format::stopping(), "stopped (Ctrl-C)");
        let kept = super::said::Kept::of(
            link_core::lnk()
                .args(["box", "run", name, "--"])
                .args(&args),
        )
        .within("running lnk box run")?;
        if !kept.status.success() {
            return Err(link_format::child_failed(
                kept.status,
                kept.under(format!(
                    "couldn't get your box {name} ready for an agent: lnk {} failed there",
                    args.join(" ")
                )),
            ));
        }
    }
    Ok(())
}

/// Box `name` answers: an error saying why it doesn't, the box, the
/// network or SSH, and what to do, when it doesn't.
pub fn reach(name: &str) -> anyhow::Result<()> {
    let output = link_core::lnk()
        .args(["box", "run", name, "--", "--version"])
        .stdin(Stdio::null())
        .output()
        .within("running lnk box run")?;
    if output.status.success() {
        return Ok(());
    }
    let said = String::from_utf8_lossy(&output.stderr)
        .lines()
        .map(link_format::clean)
        .rfind(|line| !line.trim().is_empty())
        .unwrap_or_default();
    // What its cloud says of it now, not what this computer last saw.
    let listed = boxes(false)
        .ok()
        .and_then(|listed| listed.into_iter().find(|b| b.name == name));
    // One on this computer has no lnk of its own, only this one's.
    if let Some(b) = &listed
        && b.kind == "here"
        && b.state == "running"
    {
        return Err(link_format::refused(anyhow!(
            "your box {name} is on this computer and can't run lnk, so it can't hold an agent: lnk box create <cloud> makes one that can"
        )));
    }
    let state = listed.map(|b| b.state);
    Err(link_format::refused(anyhow!(
        "{}",
        unreachable(name, state.as_deref(), &said)
    )))
}

/// Box `name` kept from being deleted while something is taken to or from
/// it, refused while `lnk box delete` has it, or began to delete it and was
/// cut off, its cloud perhaps still at it.
pub(crate) fn stays(name: &str) -> anyhow::Result<link_box_contract::going::Hold> {
    let hold = waits(name)?;
    if cut_off(name, &hold)? {
        return Err(refused(anyhow!(
            "a deletion of your box {name} was cut off, and its cloud may still be at it, so \
             nothing goes there or leaves it: lnk box start {name} keeps the box, if it's still \
             there, and lnk box delete {name} finishes deleting it, with all that's on it"
        )));
    }
    Ok(hold)
}

/// Box `name` as [`stays`] keeps it, a deletion of it that was cut off or
/// not: for what takes nothing there or from there.
pub(crate) fn waits(name: &str) -> anyhow::Result<link_box_contract::going::Hold> {
    link_box_contract::going::stays(name)?.ok_or_else(|| {
        refused(anyhow!(
            "your box {name} is being deleted, so nothing goes there or leaves it: lnk box list \
             shows it once that's over"
        ))
    })
}

/// Whether a deletion of box `name`, held by `hold`, was cut off. Another
/// machine of its name since isn't the one being deleted, and one its cloud
/// no longer has holds nothing up.
pub(crate) fn cut_off(name: &str, hold: &link_box_contract::going::Hold) -> anyhow::Result<bool> {
    let Some(id) = hold.begun()? else {
        return Ok(false);
    };
    Ok(boxes(true)?
        .iter()
        .any(|b| b.name == name && b.id == id && !b.is_gone()))
}

/// Why box `name` didn't answer, in words a person acts on: from its
/// `state` in its cloud (none: it isn't one of your boxes any more) and
/// what `lnk box run` there `said` last.
fn unreachable(name: &str, state: Option<&str>, said: &str) -> String {
    const NETWORK: [&str; 5] = [
        "Connection refused",
        "timed out",
        "No route to host",
        "Network is unreachable",
        "Could not resolve",
    ];
    const LOGIN: [&str; 2] = ["Permission denied", "Host key verification failed"];
    match state {
        None => format!(
            "couldn't reach your box {name}: it isn't one of your boxes any more, so it may have \
             been deleted (lnk box list lists them)"
        ),
        Some(state) if state != "running" => format!(
            "couldn't reach your box {name}, which is {state}: lnk box start {name} starts it"
        ),
        Some(_) if NETWORK.iter().any(|w| said.contains(w)) => format!(
            "couldn't reach your box {name}: it runs, but this computer can't reach its SSH \
             port, which the network here may block ({said}); LNK_BOX_SSH=tunnel reaches it \
             through its cloud's tunnel over HTTPS"
        ),
        Some(_) if LOGIN.iter().any(|w| said.contains(w)) => format!(
            "couldn't reach your box {name}: it runs and answers, but refused this computer's \
             SSH login ({said})"
        ),
        Some(_) => format!(
            "couldn't reach your box {name}: it runs, but lnk box run there failed ({said})"
        ),
    }
}

/// Credentials reaching only agent `id`'s buckets, for a box (`lnk storage
/// keys` here); none without the storage module, or buckets with them.
/// Why a cloud made none, `lnk storage keys` says to you, on stderr.
pub(crate) fn bucket_credentials(id: &str) -> Option<link_secretive::Secret<link_secretive::Json>> {
    link_core::find_module("storage")?;
    let output = link_core::lnk()
        .args(["storage", "keys"])
        .args(link_agent::owners::agent_flag(id).ok()?)
        .stdin(Stdio::null())
        .stderr(Stdio::inherit())
        .output()
        .ok()
        .filter(|o| o.status.success())?;
    let printed = link_secretive::Secret::new(output.stdout);
    let keys: link_secretive::Secret<link_secretive::Json> =
        serde_json::from_slice(printed.expose()).ok()?;
    // It replaced the one before only in the clouds that made one, so a key
    // still to revoke stays noted.
    keys.expose()
        .as_object()
        .is_some_and(|k| !k.is_empty())
        .then_some(keys)
}

/// Where `lnk agent move` takes an agent.
#[derive(Debug, PartialEq)]
pub(crate) enum Dest {
    /// This computer.
    Here,
    /// Your box of that name.
    Box(String),
    /// A new box in the cloud account of that name, which has none of yours.
    New(String),
    /// A new box in the cloud account of that name, from your image there.
    Image { account: String, image: String },
    /// The cloud account of that name, which hosts agents itself.
    Hosted(String),
}

impl Dest {
    /// A place [`place`](super::place) names: `None` for a box not made yet.
    pub(crate) fn known(&self) -> Option<Option<String>> {
        match self {
            Dest::Here => Some(None),
            Dest::Box(name) => Some(Some(name.clone())),
            Dest::New(_) | Dest::Image { .. } | Dest::Hosted(_) => None,
        }
    }

    /// Where it is from a team kept on this computer: this computer is
    /// the team's home, a box another machine.
    pub(crate) fn toward(&self) -> link_agent_team::moving::Toward {
        use link_agent_team::moving::Toward;
        match self {
            Dest::Here => Toward::Home,
            Dest::Box(_) | Dest::New(_) | Dest::Image { .. } => Toward::Machine,
            Dest::Hosted(_) => Toward::Hosted,
        }
    }

    /// Where it is from a team cloud account `account` keeps: that
    /// account is the team's home, any other hosting one a cloud, and
    /// this computer or a box a machine.
    pub(crate) fn toward_hosted(&self, account: &str) -> link_agent_team::moving::Toward {
        use link_agent_team::moving::Toward;
        match self {
            Dest::Hosted(to) if to == account => Toward::Home,
            Dest::Hosted(_) => Toward::Hosted,
            Dest::Here | Dest::Box(_) | Dest::New(_) | Dest::Image { .. } => Toward::Machine,
        }
    }
}

/// Box `name`'s installation ID, as this computer knows it (`lnk box list
/// --here`): what a copy noted there is checked by, so another box made
/// under the name is never taken for it. None when it isn't known yet.
pub(crate) fn box_machine(name: &str) -> Option<String> {
    boxes(true)
        .ok()?
        .into_iter()
        .find(|b| b.name == name)
        .and_then(|b| b.machine())
}

/// What [`choose`] makes of where `lnk agent move` goes.
#[derive(Debug, PartialEq)]
pub(crate) enum Chosen {
    /// That place.
    Is(Dest),
    /// This box, which you didn't name and this computer didn't make:
    /// asked about first.
    Found(String),
}

/// Where `to` is: this machine, a box of yours (`--on`), else a cloud
/// account you connected (`--cloud`): its only box, or a new one when it
/// has none. A box this computer didn't make, found by its tags, is taken
/// only by `--on` its name or a yes on a terminal (`agent` names the agent
/// moving).
pub(crate) fn destination(out: &mut Out, to: &Target, agent: &str) -> Result<Dest, Report> {
    let name = match to {
        Target::Here => return Ok(Dest::Here),
        Target::On(name) => name.as_str(),
        Target::Cloud { cloud, zone } => {
            if zone.is_some() {
                return Err(Report::error(sentence!(
                    "An agent moves to a cloud, not to a zone of it: {} picks one.",
                    cmd!("lnk box create {} --zone <zone>", Name::new("cloud", cloud))
                ))
                .exit(Exit::Usage));
            }
            cloud.as_str()
        }
    };
    let clouds = match to {
        Target::Cloud { .. } => connected(out, name)?,
        // Only a cloud's move asks which accounts there are.
        Target::Here | Target::On(_) => clouds().unwrap_or_default(),
    };
    // An account that hosts agents has no box: the agent goes to it.
    if matches!(to, Target::Cloud { .. })
        && clouds.iter().any(|c| c == name)
        && link_agent_place::account(name).is_some_and(|a| hosted::runs_agents(&a))
    {
        return Ok(Dest::Hosted(name.to_string()));
    }
    // The boxes this computer knows first (finding the agent may just
    // have asked the clouds); the clouds only for one it doesn't.
    let chosen = match boxes(true) {
        Ok(known) if known.iter().any(|b| b.name == name) => choose(to, &known, &clouds)?,
        _ => choose(to, &boxes(false)?, &clouds)?,
    };
    let found = match chosen {
        Chosen::Is(dest) => return Ok(dest),
        Chosen::Found(name) => name,
    };
    let tags = "a box this computer didn't make, yours only by its tags in the cloud account, \
                which anyone who can tag machines there can set";
    let move_by_name = cmd!(
        "lnk agent move --on {} --agent {}",
        Name::new("box", &found),
        Name::new("agent", agent)
    );
    if !out.can_ask() {
        let report = Report::error(sentence!(
            "{} is a cloud account of yours, and {} is {}.",
            Name::new("cloud", name),
            Name::new("box", &found),
            tags
        ))
        .why(prose!("Run this on a terminal to be asked."));
        return Err(report
            .exit(Exit::Usage)
            .next(move_by_name, "move to it by its name"));
    }
    out.block(Report::warning(sentence!(
        "{} is {}.",
        Name::new("box", &found),
        tags
    )));
    let moves = out.ask(
        Question::confirm(
            sentence!(
                "Move {} to {}?",
                Name::new("agent", agent),
                Name::new("box", &found)
            ),
            false,
        )
        .why(prose!("No stops here, and nothing moves.")),
    )?;
    if !moves {
        return Err(
            Report::error(sentence!("Not moving {}.", Name::new("agent", agent)))
                .exit(Exit::Usage)
                .next(move_by_name, "move to it by its name"),
        );
    }
    Ok(Dest::Box(found))
}

/// Your cloud accounts' names, with `name` among them: when it isn't
/// connected and is a kind of cloud, in a terminal, `lnk cloud connect
/// <name>` runs here once you say yes; otherwise, or with a no, a usage
/// error naming what connects it: `lnk cloud connect <name>` for a kind,
/// and for any other name `lnk cloud connect <kind> --name <name>`, since
/// connect takes a kind.
fn connected(out: &mut Out, name: &str) -> Result<Vec<String>, Report> {
    let known = clouds()?;
    if known.iter().any(|c| c == name) {
        return Ok(known);
    }
    let is_kind = link_cloud_contract::KNOWN.iter().any(|(k, _)| *k == name);
    let connect = cmd!("lnk cloud connect {}", Name::new("cloud", name));
    let unconnected = || {
        let report = Report::error(sentence!(
            "No cloud account is named {}, so nothing moved.",
            Name::new("cloud", name)
        ));
        connect_steps(report, name)
            .next(cmd!("lnk cloud list"), "list the accounts you connected")
            .exit(Exit::Usage)
    };
    if !is_kind || !out.can_ask() {
        return Err(unconnected());
    }
    let yes = out.ask(Question::confirm(
        sentence!(
            "No cloud account is named {}. Connect it now with {}?",
            Name::new("cloud", name),
            connect.clone()
        ),
        true,
    ))?;
    if !yes {
        return Err(unconnected());
    }
    // `lnk cloud connect` asks its own questions on this terminal.
    out.hand_over();
    let status = link_core::lnk()
        .args(["cloud", "connect", name])
        .status()
        .within("running lnk cloud connect")?;
    let clouds = clouds()?;
    match status.success() && clouds.iter().any(|c| c == name) {
        true => Ok(clouds),
        false => Err(Report::error(sentence!(
            "{} isn't connected, so nothing moved.",
            Name::new("cloud", name)
        ))
        .why(prose!("The reason is above."))
        .next(connect, "try connecting again")
        .exit(Exit::Usage)),
    }
}

/// `report` with what connects an account called `name`: `lnk cloud
/// connect <name>` where `name` is a kind of cloud, else `lnk cloud connect
/// <kind> --name <name>` for each kind Link has.
fn connect_steps(report: Report, name: &str) -> Report {
    if link_cloud_contract::KNOWN.iter().any(|(k, _)| *k == name) {
        return report.next(
            cmd!("lnk cloud connect {}", Name::new("cloud", name)),
            "connect it, then move again",
        );
    }
    link_cloud_contract::KNOWN
        .iter()
        .fold(report, |report, (kind, what)| {
            report.next(
                cmd!(
                    "lnk cloud connect {} --name {}",
                    Name::new("cloud", *kind),
                    Name::new("cloud", name)
                ),
                phrase!(
                    "connect your {} account as {}, then move again",
                    Foreign::new(what),
                    Name::new("cloud", name)
                ),
            )
        })
}

/// [`destination`], given your boxes and your cloud accounts' names: for
/// `--on`, the box named so; for `--cloud`, the only box in that account,
/// else a new one there when it has none. A box this computer didn't
/// make, the only one in its account, is [`Chosen::Found`].
pub(crate) fn choose(to: &Target, boxes: &[Listed], clouds: &[String]) -> anyhow::Result<Chosen> {
    let to = match to {
        Target::On(name) => {
            if !boxes.iter().any(|b| b.name == *name) {
                return Err(refused(anyhow!(
                    "no box named {name:?}: lnk box list lists your boxes"
                )));
            }
            return Ok(Chosen::Is(Dest::Box(name.clone())));
        }
        Target::Cloud { cloud, .. } => cloud.as_str(),
        Target::Here => return Ok(Chosen::Is(Dest::Here)),
    };
    if !clouds.iter().any(|c| c == to) {
        let connect = match link_cloud_contract::KNOWN.iter().any(|(k, _)| *k == to) {
            true => format!("lnk cloud connect {to}"),
            false => {
                let kinds: Vec<_> = link_cloud_contract::KNOWN.iter().map(|(k, _)| *k).collect();
                format!("lnk cloud connect <{}> --name {to}", kinds.join(" or "))
            }
        };
        return Err(refused(anyhow!(
            "no cloud account named {to:?}: {connect} connects one, and lnk cloud list lists \
             yours"
        )));
    }
    let mut in_cloud: Vec<&Listed> = boxes.iter().filter(|b| b.account == to).collect();
    in_cloud.sort_unstable_by(|a, b| a.name.cmp(&b.name));
    match in_cloud[..] {
        [one] if one.made_here() => Ok(Chosen::Is(Dest::Box(one.name.clone()))),
        [one] => Ok(Chosen::Found(one.name.clone())),
        [] => Ok(Chosen::Is(Dest::New(to.to_string()))),
        _ => {
            let names: Vec<&str> = in_cloud.iter().map(|b| b.name.as_str()).collect();
            Err(refused(anyhow!(
                "you have {} boxes in {to}: {}. Move to one by its name: lnk agent move --on {}",
                names.len(),
                names.join(", "),
                names[0]
            )))
        }
    }
}

/// Your boxes (`lnk box list --json`), only those this computer knows
/// with `here` (`--here`, no cloud asked).
pub(crate) fn boxes(here: bool) -> anyhow::Result<Vec<Listed>> {
    let output = link_core::lnk()
        .args(["box", "list"])
        .args(here.then_some("--here"))
        .arg("--json")
        .stdin(Stdio::null())
        .output()
        .within("running lnk box list")?;
    // Not a refusal: lnk box list itself failed to run.
    ensure!(
        output.status.success(),
        "lnk box list failed: {}",
        link_format::clean(String::from_utf8_lossy(&output.stderr).trim())
    );
    // Not a refusal: lnk box list's own output is unreadable.
    serde_json::from_slice(&output.stdout).within("reading lnk box list --json")
}

/// Your cloud accounts' names (`lnk cloud list --json`), or why they
/// can't be read: a move told none is connected would offer to connect
/// an account that is.
pub(crate) fn clouds() -> anyhow::Result<Vec<String>> {
    #[derive(Deserialize)]
    struct Account {
        name: String,
    }
    // With no cloud module there is no account to list.
    if !link_core::module_present("cloud") {
        return Ok(Vec::new());
    }
    // Its reason, on this terminal as it says it.
    let output = link_core::lnk()
        .args(["cloud", "list", "--json"])
        .stdin(Stdio::null())
        .stderr(Stdio::inherit())
        .output()
        .within("running lnk cloud list")?;
    if !output.status.success() {
        return Err(link_format::child_failed(
            output.status,
            anyhow!("reading your cloud accounts failed (above)"),
        ));
    }
    let accounts: Vec<Account> =
        // Not a refusal: lnk cloud list's own output is unreadable.
        serde_json::from_slice(&output.stdout).within("reading lnk cloud list --json")?;
    Ok(accounts.into_iter().map(|a| a.name).collect())
}

/// A new box in cloud account `account` (`lnk box create <account>`), from
/// your `image` there if given, else in one that has none of yours; its
/// name. It's billed, so `lnk box create` asks before making it, as it
/// always does, unless the move was given `yes` (`--yes`).
pub(crate) fn start_box(
    out: &mut Out,
    account: &str,
    image: Option<&str>,
    yes: bool,
) -> anyhow::Result<String> {
    out.block(Note(match image {
        Some(image) => sentence!(
            "A box in {} from your image {}: {} makes it, billed by the cloud at its rates.",
            Name::new("cloud", account),
            Foreign::new(image),
            cmd!(
                "lnk box create {} --image {}",
                Name::new("cloud", account),
                Foreign::new(image)
            )
        ),
        None => sentence!(
            "You have no box in {}: {} makes one, billed by the cloud at its rates.",
            Name::new("cloud", account),
            cmd!("lnk box create {}", Name::new("cloud", account))
        ),
    }));
    // Ctrl-C reaches `lnk box create` too, which keeps what it made so far:
    // the move outlives it, then deletes that box, rather than ending first
    // and leaving it billing.
    let stopping = out.on_stop(
        Report::warning(sentence!("Ctrl-C: stopping the move.")).why(prose!(
            "The agent stays where it was, and the box being made for the move is deleted once {} \
             ends. Ctrl-C again quits at once, leaving the box billing.",
            cmd!("lnk box create")
        )),
        Report::warning(sentence!(
            "Quit before the box made for the move was deleted."
        ))
        .next(
            cmd!("lnk box list"),
            "find the box, which bills while it's there",
        ),
    );
    out.hand_over();
    let mine = |listed: Vec<Listed>| -> Vec<String> {
        listed
            .into_iter()
            .filter(|b| b.account == account)
            .map(|b| b.name)
            .collect()
    };
    let before = mine(boxes(true)?);
    let started = link_core::lnk()
        .args(["box", "create", "--cloud", account])
        .args(image.map(|i| ["--image", i]).into_iter().flatten())
        .args(yes.then_some("--yes"))
        .status()
        .within("running lnk box create")?;
    if !started.success() {
        // One it made but couldn't set up bills all the same: deleted, as
        // a box made for a move that didn't finish is. Its cloud is asked,
        // since a create cut off may not have kept its instance here yet.
        let after = boxes(false).or_else(|_| boxes(true)).unwrap_or_default();
        let made = left_made(&before, &after, account);
        for name in &made {
            let mut deleted = MadeBox::default();
            deleted.made(name.clone());
            drop(deleted);
        }
        let stopped = link_format::stopping();
        drop(stopping);
        return Err(match (made.is_empty(), stopped) {
            (_, true) => refused(anyhow!(
                "the move stopped (Ctrl-C) as its box was made in {account}, so the agent stayed \
                 where it was"
            )),
            (true, false) => refused(anyhow!(
                "no box made in {account}, so the agent stayed where it was (lnk agent move --yes \
                 makes one without asking)"
            )),
            (false, false) => refused(anyhow!(
                "the box made in {account} couldn't be set up (above), so the agent stayed where \
                 it was"
            )),
        });
    }
    // The newest there: the one just made.
    let made = boxes(true)?
        .into_iter()
        .filter(|b| b.account == account)
        .max_by_key(|b| b.created)
        .map(|b| b.name)
        // Not a refusal: lnk box create succeeded yet left no box to find.
        .within(format!("lnk box create {account} made no box there"))?;
    // Ctrl-C came as it finished: the box goes all the same.
    if link_format::stopping() {
        let mut deleted = MadeBox::default();
        deleted.made(made);
        drop(deleted);
        drop(stopping);
        return Err(refused(anyhow!(
            "the move stopped (Ctrl-C) as its box was made in {account}, so the agent stayed \
             where it was"
        )));
    }
    drop(stopping);
    Ok(made)
}

/// The boxes of `account` in `after` that weren't in `before`: those a
/// `lnk box create` between them made. Only one this computer made: a box
/// found by its tags alone is someone else's to delete.
fn left_made(before: &[String], after: &[Listed], account: &str) -> Vec<String> {
    after
        .iter()
        .filter(|b| b.account == account && b.made_here() && !before.contains(&b.name))
        .map(|b| b.name.clone())
        .collect()
}

/// A box `lnk agent move` made for itself (`lnk box create`), deleted
/// with its disk when the move ends without the agent answering there
/// (`lnk box delete --yes`), so a failed move leaves nothing billing.
/// Kept once the agent answers there, or while it may run there.
#[derive(Default)]
pub(crate) struct MadeBox(Option<String>);

impl MadeBox {
    /// The box, while it's still to be deleted.
    pub(crate) fn name(&self) -> Option<&str> {
        self.0.as_deref()
    }

    /// `name`, just made: deleted unless kept.
    pub(crate) fn made(&mut self, name: String) -> String {
        self.0 = Some(name.clone());
        name
    }

    /// Kept: the box outlives this guard.
    pub(crate) fn disarm(&mut self) {
        self.0 = None;
    }
}

impl Drop for MadeBox {
    fn drop(&mut self) {
        let Some(name) = self.0.take() else {
            return;
        };
        Out::from_env().block(Note(sentence!(
            "The move didn't finish: deleting {}, made for it, so it doesn't bill.",
            Name::new("box", &name)
        )));
        let deleted = link_core::lnk()
            .args(["box", "delete", &name, "--yes"])
            .stdin(Stdio::null())
            .status()
            .is_ok_and(|status| status.success());
        if !deleted {
            Out::from_env().block(
                Report::warning(sentence!(
                    "{}, made for this move, couldn't be deleted, and it bills while it's there.",
                    Name::new("box", &name)
                ))
                .why(prose!(
                    "The reason is above. Where an agent may live only on it, run the command \
                     named there first."
                ))
                .next(
                    cmd!("lnk box delete {}", Name::new("box", &name)),
                    "then delete it",
                ),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What an agent's or a team's move gives on failure, wherever it
    /// stopped, is declared by both: never a panic in a debug build for
    /// a Next its action doesn't hold (Pass 5's `team move newsroom
    /// p4g-box` and the never-started agent's move).
    #[test]
    fn a_moves_failures_lead_only_where_its_action_declares() {
        let actions = crate::navigation::navigation();
        let given = [
            link_format::cmd!("lnk cloud connect gcp"),
            link_format::cmd!("lnk cloud list"),
            link_format::cmd!("lnk box list"),
            link_format::cmd!("lnk box start gcp-1"),
            link_format::cmd!("lnk box create gcp"),
            link_format::cmd!("lnk agent start"),
            link_format::cmd!("lnk agent list"),
            link_format::cmd!("lnk agent team start research"),
        ];
        for action in ["agent move", "agent team move"] {
            let declared: Vec<String> = actions[action]["fail"]
                .as_array()
                .unwrap()
                .iter()
                .map(|t| t.as_str().unwrap().to_string())
                .collect();
            let typed = link_format::Command::fill(&format!("lnk {action}"), vec![]);
            for next in &given {
                assert!(
                    link_format::nexts::declares(&declared, next, &typed),
                    "{action} doesn't declare {}",
                    next.text()
                );
            }
        }
    }

    #[test]
    fn an_unreachable_box_says_whether_its_the_box_the_network_or_ssh() {
        let refused = "ssh: connect to host 34.68.244.52 port 22: Connection refused";
        let network = unreachable("gcp-1", Some("running"), refused);
        assert!(network.contains("network here may block"), "{network}");
        assert!(network.contains("LNK_BOX_SSH=tunnel") && network.contains(refused));
        let stopped = unreachable("gcp-1", Some("stopped"), refused);
        assert!(
            stopped.contains("which is stopped: lnk box start gcp-1"),
            "{stopped}"
        );
        let gone = unreachable("gcp-1", None, refused);
        assert!(gone.contains("may have been deleted"), "{gone}");
        let login = unreachable(
            "gcp-1",
            Some("running"),
            "me@1.2.3.4: Permission denied (publickey).",
        );
        assert!(
            login.contains("refused this computer's SSH login"),
            "{login}"
        );
    }

    /// A failed create leaves the box it made in that account to delete,
    /// never one another account holds or one found there by its tags.
    #[test]
    fn a_box_create_that_failed_leaves_the_box_it_made_to_delete() {
        let before = ["gcp-1".to_string()];
        let after = listed(
            &[("gcp-1", "gcp"), ("gcp-2", "gcp"), ("aws-1", "aws")],
            &[("c1", "gcp")],
        );
        assert_eq!(left_made(&before, &after, "gcp"), ["gcp-2"]);
        let all = ["gcp-1".to_string(), "gcp-2".to_string()];
        assert!(left_made(&all, &after, "gcp").is_empty());
    }

    /// Boxes this computer made (a `created` time), plus those found in
    /// a cloud by their tags.
    fn listed(made: &[(&str, &str)], found: &[(&str, &str)]) -> Vec<Listed> {
        let made = made.iter().map(|b| (b, 1));
        let found = found.iter().map(|b| (b, 0));
        made.chain(found)
            .map(|((name, account), created)| Listed {
                name: name.to_string(),
                account: account.to_string(),
                created,
                ..Listed::default()
            })
            .collect()
    }

    /// A cloud picks its only box, starts one when it has none, and asks
    /// which when it has several; `--on` a box's name is that box.
    #[test]
    fn a_cloud_names_its_only_box() {
        let clouds = ["aws".to_string(), "gcp".to_string()];
        let boxes = listed(&[("aws-1", "aws"), ("gcp-1", "gcp"), ("gcp-2", "gcp")], &[]);
        let cloud = |name: &str| Target::Cloud {
            cloud: name.into(),
            zone: None,
        };
        let pick = |to: &Target| choose(to, &boxes, &clouds);
        assert_eq!(
            pick(&cloud("aws")).unwrap(),
            Chosen::Is(Dest::Box("aws-1".into()))
        );
        assert_eq!(
            pick(&Target::On("gcp-2".into())).unwrap(),
            Chosen::Is(Dest::Box("gcp-2".into()))
        );
        let several = pick(&cloud("gcp")).unwrap_err().to_string();
        assert!(
            several.contains("2 boxes in gcp: gcp-1, gcp-2"),
            "{several}"
        );
        let none = choose(&cloud("aws"), &listed(&[("gcp-1", "gcp")], &[]), &clouds).unwrap();
        assert_eq!(none, Chosen::Is(Dest::New("aws".into())));
        // What you named and isn't there is your usage, never a bug of
        // Link's to report: an issue isn't offered.
        let refusal = |err: anyhow::Error| {
            let report = Report::from(err);
            assert!(!report.is_bug(), "{}", report.headline);
            assert_eq!(report.exit, Exit::Usage);
            report.headline.to_string()
        };
        let unknown = refusal(pick(&cloud("azure")).unwrap_err());
        assert!(unknown.contains("no cloud account"), "{unknown}");
        // azure is a name, not a kind Link has: lnk cloud connect takes a
        // kind, so what connects an account called azure names --name.
        assert!(
            unknown.contains("lnk cloud connect <aws or gcp> --name azure"),
            "{unknown}"
        );
        // aws is a kind: connecting it needs no name.
        let kind = refusal(choose(&cloud("aws"), &boxes, &[]).unwrap_err());
        assert!(kind.contains("lnk cloud connect aws connects"), "{kind}");
        let no_box = refusal(pick(&Target::On("azure".into())).unwrap_err());
        assert!(no_box.contains("no box named"), "{no_box}");
        refusal(pick(&cloud("gcp")).unwrap_err());
        // A box named like a cloud is that box under --on, and the cloud's
        // own box under --cloud.
        let named = listed(&[("aws", "work"), ("aws-1", "aws")], &[]);
        assert_eq!(
            choose(&Target::On("aws".into()), &named, &clouds).unwrap(),
            Chosen::Is(Dest::Box("aws".into()))
        );
        assert_eq!(
            choose(&cloud("aws"), &named, &clouds).unwrap(),
            Chosen::Is(Dest::Box("aws-1".into()))
        );
    }

    /// A box found only by its tags, which anyone who can tag machines in
    /// a shared account can plant, is never taken for its cloud without
    /// asking; `--on` its own name it is.
    #[test]
    fn a_box_found_by_its_tags_is_asked_about() {
        let clouds = ["aws".to_string(), "gcp".to_string()];
        let boxes = listed(&[("gcp-1", "gcp")], &[("aws-1", "aws")]);
        let cloud = |name: &str| Target::Cloud {
            cloud: name.into(),
            zone: None,
        };
        let pick = |to: &Target| choose(to, &boxes, &clouds).unwrap();
        assert_eq!(pick(&cloud("aws")), Chosen::Found("aws-1".into()));
        assert_eq!(
            pick(&Target::On("aws-1".into())),
            Chosen::Is(Dest::Box("aws-1".into()))
        );
        assert_eq!(pick(&cloud("gcp")), Chosen::Is(Dest::Box("gcp-1".into())));
        // Among several, it's named as the others are.
        let several = choose(
            &cloud("aws"),
            &listed(&[("aws-2", "aws")], &[("aws-1", "aws")]),
            &clouds,
        );
        let several = several.unwrap_err().to_string();
        assert!(
            several.contains("2 boxes in aws: aws-1, aws-2"),
            "{several}"
        );
    }

    #[test]
    fn a_box_gets_what_a_model_call_goes_through() {
        assert_eq!(box_modules(false), ["agent", "secret", "model"]);
        assert!(box_modules(true).contains(&"storage"));
    }
}
