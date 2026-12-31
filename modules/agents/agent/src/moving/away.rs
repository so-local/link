//! `lnk agent move`, on your computer: the copy and the switch, each
//! machine's `send` piped into the other's `receive`, and the agent taken
//! back where it was when the switch fails.

use link_format::WithinExt;
use std::process::Stdio;

use anyhow::{anyhow, ensure};
use link_agent::adapter::Adapter;
use link_agent::grants::Grants;
use link_agent::hosted;
use link_agent::moved;
use link_agent::sandbox_file::{self};
use link_agent::settings::{self};
use link_format::{
    Done, Exit, Foreign, Name, Note, Out, Question, Report, Sentence, Steps, cmd, phrase, prose,
    sentence,
};

use super::buckets::has_buckets;
use super::journal::{
    End, Ending, Journal, Step, Undone, hosted_undone, recover, stands, stopped_there,
    switched_unheard, undo_there, went,
};
use super::machines::{
    Dest, MadeBox, bucket_credentials, clouds, destination, reach, ready_box, start_box, stays,
};
use super::receiving::{Target, settle, start_there};
use super::said::Now;
use super::sending::{Source, human};
use super::there::{Whole, refuse_same, refuse_same_early, there};
use super::{Header, find_moving, hosted_place, lnk_at, place};

