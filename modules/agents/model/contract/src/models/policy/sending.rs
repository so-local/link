//! What the owner's data rule lets leave this machine: the service that a
//! request reaches, and why it can't be sent there.

use super::{Data, Policy, agreed, barred, data, held};
use crate::models::constants::PROVIDER_HOSTS;

/// What every refusal of a request says, by which a client knows one that
/// Link's proxy made.
pub const SENT_NOTHING: &str = "so Link sent nothing";

/// Why a prompt can't be sent to `service` under `policy`, and the ways
/// forward, or none. Only `zero_retention` holds a request here: one to a
/// service that breaks it by [`barred`]'s facts never leaves, unless it's
/// a host of the owner's, whose terms the owner's word stands for.
pub fn refused(policy: &Policy, service: &str) -> Option<String> {
    refused_for(policy, service, None)
}

/// [`refused`], for a request that asks for the data rule `asked`: judged
/// by [`held`], the stricter of that and the owner's, never by the owner's
/// alone.
pub fn refused_for(policy: &Policy, service: &str, asked: Option<Data>) -> Option<String> {
    let rule = held(policy, asked);
    if rule != Data::ZeroRetention {
        return None;
    }
    // Whether the owner's own rule is as strict, else the request's alone
    // is, which no other choice of the owner's loosens.
    let owners = data(policy) == rule;
    let whose = match owners {
        true => "your data rule is",
        false => "this request asked for",
    };
    let mut strict = policy.clone();
    strict.filter.get_or_insert_default().data = Some(rule);
    let policy = &strict;
    let terms = crate::linked().handling.get(service);
    if terms.is_none() && agreed(policy, service) {
        return None;
    }
    let why = barred(crate::linked(), service, policy)?;
    let file = "~/.lnk/safe/models/policy.toml";
    let router = "use the model through OpenRouter, whose hosts are held to the rule";
    let confirm = format!(
        "confirm it with zero_retention_agreements = {} under [filter] in {file}",
        agreeing_too(policy, service)
    );
    Some(match terms {
        Some(terms) if !terms.trains => format!(
            "{}, {SENT_NOTHING}: {router} \
             (lnk agent model set openrouter/{service}/<model>), or, if your account has a \
             zero-retention agreement with {service}, {confirm}",
            why.trim_end_matches('.')
                .replace("your data rule is", whose)
        ),
        Some(_) => format!(
            "{} {SENT_NOTHING}: {router}",
            why.replace("refuses.", "refuses,")
        ),
        None => {
            let host = link_format::clean(service);
            let own = if check(service).is_ok() {
                format!(", or, if {host} neither keeps your prompts nor trains on them, {confirm}")
            } else if of_provider(service) == Some("openrouter") {
                String::new()
            } else {
                ", or, if it neither keeps your prompts nor trains on them, reach it in \
                 base_url by its full name or IP address, which you can then confirm"
                    .to_string()
            };
            let other = match owners {
                true => format!(", or choose another rule with data under [filter] in {file}"),
                false => String::new(),
            };
            format!(
                "Link has not read the terms of {host} on your prompts, and {whose} \
                 zero_retention, {SENT_NOTHING}: {router}{own}{other}"
            )
        }
    })
}

/// The owner's confirmations with `service` among them, as the file's
/// line lists them.
fn agreeing_too(policy: &Policy, service: &str) -> String {
    let confirmed = policy
        .filter
        .as_ref()
        .and_then(|filter| filter.zero_retention_agreements.as_deref())
        .unwrap_or_default();
    let named: Vec<String> = confirmed
        .iter()
        .map(String::as_str)
        .chain([service])
        .map(|name| format!("\"{name}\""))
        .collect();
    format!("[{}]", named.join(", "))
}

/// An error unless an agreement can name `name`: a provider whose terms
/// Link has read, or a host of the owner's exactly as [`service`] names
/// it. A name with no dot is no host here, since it can't be told from a
/// mistyped provider.
pub(super) fn check(name: &str) -> anyhow::Result<()> {
    let services = &crate::linked().handling;
    if services.contains_key(name) {
        return Ok(());
    }
    let shown = link_format::clean(name);
    let owner = match name {
        "openrouter" => Some(name),
        host => of_provider(host),
    };
    match owner {
        Some("openrouter") => anyhow::bail!(
            "zero_retention_agreements names {shown:?}, which needs no agreement: each request \
             to OpenRouter carries your data rule, so leave it out"
        ),
        Some(owner) => anyhow::bail!(
            "zero_retention_agreements names {shown:?}, a host of {owner}'s: write {owner:?}"
        ),
        None => {}
    }
    let labels: Vec<&str> = name.split('.').collect();
    let named = name.len() <= 253
        && labels.len() > 1
        && labels.iter().all(|label| {
            !label.is_empty()
                && !label.starts_with('-')
                && label
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"-_".contains(&b))
        })
        && !link_sandbox_route::http::ends_in_number(name);
    anyhow::ensure!(
        named || name.parse::<std::net::IpAddr>().is_ok(),
        "zero_retention_agreements names {shown:?}, which is neither a provider Link knows ({}) \
         nor a host name: write one of them, or the host alone, in lower case, as \
         \"gw.example\", with no https://, port, path or *",
        services.keys().cloned().collect::<Vec<_>>().join(", ")
    );
    Ok(())
}

