//! `lnk storage push`, `clean` and `delete`: files sent to every cloud and
//! checked, then the local or the cloud copies removed.

use super::*;
use anyhow::anyhow;
use connecting::show_password;
use link_format::look::Mark;
use link_format::{WithinExt, refused};
use link_storage::hosted::{How, Way};

/// `folder`'s bucket in each of `accounts`, making those missing (an
/// owner's folder gets one, encrypted, on its first push). A bucket is
/// billed by its cloud, so one is made only after a yes (`yes`, `--yes`).
fn buckets_for_push(
    out: &mut Out,
    rclone: &Rclone,
    clouds: &mut Clouds,
    accounts: &[Account],
    folder: &Folder,
    yes: bool,
) -> anyhow::Result<Vec<Cloud>> {
    let mut billed = Vec::new();
    for account in accounts {
        if account.recorded(&folder.id).is_none()
            && account.serves(&folder.id)
            && connect::bucket_based(rclone, account)?
        {
            billed.push(account.name.as_str());
        }
    }
    if !billed.is_empty() {
        let question = sentence!(
            "Make a bucket for {} in {}, billed by {}?",
            Foreign::new(&folder.label()),
            Foreign::new(&billed.join(" and ")),
            if billed.len() == 1 {
                "that cloud"
            } else {
                "each cloud"
            }
        );
        if !confirm(out, question, yes)? {
            return Err(declined(sentence!("Nothing was sent.")));
        }
    }
    let mut made: Option<String> = None;
    let mut made_in = Vec::new();
    for account in accounts {
        if account.recorded(&folder.id).is_some() || !account.serves(&folder.id) {
            continue;
        }
        connect::check_folder(rclone, &clouds.clouds, account, &folder.id)?;
        let stored = clouds
            .clouds
            .iter_mut()
            .find(|a| a.name == account.name)
            .within("the cloud went away")?;
        out.block(Note(sentence!(
            "Making a bucket for {} in {}{}.",
            Foreign::new(&folder.label()),
            Name::new("storage", account.name.clone()),
            if folder.is_owned() { ", encrypted" } else { "" }
        )));
        // One password per owner, whichever cloud its buckets are in.
        let kept = match folder.is_owned() {
            true => connect::owner_password(&folder.id)?,
            false => None,
        };
        let password = match (&made, &kept) {
            (Some(password), _) => Password::Given(password),
            (None, Some(obscured)) => Password::Obscured(obscured),
            (None, None) => Password::New,
        };
        let new = connect::add_bucket(
            rclone,
            stored,
            &folder.id,
            None,
            None,
            folder.is_owned(),
            password,
            &mut asking(out, yes),
        )?;
        let stored = stored.clone();
        clouds.save()?;
        if let (Some(owner), Some(bucket)) = (&folder.owner, stored.buckets.get(&folder.id)) {
            connect::label(&stored, &bucket.name, &owner.id, &owner.name);
        }
        if made.is_none() && new.is_some() {
            made = new;
        }
        made_in.push(account.name.as_str());
    }
    if let Some(password) = made {
        show_password(out, &made_in.join(" and "), &folder.label(), &password);
    }
    let names: Vec<&str> = accounts.iter().map(|a| a.name.as_str()).collect();
    let to = clouds
        .clouds
        .iter()
        .filter(|a| names.contains(&a.name.as_str()));
    Clouds::buckets(&to.cloned().collect::<Vec<_>>(), &folder.id)
}

