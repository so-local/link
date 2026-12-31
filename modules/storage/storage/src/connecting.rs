//! `lnk storage connect`, `create`, `disconnect`, `delete`, `show`
//! and `list`: the clouds files go to, connected and listed. They read
//! and change settings only, so they work from `clouds.toml`, never
//! asking a module which folders it keeps: each bucket there is keyed by
//! its folder's key, `personal` or an owner's ID, which names the owner
//! ([`files::label_of`]). Only `connect --owner-bucket` without
//! `--owner` asks, to find the one owner here.

use super::*;

/// Shows an encryption password Link just made, once: while the command
/// runs, for the person to save.
pub(super) fn show_password(out: &mut Out, cloud: &str, label: &str, password: &str) {
    out.now(
        Section::new(phrase!(
            "Encryption password for {} in {}",
            Foreign::new(label),
            Foreign::new(cloud)
        ))
        .with(Verbatim::new().line(password)),
    );
    out.block(Note(sentence!(
        "Save it now, in a password manager: without it those files can't be read, by anyone. It's also kept in {}.",
        Where::new("~/.lnk/safe/storage")
    )));
}

/// `lnk storage create` and `connect`: `yes` (`--yes`) says yes to a
/// bucket `create` makes, which its cloud bills.
pub(super) fn connect_cloud(out: &mut Out, kind: Kind, options: Options, yes: bool) -> Ran {
    let personal = files::personal()?;
    let _lock = files::config_lock()?;
    let mut clouds = Clouds::load()?;
    let rclone = Rclone::new()?;
    if kind == Kind::Rclone {
        // rclone's sign-in says where to sign in on the terminal.
        let _handed = out.hand_over();
    }
    let connected = connect::connect(
        &rclone,
        std::slice::from_ref(&personal),
        &clouds.clouds,
        kind,
        options,
        &mut asking(out, yes),
    )?;
    let account = connected.account;
    clouds.clouds.push(account.clone());
    clouds.save()?;
    for (name, password) in &connected.new_passwords {
        show_password(
            out,
            &account.name,
            &files::label_of(name),
            password.expose(),
        );
    }
    let mut buckets = Fields::new();
    let mut held = Vec::new();
    for key in account.folders() {
        let Some(cloud) = account.cloud(key)? else {
            continue;
        };
        buckets = buckets.row(
            Foreign::new(&files::label_of(key)).as_str(),
            Foreign::new(&cloud.describe()),
        );
        let mut manifest = Manifest::open(key)?;
        let count = ops::refresh(&rclone, &mut manifest, &cloud)?.files;
        manifest.save()?;
        if count > 0 {
            held.push(count);
        }
    }
    if !buckets.is_empty() {
        out.block(buckets);
    }
    for count in held {
        out.block(Note(sentence!(
            "It already holds {}.",
            Count::new(count as u64, "file", "files")
        )));
    }
    std::fs::create_dir_all(&personal.root).within("making your files' folder")?;
    Ok(Done::success(sentence!(
        "Connected {}, with {}.",
        Name::new("storage", account.name.clone()),
        Foreign::new(&connected.login)
    ))
    .next(
        cmd!("lnk storage push <folder>"),
        phrase!("send what you put in {}", Where::new(personal.root.clone())),
    )
    .next(
        cmd!("lnk storage list --tree"),
        phrase!("see what a cloud holds"),
    )
    .next(
        cmd!("lnk storage pull <folder>"),
        phrase!("get what it holds"),
    ))
}

