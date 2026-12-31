//! Owner messages reuse personal-agent chat after resolving the team target.
//! One message follows the team as it moves ([`crate::following`]).
use super::*;
use crate::following::Found;

pub(super) async fn run(out: &mut Out, args: cli::ChatSendArgs) -> Result<Done, Report> {
    let mut chat = cli::Chat::team(&args);
    let team = team_of(&args);
    if chat.live {
        return once(out, &args, &chat).await.and_then(|found| match found {
            Found::Done(done) => Ok(done),
            Found::Moving(why) => Err(Report::error(sentence!("{}.", why))),
            Found::Later(later) => Err(Report::error(sentence!("{}.", later.why))),
        });
    }
    if chat.chat.is_none() {
        // The team's thread, from its ID.
        let named = cli::hosted_name(team, args.cloud.as_deref());
        let id = match remote::is_remote(&named) {
            true => remote::find(&named)?.1.id,
            false => team_now(&named)?.id,
        };
        chat = chat.with_resolved_chat(format!("{}:{id}", link_connection_contract::CHAT))?;
    }
    let args = &args;
    crate::following::team(out, team, &chat, async |out, chat| {
        once(out, args, chat).await
    })
    .await
}

/// One try of `chat`, the message of `args`: to the member where the team
/// is now, or why it's not taken yet.
async fn once(out: &mut Out, args: &cli::ChatSendArgs, chat: &cli::Chat) -> Result<Found, Report> {
    let named = cli::hosted_name(team_of(args), args.cloud.as_deref());
    if remote::is_remote(&named) {
        // The cloud resolves the member from the team's file at the
        // message: its lead, or the member named.
        let (account, hosted) = remote::find(&named)?;
        let to = args.member.clone().unwrap_or_else(|| hosted.name.clone());
        let talked = link_agent::chat::Chat::hosted_team(
            account,
            hosted.id,
            args.member.clone(),
            chat.named_or_new()?,
        );
        return Ok(Found::of(
            crate::conversations::talk_or_later(out, talked, &to, chat).await?,
        ));
    }
    let team = team_now(&named)?;
    let (_, entry) = team.target(args.member.as_deref())?;
    entry
        .owner
        .is_none()
        .then_some(())
        .within("an outside member is reached through its hosting transport")?;
    let mut names = settings::names()?
        .into_iter()
        .filter(|name| settings::key_of(name) == entry.id);
    let name = names
        .next()
        .within("the selected member is not on this machine")?;
    names
        .next()
        .is_none()
        .then_some(())
        .within("more than one local agent has the selected member's ID")?;
    crate::following::found(out, &name, chat).await
}

/// The team `lnk agent chat send --team` messages: [`super::owns`] takes
/// only a send that names one.
fn team_of(args: &cli::ChatSendArgs) -> &str {
    args.team.as_deref().expect("a team's send names its team")
}