pub fn move_to(
    out: &mut Out,
    named: Option<&str>,
    to: &link_workplace::Target,
    image: Option<&str>,
    no_start: bool,
    yes: bool,
) -> Result<Done, Report> {
    // A box and a cloud account are the box and cloud modules'.
    if *to != link_workplace::Target::Here {
        link_core::ensure("box", &format!("lnk agent move {to}"))?;
        link_core::ensure("cloud", &format!("lnk agent move {to}"))?;
    }
    let mut found = find_moving(named, to)?;
    let id = found.id.clone().ok_or_else(|| {
        Report::error(sentence!(
            "{} has no ID yet.",
            Name::new("agent", &found.name)
        ))
        .next(cmd!("lnk upgrade"), "upgrade lnk where it runs")
    })?;
    link_machine::machine::check_id(&id)?;
    // A member of a team on one of your boxes moves only with its team.
    super::teams::refuse_alone(&found.name, &id)?;
    // A whole team's move it was in that ended without a word, finished
    // or taken back for every member first.
    let with_team = super::teams::recover_member(out, &id, Ending::Move)?;
    // One move of an agent at a time, from this computer.
    let _moving = super::lock::moving_lock(&id, &found.name)?;
    // One that ended before it finished, finished or taken back first:
    // the agent may be elsewhere by then.
    let recovered = recover(out, &id, Ending::Move)? || with_team;
    super::buckets::revoke_again(out, &id, &found.name)?;
    if recovered {
        found = find_moving(named, to)?;
        if found.id.as_deref() != Some(id.as_str()) {
            return Err(Report::error(sentence!(
                "{} is another agent now.",
                Name::new("agent", &found.name)
            ))
            .exit(Exit::Usage)
            .next(
                cmd!("lnk agent move {}", Foreign::new(&to.to_string())),
                "move it again",
            ));
        }
    }
    let name = found.name.clone();
    let agent = Name::new("agent", &name);
    let from = found.at.clone();
    if from.is_none() && link_agent::settings::Settings::path_of(&name).exists() {
        super::receiving::rest_of_home(out, &link_agent::settings::Settings::load(&name)?)?;
        crate::migrate::before_move(out, &name)?;
    }
    // A box says which agent it has, by ID: never one this computer
    // knows went elsewhere. So a box can't take another agent's place
    // here: its note, its buckets' key on the box it's on.
    let note = moved::of_id(&id)?;
    if let (Some(box_name), Some(note)) = (&from, &note)
        && note.to.name != *box_name
    {
        return Err(Report::error(sentence!(
            "{} says it has agent {} ({}), which runs on {} by this computer's note.",
            Name::new("box", box_name),
            &agent,
            Foreign::new(&id),
            Foreign::new(&note.place())
        ))
        .why(prose!(
            "Not moving it. If it went from there to {} from another computer, delete \
             ~/.lnk/safe/agents/transfers/moved/{}.toml and move it again.",
            Name::new("box", box_name),
            Foreign::new(&id)
        )));
    }
    // Nor one this computer has.
    if let Some(box_name) = &from {
        super::refuse_borrowed(box_name, &name, &id)?;
    }
    let to = match image {
        // Always a new box: one from the image, set up already.
        Some(image) => {
            let link_workplace::Target::Cloud { cloud, .. } = to else {
                return Err(Report::error(sentence!(
                    "{} starts a new box from your image, in a cloud account: {}.",
                    Foreign::new("--image"),
                    cmd!("--cloud <cloud>")
                ))
                .exit(Exit::Usage));
            };
            if !clouds()?.iter().any(|c| c == cloud) {
                return Err(Report::error(sentence!(
                    "{} starts a new box from your image, in a cloud account: {} isn't one of \
                     yours.",
                    Foreign::new("--image"),
                    Name::new("cloud", cloud)
                ))
                .exit(Exit::Usage)
                .next(cmd!("lnk cloud list"), "list your cloud accounts"));
            }
            Dest::Image {
                account: cloud.clone(),
                image: image.to_string(),
            }
        }
        None => destination(out, to, &name)?,
    };
    // A member of a team goes alone only where the team's guarantees
    // hold, refused before anything is made for the move: of a team a
    // cloud hosting agents keeps, through the ways back that cloud says it
    // has; of a team kept here, which has none.
    let own = found
        .here
        .as_ref()
        .map(|settings| sandbox_file::of(&settings.name).spec.teams);
    let refused =
        |err: anyhow::Error| Report::error(Sentence::adopt(&format!("{err:#}"))).exit(Exit::Usage);
    // The teams a cloud keeps, as that cloud says them now, which a copy
    // of one's file here doesn't make a team kept here.
    let teams =
        hosted::check_member_move(&id, own.as_ref(), |account| to.toward_hosted(&account.name))
            .map_err(refused)?;
    settings::check_member_move(&id, own.as_ref(), to.toward(), &teams.kept_there)
        .map_err(refused)?;
    let hosted_target = match &to {
        Dest::Hosted(account) => {
            if found.runs_agents {
                return Err(Report::error(sentence!(
                    "Move {} here before moving it to another hosted account.",
                    &agent
                ))
                .exit(Exit::Usage)
                .next(
                    cmd!("lnk agent move here --agent {}", &agent),
                    "bring it here first",
                ));
            }
            if no_start {
                return Err(Report::error(sentence!(
                    "A hosted account starts the agent at the switch."
                ))
                .why(prose!(
                    "{} is only for a machine.",
                    Foreign::new("--no-start")
                ))
                .exit(Exit::Usage));
            }
            // Asked before its move there starts.
            super::hosted_billed(out, account, &name, yes)?;
            Some(Target::hosted(&found, &id, account)?)
        }
        _ => None,
    };
    if let Some(to) = to.known()
        && !found.runs_agents
        && from == to
    {
        // The earlier move it finished took it there: this move is done.
        let on = Foreign::new(&place(&to));
        return if recovered {
            Ok(Done::success(sentence!("{} runs on {} now.", &agent, on)))
        } else {
            Err(Report::error(sentence!("{} is on {} already.", &agent, on)).exit(Exit::Usage))
        };
    }
    // The same place under another name: nothing is asked, readied or
    // copied, since the copy a move ends by removing would be the only one.
    let didnt = sentence!("{} didn't move.", &agent);
    let apart = match (&to, found.runs_agents) {
        (Dest::Box(on), false) => refuse_same_early(&didnt, &from, on)?,
        _ => true,
    };
    // From a cloud account that hosts it: the account says whether it may
    // go now, before anything is made for it.
    let source = match found.runs_agents {
        true => {
            let account_name = from.clone().unwrap_or_default();
            let account = link_agent_place::account(&account_name).ok_or_else(|| {
                link_format::refused(anyhow!(
                    "{name} runs on {}, which isn't a cloud account here: lnk cloud list",
                    hosted_place(&account_name)
                ))
            })?;
            let reply = hosted::call(&account, "agent-out", |r| {
                r.agent = Some(link_agent_place::HostedAgent {
                    id: id.clone(),
                    name: name.clone(),
                    ..Default::default()
                });
            })?;
            hosted::unless_refused(&account.name, &reply)?;
            let move_id = hosted::move_of(&reply, "agent-out")?;
            if let Some(bytes) = reply.size {
                out.block(Note(sentence!(
                    "{} holds {} of {}'s files and memory.",
                    Foreign::new(&hosted_place(&account.name)),
                    Foreign::new(&human(bytes)),
                    &agent
                )));
            }
            Source::Hosted {
                account: Box::new(account),
                move_id,
            }
        }
        false => Source::Machine(
            from.clone(),
            match &hosted_target {
                Some(Target::Hosted { move_id, .. }) => move_id.clone(),
                _ => link_agent_contract::moving::new_move_id()?,
            },
        ),
    };
    let from_place = source.place();
    if let Some(settings) = &found.here
        && settings.model.is_none()
    {
        return Err(Report::error(sentence!("{} isn't set up yet.", &agent))
            .next(cmd!("lnk agent start"), "set it up"));
    }
    // A model on this computer can't come to a box: a key for one there.
    let local_model = found
        .here
        .as_ref()
        .and_then(|s| s.model.as_ref())
        .is_some_and(|m| m.is_local());
    let key = match () {
        () if hosted_target.is_none() && from.is_none() && to != Dest::Here && local_model => {
            match settings::keys_from_env().as_slice() {
                [set] => Some(set.key.duplicate()),
                several @ [_, _, ..] => Some(crate::model::pick_key(out, &name, several)?),
                [] => {
                    if !out.can_ask() {
                        return Err(Report::error(sentence!(
                            "Your agent uses a model on this computer, which a box can't reach."
                        ))
                        .why(prose!(
                            "Set an API key for it there in {}.",
                            Foreign::new(settings::KEY_VARS_TEXT)
                        ))
                        .exit(Exit::Usage));
                    }
                    Some(
                        out.ask(
                            Question::hidden(sentence!(
                                "An API key for it there (Anthropic, OpenAI or OpenRouter)?"
                            ))
                            .why(prose!(
                                "Your agent uses a model on this computer, which a box can't \
                                 reach."
                            )),
                        )?,
                    )
                }
            }
        }
        () => None,
    };
    if let Some(key) = &key {
        crate::model::hosted(key, None).inspect_err(|_| {
            source.abort(out);
        })?;
    }
    // Leaving this computer: what its harness needs beyond Link's
    // defaults, asked here before anything moves (and allowed for its
    // harness here too); the answer goes with it.
    let grants = match &found.here {
        Some(settings) if hosted_target.is_none() => {
            let harness = settings.harness();
            if let Ok(adapter) = Adapter::find(harness) {
                crate::lossy(crate::permissions::answer_needs(
                    out, settings, harness, &adapter,
                ))?;
            }
            Some(Grants::load(harness)?)
        }
        _ => None,
    };
    // Until the copy's switch: a failure gives the agent back to where it
    // was, and the account that hosts it ends its move.
    // From here until it answers where it went, Ctrl-C or a closed
    // terminal ends the move as a failure does, never lnk midway: a box
    // made for it is deleted, and the agent answers where it was.
    let guard = Unstoppable::new();
    // Once there's something to undo (a box made for the move, or the
    // copy begun), Ctrl-C says at once that the move stops and what's
    // undone; before then, one Ctrl-C stops it, as any step.
    let mut on_stop = None;
    // A box made for this move alone is deleted if the move fails.
    let mut made = MadeBox::default();
    let readied = (|| -> anyhow::Result<_> {
        // A cloud with no box of yours: one made there now, as `lnk box
        // create`.
        let to = match to {
            Dest::Here => None,
            Dest::Box(box_name) => Some(box_name),
            Dest::New(account) => Some(made.made(start_box(out, &account, None, yes)?)),
            Dest::Image { account, image } => {
                Some(made.made(start_box(out, &account, Some(&image), yes)?))
            }
            Dest::Hosted(_) => None,
        };
        // A box made for it: Ctrl-C from now deletes it, saying so.
        if let Some(box_name) = made.name() {
            let (now, again) = stop_says(&agent, &from_place, Some(box_name));
            on_stop = Some(out.on_stop(now, again));
        }
        // Both ends answer.
        let from_box = from.as_ref().filter(|_| !found.runs_agents);
        let mut held = Vec::new();
        for box_name in [from_box, to.as_ref()].into_iter().flatten() {
            held.push(stays(box_name)?);
            reach(box_name)?;
        }
        Ok((to, held))
    })();
    // Held until the move ends, let go before a box made for it is deleted.
    let (to, _held) = readied.inspect_err(|_| {
        source.abort(out);
        if let Some(target) = &hosted_target {
            target.abort(out);
        }
    })?;
    let target = hosted_target.unwrap_or_else(|| Target::Machine(to.clone()));
    let mut steps = Steps::new(1);

    let backs_up = to.is_some() && has_buckets(&id);
    // A box starts with lnk alone: the harness, its sandbox, and for
    // backups the storage module, before the agent comes.
    if let Some(box_name) = &to {
        ready_box(out, box_name, backs_up, found.harness.as_deref(), &agent).inspect_err(|_| {
            source.abort(out);
        })?;
        // One that couldn't say before it was ready says now.
        if !apart {
            refuse_same(&didnt, &from, box_name)?;
        }
    }
    guard.check().inspect_err(|_| {
        source.abort(out);
    })?;
    // On a box, always behind its proxy, from the box's own address (never
    // the cloud's metadata service or the provider's network).
    let upstream = to.as_ref().map(|_| "direct".to_string());
    out.step(
        &mut steps,
        phrase!(
            "Moving {} from {} to {}",
            &agent,
            Foreign::new(&from_place),
            Foreign::new(&target.place())
        ),
    );
    // Leaving this computer, it keeps what you granted it here; this
    // computer never takes that from a box's word (`receive`).
    let sandbox = match &found.here {
        Some(settings) if from.is_none() => Some(sandbox_file::load(&settings.name)?),
        _ => None,
    };
    let mut header = Header {
        key,
        sealed: None,
        upstream,
        bucket_credentials: None,
        sandbox,
        grants,
        yes,
        on: None,
    };
    // The copy, while it answers where it is; then the switch, paused
    // there: put in place there, not started; what its harness needs
    // there asked here, in this terminal; then started. Refused, or
    // failing, the copy there goes again (`left`, as a move away would),
    // and it answers where it was: one copy, never two.
    let (mut switched, mut warned) = (None, Vec::new());
    let mut whole = None;
    let mut hosted_machine = None;
    let mut attachments_left = 0;
    // How far it got, noted as it goes: a move that ends without a word
    // (killed, the computer off) is finished or taken back by the next
    // `move` or `start` of it here.
    let mut journal = Journal {
        name: name.clone(),
        id: id.clone(),
        service: found.service.clone(),
        move_id: source.move_id().to_string(),
        from: match (&from, found.runs_agents) {
            (Some(account), true) => End::Hosted(account.clone()),
            (Some(box_name), false) => End::Box(box_name.clone()),
            (None, _) => End::Here,
        },
        to: match (&target, &to) {
            (Target::Hosted { account, .. }, _) => End::Hosted(account.name.clone()),
            (_, Some(box_name)) => End::Box(box_name.clone()),
            (_, None) => End::Here,
        },
        no_start,
        without: if matches!(
            &target,
            Target::Hosted {
                managed_models: true,
                ..
            }
        ) {
            vec![
                link_agent_identity::own::OwnSecret::Model.to_use()?,
                link_agent_identity::own::OwnSecret::Fallback.to_use()?,
            ]
        } else {
            Vec::new()
        },
        step: Step::Copy,
        at: None,
    };
    if on_stop.is_none() {
        let (now, again) = stop_says(&agent, &from_place, None);
        on_stop = Some(out.on_stop(now, again));
    }
    journal.save().inspect_err(|_| {
        source.abort(out);
    })?;
    // A box has no account of yours: credentials reaching only its buckets,
    // made once it's ready and the move is noted, so one that fails or is
    // cut from here revokes them ([`Journal::key_back`]).
    if backs_up {
        header.bucket_credentials = bucket_credentials(&id);
    }
    let moved = (|| -> anyhow::Result<()> {
        let have = target.have(&id)?;
        let have = source.copy(out, &name, &id, &target, &have)?;
        let started = std::time::Instant::now();
        journal.reached(Step::Paused)?;
        source.pause(out, &name, &id)?;
        guard.check()?;
        // Where its keys go, noted before they're sent: `lnk secret
        // remove` reaches them there.
        if let Some(destination) = target.keys_at()
            && let Some(service) = &journal.service
        {
            link_secret_contract::copied_without(service, destination, journal.without.clone())?;
        }
        // An account answers as it takes the switch.
        if let Some(answers) = source.switch(out, &name, &id, &target, &header, &have)? {
            (whole, hosted_machine) = (Some(answers.whole), answers.machine);
            attachments_left = answers.attachments_left;
        }
        journal.at = target.keys_at().filter(|_| target.is_hosted());
        journal.reached(Step::Switched)?;
        guard.check()?;
        if !no_start && !target.is_hosted() {
            settle(out, &name, &to)?;
            // Noted before it's asked: from here the copy there may be the
            // newest.
            journal.reached(Step::Starting)?;
            warned = start_there(&name, &from_place, &to, Some(source.move_id()))?;
        }
        guard.check()?;
        switched = Some(started.elapsed());
        // Done once it answers there; else its copy there goes again.
        if whole.is_none() {
            whole = arrived(&to, &name, &id, no_start);
        }
        let Some(at) = &whole else {
            return Err(link_format::refused(anyhow!(
                "{name} came to {} but didn't answer there as running: lnk agent show --agent \
                 {name} there says why",
                place(&to)
            )));
        };
        journal.at.get_or_insert_with(|| at.place().clone());
        journal.reached(Step::Answered)
    })();
    let failed = moved.err().map(|err| {
        // A stop (Ctrl-C, or its terminal closed) is what ended it, whatever
        // the step it cut off said: never a failure there.
        let err = after_stop(&name, guard.check().is_err(), err);
        // Its copy there removed, and it answering where it was, before
        // anything is said.
        // An account's copy is gone only once it says the move is over.
        let step = journal.step;
        let undone = match step {
            _ if target.is_hosted() => hosted_undone(&journal, target.abort(out)),
            Step::Copy => Undone::Gone,
            // Taken back only once it's stopped there, and noted so.
            Step::Starting if !stopped_there(&journal, &to) => Undone::Held,
            Step::Starting if !journal.taking_back() => Undone::Held,
            _ => undo_there(out, &journal, &source),
        };
        (err, undone)
    });
    let failed = match failed {
        // It ended well, its answer lost: finished as one that was heard.
        Some((_, Undone::Switched(there, on))) => {
            switched_unheard(out, &agent, &target.place(), &on);
            journal.at = target.keys_at();
            journal.reached(Step::Answered)?;
            whole = Some(there);
            hosted_machine = Some(on);
            None
        }
        failed => failed,
    };
    if let Some((err, undone)) = failed {
        if let Undone::Last(_) = undone {
            // The box it went to may have the last copy, so it stays too.
            made.disarm();
            drop(guard);
            out.block(stands(Report::warning, &agent, &journal.from, &journal.to));
            return Err(err);
        }
        if let Undone::Held = undone {
            // It may run there: the box stays until a move finishes or
            // takes it back.
            made.disarm();
            drop(guard);
            out.block(
                Report::warning(sentence!(
                    "The move didn't finish, and {} may run on {}, which doesn't answer or \
                     couldn't stop it.",
                    &agent,
                    Foreign::new(&target.place())
                ))
                .why(prose!(
                    "It stays stopped on {}, so it never answers in both. Moving it again once \
                     {} answers finishes the move or takes it back.",
                    Foreign::new(&from_place),
                    Foreign::new(&target.place())
                ))
                .next(
                    match (&to, &target) {
                        (Some(box_name), _) => cmd!(
                            "lnk agent move --on {} --agent {}",
                            Name::new("box", box_name),
                            &agent
                        ),
                        (None, Target::Hosted { account, .. }) => cmd!(
                            "lnk agent move --cloud {} --agent {}",
                            Name::new("cloud", &account.name),
                            &agent
                        ),
                        (None, _) => cmd!("lnk agent move --here --agent {}", &agent),
                    },
                    "finish or take it back",
                ),
            );
            return Err(err);
        }
        let resumed = !matches!(undone, Undone::Unsaid) && source.resume(out, &name, &id);
        // The key made for the box it didn't go to, revoked; made again where
        // it stays on a box.
        journal.key_back(out);
        drop(guard);
        let from_hosted = matches!(source, Source::Hosted { .. });
        if !resumed && from_hosted {
            // An account that didn't say it answers there again: kept as
            // far as it got, to tell it again.
            out.block(Report::warning(sentence!(
                "The move didn't finish, and {} didn't say {} answers there again: the next \
                 {} or {} of it here tells it again.",
                Foreign::new(&from_place),
                &agent,
                cmd!("lnk agent move"),
                cmd!("lnk agent start")
            )));
            return Err(err);
        }
        match undone {
            Undone::Kept => {
                link_format::Reported::reported(
                    journal.reached(Step::Back),
                    "record that the move was taken back",
                );
            }
            _ => journal.remove(),
        }
        // One that moved out of Link answers from its own install, still on.
        // A record that can't be read is no word that it answers here.
        let answers =
            resumed && (from.is_some() || matches!(crate::migrate::moved_out(&name), Ok(None)));
        out.block(Note(match answers {
            true => sentence!(
                "The move didn't finish; {} answers on {} again.",
                &agent,
                Foreign::new(&from_place)
            ),
            false => sentence!(
                "The move didn't finish; {} is on {} as it was.",
                &agent,
                Foreign::new(&from_place)
            ),
        }));
        if !resumed {
            out.block(
                Report::warning(sentence!("It didn't start."))
                    .next(cmd!("lnk agent start"), "try again there"),
            );
        }
        match undone {
            Undone::Kept if target.is_hosted() => out.block(Report::warning(sentence!(
                "{} didn't say the move is over: the next {} or {} of {} here tells it again.",
                Foreign::new(&target.place()),
                cmd!("lnk agent move"),
                cmd!("lnk agent start"),
                &agent
            ))),
            Undone::Kept => out.block(Report::warning(sentence!(
                "{} doesn't answer: its copy there, if one came, is stopped, and the next {} or \
                 {} of {} here removes it.",
                Foreign::new(&place(&to)),
                cmd!("lnk agent move"),
                cmd!("lnk agent start"),
                &agent
            ))),
            _ => {}
        }
        return Err(err);
    }
    drop(guard);
    target.complete();
    // It answers there: the box is its home now, and Ctrl-C undoes nothing.
    made.disarm();
    drop(on_stop);
    if let Some(took) = switched {
        out.block(Note(sentence!(
            "Switched in {} s.",
            format!("{:.1}", took.as_secs_f64())
        )));
    }
    let whole = whole.within("where it went")?;
    // A copy where it was that couldn't be removed is said there, its
    // journal kept for the next move or start to remove it.
    // From a box to another with buckets, but no key made for the new one.
    let new_box_keyless =
        from.is_some() && !found.runs_agents && backs_up && header.bucket_credentials.is_none();
    let _went = went(
        out,
        &journal,
        &source,
        &whole,
        (new_box_keyless, false),
        true,
    )?;
    super::said::warn_once(out, &warned);
    super::said::attachments_left(
        out,
        attachments_left,
        &agent,
        super::said::messages_alone(&target.place()),
    );
    if let (true, Some(settings)) = (target.is_hosted(), &found.here) {
        super::said::connections_left(out, &name, &target.place(), settings.connections.keys());
    }
    let now = match (&to, &target) {
        (Some(box_name), _) => Now::on_box(box_name),
        (None, Target::Hosted { account, .. }) => Now::Hosted {
            account: account.name.clone(),
            machine: hosted_machine,
        },
        (None, _) => Now::Here,
    };
    let (fields, done) = super::said::agent_moved(&name, &now, &target.place());
    out.block(fields);
    Ok(done)
}

