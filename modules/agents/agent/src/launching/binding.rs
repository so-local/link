//! An agent's key for this start, bound where its proxy's routes are
//! proved.

use link_agent::losses::{self, Turn};
use link_format::{Exit, Name, Report, WithinExt, cmd, sentence};
use link_sandbox_binding::Binding;

use crate::settings::{self, Settings};

/// Binds `settings`' agent with a key of this start's own, which its
/// proxy's routes prove its calls with when it has no bridge. A bind that
/// fails fails the start: an agent's routes are never called as a
/// person's run, whose tools and pages are fixed when its proxy starts,
/// so a grant taken back would keep holding.
pub(super) fn bind_routes(
    keys: &link_sandbox_binding::Keyring,
    settings: &Settings,
) -> Result<Binding, Report> {
    let key = link_secretive::Secret::new(link_files::random_token().within("making its key")?);
    let bound = keys.bind(&settings.identity(), &key).inspect_err(|_| {
        keys.unbind(&settings.key(), &link_secret_contract::keeper::RouteRevoker);
    });
    Ok(bound.within("binding its key for this start")?)
}

/// This start's turn ([`losses::turn`]), none too where the key it `bound`
/// was taken back since, and its routes with it: a stop, or a loss of an
/// agent that looked stopped. It sets up again, with a new one, unless its
/// owner stopped or deleted the agent meanwhile ([`wanted`]).
pub(super) fn turn(settings: &Settings, bound: &Binding) -> Result<Option<Turn>, Report> {
    let Some(turn) = losses::turn(settings)? else {
        return Ok(None);
    };
    wanted(settings)?;
    let now = link_sandbox_binding::Keyring::here().read_bound(&settings.key())?;
    Ok(now.is_some_and(|now| now.key == bound.key).then_some(turn))
}

/// Whether the agent this start is of is still to start: an error once
/// it was deleted, or stopped since the start began.
pub(super) fn wanted(settings: &Settings) -> Result<(), Report> {
    let shown = Name::new("agent", &settings.name);
    // One never saved has no ID to lose.
    let gone = settings.agent_id().is_some()
        && !(settings.path().exists()
            && settings::records::id_here(&settings.name)?.as_deref() == settings.agent_id());
    if gone {
        return Err(
            Report::error(sentence!("{} was deleted while it started.", &shown))
                .exit(Exit::Usage)
                .next(cmd!("lnk agent show"), "see what's here"),
        );
    }
    if settings.stopped_since() {
        return Err(
            Report::error(sentence!("{} was stopped while it started.", &shown))
                .exit(Exit::Usage)
                .next(cmd!("lnk agent start --agent {}", &shown), "start it again"),
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An agent that can't be bound isn't started: its routes would
    /// otherwise be called as a person's run, by what its proxy was
    /// started with rather than what it's granted at each call.
    #[test]
    fn an_agent_that_cant_be_bound_isnt_started() {
        let _config = crate::tests::own_config();
        let dir = link_test_kit::TempDir::new("unbound");
        let keys = link_sandbox_binding::Keyring::at(&dir.path().join("keys"));
        let mut settings = Settings::default();
        settings.name = "unbound".into();
        settings.owner = Some("not an owner!".into());
        let refused = bind_routes(&keys, &settings).expect_err("it was bound");
        assert!(
            refused.headline.to_string().contains("binding its key"),
            "{}",
            refused.headline
        );
        assert!(keys.bound(&settings.key()).is_none());
        settings.owner = Some("someone@here".into());
        bind_routes(&keys, &settings).unwrap();
        assert!(keys.bound(&settings.key()).is_some());
    }
}
