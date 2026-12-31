//! `lnk storage list --tree`, `pull` and `restore`: what the clouds hold, brought
//! back.

use std::path::PathBuf;

use super::*;
use link_format::WithinExt;
use link_storage::constants::{COMMANDS_SHOWN, RUN_UNASKED};
use link_storage::hosted::Way;
use pushing::{print_checks, through_accounts};

pub(super) fn tree(
    out: &mut Out,
    path: Option<&str>,
    level: Option<usize>,
    dirs_only: bool,
    refresh: bool,
) -> Ran {
    let folders = touched(out, files::folders()?);
    let shown: Vec<(Folder, String)> = match path {
        Some(path) => by_folder(&folders, &[path.to_string()])?
            .into_iter()
            .map(|(folder, mut paths)| (folder, paths.remove(0)))
            .collect(),
        None => folders.iter().map(|f| (f.clone(), String::new())).collect(),
    };
    let accounts = Clouds::load()?.clouds;
    let mut by_name = serde_json::Map::new();
    let mut drawn = 0;
    for (folder, prefix) in &shown {
        let clouds = Clouds::recorded_buckets(&accounts, &folder.id);
        let mut manifest = Manifest::open(&folder.id)?;
        if refresh && !clouds.is_empty() {
            let clouds = Clouds::buckets(&accounts, &folder.id)?;
            apart(&clouds, &folders)?;
            let rclone = Rclone::new()?;
            for cloud in &clouds {
                ops::refresh(&rclone, &mut manifest, cloud)
                    .within(format!("listing {}", cloud.name))?;
            }
            manifest.save()?;
        }
        let rows = ops::tree(&folder.root, &manifest, &clouds, prefix)?;
        by_name.insert(folder.id.clone(), serde_json::to_value(&rows)?);
        if out.is_json() {
            continue;
        }
        let label = tilde(&folder.root.join(prefix));
        if rows.is_empty() {
            // With no path, a folder that's empty everywhere isn't drawn.
            if path.is_some() {
                out.block(Note(sentence!(
                    "There is nothing in {} yet.",
                    Foreign::new(&label)
                )));
            }
            continue;
        }
        let mut drawing = String::new();
        if drawn > 0 {
            drawing.push('\n');
        }
        drawn += 1;
        let names: Vec<String> = clouds.iter().map(|c| c.name.clone()).collect();
        // A tree drawn like `tree`'s: a document of its own.
        drawing += &link_storage::tree::render(&rows, &names, &label, prefix, level, dirs_only);
        out.data(drawing.as_bytes());
    }
    out.reply(&serde_json::Value::Object(by_name));
    if path.is_none() && drawn == 0 && !out.is_json() {
        out.block(Note(sentence!(
            "There is nothing yet in {}.",
            Where::new(folders[0].root.clone())
        )));
        return Ok(Done::shown().next(
            cmd!("lnk storage push <folder>"),
            phrase!("send what you put there"),
        ));
    }
    Ok(Done::shown())
}

