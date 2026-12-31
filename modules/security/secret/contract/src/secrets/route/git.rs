//! Git's own way to a secret's service: its settings for one run, in the
//! run's variables alone, so a checkout keeps the service's own address and
//! nothing of the run.

use std::collections::BTreeMap;

use super::SecretRule;

/// A secret git may send: its rule, its service's root on the proxy
/// ([`super::url`]), and what a program is given in its place.
pub struct ForGit<'a> {
    pub rule: &'a SecretRule,
    pub url: String,
    pub placeholder: &'a link_secretive::Secret,
}

impl ForGit<'_> {
    /// Whether it goes as HTTP Basic, which hosts of repositories take. An
    /// agent's git sends no other: with one its host refuses, even a public
    /// repository's clone would fail.
    pub fn basic(&self) -> bool {
        let header = self.rule.header.as_ref();
        header.is_some_and(|header| header.basic.is_some())
    }
}

/// The variables that have git reach each of `secrets`' services by its own
/// address (`https://github.com/…`) through the proxy, the placeholder in its
/// header: none for one that goes in a path. Where two are for one host, the
/// one for HTTP Basic is git's, as hosts of repositories take a token.
pub fn git_variables(secrets: &[ForGit<'_>]) -> BTreeMap<String, String> {
    let mut hosts: BTreeMap<&str, &ForGit<'_>> = BTreeMap::new();
    for secret in secrets.iter().filter(|secret| secret.rule.header.is_some()) {
        let one = hosts.entry(&secret.rule.host).or_insert(secret);
        if secret.basic() && !one.basic() {
            *one = secret;
        }
    }
    let mut settings = Vec::new();
    for (host, secret) in hosts {
        let Some(header) = &secret.rule.header else {
            continue;
        };
        let (url, filled) = (&secret.url, header.filled(secret.placeholder.expose()));
        settings.push((format!("url.{url}/.insteadOf"), format!("https://{host}/")));
        // Git sends every header set for a place: an empty one drops those
        // before it, such as one a checkout kept from an earlier run.
        let key = format!("http.{url}/.extraHeader");
        settings.push((key.clone(), String::new()));
        settings.push((key, format!("{}: {filled}", header.name)));
    }
    let mut variables = BTreeMap::new();
    if settings.is_empty() {
        return variables;
    }
    variables.insert("GIT_CONFIG_COUNT".into(), settings.len().to_string());
    for (i, (key, value)) in settings.into_iter().enumerate() {
        variables.insert(format!("GIT_CONFIG_KEY_{i}"), key);
        variables.insert(format!("GIT_CONFIG_VALUE_{i}"), value);
    }
    variables
}

#[cfg(test)]
mod tests {
    use super::super::SecretHeader;
    use super::*;

    #[test]
    fn git_reaches_each_host_once_and_by_basic_where_there_is_one() {
        let rule = |host: &str, basic: Option<&str>| SecretRule {
            host: host.into(),
            header: Some(SecretHeader {
                name: "Authorization".into(),
                value: "Bearer {secret}".into(),
                basic: basic.map(String::from),
            }),
            ..Default::default()
        };
        let bearer = rule("git.example.com:8443", None);
        let basic = rule("git.example.com:8443", Some("x-access-token"));
        let in_path = SecretRule {
            header: None,
            ..rule("api.example.com", None)
        };
        let placeholder = "link-wire-1".to_string().into();
        let one = |rule, name| ForGit {
            rule,
            url: super::super::url(1, name),
            placeholder: &placeholder,
        };
        assert!(git_variables(&[one(&in_path, "path")]).is_empty());
        let given = git_variables(&[
            one(&bearer, "bearer"),
            one(&basic, "basic"),
            one(&in_path, "path"),
        ]);
        assert_eq!(given["GIT_CONFIG_COUNT"], "3");
        assert_eq!(given["GIT_CONFIG_VALUE_0"], "https://git.example.com:8443/");
        for key in ["GIT_CONFIG_KEY_0", "GIT_CONFIG_KEY_1", "GIT_CONFIG_KEY_2"] {
            assert!(given[key].contains("/_link/secret/basic/."), "{given:?}");
        }
        assert_eq!(given["GIT_CONFIG_VALUE_1"], "");
        assert!(!given["GIT_CONFIG_VALUE_2"].contains("link-wire-1"));
    }
}