pub(super) fn push(
    out: &mut Out,
    args: &[String],
    to: &Only,
    options: &ops::Push,
    yes: bool,
) -> Ran {
    link_storage::keeping::check_push(&options.flags, options.replace)?;
    let folders = touched(out, files::folders_with_hosted()?);
    let (hosted, groups): (Vec<_>, Vec<_>) = by_folder(&folders, args)?
        .into_iter()
        .partition(|(folder, _)| folder.hosted.is_some());
    // A folder a cloud account keeps: through that account.
    if options.archive
        && let Some((folder, _)) = hosted.first()
    {
        return Err(refused(anyhow!(
            "{} are kept on a cloud account, which has no archive tier: leave out --archive for them",
            folder.label()
        )));
    }
    let flags = &options.flags;
    let kept = through_accounts(out, Way::Push, &hosted, options.replace, to, flags)?;
    if groups.is_empty() {
        return match kept {
            false => Ok(Done::shown()),
            true => Err(said(
                Report::error(sentence!("Not every file was sent."))
                    .next(replacing(out), phrase!("replace the copies that differ")),
            )),
        };
    }
    let _lock = files::config_lock()?;
    let mut clouds = Clouds::load()?;
    let (accounts, away) = clouds.pick_there(to)?;
    without(&away);
    if options.archive {
        out.block(
            Report::warning(sentence!(
                "The archive tier costs about $1 per TB a month, with two catches."
            ))
            .why(prose!(
                "Reading files back takes up to 12 hours on aws, and costs money on both. Deleting them within 180 days (aws) or 365 days (gcp) is charged anyway."
            )),
        );
        if !confirm(out, sentence!("Archive them?"), yes)? {
            return Err(declined(sentence!("Nothing was sent.")));
        }
    }
    let rclone = Rclone::new()?.paced(&options.flags);
    // An account past what it may keep reads only: nothing is sent.
    for account in &accounts {
        if let Some((_, message)) = rclone.reads_only(&account.name)? {
            return Err(said(
                Report::error(sentence!(
                    "{} takes nothing more.",
                    Name::new("storage", account.name.clone())
                ))
                .why(Prose::from(Sentence::adopt(&message)))
                .next(cmd!("lnk storage list"), phrase!("see your clouds")),
            ));
        }
    }
    let mut all_same = away.is_empty() && !kept;
    let mut differ = kept;
    // Each folder's sending a step: Ctrl-C says the push stopped there
    // and names the same push to type again, which skips what was sent
    // and checked already.
    let mut steps = link_format::Steps::new(groups.len());
    for (folder, paths) in &groups {
        heading(out, folder);
        let targets = buckets_for_push(out, &rclone, &mut clouds, &accounts, folder, yes)?;
        apart(&targets, &folders)?;
        let mut manifest = Manifest::open(&folder.id)?;
        let names: Vec<&str> = targets.iter().map(|c| c.name.as_str()).collect();
        out.step(
            &mut steps,
            phrase!(
                "Sending {} to {}",
                Foreign::new(&folder.label()),
                Foreign::new(&names.join(" and "))
            ),
        );
        // Its owner may run meanwhile, and write there: one that's stopped
        // now may be woken before the sending ends.
        let options = ops::Push {
            gather: match folder.is_owned() {
                true => Some(rclone.gathering()?),
                false => None,
            },
            ..options.clone()
        };
        let keep = manifest.saving();
        let result = ops::push(
            &rclone,
            &folder.root,
            &mut manifest,
            &targets,
            paths,
            &options,
            &keep,
        );
        manifest.save()?;
        let reports = result?;
        print_checks(
            out,
            &reports,
            "pushed with --replace, the file here replaces the copy there",
        );
        all_same &= reports.iter().all(Checked::all_same);
        differ |= reports.iter().any(|r| !r.differs.is_empty());
    }
    if all_same {
        Ok(Done::success(sentence!("Every file is in every cloud."))
            .next(
                cmd!("lnk storage list --tree"),
                phrase!("see where each file is"),
            )
            .next(
                cmd!("lnk storage clean <folder>"),
                phrase!("free the space the checked files take here"),
            ))
    } else {
        let mut report = Report::error(sentence!("Not every file is in every cloud yet."));
        if differ {
            report = report.next(replacing(out), phrase!("replace the copies that differ"));
        }
        if !away.is_empty() {
            report = report.next(
                out.typed(),
                phrase!("run the same push again once every cloud is there"),
            );
        } else if !differ {
            report = report.next(out.typed(), phrase!("run the same push again"));
        }
        Err(said(report.next(
            cmd!("lnk storage list --tree"),
            phrase!("see which are missing"),
        )))
    }
}

/// Says that this goes on without each drive of `away`.
pub(super) fn without(away: &[link_storage::clouds::Away]) {
    for one in away {
        link_storage::said::warn(
            sentence!(
                "This goes on without {}.",
                Name::new("storage", one.name.clone())
            ),
            &one.why,
        );
    }
}