pub(super) fn pull(
    out: &mut Out,
    args: &[String],
    flags: &[String],
    from: &Only,
    options: &Download,
    yes: bool,
) -> Ran {
    let folders = touched(out, files::folders_with_hosted()?);
    let (hosted, groups): (Vec<_>, Vec<_>) = by_folder(&folders, args)?
        .into_iter()
        .partition(|(folder, _)| folder.hosted.is_some());
    // A folder a cloud account keeps: from that account.
    let kept = through_accounts(out, Way::Pull, &hosted, options.replace, from, flags)?;
    if groups.is_empty() {
        return match kept {
            false => Ok(Done::shown()),
            true => Err(said(
                Report::error(sentence!("Not every file came back.")).next(
                    pushing::replacing(out),
                    phrase!("replace the files that differ"),
                ),
            )),
        };
    }
    let (accounts, away) = Clouds::load()?.pick_there(from)?;
    pushing::without(&away);
    // Its owner could change the files as they arrive.
    for (folder, _) in &groups {
        folder.running.refuse("pulling files")?;
    }
    let mut all_same = !kept;
    let mut restoring = false;
    let mut differ = kept;
    let mut unmatched = false;
    // Files to take as one cloud has them, and that cloud.
    let mut older: Vec<(PathBuf, String)> = Vec::new();
    let mut changed: Vec<(PathBuf, String)> = Vec::new();
    for (folder, patterns) in &groups {
        heading(out, folder);
        let clouds = Clouds::buckets(&accounts, &folder.id)?;
        apart(&clouds, &folders)?;
        let mut manifest = Manifest::open(&folder.id)?;
        // A cloud named, and its copy asked for as it is.
        let as_is = options.replace && !from.is_empty();
        let mut plan = ops::plan_pull(&folder.root, &manifest, &clouds, patterns, as_is)?;
        if !plan.here.is_empty() {
            out.block(Note(sentence!(
                "{} here already.",
                Count::new(plan.here.len() as u64, "file is", "files are")
            )));
        }
        if !plan.refused.is_empty() {
            out.block(Report::warning(sentence!(
                "Not pulling {}, for example {}, since a folder on the way to them here is a link, which would lead outside the folder.",
                Count::new(plan.refused.len() as u64, "file", "files"),
                Foreign::new(&plan.refused[0])
            )));
            all_same = false;
        }
        if !plan.unmatched.is_empty() {
            out.block(Report::warning(sentence!(
                "Nothing known in your clouds matches {}.",
                Foreign::new(&plan.unmatched.join(" and "))
            )));
            all_same = false;
            unmatched = true;
        }
        // Only a drive that's away has them, as far as this machine knows.
        if !away.is_empty() && !plan.elsewhere.is_empty() {
            out.block(Report::warning(sentence!(
                "Not pulling {}, for example {}, since no cloud that is there has them.",
                Count::new(plan.elsewhere.len() as u64, "file", "files"),
                Foreign::new(&plan.elsewhere[0])
            )));
            all_same = false;
        }
        if let Some((file, cloud)) = plan.newer.first() {
            out.block(Report::warning(sentence!(
                "Not pulling {}, for example {}, whose latest version is in {}: what is there now is older.",
                Count::new(plan.newer.len() as u64, "file", "files"),
                Foreign::new(file),
                Name::new("storage", cloud.clone())
            )));
            older.extend(plan.newer.iter().filter_map(|(file, _)| {
                let copies = &manifest.files.get(file)?.clouds;
                let there = clouds.iter().find(|c| copies.contains_key(&c.name))?;
                Some((folder.root.join(file), there.name.clone()))
            }));
            all_same = false;
        }
        if options.keeping.none {
            for (cloud, files) in plan.restore.iter().chain(&plan.download) {
                let files = ops::would_come(&folder.root, files, options);
                if let Some(file) = files.first() {
                    out.block(Note(sentence!(
                        "Would bring up to {} from {}, for example {}.",
                        Count::new(files.len() as u64, "file", "files"),
                        Name::new("storage", cloud.name.clone()),
                        Foreign::new(file)
                    )));
                }
            }
            continue;
        }
        for (cloud, files) in &plan.restore {
            out.block(Report::warning(sentence!(
                "{} in {}'s archive tier: what isn't restored already is restored first, which takes up to 12 hours and costs money.",
                Count::new(files.len() as u64, "file is", "files are"),
                Name::new("storage", cloud.name.clone())
            )));
        }
        let costly: Vec<&Cloud> = plan
            .download
            .iter()
            .filter(|(c, _)| matches!(c.kind, Kind::Aws | Kind::Gcp))
            .map(|(c, _)| c)
            .collect();
        if !costly.is_empty() && plan.bytes > 1_000_000_000 {
            let names: Vec<&str> = costly.iter().map(|c| c.name.as_str()).collect();
            out.block(Report::warning(sentence!(
                "Downloading {} from {} is charged by the cloud, about $90 per TB.",
                link_format::Size(plan.bytes),
                Foreign::new(&names.join(" and "))
            )));
        }
        if (!plan.restore.is_empty() || (!costly.is_empty() && plan.bytes > 1_000_000_000))
            && !confirm(out, sentence!("Go ahead?"), yes)?
        {
            return Err(declined(sentence!("Nothing was pulled.")));
        }
        if plan.download.is_empty() && plan.restore.is_empty() {
            changed.extend(name_changed(out, &folder.root, &plan));
            continue;
        }
        let rclone = Rclone::new()?.paced(&options.flags);
        if !as_is {
            ops::look_beside(&rclone, &mut manifest, &clouds, &mut plan);
        }
        let result = ops::apply_pull(&rclone, &folder.root, &mut manifest, &plan, options);
        if let Ok(reports) = &result
            && !as_is
        {
            let came = reports.iter().flat_map(|report| &report.same);
            let came: Vec<String> = came.cloned().collect();
            let manifest = &mut manifest;
            ops::check_beside(&rclone, &folder.root, manifest, &clouds, &mut plan, &came);
        }
        manifest.save()?;
        changed.extend(name_changed(out, &folder.root, &plan));
        let reports = result?;
        if let Some(file) = plan.unknown.first() {
            out.block(Report::warning(sentence!(
                "{} pulled, for example {}, with a copy in another cloud that was never checked, so it may be another version: lnk storage push checks it now.",
                Count::new(plan.unknown.len() as u64, "file", "files"),
                Foreign::new(file)
            )));
        }
        print_checks(
            out,
            &reports,
            "pulled with --replace, the copy there replaces the file here",
        );
        let came = reports.iter().flat_map(|report| &report.came);
        let unasked: Vec<&String> = came.filter(|file| runs_unasked(file)).collect();
        if let Some(file) = unasked.first() {
            out.block(Report::warning(sentence!(
                "{} that came, for example {}, can run on its own once you enter the folder or use Git there: read it first if anyone else can write to the cloud.",
                Count::new(unasked.len() as u64, "file", "files"),
                Foreign::new(file)
            )));
        }
        restoring |= reports.iter().any(|r| !r.waiting.is_empty());
        all_same &= reports.iter().all(Checked::all_same);
        differ |= reports.iter().any(|r| !r.differs.is_empty());
    }
    if options.keeping.none {
        out.block(Note(sentence!("This was a dry run: nothing was brought.")));
        return Ok(Done::shown());
    }
    if restoring {
        out.block(Note(sentence!(
            "Restores were asked for, and take up to 12 hours."
        )));
    }
    if all_same && changed.is_empty() {
        Ok(Done::success(sentence!("Every file came back.")).next(
            cmd!("lnk storage list --tree"),
            phrase!("see where each file is"),
        ))
    } else if restoring {
        Err(said(
            Report::error(sentence!("Not every file came back yet."))
                .next(
                    out.typed(),
                    phrase!("run the same pull again once the restores are done"),
                )
                .next(
                    cmd!("lnk storage list --tree"),
                    phrase!("see which are missing"),
                ),
        ))
    } else {
        let mut report = Report::error(match all_same {
            true => sentence!("Every file came back, but perhaps not its latest version."),
            false => sentence!("Not every file came back."),
        });
        if differ {
            report = report.next(
                pushing::replacing(out),
                phrase!("replace the files that differ"),
            );
        }
        if unmatched {
            report = report.next(
                cmd!("lnk storage list --tree --refresh"),
                phrase!("look in your clouds for what matched nothing"),
            );
        }
        if !older.is_empty() || !away.is_empty() {
            report = report.next(
                out.typed(),
                phrase!("run the same pull again with every cloud there"),
            );
        }
        let accounts = Clouds::load()?;
        let older = older.iter().map(|one| (one, false));
        let taken: Vec<_> = older.chain(changed.iter().map(|one| (one, true))).collect();
        let mut shown = 0;
        for ((file, cloud), changed) in &taken {
            let Some(command) = take_copy(&accounts, file, cloud) else {
                continue;
            };
            if shown == COMMANDS_SHOWN {
                break;
            }
            shown += 1;
            report = report.next(
                command,
                match changed {
                    true => phrase!("take the changed copy of this file"),
                    false => phrase!("take the older copy of this file"),
                },
            );
        }
        if shown < taken.len() {
            report = report.why(prose!(
                "{} more can be taken the same way, each by its own path.",
                Count::new((taken.len() - shown) as u64, "file", "files")
            ));
        }
        Err(said(report.next(
            cmd!("lnk storage list --tree"),
            phrase!("see which are missing"),
        )))
    }
}