/// The copy `journal`'s move left on `to`, stopped there and removed again
/// (`lnk agent left`, as a move away would): the agent is `whole`
/// elsewhere, as that place says. It's named by its ID too, so another
/// agent of that name there is never stopped or removed. Whether it was;
/// said when it can't be.
pub(crate) fn take_back(
    out: &mut Out,
    journal: &Journal,
    to: &Option<String>,
    source: &Source,
    whole: &Whole,
) -> bool {
    let (name, id) = (&journal.name, &journal.id);
    if !whole.frees(id, to) {
        return false;
    }
    // Started there already: stopped first, as only a stopped agent can
    // have left.
    super::sending::stop_by_id(to, name, id);
    let at = whole.place();
    let mut left = lnk_at(to, name, &["left"]);
    left.arg(if at.cloud { "--cloud" } else { "--on" });
    left.arg(&at.name);
    left.args(["--move", source.move_id(), "--agent-id", id]);
    if let Some(machine) = &at.id {
        left.args(["--machine-id", machine]);
    }
    let output = left.stdin(Stdio::null()).stdout(Stdio::null()).output();
    let removed = output.as_ref().is_ok_and(|o| o.status.success());
    if !removed {
        link_format::answered("remove the copy there", output);
        out.block(Report::warning(sentence!(
            "Its copy on {} is stopped but couldn't be removed: don't start it there, where it \
             would answer beside the one on {}.",
            Foreign::new(&place(to)),
            Foreign::new(&source.place())
        )));
    }
    removed
}

