//! The proxy's password, given as Chromium is challenged for it. Beside
//! Chromium's own sandbox (macOS) the proxy listens on this machine's
//! loopback, where any program reaches it, so it carries only requests
//! naming the run's password, and answers any other `407`. Chromium
//! takes no password in `--proxy-server`, so the tool gives it over
//! DevTools: the browser's every request is paused (`Fetch.enable` with
//! `handleAuthRequests`, which takes no narrower pattern) and let go at
//! once, and a proxy's challenge is answered with the password, once per
//! request. A site's own challenge is cancelled, as Chromium cancels one
//! no one answers.

use std::collections::VecDeque;
use std::sync::Mutex;

use anyhow::Result;
use link_secretive::Secret;
use serde_json::json;

use crate::cdp::{Answering, Cdp};

/// Who the proxy is told is asking, and the run's password, as the
/// address pointing a program at its proxy names them
/// (`http://lnk:<password>@127.0.0.1:<port>`).
pub(crate) struct Password {
    user: String,
    password: Secret,
}

impl Password {
    /// The user and password `proxy`, the address pointing a program at
    /// its proxy, names: none when it names none, as inside Link's
    /// sandbox on Linux, where no other program reaches the proxy.
    pub fn of(proxy: &str) -> Option<Password> {
        let url = url::Url::parse(proxy).ok()?;
        let password = url.password().filter(|p| !p.is_empty())?;
        Some(Password {
            user: url.username().to_string(),
            password: Secret::from(password.to_string()),
        })
    }
}

/// Pauses the browser's every request for its proxy's challenge
/// ([`answering`] lets each go).
pub(crate) fn enable(cdp: &Cdp) -> Result<()> {
    cdp.call(
        "Fetch.enable",
        json!({"handleAuthRequests": true}),
        None,
        crate::settings::get().call(),
    )?;
    Ok(())
}

/// The answer each paused request gets as it comes: let go, or, for its
/// proxy's first challenge, `password`; a site's challenge, and a
/// proxy's second of the same request, are cancelled.
pub(crate) fn answering(password: Password) -> Answering {
    let answered = Mutex::new(VecDeque::new());
    Box::new(move |event| {
        let params = &event["params"];
        let request = params["requestId"].clone();
        match event["method"].as_str() {
            Some("Fetch.requestPaused") => {
                Some(("Fetch.continueRequest", json!({"requestId": request})))
            }
            Some("Fetch.authRequired") => {
                let first = params["authChallenge"]["source"] == "Proxy"
                    && once(&answered, request.as_str().unwrap_or_default());
                let response = match first {
                    true => json!({
                        "response": "ProvideCredentials",
                        "username": password.user,
                        "password": password.password.expose(),
                    }),
                    false => json!({"response": "CancelAuth"}),
                };
                Some((
                    "Fetch.continueWithAuth",
                    json!({"requestId": request, "authChallengeResponse": response}),
                ))
            }
            _ => None,
        }
    })
}

/// Whether `request` is answered for the first time, now remembered, the
/// oldest forgotten past `challenges_kept`.
fn once(answered: &Mutex<VecDeque<String>>, request: &str) -> bool {
    let mut answered = answered.lock().unwrap_or_else(|e| e.into_inner());
    if answered.iter().any(|seen| seen == request) {
        return false;
    }
    answered.push_back(request.to_string());
    while answered.len() > crate::settings::get().challenges_kept {
        answered.pop_front();
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    fn challenged(source: &str, request: &str) -> Value {
        json!({"method": "Fetch.authRequired", "params": {
            "requestId": request,
            "authChallenge": {"source": source, "origin": "http://127.0.0.1:1", "scheme": "basic"},
        }})
    }

    /// The address pointing a program at its proxy names its password
    /// beside Chromium's own sandbox, and none inside Link's.
    #[test]
    fn the_password_is_the_proxys_address_own() {
        let password = Password::of("http://lnk:0123abcd@127.0.0.1:50123").unwrap();
        assert_eq!(password.user, "lnk");
        assert_eq!(password.password.expose(), "0123abcd");
        assert!(Password::of("http://127.0.0.1:50123").is_none());
        assert!(Password::of("not an address").is_none());
    }

    /// Every paused request is let go, the proxy's first challenge of a
    /// request gets the password and its second is cancelled, and a
    /// site's own is cancelled.
    #[test]
    fn only_the_proxys_first_challenge_gets_the_password() {
        let answer = answering(Password::of("http://lnk:0123abcd@127.0.0.1:1").unwrap());
        let paused = json!({"method": "Fetch.requestPaused", "params": {"requestId": "r1"}});
        assert_eq!(
            answer(&paused),
            Some(("Fetch.continueRequest", json!({"requestId": "r1"})))
        );
        let (call, given) = answer(&challenged("Proxy", "r1")).unwrap();
        assert_eq!(call, "Fetch.continueWithAuth");
        assert_eq!(
            given["authChallengeResponse"],
            json!({"response": "ProvideCredentials", "username": "lnk", "password": "0123abcd"})
        );
        let cancel = json!({"response": "CancelAuth"});
        let again = answer(&challenged("Proxy", "r1")).unwrap().1;
        assert_eq!(again["authChallengeResponse"], cancel);
        let site = answer(&challenged("Server", "r2")).unwrap().1;
        assert_eq!(site["authChallengeResponse"], cancel);
        assert!(answer(&json!({"method": "Page.loadEventFired"})).is_none());
    }

    /// Past `challenges_kept` requests the oldest is forgotten, so what's
    /// remembered never grows.
    #[test]
    fn the_requests_remembered_are_bounded() {
        let answered = Mutex::new(VecDeque::new());
        let most = crate::settings::get().challenges_kept;
        for n in 0..=most {
            assert!(once(&answered, &n.to_string()));
        }
        assert_eq!(answered.lock().unwrap().len(), most);
        assert!(once(&answered, "0"), "the oldest is forgotten");
        assert!(!once(&answered, &most.to_string()));
    }
}