pub(super) fn disconnect(out: &mut Out, name: &str, yes: bool) -> Ran {
    let personal = files::personal()?;
    let _lock = files::config_lock()?;
    let mut clouds = Clouds::load()?;
    let account = clouds
        .get(name)
        .cloned()
        .ok_or_else(|| said(not_connected(name)))?;
    // One that can't be reached is disconnected all the same.
    let seen = Rclone::installed()
        .and_then(|rclone| only_copies(&rclone.brief(), &clouds, &account, &personal))
        .or_else(|err| {
            link_storage::said::warn(
                sentence!(
                    "{} couldn't be listed, so this goes by what was last seen there.",
                    Name::new("storage", name)
                ),
                &err,
            );
            last_seen(&account, &personal)
        });
    let held = seen?;
    let beside = held.beside(name);
    let Held {
        mut manifests,
        only,
        ..
    } = held;
    let had_beside = beside.is_some();
    // Keys made for a box to reach an agent's buckets here: revoked while
    // the cloud can still be asked, collected first to warn before asking.
    // Only an agent's buckets are keyed to a box, and only storage with a
    // cloud account makes keys: a drive never does.
    let agent_keys: Vec<(String, String, Option<String>)> = account
        .account
        .as_ref()
        .map(|_| {
            account
                .buckets
                .iter()
                .filter_map(|(folder, bucket)| {
                    let owner = files::owner_of(folder)?;
                    if owner.id.kind().as_str() != "agent" {
                        return None;
                    }
                    let cloud = account.recorded(folder)?;
                    Some((
                        format!("{}:{}", owner.id.kind(), owner.id.id()),
                        cloud.bucket,
                        bucket.cloud_account.clone(),
                    ))
                })
                .collect()
        })
        .unwrap_or_default();
    if !only.is_empty() || had_beside || !agent_keys.is_empty() {
        if !only.is_empty() {
            out.block(Note(sentence!(
                "{} this version only in {}, for example {}.",
                Count::new(only.len() as u64, "file has", "files have"),
                Name::new("storage", name),
                Foreign::new(&only[0])
            )));
        }
        if let Some(beside) = beside {
            out.block(Note(beside));
        }
        if !only.is_empty() || had_beside {
            out.block(Note(sentence!(
                "They stay there, but lnk storage won't know about them until you connect it again."
            )));
        }
        if account.buckets.values().any(|bucket| bucket.encrypted) {
            out.block(Note(sentence!(
                "Connecting it again asks for its encryption password, which this machine forgets."
            )));
        }
        if !agent_keys.is_empty() {
            out.block(Note(sentence!(
                "An agent backs up to buckets in {}: their box keys are revoked first, so a box an \
                 agent runs on stops backing up there until you move it home and out to a box again.",
                Name::new("storage", name)
            )));
        }
        if !confirm(out, sentence!("Disconnect anyway?"), yes)? {
            return Err(declined(sentence!("Nothing was disconnected.")));
        }
    }
    // One that can't be revoked is noted apart from the record this takes,
    // so `lnk storage revoke` still asks about it, and the disconnect goes on.
    let mut revoked_any = false;
    if let Some(keys) = &account.account {
        for (owner_flag, bucket_name, made_in) in &agent_keys {
            match connect::revoke_key(keys, bucket_name, made_in.as_deref()) {
                Ok(()) => revoked_any = true,
                Err(err) => {
                    link_storage::made_keys::note(link_storage::made_keys::Made {
                        owner: owner_flag.clone(),
                        cloud: keys.clone(),
                        bucket: bucket_name.clone(),
                        cloud_account: made_in.clone(),
                    })?;
                    link_storage::said::warn_next(
                        sentence!(
                            "The box key to {} couldn't be revoked, so it stays until this cloud is \
                         connected again.",
                            Foreign::new(bucket_name)
                        ),
                        &err,
                        cmd!("lnk storage revoke --owner {}", owner_flag),
                        "revoke it by hand once this cloud is connected again",
                    )
                }
            }
        }
    }
    if revoked_any {
        out.block(Note(sentence!(
            "Revoked any box key to an agent's buckets here, while this cloud could still be asked."
        )));
    }
    forget(&mut clouds, &account, &mut manifests)?;
    Ok(Done::success(sentence!(
        "Disconnected {}; its buckets stay in the cloud.",
        Name::new("storage", name)
    ))
    .next(
        Next::typed(connecting_again(&account)),
        phrase!("connect it again"),
    ))
}

/// The words of the command that connects `account` again, as it was: with
/// its encryption, without which a push would send files there in the
/// clear.
fn connecting_again(account: &Account) -> Vec<String> {
    let kind = account.kind.name().to_string();
    let kind = account.backend.clone().unwrap_or(kind);
    let mut again: Vec<String> = ["lnk", "storage", "connect", &kind].map(Into::into).into();
    let mut add = |flag: &str, value: String| again.extend([flag.to_string(), value]);
    if let Some(path) = &account.path {
        add("--path", path.clone());
    }
    if account.name != kind {
        let named = match account.kind {
            Kind::Aws | Kind::Gcp => "--cloud",
            _ => "--name",
        };
        add(named, account.name.clone());
    }
    let personal = account.buckets.get(PERSONAL);
    if let Some(bucket) = personal {
        add("--bucket", bucket.name.clone());
    }
    // An owner is named by its ID's id, which `--owner` takes in place
    // of its name. Its bucket is always encrypted.
    let owned = account
        .folders()
        .into_iter()
        .find_map(|key| Some((files::owner_of(key)?, account.buckets.get(key)?)));
    if let Some((owner, bucket)) = owned {
        add("--owner", format!("{}:{}", owner.id.kind(), owner.id.id()));
        add("--owner-bucket", bucket.name.clone());
    }
    if personal.is_some_and(|bucket| bucket.encrypted) {
        again.push("--encrypt".into());
    }
    again
}

