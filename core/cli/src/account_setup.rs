//! Successful account sign-in activates only locally declared components.

use link_core::owner::AccountAnswer;
use link_format::{Done, Out, Report};

pub(super) async fn run(out: &mut Out) -> Result<Done, Report> {
    let wanted: Vec<_> = link_core::owner::ACCOUNT
        .ask(&())
        .into_iter()
        .filter_map(|answer| answer.reply.ok())
        .flat_map(|login| selected(&crate::registry::REGISTRY, &login))
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect();
    if !wanted.is_empty() && !crate::installing::missing(&wanted)?.is_empty() {
        return crate::installing::add(out, &wanted).await;
    }
    Ok(Done::shown())
}

fn selected<'a>(
    registry: &'a std::collections::BTreeMap<String, link_component::Resolved>,
    login: &AccountAnswer,
) -> Vec<&'a str> {
    let Some(service) = login.service() else {
        return vec![];
    };
    registry
        .values()
        .filter(|component| component.after_sign_in(service))
        .map(|component| component.component.id.as_str())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use link_core::owner::{AccountAnswerLoggedIn, AccountAnswerLoggedOut};

    #[test]
    fn signed_out_and_unrelated_logins_activate_nothing() {
        let mut registry = link_cli::registry().clone();
        let component = registry.values_mut().next().unwrap();
        component.account_services = vec!["https://accounts.example".into()];
        let id = component.component.id.clone();
        let out = AccountAnswer::LoggedOut(AccountAnswerLoggedOut {
            account: "acme".into(),
            login: "lnk example login".into(),
        });
        assert!(selected(&registry, &out).is_empty());
        let login = |service: &str| {
            AccountAnswer::LoggedIn(AccountAnswerLoggedIn {
                owner: "acct-owner".into(),
                service: service.into(),
            })
        };
        assert_eq!(
            selected(&registry, &login("https://accounts.example")),
            [id]
        );
        for origin in [
            "https://another.example",
            "https://accounts.example.evil",
            "https://accounts.example/path",
            "http://accounts.example",
        ] {
            assert!(selected(&registry, &login(origin)).is_empty(), "{origin}");
        }
    }
}