/// Set while an [`Unstoppable`] is: Ctrl-C, a closed terminal or a
/// stop came.
pub(crate) static STOP_ASKED: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

/// `/dev/null`, open for [`stop_asked`] to put in place of stdin.
pub(crate) static NULL_FD: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(-1);

/// SIGINT, SIGHUP or SIGTERM while an [`Unstoppable`] is: noted, and
/// stdin ended, so a question waiting on it is answered no.
extern "C" fn stop_asked(_: libc::c_int) {
    STOP_ASKED.store(true, std::sync::atomic::Ordering::SeqCst);
    let null = NULL_FD.load(std::sync::atomic::Ordering::SeqCst);
    if null >= 0 {
        // SAFETY: dup2 is async-signal-safe, on descriptors this
        // process holds.
        unsafe { libc::dup2(null, 0) };
    }
}

/// While it lives, Ctrl-C, a closed terminal or a stop doesn't end
/// `lnk` between a move's pause and the agent answering where it went:
/// what `lnk` runs then ends as it would, the question it asks is
/// answered no, and the move fails as any failure does ([`Self::check`]),
/// the agent answering where it was. As it drops, they end `lnk` again.
pub(crate) struct Unstoppable;

/// A closed terminal or a stop; Ctrl-C is the formatter's
/// ([`Out::on_stop`]), which says at once that the move stops.
pub(crate) const STOPS: [libc::c_int; 2] = [libc::SIGHUP, libc::SIGTERM];