/// Whether `file` is one of [`RUN_UNASKED`], in whichever folder.
fn runs_unasked(file: &str) -> bool {
    let file = format!("/{file}");
    RUN_UNASKED.iter().any(|name| match name.ends_with('/') {
        true => file.contains(&format!("/{name}")),
        false => file.ends_with(&format!("/{name}")),
    })
}

/// Names the files another cloud has a copy of that was changed there, by
/// a person or a program, and may be newer than any Link knows of: each
/// by its path under `root`, with that cloud.
fn name_changed(out: &mut Out, root: &Path, plan: &ops::PullPlan) -> Vec<(PathBuf, String)> {
    if let Some((file, cloud)) = plan.changed.first() {
        out.block(Report::warning(sentence!(
            "{} here, for example {}, may not be the latest: the copy in {} is another, which no check has seen.",
            Count::new(plan.changed.len() as u64, "file", "files"),
            Foreign::new(file),
            Name::new("storage", cloud.clone())
        )));
    }
    let changed = plan.changed.iter();
    changed
        .map(|(file, cloud)| (root.join(file), cloud.clone()))
        .collect()
}

/// The command that takes `file` alone as `cloud` has it. None for one
/// whose own name reads as a pattern, which could take others too, or
/// isn't text, and for a cloud that isn't connected.
fn take_copy(clouds: &Clouds, file: &Path, cloud: &str) -> Option<link_format::Command> {
    let file = file.to_str().filter(|file| !file.contains(['*', '?']))?;
    let account = clouds.get(cloud)?;
    Some(match &account.account {
        Some(account) => cmd!(
            "lnk storage pull {} --cloud {} --replace",
            file,
            account.as_str()
        ),
        None => cmd!("lnk storage pull {} --remote {} --replace", file, cloud),
    })
}

