//! What a box is tagged with: links checked, tagged resources listed,
//! one deleted by its id.

use super::*;
use link_box::said::{Asks, usage};
use link_cloud_contract::MachineState;
use link_format::{Question, Refuser, Sentence, Table};

/// A tag, `KEY=VALUE`.
fn split(text: &str) -> anyhow::Result<(&str, &str)> {
    text.split_once('=').ok_or_else(|| {
        usage(
            sentence!("Couldn't read the tag {}.", Value::from(text.to_string())),
            prose!("A tag is KEY=VALUE."),
            cmd!("lnk box list --tag KEY=VALUE"),
            "list boxes by a tag",
        )
    })
}

/// Link-owned tags are a separate internal interface from a person's tags.
pub(super) fn link_tag(text: &str) -> anyhow::Result<(String, String)> {
    let (key, value) = split(text)?;
    if !key.starts_with("lnk-")
        || matches!(
            key,
            "lnk-box" | "lnk-machine" | "lnk-owner" | "lnk-deadline"
        )
    {
        return Err(usage(
            sentence!("Couldn't use the tag {}.", Value::from(key.to_string())),
            prose!("A Link tag starts with lnk-, and the tags of the box itself are reserved."),
            cmd!("lnk box spec show"),
            "see what a spec holds",
        ));
    }
    for word in [key, value] {
        if word.is_empty()
            || word.len() > 63
            || !word
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"_-".contains(&b))
        {
            return Err(usage(
                sentence!("Couldn't use the tag {}.", Value::from(text.to_string())),
                prose!("A Link tag uses lowercase letters, digits, underscores and dashes."),
                cmd!("lnk box spec show"),
                "see what a spec holds",
            ));
        }
    }
    Ok((key.to_string(), value.to_string()))
}

/// `lnk box check`: the attachments of the spec `path` and `fields`
/// make, looked up in account `name`, nothing made.
pub(super) fn check_attachments_on(
    out: &mut Out,
    path: Option<&std::path::Path>,
    fields: &link_spec::FieldFlags,
    name: &str,
    zone: Option<&str>,
) -> anyhow::Result<Done> {
    let account = account(name)?;
    let kind = account.kind.clone();
    let spec = BoxSpec::made(path, fields, Some((kind.as_str(), zone)))?.spec;
    let place = spec.want(&account.kind).region.map(|p| p.to_string());
    if !spec.attach().is_empty() {
        let checked = cloud::call(
            &account.kind.clone(),
            "defaults",
            &Request {
                account,
                place,
                // A request for its attachments alone: every other part
                // of a machine its declared default.
                spec: Some(serde_json::from_value(serde_json::json!({
                    "name": "",
                    "size": "",
                    "user_data": "",
                    "attach": spec.attach(),
                }))?),
                ..Default::default()
            },
        )?;
        if checked.attachments != Some(true) {
            return Err(said(
                Report::error(sentence!(
                    "Couldn't check the attachments, since this cloud's adapter does not check them."
                ))
                .next(cmd!("lnk upgrade"), "update Link's own adapters"),
            ));
        }
    }
    out.reply(&link_actions::answer::output::<link_box::cli::Checked>(
        &serde_json::json!({"kind": "attachments", "attachments": "present"}),
    )?);
    Ok(Done::success(sentence!(
        "The attachments the spec names are present in {}.",
        Name::new("account", name)
    )))
}