impl Unstoppable {
    pub(crate) fn new() -> Self {
        STOP_ASKED.store(false, std::sync::atomic::Ordering::SeqCst);
        if let Ok(null) = std::fs::File::open("/dev/null") {
            NULL_FD.store(
                std::os::fd::IntoRawFd::into_raw_fd(null),
                std::sync::atomic::Ordering::SeqCst,
            );
        }
        let guard = Unstoppable;
        guard.arm();
        guard
    }

    /// Its handlers again, a stop already asked kept: a step's own
    /// handler (`out.step`) replaces them.
    fn arm(&self) {
        for signal in STOPS {
            // SAFETY: the handler only stores and calls dup2.
            unsafe { libc::signal(signal, stop_asked as *const () as libc::sighandler_t) };
        }
    }

    /// An error once a stop came.
    pub(crate) fn check(&self) -> anyhow::Result<()> {
        ensure!(
            !STOP_ASKED.load(std::sync::atomic::Ordering::SeqCst) && !link_format::stopping(),
            "stopped (Ctrl-C, or its terminal closed)"
        );
        Ok(())
    }
}

/// `err`, what ended a move's step, said as the stop that cut it off when
/// one came (`stopped`): the person reads only that it was interrupted,
/// since the step failed because of the stop, and the step's own words go
/// under it in the trace, which the failure's record keeps, never dropped
/// unread.
#[track_caller]
fn after_stop(name: &str, stopped: bool, err: anyhow::Error) -> Report {
    match stopped {
        true => {
            let mut said = Report::from(anyhow::anyhow!(
                "{name}'s move was interrupted (Ctrl-C, or its terminal closed)"
            ));
            said.trace.extend(link_format::Trace::of(&err));
            said
        }
        false => Report::from(err),
    }
}