/// Pushes or pulls each of `hosted`, folders a cloud account keeps,
/// through its account, and says what went: whether files that differ
/// were kept where they'd have been replaced. Nothing moves unless each
/// can go as it's asked.
pub(super) fn through_accounts(
    out: &mut Out,
    way: Way,
    hosted: &[(Folder, Vec<String>)],
    replace: bool,
    only: &Only,
    flags: &[String],
) -> anyhow::Result<bool> {
    let asked = hosted
        .iter()
        .map(|(folder, paths)| Ok((folder, paths, How::of(folder, replace, only, flags)?)))
        .collect::<anyhow::Result<Vec<_>>>()?;
    let mut kept = false;
    for (folder, paths, how) in asked {
        heading(out, folder);
        let account = folder.hosted.as_deref().unwrap_or_default();
        let paths: Vec<String> = match way {
            Way::Push => paths.clone(),
            Way::Pull => paths.iter().filter(|p| !p.is_empty()).cloned().collect(),
        };
        let moved = match way {
            Way::Push => link_storage::hosted::push(folder, &paths, how)?,
            Way::Pull => link_storage::hosted::pull(folder, &paths, how)?,
        };
        let shown: Vec<String> = moved
            .sent
            .iter()
            .take(5)
            .map(|p| link_format::clean(p))
            .collect();
        let more = match moved.sent.len() {
            n if n > 5 => format!(" and {} more", n - 5),
            _ => String::new(),
        };
        let went = sentence!(
            "{} {} its copy on {}{}, and {} the same there already.",
            Count::new(moved.sent.len() as u64, "file", "files"),
            match (way, how.dry_run) {
                (Way::Push, false) => "sent to",
                (Way::Push, true) => "would be sent to",
                (Way::Pull, false) => "brought from",
                (Way::Pull, true) => "would be brought from",
            },
            Foreign::new(account),
            match shown.is_empty() {
                true => String::new(),
                false => format!(" ({}{more})", shown.join(", ")),
            },
            moved.same
        );
        match how.dry_run {
            true => out.block(Note(went)),
            false => out.block(Success::new(went)),
        }
        if let Some(first) = moved.differ.first() {
            let count = Count::new(moved.differ.len() as u64, "file", "files");
            let first = Foreign::new(first);
            out.block(Report::warning(match way {
                Way::Push => sentence!(
                    "Not sending {}, for example {}, whose copy on {} differs.",
                    count,
                    first,
                    Foreign::new(account)
                ),
                Way::Pull => sentence!(
                    "Not bringing {}, for example {}, that differ from what is here.",
                    count,
                    first
                ),
            }));
            kept |= !how.dry_run;
        }
    }
    Ok(kept)
}

/// What each cloud's check found, `fix` saying what to do about copies
/// that differ.
pub(super) fn print_checks(out: &mut Out, reports: &[Checked], fix: &str) {
    const SHOWN: usize = 5;
    let list = |paths: &[String]| {
        let mut text = paths
            .iter()
            .take(SHOWN)
            .cloned()
            .collect::<Vec<_>>()
            .join(", ");
        if paths.len() > SHOWN {
            text += &format!(" and {} more", paths.len() - SHOWN);
        }
        text
    };
    let mut table = Table::new(
        ["Cloud", "Checked", "What the check found"],
        sentence!("Nothing was checked."),
    );
    for report in reports {
        let mut parts = Vec::new();
        if report.unchanged > 0 {
            parts.push(format!("{} unchanged since checked", report.unchanged));
        }
        if !report.missing.is_empty() {
            parts.push(format!(
                "{} missing ({})",
                report.missing.len(),
                list(&report.missing)
            ));
        }
        if !report.differs.is_empty() {
            let verb = if report.differs.len() == 1 {
                "differs"
            } else {
                "differ"
            };
            parts.push(format!(
                "{} {verb} ({}; {fix})",
                report.differs.len(),
                list(&report.differs)
            ));
        }
        if !report.errors.is_empty() {
            let paths: Vec<String> = report
                .errors
                .iter()
                .map(|(p, why)| format!("{p}: {why}"))
                .collect();
            parts.push(format!("{} not checked ({})", paths.len(), list(&paths)));
        }
        if !report.waiting.is_empty() {
            parts.push(format!(
                "{} waiting for their restore ({})",
                report.waiting.len(),
                list(&report.waiting)
            ));
        }
        let mark = match report.all_same() {
            true => Mark::Success,
            false => Mark::Error,
        };
        table.row([
            Value::from(Name::new("storage", report.cloud.clone())),
            Value::from(mark),
            Value::from(Foreign::new(&format!(
                "{} checked{}{}",
                report.same.len(),
                if parts.is_empty() { "" } else { "; " },
                parts.join("; ")
            ))),
        ]);
    }
    out.block(table);
}