/// `lnk box list --tag`: every box with `tags`, whoever's it is, as its
/// cloud lists it. What an account couldn't answer for, but not a place
/// its login's policy denies, is said and fails
/// the command once what came is shown, so a program never takes a box
/// that isn't in a short list for one that's gone.
pub(super) fn list_tagged(
    out: &mut Out,
    tags: &[String],
    on: Option<&str>,
) -> anyhow::Result<Done> {
    let tags = tags
        .iter()
        .map(|s| {
            let (k, v) = split(s)?;
            Ok((k.to_string(), v.to_string()))
        })
        .collect::<anyhow::Result<std::collections::BTreeMap<_, _>>>()?;
    let names = match on {
        Some(name) => vec![name.to_string()],
        None => accounts().map_err(|err| said(failed(crate::listing::unlisted(), err)))?,
    };
    let mut listed = Vec::new();
    let mut whole = true;
    for name in names {
        let asked = account(&name).and_then(|account| {
            let kind = account.kind.clone();
            let request = Request {
                account,
                ..Default::default()
            };
            Ok((cloud::call(&kind, "list", &request)?, kind))
        });
        let (found, kind) = match asked {
            Ok(answered) => answered,
            Err(err) => {
                whole = false;
                out.block(
                    Report::warning(sentence!(
                        "Couldn't ask {} for its boxes.",
                        Name::new("account", &name)
                    ))
                    .why(words(&err)),
                );
                continue;
            }
        };
        // A place its login's policy denies is said and leaves the list
        // whole, or an account with one would never have a list to use.
        whole &= found.partial != Some(true);
        for missing in crate::listing::missing(&name, &found) {
            out.block(missing);
        }
        let cloud_account = found.cloud_account;
        for f in found.boxes.unwrap_or_default().into_iter().filter(|f| {
            f.state != MachineState::Gone && tags.iter().all(|(k, v)| f.tags.get(k) == Some(v))
        }) {
            listed.push(link_box_contract::Listed {
                tags: f.tags,
                name: f.name,
                account: name.clone(),
                cloud_account: cloud_account.clone(),
                kind: kind.clone(),
                place: f.place,
                id: f.id,
                machine_id: f.machine_id,
                size: f.size,
                ip: f.ip,
                state: f.state.as_str().into(),
                deadline: f.deadline,
                found: "cloud".into(),
                ..Default::default()
            });
        }
    }
    out.reply(&link_actions::answer::output::<link_box::cli::Boxes>(
        &listed,
    )?);
    let mut table = Table::new(
        ["Account", "Place", "Id", "Name"],
        match whole {
            true => sentence!("No boxes have those tags."),
            false => sentence!("No boxes with those tags were found."),
        },
    );
    for b in &listed {
        table.row([
            Value::from(&b.account),
            Value::from(&b.place),
            Value::from(&b.id),
            Name::new("box", &b.name).into(),
        ]);
    }
    out.block(table);
    Ok(match whole {
        true => Done::shown(),
        false => Done::passed(Exit::Failure.code().into()),
    })
}

/// Checks a cloud ID or place given on the command line: letters, digits,
/// dots, underscores and dashes, never a flag.
fn plain(value: &str) -> anyhow::Result<()> {
    if !link_box::plain(value) {
        return Err(usage(
            sentence!(
                "Couldn't use {} as a cloud ID or place.",
                Value::from(value.to_string())
            ),
            prose!("An ID or place is letters, digits, dots, underscores and dashes."),
            cmd!("lnk box list --tag KEY=VALUE"),
            "list boxes by a tag, with their IDs",
        ));
    }
    Ok(())
}

/// The machine a cloud's own ID names, asked for before it's changed.
enum Named {
    /// The boxes this computer keeps for it, none for one another
    /// installation made.
    There { kept: Vec<Machine>, stops: bool },
    /// Its cloud has none there, with the boxes kept for it.
    Gone(Vec<Machine>),
}

/// The machine `id` in `place` of `cloud_name`, for `lnk box <verb> --id`.
/// Refused where `place` isn't where this computer's own box is, since a
/// cloud asked in the wrong place says there's none, and where Link
/// didn't make it: it's someone's own.
fn named(verb: &str, id: &str, cloud_name: &str, place: &str) -> anyhow::Result<Named> {
    for value in [id, place] {
        plain(value)?;
    }
    let kept: Vec<Machine> = Boxes::load()?
        .boxes
        .into_iter()
        .filter(|b| b.account == cloud_name && b.id == id)
        .collect();
    let shown = Value::from(id.to_string());
    if let Some(machine) = kept.iter().find(|b| b.place != place) {
        let named = Name::new("box", &machine.name);
        return Err(usage(
            sentence!("Couldn't find the machine {} there.", shown),
            prose!(
                "It is {}, which is in {}.",
                &named,
                Value::from(machine.place.clone())
            ),
            cmd!("lnk box {} {}", verb, &named),
            "name it by its box",
        ));
    }
    let state = match kept.first() {
        // Only the account that made one can say it's gone.
        Some(machine) => match link_box::state_of(machine)? {
            Some(MachineState::Gone) => Reply {
                state: Some(MachineState::Gone),
                ..Reply::default()
            },
            _ => call(machine, "state")?,
        },
        None => {
            let account = account(cloud_name)?;
            let asked = |command: &str| {
                cloud::call(
                    &account.kind,
                    command,
                    &Request {
                        account: account.duplicate(),
                        place: Some(place.to_string()),
                        places: cloud::carried(match command {
                            "list" => vec![place.to_string()],
                            _ => Vec::new(),
                        }),
                        id: (command != "list").then(|| id.to_string()),
                        ..Default::default()
                    },
                )
            };
            let made = asked("list")?
                .boxes
                .into_iter()
                .flatten()
                .any(|b| b.id == id);
            let state = asked("state")?;
            if !made && !ended(state.state) {
                return Err(usage(
                    sentence!("Didn't {} {}, which Link didn't make.", verb, shown),
                    prose!("It has none of the tags Link gives a box, so it is left as it is."),
                    cmd!("lnk box list --tag KEY=VALUE"),
                    "list the boxes Link made by a tag",
                ));
            }
            state
        }
    };
    Ok(match ended(state.state) {
        true => Named::Gone(kept),
        false => Named::There {
            kept,
            stops: state.stops != Some(false),
        },
    })
}