/// What an account holds, as its clouds or this machine say.
#[derive(Default)]
struct Held {
    /// Each manifest of a folder it has a bucket for, held to forget it.
    manifests: Vec<Locked>,
    /// The files whose only good copy is in it.
    only: Vec<String>,
    /// Whether any of those is here too, as another version or one never
    /// checked, and whether any isn't.
    here: bool,
    away: bool,
    /// The owners whose conversations, memory and jobs are in their
    /// buckets, by their folders' keys: no file of a folder, and no other
    /// copy of them is known.
    keeps: Vec<String>,
    /// Whether nothing could say so, and they may be.
    unseen: bool,
    /// The files in it that Link can't read, by their names there.
    unread: Vec<String>,
}

impl Held {
    /// Counts `only`, files of the folder at `root` in it alone.
    fn found_only(&mut self, root: Option<&Path>, only: Vec<String>) {
        let (here, away) = crate::pushing::here_or_away(root, &only);
        self.here |= here;
        self.away |= away;
        self.only.extend(only);
    }

    /// What of its owners cloud `name` keeps beside their files, or may.
    fn beside(&self, name: &str) -> Option<Sentence> {
        if self.keeps.is_empty() {
            return None;
        }
        let names = files::names();
        let owners = self.keeps.iter().map(|key| {
            let owner = files::owner_in(key, &names).map(|owner| owner.name);
            Detail::new("owner", owner.unwrap_or_else(|| files::label_of(key))).into()
        });
        let (owners, name) = (Value::List(owners.collect()), Name::new("storage", name));
        Some(match self.unseen {
            false => sentence!(
                "The conversations, memory and jobs of {} are kept in {}.",
                owners,
                name
            ),
            true => sentence!(
                "The conversations, memory and jobs of {} may be kept in {}, which couldn't be seen.",
                owners,
                name
            ),
        })
    }
}

/// Where `key`'s folder is here. Only your files' is known (`personal`):
/// an owner's file no other cloud has counts, here or not, since where
/// its folder is goes unasked.
fn root_of<'a>(key: &str, personal: &'a Folder) -> Option<&'a std::path::Path> {
    (key == PERSONAL).then_some(personal.root.as_path())
}

/// `account`'s manifests and only copies as its buckets list now, what
/// another machine sent among them, and as each of `clouds` that's said
/// to hold another copy does, and the owners whose conversations, memory
/// and jobs are in them. A bucket that isn't there holds nothing,
/// unless files were seen in it: the engine says the same of a disk that
/// isn't mounted, so it's unseen, an error.
fn only_copies(
    rclone: &Rclone,
    clouds: &Clouds,
    account: &Account,
    personal: &Folder,
) -> anyhow::Result<Held> {
    let mut held = Held::default();
    for key in account.folders() {
        let mut manifest = Manifest::open(key)?;
        if let Some(cloud) = account.cloud(key)? {
            match rclone.exists(&cloud)? {
                true => {
                    let seen = ops::refresh(rclone, &mut manifest, &cloud)?;
                    held.unread.extend(seen.refused);
                    if rclone.keeps_collections(&cloud)? {
                        held.keeps.push(key.to_string());
                    }
                }
                false if manifest.holds(&cloud.name) => {
                    return Err(anyhow::anyhow!(
                        "{} isn't there now: its disk may not be mounted",
                        cloud.describe()
                    ));
                }
                false => {}
            }
        }
        let others: Vec<Cloud> = Clouds::recorded_buckets(&clouds.clouds, key)
            .into_iter()
            .filter(|cloud| cloud.name != account.name)
            .collect();
        let root = root_of(key, personal);
        let only = ops::only_in_now(rclone, root, &mut manifest, &account.name, &others);
        held.found_only(root, only);
        held.manifests.push(manifest);
    }
    Ok(held)
}