pub(super) fn clean(out: &mut Out, args: &[String], dry_run: bool, yes: bool) -> Ran {
    let folders = touched(out, files::folders()?);
    let groups = by_folder(&folders, args)?;
    let accounts = Clouds::load()?.pick(&Only::default())?;
    // Before anything is deleted in any folder.
    if !dry_run {
        for (folder, _) in &groups {
            folder.running.refuse("deleting files")?;
        }
    }
    let mut deleted = 0;
    for (folder, paths) in &groups {
        heading(out, folder);
        let missing: Vec<&str> = accounts
            .iter()
            .filter(|a| a.serves(&folder.id) && a.recorded(&folder.id).is_none())
            .map(|a| a.name.as_str())
            .collect();
        if !missing.is_empty() {
            return Err(said(
                Report::error(sentence!(
                    "Nothing was deleted: {} has no copy of {} yet.",
                    Foreign::new(&missing.join(" and ")),
                    Foreign::new(&folder.label())
                ))
                .exit(Exit::Usage)
                .next(of_files("push", args), phrase!("send them first")),
            ));
        }
        let clouds = Clouds::buckets(&accounts, &folder.id)?;
        apart(&clouds, &folders)?;
        let rclone = Rclone::new()?;
        let mut manifest = Manifest::open(&folder.id)?;
        let result = ops::plan_clean(&rclone, &folder.root, &mut manifest, &clouds, paths);
        manifest.save()?;
        let plan = result?;
        print_checks(
            out,
            &plan.checks,
            "pushed with --replace, the file here replaces the copy there",
        );
        if !plan.safe() {
            return Err(said(
                Report::error(sentence!(
                    "Nothing was deleted: not every cloud has a checked copy of every file."
                ))
                .next(of_files("push", args), phrase!("send them first")),
            ));
        }
        let what = format!("{} files ({})", plan.files.len(), human(plan.bytes()));
        if dry_run {
            out.block(Text(prose!(
                "It is safe to delete here: {}.",
                Foreign::new(&what)
            )));
            continue;
        }
        let names: Vec<&str> = clouds.iter().map(|c| c.name.as_str()).collect();
        if !confirm(
            out,
            sentence!(
                "Delete {} of {} ({}) from this machine, when {} each have a checked copy?",
                Foreign::new(&what),
                Foreign::new(&folder.label()),
                Where::new(folder.root.clone()),
                Foreign::new(&names.join(" and "))
            ),
            yes,
        )? {
            return Err(declined(sentence!("Nothing was deleted.")));
        }
        // The answer may have taken a while: its owner may have started.
        if folder.is_owned() {
            files::running(&folder.id)?.refuse("deleting files")?;
        }
        let kept = ops::apply_clean(&folder.root, &plan)?;
        deleted += plan.files.len() - kept.len();
        if !kept.is_empty() {
            out.block(Note(sentence!(
                "Kept {} that changed after the check, for example {}.",
                Count::new(kept.len() as u64, "file", "files"),
                Foreign::new(&kept[0])
            )));
        }
    }
    Ok(match dry_run {
        true => Done::shown().next(
            out.typed().without(&[("--dry", false)]),
            phrase!("delete them"),
        ),
        false => Done::success(sentence!(
            "Deleted {} here.",
            Count::new(deleted as u64, "file", "files")
        ))
        .next(of_files("pull", args), phrase!("get them back")),
    })
}

/// `lnk storage <verb>` of the files at `args`, as they were typed, or of
/// a folder to name where there are none.
fn of_files(verb: &str, args: &[String]) -> link_format::Command {
    let own = ["lnk", "storage", verb].into_iter().map(String::from);
    let command = link_format::Command::typed(own.chain(args.iter().cloned()));
    match args.is_empty() {
        true => command.and("<folder>"),
        false => command,
    }
}

/// What was typed, with `--replace`.
pub(super) fn replacing(out: &Out) -> link_format::Command {
    let typed = out.typed().without(&[("--replace", false)]);
    typed.and("--replace")
}

/// Which copies elsewhere keep a file from being the last of it.
pub(super) fn counted() -> link_format::Prose {
    prose!("A copy elsewhere counts only once a push or a pull has checked that it's the same.")
}

/// `report` with what gives files whose last copy is in a cloud another
/// one: a push for those `here`, and a pull before it for those `away`, of
/// the files at `args`, or of a folder to name where there are none.
pub(super) fn copied_first(report: Report, here: bool, away: bool, args: &[String]) -> Report {
    let report = match away {
        true => report.next(of_files("pull", args), phrase!("get what isn't here")),
        false => report,
    };
    match here || away {
        true => report.next(
            of_files("push", args),
            phrase!("check the files here against their copies"),
        ),
        false => report,
    }
}

/// Whether a file is at any of `paths` in `root`, and whether none is at
/// any of them.
pub(super) fn here_or_away(root: Option<&Path>, paths: &[String]) -> (bool, bool) {
    let is_here = |path: &String| root.is_some_and(|root| root.join(path).is_file());
    (paths.iter().any(is_here), !paths.iter().all(is_here))
}