/// `lnk storage restore`: the buckets of the owner `named` names
/// (`<kind>:<name>`, or its ID's id in place of the name, when two of
/// its kind have the name) adopted here, with the password the user
/// saved, and its files pulled into `into`. Only `{"owner", "buckets",
/// "labels"}` goes to stdout, for the module that keeps the owner; what
/// it says and asks goes to stderr.
pub(super) fn restore(out: &mut Out, named: &str, into: &Path) -> Ran {
    let found = owners::find_named(named)
        .map_err(|err| said(said::failed(sentence!("That doesn't name an owner."), err)))?;
    // A second bucket with the same labels, in one cloud, is refused:
    // it would take the owner's place.
    let found: Vec<owners::Found> = owners::one_per_cloud(found)?;
    let mut ids: Vec<&Owner> = found.iter().map(|b| &b.owner).collect();
    ids.sort();
    ids.dedup();
    let owner = match ids.as_slice() {
        [one] => (*one).clone(),
        [] => {
            return Err(said(
                usage(
                    sentence!(
                        "There is no bucket of {} in your cloud accounts.",
                        Foreign::new(named)
                    ),
                    cmd!("lnk cloud list"),
                    phrase!("see your cloud accounts"),
                )
                .why(prose!(
                    "Link finds an owner's buckets by the labels it gives them when it makes them."
                )),
            ));
        }
        many => {
            let ids: Vec<&str> = many.iter().map(|o| o.as_str()).collect();
            return Err(said(usage(
                sentence!(
                    "Buckets of {} are named {}.",
                    Count::new(many.len() as u64, "owner", "owners"),
                    Foreign::new(named)
                ),
                cmd!(
                    "lnk storage restore --owner <kind>:<id> --folder {}",
                    tilde(into).as_str()
                ),
                phrase!("pick one by its ID: {}", Foreign::new(&ids.join(", "))),
            )));
        }
    };
    let name = found
        .iter()
        .find(|b| b.owner == owner)
        .map(|b| b.name.clone())
        .unwrap_or_default();
    let buckets: std::collections::BTreeMap<String, owners::Carried> = found
        .iter()
        .filter(|b| b.owner == owner)
        .map(|b| {
            let carried = owners::Carried {
                name: b.bucket.clone(),
                resource: None,
            };
            (b.cloud.clone(), carried)
        })
        .collect();
    // What `lnk storage label` added to each, set with your accounts.
    let labels: std::collections::BTreeMap<String, std::collections::BTreeMap<String, String>> =
        found
            .iter()
            .filter(|b| b.owner == owner)
            .map(|b| (b.cloud.clone(), b.labels.clone()))
            .collect();
    out.block(Note(sentence!(
        "Restoring {} from {}.",
        Foreign::new(&format!("{}:{name}", owner.kind())),
        Foreign::new(
            &buckets
                .iter()
                .map(|(cloud, bucket)| format!("{cloud} ({})", bucket.name))
                .collect::<Vec<_>>()
                .join(" and ")
        )
    )));
    let password = out
        .ask(Question::hidden(sentence!(
            "What is the encryption password of its files?"
        )))
        .map_err(said)?;
    // A box's way in: credentials reaching only its buckets; elsewhere the
    // account's own.
    // Its buckets as just found, not looked for again.
    let its: Vec<owners::Found> = found.into_iter().filter(|b| b.owner == owner).collect();
    let credentials = owners::keys_of(its.clone()).unwrap_or_default();
    let adopting = owners::Adopting {
        plain: Some(password),
        buckets: buckets.clone(),
        credentials,
        password: None,
    };
    for line in owners::adopt(&Rclone::new()?, &owner, &adopting, Some(its))? {
        out.block(Note(Sentence::adopt(&line)));
    }
    link_files::create_private_dir(into).within("making the folder for its files")?;
    // Its files, as `lnk storage pull <folder>` gets them, saying so on
    // stderr: stdout is the answer.
    let _ = out.hand_over();
    let me = link_secretive::process::program().within("finding lnk-storage")?;
    let pulled = link_secretive::process::ours(me)
        .args(link_storage::cli::pull_again(into))
        .stdin(std::process::Stdio::inherit())
        .stdout(link_format::streams::child_stderr().within("handing it stderr")?)
        .status()
        .within("pulling its files")?;
    if !pulled.success() {
        return Err(said(
            Report::error(sentence!("Its files didn't all come back."))
                .why(prose!("The lines above say which."))
                .next(
                    cmd!("lnk storage pull {}", tilde(into).as_str()),
                    phrase!("try for the rest"),
                ),
        ));
    }
    // Each bucket by its name in its cloud, as its labels found it.
    let named: std::collections::BTreeMap<&String, &String> =
        buckets.iter().map(|(cloud, b)| (cloud, &b.name)).collect();
    plumbing(
        out,
        &serde_json::json!({"owner": owner, "buckets": named, "labels": labels}),
    );
    Ok(Done::shown())
}