/// [`only_copies`], and what no listing of its encrypted buckets shows.
fn all_in(
    rclone: &Rclone,
    clouds: &Clouds,
    account: &Account,
    personal: &Folder,
) -> anyhow::Result<Held> {
    let mut held = only_copies(rclone, clouds, account, personal)?;
    for key in account.folders() {
        if let Some(cloud) = account.cloud(key)?
            && rclone.exists(&cloud)?
        {
            held.unread.extend(rclone.unread(&cloud)?);
        }
    }
    Ok(held)
}

/// The same as this machine last saw, no cloud asked: each owner's
/// bucket that may keep its conversations, memory and jobs (only an
/// encrypted one does) counts as one that does.
fn last_seen(account: &Account, personal: &Folder) -> anyhow::Result<Held> {
    let mut held = Held {
        unseen: true,
        ..Held::default()
    };
    for key in account.folders() {
        let manifest = Manifest::open(key)?;
        let root = root_of(key, personal);
        held.found_only(root, ops::only_in(root, &manifest, &account.name, &[]));
        held.manifests.push(manifest);
        if key != PERSONAL && account.recorded(key).is_some_and(|cloud| cloud.encrypted) {
            held.keeps.push(key.to_string());
        }
    }
    Ok(held)
}

/// No cloud by `name` is connected.
fn not_connected(name: &str) -> Report {
    usage(
        sentence!("No cloud {} is connected.", Foreign::new(name)),
        cmd!("lnk storage list"),
        phrase!("see the clouds that are connected"),
    )
}

