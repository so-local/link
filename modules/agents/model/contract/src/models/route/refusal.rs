//! The route that says why an agent's hosted model stopped answering, to
//! whatever runs its harness: no backend or key goes with it.

use link_sandbox_route::{Bridge, Route};

/// Its name, by which its bridge knows it.
pub const NAME: &str = "model-refusal";

/// Where it is on the agent's proxy.
const PREFIX: &str = "/_link/model-refusal";

/// The variable its address is in, in the harness's environment.
const URL: &str = "LNK_MODEL_REFUSAL_URL";

/// Its one thing to read, how long ago the time asked about began, in
/// milliseconds.
const LAST: &str = "last?within=";

/// The route, served by `bridge`.
pub fn route(bridge: Bridge) -> Route {
    Route {
        name: NAME.into(),
        prefix: PREFIX.into(),
        bridge,
        given: "{}".to_string().into(),
        needs_url_secret: true,
        env: [(URL.into(), link_sandbox_route::url_of(PREFIX, true))].into(),
        ..Route::default()
    }
}

/// Its address in this program's environment, if any.
pub fn address() -> Option<String> {
    std::env::var(URL).ok()
}

/// What's asked, below the route's address, of the last `within`.
pub fn asking(within: std::time::Duration) -> String {
    format!("{LAST}{}", within.as_millis())
}

/// The time asked about, from a request's `target`.
pub fn asked(target: &str) -> Option<std::time::Duration> {
    let within = target.strip_prefix(PREFIX)?.strip_prefix('/')?;
    let within = within.strip_prefix(LAST)?.parse().ok()?;
    Some(std::time::Duration::from_millis(within))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    /// What's asked is what's read, and nothing else is.
    #[test]
    fn only_a_time_can_be_asked_about() {
        let within = Duration::from_millis(1234);
        assert_eq!(asked(&format!("{PREFIX}/{}", asking(within))), Some(within));
        for other in [
            "/_link/model-refusal",
            "/_link/model-refusal/last",
            "/_link/model-refusal/last?within=-1",
            "/_link/model-refusal/last?within=1&agent=other",
            "/_link/model/last?within=1",
        ] {
            assert_eq!(asked(other), None, "{other}");
        }
    }
}