/// `lnk storage remove <paths>`: files deleted from your clouds. A cloud's
/// name that's no file of yours is refused.
pub(super) fn delete(
    out: &mut Out,
    args: &[String],
    from: &Only,
    everywhere: bool,
    yes: bool,
) -> Ran {
    let folders = touched(out, files::folders()?);
    let all = Clouds::load()?;
    for arg in args {
        if all.get(arg).is_some() && a_path(&folders, arg).is_none() {
            return Err(said(
                usage(
                    sentence!(
                        "{} is a cloud, and no file of yours.",
                        Name::new("storage", arg.clone())
                    ),
                    cmd!("lnk storage delete {}", arg.as_str()),
                    phrase!("delete the cloud's buckets"),
                )
                .why(prose!("The command remove removes files from your clouds.")),
            ));
        }
    }
    let groups = by_folder(&folders, args)?;
    let targets = all.pick(from)?;
    let mut deleted = false;
    let mut left = false;
    for (folder, patterns) in &groups {
        heading(out, folder);
        // A copy in one that isn't there now is never counted: it can't be
        // listed.
        let every = Clouds::recorded_buckets(&all.clouds, &folder.id);
        let chosen = Clouds::buckets(&targets, &folder.id)?;
        apart(&every, &folders)?;
        let rclone = Rclone::new()?;
        let mut manifest = Manifest::open(&folder.id)?;
        let plan = ops::plan_remove(
            &rclone,
            &folder.root,
            &mut manifest,
            &every,
            &chosen,
            patterns,
        )?;
        if let Some((_, file, why)) = plan.linked.first() {
            left = true;
            out.block(
                Report::warning(sentence!(
                    "{} can't be deleted, for example {}.",
                    Count::new(plan.linked.len() as u64, "copy", "copies"),
                    Foreign::new(file)
                ))
                .why(link_format::Prose::from(link_format::Sentence::adopt(why))),
            );
        }
        if let Some((cloud, file)) = plan.gone.first() {
            // Saved now, as nothing asked below changes it.
            manifest.save()?;
            out.block(Note(sentence!(
                "{} gone already, for example {} from {}.",
                Count::new(plan.gone.len() as u64, "copy was", "copies were"),
                Foreign::new(file),
                Name::new("storage", cloud.clone())
            )));
        }
        if plan.delete.is_empty() {
            manifest.save()?;
            continue;
        }
        if !plan.last_copies.is_empty() && !everywhere {
            let report = Report::error(sentence!(
                "{} would have no other copy of this version, for example {}.",
                Count::new(plan.last_copies.len() as u64, "file", "files"),
                Foreign::new(&plan.last_copies[0])
            ))
            .why(counted())
            .exit(Exit::Usage);
            let (here, gone) = here_or_away(Some(&folder.root), &plan.last_copies);
            return Err(said(copied_first(report, here, gone, args).next(
                out.typed().and("--everywhere"),
                phrase!("delete them anyway"),
            )));
        }
        if !plan.archived.is_empty() {
            out.block(Report::warning(sentence!(
                "{} are in an archive tier: deleting them before its minimum period (180 days on aws, 365 on gcp) is charged anyway.",
                Count::new(plan.archived.len() as u64, "file", "files")
            )));
        }
        let summary: Vec<String> = plan
            .delete
            .iter()
            .map(|(c, files)| format!("{} from {}", files.len(), c.name))
            .collect();
        let question = match plan.last_copies.is_empty() {
            true => sentence!("Delete {}?", Foreign::new(&summary.join(", "))),
            false => sentence!(
                "Delete {}, when {} will be gone for good?",
                Foreign::new(&summary.join(", ")),
                Count::new(plan.last_copies.len() as u64, "file", "files")
            ),
        };
        if !confirm(out, question, yes)? {
            return Err(declined(sentence!("Nothing was deleted.")));
        }
        let result = ops::apply_remove(&rclone, &mut manifest, &plan);
        manifest.save()?;
        result?;
        deleted = true;
    }
    if left {
        return Err(said(
            Report::error(sentence!("Not every copy was deleted.")).next(
                out.typed(),
                phrase!("run the same command again once the links are gone"),
            ),
        ));
    }
    Ok(match deleted {
        true => Done::success(sentence!("Deleted.")).next(
            cmd!("lnk storage list --tree"),
            phrase!("see what the clouds hold now"),
        ),
        false => Done::shown(),
    })
}