/// The service that a request to `provider` at `base_url` reaches, for
/// [`refused`]: none for a model on this machine, or for an address on
/// Link's proxy, which judges the request where it leaves. An address
/// that isn't the provider's own is a service by its host, whatever API
/// it speaks, since the provider's terms don't hold there.
pub fn service(provider: &str, base_url: Option<&str>) -> Option<String> {
    if matches!(provider, "ollama" | "local") {
        return None;
    }
    let declared = crate::providers::declared(provider).map(|declared| declared.base_url.as_str());
    let Some(url) = base_url.filter(|url| !url.is_empty()).or(declared) else {
        return Some(provider.to_string());
    };
    let (scheme, rest) = url.split_once("://").unwrap_or(("", url));
    let (authority, path) = rest.split_once('/').unwrap_or((rest, ""));
    let host = authority.rsplit('@').next().unwrap_or(authority);
    let host = match host.strip_prefix('[') {
        Some(six) => six.split(']').next().unwrap_or(six),
        None => host.split([':', '?', '#']).next().unwrap_or(host),
    };
    let proxied = scheme == "http"
        && format!("/{path}").starts_with(crate::route::HOSTED)
        && !host.contains('.');
    if proxied || matches!(host, "localhost" | "127.0.0.1" | "::1") {
        return None;
    }
    Some(service_at(provider, host))
}

/// The service at `host`, asked as `provider` is: the provider whose own
/// it is, else the host. OpenRouter is itself only when asked as itself,
/// since only that request carries the rule, and a machine that has a
/// provider's name isn't the provider. A port of its own (`name:port`)
/// changes nothing.
pub fn service_at(provider: &str, host: &str) -> String {
    let host = portless(host).to_ascii_lowercase();
    let host = host.strip_suffix('.').unwrap_or(&host);
    match of_provider(host) {
        Some(named) if named != "openrouter" || provider == "openrouter" => named.to_string(),
        _ if PROVIDER_HOSTS.iter().any(|(named, _)| *named == host) => format!("the host {host}"),
        _ => host.to_string(),
    }
}

/// `host` with no port of its own (`name:port`). An IPv6 address stays whole.
pub fn portless(host: &str) -> &str {
    match host.split_once(':') {
        Some((name, port)) if !port.contains(':') => name,
        _ => host,
    }
}

/// The provider `host` is one of, its own or one under it.
fn of_provider(host: &str) -> Option<&'static str> {
    PROVIDER_HOSTS
        .iter()
        .find(|(_, own)| {
            host.strip_suffix(own)
                .is_some_and(|before| before.is_empty() || before.ends_with('.'))
        })
        .map(|(named, _)| *named)
}

#[cfg(test)]
mod tests {
    use super::super::tests::{agreeing, ruled};
    use super::*;

    #[test]
    fn a_port_of_its_own_changes_no_service() {
        assert_eq!(service_at("openai", "api.openai.com:8443"), "openai");
        assert_eq!(service_at("openai", "gw.example:8443"), "gw.example");
    }

    #[test]
    fn a_request_is_refused_only_under_zero_retention_with_no_agreement() {
        for service in ["anthropic", "openai"] {
            for data in [Data::NoTraining, Data::TrainingAllowed] {
                assert_eq!(refused(&ruled(data), service), None);
            }
            let said = refused(&ruled(Data::ZeroRetention), service).unwrap();
            for part in [
                format!("{service}'s terms let it keep your prompts"),
                format!("openrouter/{service}/<model>"),
                format!("zero_retention_agreements = [\"{service}\"]"),
                SENT_NOTHING.into(),
            ] {
                assert!(said.contains(&part), "{part}: {said}");
            }
        }
        // An agreement holds for the service it names alone.
        let policy = agreeing("\"anthropic\"");
        assert_eq!(refused(&policy, "anthropic"), None);
        assert!(refused(&policy, "openai").is_some());
        assert_eq!(barred(&crate::link(), "anthropic", &policy), None);
        // OpenRouter is held to the rule on each request instead.
        assert_eq!(refused(&policy, "openrouter"), None);
        // Unread terms can't be known to keep the rule.
        let said = refused(&policy, "gw.example").unwrap();
        assert!(
            said.contains("has not read the terms of gw.example"),
            "{said}"
        );
        assert_eq!(refused(&ruled(Data::NoTraining), "gw.example"), None);
    }