/// `lnk storage delete <cloud>`: the cloud's buckets deleted, everything
/// in them, and the cloud forgotten. A path is refused, never read as a
/// cloud.
pub(super) fn remove_cloud(out: &mut Out, name: &str, everywhere: bool, yes: bool) -> Ran {
    let files_are = |report: Report| {
        said(report.next(
            cmd!("lnk storage remove {}", name),
            phrase!("remove files from your clouds"),
        ))
    };
    if check_name(name).is_err() {
        return Err(files_are(
            usage(
                sentence!("{} is no cloud's name.", Foreign::new(name)),
                cmd!("lnk storage list"),
                phrase!("list the clouds"),
            )
            .why(prose!("The command delete deletes a cloud's buckets.")),
        ));
    }
    let personal = files::personal()?;
    let _lock = files::config_lock()?;
    let mut clouds = Clouds::load()?;
    let account = clouds
        .get(name)
        .cloned()
        .ok_or_else(|| files_are(not_connected(name)))?;
    // A file of yours named like the cloud: the cloud's buckets go, said
    // first, and only when you're asked.
    if let Some(path) = a_path(std::slice::from_ref(&personal), name) {
        if yes {
            return Err(files_are(
                usage(
                    sentence!(
                        "{} is a cloud, and {} a file of yours.",
                        Name::new("storage", name),
                        Foreign::new(&path)
                    ),
                    cmd!("lnk storage delete {}", name),
                    phrase!("be asked before the cloud's buckets are deleted"),
                )
                .why(prose!(
                    "Removing the cloud deletes its buckets, so leave out --yes to be asked."
                )),
            ));
        }
        out.block(
            Report::warning(sentence!(
                "This deletes the cloud {}'s buckets, not {}.",
                Foreign::new(name),
                Foreign::new(&path)
            ))
            .next(
                cmd!("lnk storage remove {}", name),
                phrase!("remove the file from your clouds instead"),
            ),
        );
    }
    if let Some(path) = account.absent()? {
        return Err(said(
            Report::error(sentence!(
                "Nothing was deleted: {} isn't there.",
                link_format::Path::new(&path)
            ))
            .why(prose!(
                "Its disk may not be mounted, and still holds what was sent to it."
            ))
            .next(
                cmd!("lnk storage delete {}", name),
                phrase!("try again once it's mounted"),
            )
            .next(
                cmd!("lnk storage disconnect {}", name),
                phrase!("forget it, and leave what's on the disk"),
            ),
        ));
    }
    // Deleted with its last copies and all, no cloud need say what it
    // holds.
    let rclone = Rclone::new()?;
    let held = match everywhere {
        true => last_seen(&account, &personal)?,
        false => all_in(&rclone, &clouds, &account, &personal).map_err(|err| {
            said(
                Report::error(sentence!(
                    "Nothing was deleted: what {} holds couldn't be seen.",
                    Name::new("storage", name)
                ))
                .why(Prose::from(Sentence::adopt(&format!("{err:#}"))))
                .next(
                    cmd!("lnk storage delete {}", name),
                    phrase!("try again once it answers"),
                )
                .next(
                    cmd!("lnk storage delete {} --everywhere", name),
                    phrase!("delete its files, seen or not"),
                ),
            )
        })?,
    };
    let beside = held.beside(name);
    let Held {
        mut manifests,
        only,
        here,
        away,
        unread,
        ..
    } = held;
    let strange = unread.first().map(|first| {
        sentence!(
            "Link can't read {} in {}, for example {}.",
            Count::new(unread.len() as u64, "file", "files"),
            Name::new("storage", name),
            Foreign::new(first)
        )
    });
    let lost = match only.first() {
        Some(first) => Some(sentence!(
            "{} this version only in {}, for example {}.",
            Count::new(only.len() as u64, "file has", "files have"),
            Name::new("storage", name),
            Foreign::new(first)
        )),
        None if strange.is_some() => strange.clone(),
        None => beside.as_ref().map(|_| {
            sentence!(
                "{} keeps more than files.",
                Name::new("storage", name.to_string())
            )
        }),
    };
    if let Some(lost) = lost.filter(|_| !everywhere) {
        let mut report = Report::error(lost).exit(Exit::Usage);
        if !only.is_empty() {
            report = crate::pushing::copied_first(
                report.why(crate::pushing::counted()),
                here,
                away,
                &[],
            );
        }
        let stays = strange.is_some() || beside.is_some();
        match strange {
            Some(strange) if !only.is_empty() => out.block(Note(strange)),
            Some(_) => {
                report = report.why(prose!(
                    "Another program may have put such files there, and they'd be deleted too."
                ));
            }
            None => {}
        }
        if let Some(beside) = beside {
            report = report.why(beside);
        }
        if stays {
            report = report.next(
                cmd!("lnk storage disconnect {}", name),
                phrase!("forget it, and leave them there"),
            );
        }
        return Err(said(report.next(
            cmd!("lnk storage delete {} --everywhere", name),
            phrase!("delete them anyway"),
        )));
    }
    let buckets: Vec<Cloud> = account
        .buckets
        .keys()
        .filter_map(|folder| account.recorded(folder))
        .collect();
    let mut listed = Table::new(["Bucket"], sentence!("It has no buckets."));
    for cloud in &buckets {
        listed.row([Foreign::new(&cloud.describe())]);
    }
    out.now(listed);
    let question = match buckets.len() {
        1 => sentence!("Delete this bucket and everything in it? It can't be undone."),
        _ => sentence!("Delete these buckets and everything in them? It can't be undone."),
    };
    if !confirm(out, question, yes)? {
        return Err(declined(sentence!("Nothing was deleted.")));
    }
    // Each bucket's key goes before it does: none outlives it.
    let (mut deleted, mut gone) = (0, 0);
    connect::delete_buckets(&account, &mut connect::revoke_key, &mut |cloud| {
        let bucket = Foreign::new(&cloud.bucket);
        match rclone.delete_bucket(cloud)? {
            true => {
                deleted += 1;
                out.block(Note(sentence!("Deleted {}.", bucket)));
            }
            false => {
                gone += 1;
                out.block(Note(sentence!("{} wasn't there to delete.", bucket)));
            }
        }
        Ok(())
    })?;
    // Done, so what it changed in the settings is saved before they go.
    drop(rclone);
    // The buckets are gone: their IDs are never given again.
    link_storage::ids::retire(account.buckets.values().map(|b| b.id.as_str()))?;
    forget(&mut clouds, &account, &mut manifests)?;
    let name = Name::new("storage", name);
    Ok(Done::success(match gone == buckets.len() {
        true => sentence!("Forgot {}, whose buckets weren't there.", name),
        false => sentence!("Deleted {}'s buckets and forgot it.", name),
    }))
}