/// Whether `state` is one a machine never comes back from.
fn ended(state: Option<MachineState>) -> bool {
    state.is_some_and(MachineState::ended)
}

/// What says there's no machine `id` in `place` of `cloud_name`.
fn none_there(id: &str, cloud_name: &str, place: &str) -> Sentence {
    sentence!(
        "There is no machine {} in {}.",
        Value::from(id.to_string()),
        Value::from(format!("{cloud_name}/{place}"))
    )
}

/// The machine `id` in `place` of `cloud_name` stopped, its disk kept,
/// whether or not this computer knows it: one another installation made
/// is found by `lnk box list --tag`, which says its ID and zone.
pub(super) fn stop_id(id: &str, cloud_name: &str, place: &str) -> anyhow::Result<Done> {
    match named("stop", id, cloud_name, place)? {
        Named::Gone(_) => {
            return Err(said(
                Report::error(none_there(id, cloud_name, place))
                    .next(cmd!("lnk box list --tag KEY=VALUE"), "list boxes by a tag")
                    .exit(Exit::Usage),
            ));
        }
        Named::There { stops: false, .. } => {
            let shown = Value::from(id.to_string());
            return Err(said(crate::reaching::unstoppable("stop", &shown).next(
                cmd!(
                    "lnk box delete --id {} --cloud {} --zone {}",
                    &shown,
                    Name::new("account", cloud_name),
                    Value::from(place.to_string())
                ),
                "delete it and its disk",
            )));
        }
        Named::There { .. } => {}
    }
    let account = account(cloud_name)?;
    cloud::call(
        &account.kind.clone(),
        "stop",
        &Request {
            account,
            place: Some(place.to_string()),
            id: Some(id.to_string()),
            ..Default::default()
        },
    )?;
    Boxes::update(|boxes| {
        for saved in boxes
            .boxes
            .iter_mut()
            .filter(|b| b.account == cloud_name && b.id == id)
        {
            saved.state = "stopped".into();
        }
    })?;
    Ok(Done::success(sentence!(
        "Stopped the machine {}.",
        Value::from(id.to_string())
    ))
    .next(cmd!("lnk box list --tag KEY=VALUE"), "list boxes by a tag"))
}

pub(super) fn delete_id(
    out: &mut Out,
    id: &str,
    cloud_name: &str,
    place: &str,
    yes: bool,
) -> anyhow::Result<Done> {
    if cloud_name == "here" {
        return crate::removing::delete_here_by_id(out, id, yes);
    }
    // The boxes this computer keeps for it are asked after as any deleted
    // box is: what other modules gave each (an agent's note, a key to
    // their storage) is taken back by them.
    let (kept, gone) = match named("delete", id, cloud_name, place)? {
        Named::There { kept, .. } => (kept, false),
        Named::Gone(kept) => (kept, true),
    };
    let going = kept
        .iter()
        .map(crate::removing::going)
        .collect::<anyhow::Result<Vec<_>>>()?;
    for machine in &kept {
        crate::removing::Holding::Lost.settle(out, machine)?;
    }
    let shown = Value::from(id.to_string());
    let there = Value::from(format!("{cloud_name}/{place}"));
    let machine_id = kept.first().map_or("", |b| b.machine_id.as_str());
    let question = match gone {
        true => Question::confirm(
            sentence!(
                "Forget the machine {}, which isn't in {} anymore?",
                &shown,
                there
            ),
            false,
        )
        .why(crate::removing::forgetting(!machine_id.is_empty())),
        false => Question::confirm(
            sentence!("Delete the machine {} in {}?", &shown, there),
            false,
        ),
    };
    if !out.asks(question.yes(yes))? {
        return Err(said(Report::refusal(
            Refuser::Person,
            sentence!("Didn't delete {}.", shown),
        )));
    }
    let account = account(cloud_name)?;
    let held: Vec<_> = kept.iter().zip(&going).collect();
    crate::removing::begun(&held, id, || {
        link_box::remove(account, place, id, machine_id)
    })?;
    if gone && kept.is_empty() {
        return Ok(Done::success(none_there(id, cloud_name, place))
            .next(cmd!("lnk box list --tag KEY=VALUE"), "list boxes by a tag"));
    }
    Boxes::update(|boxes| {
        boxes
            .boxes
            .retain(|b| !(b.account == cloud_name && b.id == id));
    })?;
    for hold in &going {
        hold.end()?;
    }
    for stay in kept.iter().flat_map(|machine| released(&identity(machine))) {
        out.block(Report::warning(Sentence::adopt(&stay)));
    }
    Ok(Done::success(match gone {
        true => sentence!(
            "Forgot the machine {}, which its cloud no longer had.",
            shown
        ),
        false => sentence!("Deleted the machine {}.", shown),
    })
    .next(cmd!("lnk box list --tag KEY=VALUE"), "list boxes by a tag"))
}