    /// A request that asks for a stricter rule than the owner's is judged
    /// by its own, and one that asks for a looser rule by the owner's.
    #[test]
    fn a_request_is_judged_by_the_stricter_of_its_rule_and_the_owners() {
        use Data::{NoTraining, TrainingAllowed, ZeroRetention};
        for service in ["anthropic", "openai", "gw.example"] {
            for owner in [NoTraining, TrainingAllowed] {
                let policy = ruled(owner);
                assert_eq!(refused_for(&policy, service, None), None);
                assert_eq!(refused_for(&policy, service, Some(NoTraining)), None);
                let said = refused_for(&policy, service, Some(ZeroRetention)).unwrap();
                assert!(
                    said.contains("this request asked for zero_retention"),
                    "{said}"
                );
                assert!(!said.contains("your data rule"), "{said}");
                assert!(!said.contains("another rule"), "{said}");
            }
            for asked in [None, Some(TrainingAllowed), Some(NoTraining)] {
                let said = refused_for(&ruled(ZeroRetention), service, asked).unwrap();
                assert!(said.contains("your data rule is zero_retention"), "{said}");
            }
            // An agreement answers the request's rule as it does the owner's.
            let mut agreed = agreeing(&format!("\"{service}\""));
            agreed.filter.as_mut().unwrap().data = Some(NoTraining);
            assert_eq!(refused_for(&agreed, service, Some(ZeroRetention)), None);
        }
        let strict = refused_for(&ruled(NoTraining), "openrouter", Some(ZeroRetention));
        assert_eq!(strict, None);
    }

    /// A host the owner confirmed is sent to, itself alone, and each
    /// refusal of one names a way to confirm it that works.
    #[test]
    fn a_confirmed_host_is_sent_to_and_confirms_only_itself() {
        let strict = ruled(Data::ZeroRetention);
        for host in ["gw.example", "192.0.2.7", "2001:db8::7"] {
            let said = refused(&strict, host).unwrap();
            for part in [
                "OpenRouter".to_string(),
                format!("if {host} neither keeps your prompts nor trains on them"),
                format!("zero_retention_agreements = [\"{host}\"]"),
                "another rule".to_string(),
            ] {
                assert!(said.contains(&part), "{part}: {said}");
            }
            assert_eq!(refused(&agreeing(&format!("\"{host}\"")), host), None);
        }
        let policy = agreeing("\"gw.example\"");
        for other in ["eu.gw.example", "example", "other.example", "anthropic"] {
            assert!(refused(&policy, other).is_some(), "{other}");
        }
        // The line to write keeps what is confirmed already.
        let said = refused(&policy, "anthropic").unwrap();
        assert!(said.contains("[\"gw.example\", \"anthropic\"]"), "{said}");
        // A name with no dot can't be told from a mistyped provider, so
        // its full name or address is what's confirmed.
        let said = refused(&strict, "gpubox").unwrap();
        assert!(said.contains("full name or IP address"), "{said}");
        // OpenRouter asked as another provider doesn't carry the rule.
        let said = refused(&strict, "openrouter.ai").unwrap();
        assert!(!said.contains("zero_retention_agreements"), "{said}");
    }

    #[test]
    fn a_request_is_judged_by_where_it_goes() {
        for (provider, url, service) in [
            ("anthropic", None, Some("anthropic")),
            ("openai", Some(""), Some("openai")),
            ("openai", Some("https://api.openai.com/v1"), Some("openai")),
            (
                "openai",
                Some("https://EU.api.openai.com:443/v1"),
                Some("openai"),
            ),
            (
                "openai",
                Some("https://notapi.openai.com/v1"),
                Some("notapi.openai.com"),
            ),
            ("openai", Some("https://gw.example/v1"), Some("gw.example")),
            (
                "openai",
                Some("https://openrouter.ai/api/v1"),
                Some("openrouter.ai"),
            ),
            (
                "openrouter",
                Some("https://openrouter.ai/api/v1"),
                Some("openrouter"),
            ),
            (
                "openrouter",
                Some("https://gw.example/v1"),
                Some("gw.example"),
            ),
            (
                "openai",
                Some("http://gw.example/_link/model/v1"),
                Some("gw.example"),
            ),
            (
                "openai",
                Some("https://GW.example.:443/v1"),
                Some("gw.example"),
            ),
            (
                "openai",
                Some("http://[2001:db8::7]:80/v1"),
                Some("2001:db8::7"),
            ),
            // A machine named as a provider is isn't that provider.
            (
                "openai",
                Some("http://openrouter:8000/v1"),
                Some("the host openrouter"),
            ),
            // Here, or Link's proxy, which judges it where it leaves.
            ("local", Some("http://192.0.2.7:8000"), None),
            ("ollama", None, None),
            ("openai", Some("http://127.0.0.1:8000/v1"), None),
            ("openai", Some("http://[::1]:8000/v1"), None),
            (
                "anthropic",
                Some("http://127.0.0.1:40781/_link/model"),
                None,
            ),
            ("openai", Some("http://model/_link/model/v1"), None),
        ] {
            assert_eq!(
                super::service(provider, url).as_deref(),
                service,
                "{provider} {url:?}"
            );
        }
    }
}