impl Drop for Unstoppable {
    fn drop(&mut self) {
        for signal in STOPS {
            // SAFETY: back to what ends the process.
            unsafe { libc::signal(signal, libc::SIG_DFL) };
        }
    }
}

/// Whether agent `name` answers on `to` as agent `id`, running (or only
/// there, with `no_start`), a few times over a few seconds; the machine
/// it's on, if it does.
#[expect(
    clippy::disallowed_methods,
    reason = "backs off before asking where it arrived again"
)]
pub(crate) fn arrived(to: &Option<String>, name: &str, id: &str, no_start: bool) -> Option<Whole> {
    for attempt in 0..5 {
        if attempt > 0 {
            std::thread::sleep(std::time::Duration::from_secs(2));
        }
        let there = there(to, name, id);
        let whole = match no_start {
            true => there.has_all(),
            false => there.answers(),
        };
        if whole.is_some() {
            return whole;
        }
    }
    None
}

/// What Ctrl-C says during a move of `agent` from `from_place`: at once,
/// that the move stops, where the agent stays and what's undone; on a
/// second Ctrl-C, what quitting leaves undone. With `made`, the box made
/// for the move, which undoing it deletes.
fn stop_says(agent: &Name, from_place: &str, made: Option<&str>) -> (Report, Report) {
    let now = Report::warning(sentence!("Ctrl-C: stopping the move of {}.", agent));
    let again = Report::warning(sentence!("Quit before the move of {} was undone.", agent));
    match made {
        Some(box_name) => (
            now.why(prose!(
                "{} stays on {}, and {}, made for the move, is deleted. Ctrl-C again quits \
                 at once, leaving the box billing.",
                agent,
                Foreign::new(from_place),
                Name::new("box", box_name)
            )),
            again
                .why(prose!(
                    "The next {} or {} of it here finishes undoing the move.",
                    cmd!("lnk agent move"),
                    cmd!("lnk agent start")
                ))
                .next(
                    cmd!("lnk box delete {}", Name::new("box", box_name)),
                    "delete the box made for the move, which bills while it's there",
                ),
        ),
        None => (
            now.why(prose!(
                "{} stays on {}, and what reached where it was going is taken back. Ctrl-C \
                 again quits at once.",
                agent,
                Foreign::new(from_place)
            )),
            again.why(prose!(
                "The next {} or {} of it here finishes undoing the move.",
                cmd!("lnk agent move"),
                cmd!("lnk agent start")
            )),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::after_stop;

    /// A stop that cut a step off says only that the move was
    /// interrupted, and the step's own error stays in the trace the
    /// record keeps.
    #[test]
    fn a_stop_says_interrupted_and_keeps_the_step_s_cause() {
        let cut = anyhow::anyhow!("the copy to the box failed: connection reset");
        let said = after_stop("main", true, cut);
        assert_eq!(
            said.headline.to_string(),
            "main's move was interrupted (Ctrl-C, or its terminal closed)."
        );
        assert!(said.why.is_none(), "{:?}", said.why);
        let kept = format!("{:?}", said.trace);
        assert!(kept.contains("connection reset"), "{kept}");
        let plain = after_stop("main", false, anyhow::anyhow!("refused"));
        assert_eq!(plain.headline.to_string(), "refused.");
    }
}
