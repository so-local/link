//! An agent that waits for its owner: its harness asks something nobody
//! has answered, so no start that nobody is there to answer, a boot's or
//! its bridge's, starts it.

use link_agent::adapter::Adapter;
use link_agent::settings::Settings;
use link_format::{Foreign, Name, Report, cmd, prose, sentence};

/// What agent `settings`' harness asks and nobody has answered, as a start
/// would ask it, said after its name: what it needs beyond what it was
/// given, and to download its programs into a home with nothing in it. None
/// too where the harness can't say, which its start does.
pub(crate) fn asks(settings: &Settings) -> Option<String> {
    let name = settings.harness();
    let asked = Adapter::find(name)
        .map_err(Report::from)
        .and_then(|adapter| {
            let (needs, ..) = crate::permissions::pending_needs(settings, name, &adapter)?;
            Ok((needs, adapter.asks_to_download(settings)?))
        });
    let (needs, download) = match asked {
        Ok(asked) => asked,
        Err(err) => {
            link_format::daemon::debug!("{name} didn't say what it asks: {}", err.headline);
            return None;
        }
    };
    let needs: Vec<&str> = needs.iter().map(|ask| ask.key.as_str()).collect();
    let needs = (!needs.is_empty()).then(|| format!("for {}", crate::and_list(&needs)));
    let download = download.map(|what| format!("to download {what}"));
    let asks: Vec<String> = needs.into_iter().chain(download).collect();
    (!asks.is_empty()).then(|| asks.join(" and "))
}

/// Agent `name`'s settings, to ask what it waits for; it's said when they
/// can't be read.
pub(crate) fn named(name: &str) -> Option<Settings> {
    match Settings::load_without_keys(name) {
        Ok(settings) => Some(settings),
        Err(err) => {
            link_format::aside_failed(&format!("read what agent {name} waits for"), &err);
            None
        }
    }
}

/// That agent `settings` waits for an answer, and what answers it.
pub(crate) fn said(settings: &Settings) -> Option<Report> {
    let asks = asks(settings)?;
    let agent = Name::new("agent", &settings.name);
    Some(
        Report::warning(sentence!("{} waits for your answer.", &agent))
            .why(prose!(
                "{} asks {}. Until you answer, it doesn't start by itself, at a boot neither.",
                Name::new("harness", settings.harness()),
                Foreign::new(&asks)
            ))
            .next(cmd!("lnk agent start --agent {}", &agent), "answer it"),
    )
}