/// Removes `account` from Link: its keys and encryption, its entry, and
/// what the manifests say it holds. Nothing in the cloud changes.
fn forget(clouds: &mut Clouds, account: &Account, manifests: &mut [Locked]) -> anyhow::Result<()> {
    let config = rclone::config_in(&files::config_dir()?);
    rclone::remove_section(&config, &account.name)?;
    for folder in account.buckets.keys() {
        if let Some(cloud) = account.recorded(folder) {
            rclone::remove_section(&config, &cloud.crypt_section())?;
        }
    }
    clouds.clouds.retain(|c| c.name != account.name);
    clouds.save()?;
    for manifest in manifests {
        manifest.forget_cloud(&account.name);
        manifest.save()?;
    }
    Ok(())
}

/// `lnk storage show <name>`: one cloud, its type and where it is, then
/// a section for each folder it holds, its bucket and its encryption,
/// never a credential: the state `lnk issue create` puts in an issue.
pub(super) fn show_cloud(out: &mut Out, name: &str) -> Ran {
    let clouds = Clouds::load()?;
    let Some(account) = clouds.clouds.iter().find(|a| a.name == name) else {
        return Err(said(not_connected(name)));
    };
    out.block(about(account));
    let config = rclone::config_in(&files::config_dir()?);
    for key in account.folders() {
        let Some(cloud) = account.recorded(key) else {
            continue;
        };
        let stats = Stats::of(&Manifest::read(key)?, &cloud.name);
        let mut fields = Fields::new().row("Bucket", bucket(&cloud));
        // Its heading says whose files they are as words, so a bug report
        // knows an owner's name in it only from here.
        if key != PERSONAL {
            fields = fields.row("Holds", holds(key));
        }
        if let Some(bucket) = account.buckets.get(key) {
            fields = fields.row("ID", Detail::new("bucket", bucket.resource()));
        }
        fields = fields.row("Encryption", encryption(&cloud, true));
        if cloud.encrypted {
            let kept = rclone::kept(&config, &cloud.crypt_section(), "password");
            fields = fields.row(
                "Password",
                match kept {
                    Some(rclone::Kept::File(path)) => Value::from(Where::new(path)),
                    Some(kept @ rclone::Kept::Keychain(_)) => {
                        Value::from(Detail::new("keychain", kept.describe()))
                    }
                    None => Value::from("missing here"),
                },
            );
        }
        fields = fields
            .row("In rclone", Detail::new("remote", cloud.shown_remote()))
            .row("Files", Count::new(stats.files, "file", "files"))
            .row("Size", link_format::Size(stats.bytes));
        if let Some(checked) = stats.checked {
            fields = fields.row("Last checked", link_format::Time(checked));
        }
        out.block(Section::new(phrase!("{}", holds(key))).with(fields));
    }
    if let Some(unmade) = unmade(account) {
        out.block(
            Section::new(phrase!("{}", holds(&unmade)))
                .with(Fields::new().row("Bucket", "none yet, made on the first push")),
        );
    }
    Ok(Done::shown().next(cmd!("lnk storage list"), phrase!("see every cloud")))
}

/// What a cloud is, as `show` begins it: its name, type and where it
/// is.
fn about(account: &Account) -> Fields {
    let mut fields = Fields::new()
        .key("Name", Name::new("storage", account.name.clone()))
        .row("Type", Foreign::new(kind_of(account)));
    if let Some(path) = &account.path {
        fields = fields.row("Folder", Where::new(path));
    }
    if let Some(region) = &account.region {
        fields = fields.row("Region", Foreign::new(region));
    }
    if let Some(cloud) = &account.account {
        fields = fields.row("Cloud account", Name::new("account", cloud.clone()));
    }
    if let Some(owner) = &account.only_for {
        fields = fields.row("Only for", Detail::new("owner", files::label_of(owner)));
    }
    fields
}

/// Its type as `create` named it: `aws`, `folder`, or rclone's word for
/// another.
fn kind_of(account: &Account) -> &str {
    account.backend.as_deref().unwrap_or(account.kind.name())
}

/// A bucket by its name in its cloud, or in a drive cloud, the folder
/// its files are in.
fn bucket(cloud: &Cloud) -> Value {
    match (cloud.kind, &cloud.path) {
        (Kind::Drive, Some(path)) => Value::from(Where::new(Path::new(path).join(&cloud.bucket))),
        _ => Value::from(Detail::new("bucket", &cloud.bucket)),
    }
}

