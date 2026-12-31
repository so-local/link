//! What a start says of a login the harness keeps of its own, under the
//! data rule `zero_retention`: what's sent with one goes straight to its
//! provider, past the proxy that holds every other request to the rule.

use std::path::Path;

use link_agent::adapter::Adapter;
use link_agent::settings::Settings;
use link_format::log::{Ids, Level, Line};
use link_format::{Name, Report, Sentence, Value, WithinExt, cmd, prose, sentence};
use link_model_contract::policy;

/// The warning for harness `harness`, whose home is `home`: the providers
/// it could reach past the owner's rule, or that Link couldn't tell.
/// None, and nothing asked of the adapter, unless the rule is
/// `zero_retention`; none for a provider whose agreement the owner
/// confirmed. The agent starts all the same.
pub(super) fn warning(adapter: &Adapter, harness: &Name, home: &Path) -> Option<Report> {
    let found = (|| {
        let owner = policy::load()?;
        if policy::data(&owner) != policy::Data::ZeroRetention {
            return Ok(None);
        }
        let logins = adapter.logins(home)?.within("its adapter doesn't say")?;
        // OpenRouter passes the rule only because Link puts it in each
        // request, which one of the harness's own doesn't carry.
        let past: Vec<String> = logins
            .providers
            .iter()
            .map(|provider| provider.as_str())
            .filter(|p| *p == "openrouter" || policy::refused(&owner, p).is_some())
            .map(str::to_string)
            .collect();
        anyhow::Ok(Some(past))
    })();
    match found {
        Ok(None) => None,
        Ok(Some(past)) if past.is_empty() => None,
        Ok(Some(past)) => Some(
            Report::warning(sentence!(
                "{} keeps a login of its own for {}.",
                harness,
                Value::List(past.into_iter().map(Value::from).collect())
            ))
            .why(prose!(
                "A prompt it sends with that login goes straight to the provider, so Link can't \
                 hold it to zero_retention. Sign out of it in the harness, then give Link the \
                 provider's key, which its proxy judges each request by, or use OpenRouter."
            ))
            .next(
                cmd!("lnk agent model set openrouter/<maker>/<model>"),
                "use a model through OpenRouter",
            ),
        ),
        Err(err) => Some(
            Report::warning(sentence!(
                "Link couldn't tell whether {} keeps a login of its own.",
                harness
            ))
            .why(Sentence::adopt(&format!(
                "A prompt sent with one goes straight to its provider, past zero_retention: {err:#}"
            )))
            .next(
                cmd!("lnk upgrade"),
                "update its adapter, if it's an older one",
            ),
        ),
    }
}

/// `warning` in the agent's log too, for a start in the background, whose
/// terminal may be gone when someone looks.
pub(super) fn logged(settings: &Settings, harness: &str, warning: &Report) -> anyhow::Result<()> {
    let mut text = warning.headline.to_string();
    if let Some(why) = &warning.why {
        text = format!("{text} {why}");
    }
    let ids = settings.agent_id().map(Ids::agent).unwrap_or_default();
    let path = settings.log_path(harness);
    if let Some(folder) = path.parent() {
        link_files::create_private_dir(folder).within(format!("creating {}", folder.display()))?;
    }
    link_files::saved::append(&path, &Line::now(Level::Warning, &text, ids))
}