/// A cloud as a heading: its name, type and where it is.
fn heading_of(account: &Account) -> Phrase {
    let name = Name::new("storage", account.name.clone());
    let kind = Foreign::new(kind_of(account));
    match (&account.path, &account.region) {
        (Some(path), _) => phrase!("{} ({} at {})", name, kind, Where::new(path)),
        (None, Some(region)) => phrase!("{} ({} in {})", name, kind, Foreign::new(region)),
        (None, None) => phrase!("{} ({})", name, kind),
    }
}

/// Whether a bucket is encrypted, and how: `show` says that names are
/// too (`full`).
fn encryption(cloud: &Cloud, full: bool) -> Value {
    match (cloud.encrypted, full) {
        (true, true) => Value::from("rclone crypt, file and folder names too"),
        (true, false) => Value::from("rclone crypt"),
        (false, _) => Value::from("off"),
    }
}

/// The folder `key` a bucket holds: `Your files`, or an owner's.
fn holds(key: &str) -> Value {
    holds_in(key, &Default::default())
}

/// [`holds`], an owner named as `names` says, else by its ID.
fn holds_in(key: &str, names: &std::collections::BTreeMap<String, String>) -> Value {
    match (key == PERSONAL, files::owner_in(key, names)) {
        (true, _) => Value::from("Your files"),
        (false, Some(owner)) => {
            Value::from(Detail::new("owner", format!("{}'s files", owner.name)))
        }
        (false, None) => Value::from(Detail::new("owner", files::label_of(key))),
    }
}

/// The folder a cloud is for that has no bucket in it yet: your files,
/// or in a cloud only for one owner, that owner's.
fn unmade(account: &Account) -> Option<String> {
    let unmade = account.only_for.as_deref().unwrap_or(PERSONAL).to_string();
    (account.serves(&unmade) && account.recorded(&unmade).is_none()).then_some(unmade)
}

/// What a folder's manifest says one cloud holds of it.
struct Stats {
    files: u64,
    bytes: u64,
    /// When a copy there last matched the file here.
    checked: Option<std::time::SystemTime>,
}

impl Stats {
    fn of(manifest: &Manifest, cloud: &str) -> Self {
        let copies = manifest.files.values().filter_map(|e| e.clouds.get(cloud));
        let mut stats = Stats {
            files: 0,
            bytes: 0,
            checked: None,
        };
        let mut latest = None;
        for copy in copies {
            stats.files += 1;
            stats.bytes += copy.size;
            latest = latest.max(copy.checked);
        }
        stats.checked =
            latest.map(|secs| std::time::UNIX_EPOCH + std::time::Duration::from_secs(secs));
        stats
    }
}

/// The kind of owner that's a group (a hosted team's): written under
/// `group`; every other kind (`agent`, `job`) is what runs, under
/// `workload`.
const GROUP_KIND: &str = "group";

/// A folder's owner as `lnk storage list --json` writes it: its ID under
/// the field naming its axis, and its name.
fn owner_json(owner: &crate::files::FolderOwner) -> serde_json::Value {
    let axis = match owner.id.kind().as_str() == GROUP_KIND {
        true => "group",
        false => "workload",
    };
    serde_json::json!({axis: owner.id, "name": owner.name})
}

/// `lnk storage list`: every cloud in `clouds.toml` and each bucket
/// it has, an owner's included whether or not its module is here.
pub(super) fn list_clouds(out: &mut Out) -> Ran {
    let clouds = Clouds::load()?;
    let mut manifests = std::collections::BTreeMap::new();
    for key in clouds.clouds.iter().flat_map(Account::folders) {
        if !manifests.contains_key(key) {
            manifests.insert(key, Manifest::read(key)?);
        }
    }
    // Each owner by its name, as its module says, else by its ID: asked
    // only when a bucket is an owner's, since asking starts its module.
    let owned = clouds
        .clouds
        .iter()
        .flat_map(Account::folders)
        .any(|key| files::owner_of(key).is_some());
    let names = match owned {
        true => files::names(),
        false => Default::default(),
    };
    let stats = |cloud: &Cloud| Stats::of(&manifests[cloud.folder.as_str()], &cloud.name);
    let list: Vec<_> = clouds
        .clouds
        .iter()
        .map(|account| {
            let buckets: Vec<serde_json::Value> = account
                .folders()
                .into_iter()
                .filter_map(|key| {
                    let cloud = account.recorded(key)?;
                    let Stats { files, bytes, .. } = stats(&cloud);
                    let resource = account.buckets.get(key)?.resource();
                    Some(serde_json::json!({
                        "resource": resource, "bucket": cloud.bucket,
                        "encrypted": cloud.encrypted, "remote": cloud.shown_remote(),
                        "files": files, "bytes": bytes,
                        "owner": files::owner_in(key, &names).as_ref().map(owner_json),
                    }))
                })
                .collect();
            serde_json::json!({
                "name": account.name, "kind": account.kind, "backend": account.backend,
                "region": account.region, "buckets": buckets,
            })
        })
        .collect();
    out.reply(&exact(serde_json::Value::Array(list)));
    // A section for each cloud, its buckets in a table.
    for account in &clouds.clouds {
        let mut table = Table::new(
            ["Holds", "Bucket", "Encryption", "Files", "Size"],
            sentence!("It has no buckets yet."),
        )
        .right(3)
        .right(4);
        for key in account.folders() {
            let Some(cloud) = account.recorded(key) else {
                continue;
            };
            let stats = stats(&cloud);
            table.row([
                holds_in(key, &names),
                Value::from(Foreign::new(&cloud.bucket)),
                encryption(&cloud, false),
                Value::from(Count::new(stats.files, "file", "files")),
                Value::from(link_format::Size(stats.bytes)),
            ]);
        }
        if let Some(unmade) = unmade(account) {
            table.row([
                holds(&unmade),
                Value::from("none yet, made on the first push"),
                Value::from(""),
                Value::from(""),
                Value::from(""),
            ]);
        }
        out.block(Section::new(heading_of(account)).with(table));
    }
    let empty = clouds.clouds.is_empty();
    // A cloud account connected for boxes holds no storage until `lnk
    // storage create` makes it there: each named, with its command.
    let connected = match empty {
        true => connected_accounts(),
        false => Vec::new(),
    };
    if !connected.is_empty() {
        let mut done = Done::shown();
        for (name, kind) in &connected {
            out.block(Text(prose!(
                "Your cloud account {} holds no storage yet.",
                Name::new("cloud", name.clone())
            )));
            done = match name == kind {
                true => done.next(
                    cmd!("lnk storage create {}", Name::new("cloud", kind.clone())),
                    phrase!("make storage in it"),
                ),
                false => done.next(
                    cmd!(
                        "lnk storage create {} --cloud {}",
                        Value::from(kind.clone()),
                        Name::new("cloud", name.clone())
                    ),
                    phrase!("make storage in it"),
                ),
            };
        }
        return Ok(done);
    }
    if empty {
        out.block(Text(prose!("No clouds are connected yet.")));
    }
    Ok(match empty {
        true => Done::shown().next(
            cmd!("lnk storage create <type>"),
            phrase!("connect aws, gcp, s3 or a folder"),
        ),
        false => Done::shown().next(
            cmd!("lnk storage list --tree"),
            phrase!("see what they hold"),
        ),
    })
}

/// Your `lnk cloud` accounts that can hold storage (aws, gcp), each its
/// name and kind (`lnk cloud list --json`); none when that can't say,
/// such as with no cloud module, which this never installs.
fn connected_accounts() -> Vec<(String, String)> {
    #[derive(serde::Deserialize)]
    struct Account {
        name: String,
        kind: String,
    }
    link_core::lnk()
        .args(["cloud", "list", "--json"])
        .stdin(std::process::Stdio::null())
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| serde_json::from_slice::<Vec<Account>>(&o.stdout).ok())
        .unwrap_or_default()
        .into_iter()
        .filter(|a| [Kind::Aws, Kind::Gcp].iter().any(|k| k.name() == a.kind))
        .map(|a| (a.name, a.kind))
        .collect()
}

/// `value` with every field that has no value left out, as its declared
/// shape says: a field it may leave out is absent, never null.
fn exact(value: serde_json::Value) -> serde_json::Value {
    match value {
        serde_json::Value::Object(fields) => fields
            .into_iter()
            .filter(|(_, v)| !v.is_null())
            .map(|(k, v)| (k, exact(v)))
            .collect(),
        serde_json::Value::Array(items) => items.into_iter().map(exact).collect(),
        other => other,
    }
}
