//! How the owner's machine reaches the internet ([`OwnerNetwork`]): the
//! proxy and certificate authority variables (`owner_network.toml`) of the
//! process that decides it, the owner's terminal. That one decision is
//! handed on as those variables, to an agent's background service and to
//! each tool it starts, so every way out reads the same one: the web
//! tool's requests, a sandbox's proxy ([`OwnerNetwork::upstream`]) and the
//! browser beside it.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use serde::Deserialize;

use crate::net::{Upstream, owner_upstream, proxy_bypassed};

/// `owner_network.toml`, as read: the variables' names, by what each says.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Names {
    carried: String,
    https: Vec<String>,
    http: Vec<String>,
    all: Vec<String>,
    bypass: Vec<String>,
    npm: Vec<String>,
    kept: Vec<String>,
    sandbox_reads: String,
    authorities: Vec<String>,
}

impl Names {
    fn every(&self) -> impl Iterator<Item = &String> {
        [
            &self.https,
            &self.http,
            &self.all,
            &self.bypass,
            &self.npm,
            &self.authorities,
        ]
        .into_iter()
        .flatten()
    }
}

/// `owner_network.toml`, read once.
fn names() -> &'static Names {
    static READ: OnceLock<Names> = OnceLock::new();
    READ.get_or_init(|| {
        toml::from_str(include_str!("owner_network.toml")).expect("owner_network.toml reads")
    })
}

/// How the owner's machine reaches the internet: each of
/// `owner_network.toml`'s variables that is set, by its name. Empty on a
/// machine that reaches it directly.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OwnerNetwork {
    variables: BTreeMap<String, String>,
}

impl OwnerNetwork {
    /// Whether `variable` is one that says how a machine reaches the
    /// internet, handed on or not.
    pub fn names(variable: &str) -> bool {
        let names = names();
        names
            .every()
            .chain(&names.kept)
            .chain([&names.carried])
            .any(|name| name == variable)
    }

    /// The owner's network as this process was started with it: the
    /// decision it was handed ([`OwnerNetwork::carried`]), else its own
    /// variables, where the owner's terminal decides it.
    pub fn here() -> Self {
        if let Some(carried) = std::env::var(&names().carried)
            .ok()
            .and_then(|text| serde_json::from_str::<BTreeMap<String, String>>(&text).ok())
        {
            return Self::of(carried);
        }
        Self::of(
            names()
                .every()
                .filter_map(|name| Some((name.clone(), std::env::var(name).ok()?))),
        )
    }

    /// The one variable that carries this decision to a program of
    /// Link's whose own proxy variables name something else, by its name
    /// and value: a proxy in front of a sandbox. None it would carry, it's
    /// empty.
    pub fn carried(&self) -> (String, String) {
        let text = serde_json::to_string(&self.variables).unwrap_or_default();
        (names().carried.clone(), text)
    }

    /// The name of the variable that carries the decision, which a program
    /// in a sandbox is never handed.
    pub fn carried_name() -> &'static str {
        &names().carried
    }

    /// The owner's network `variables` say, each not among
    /// `owner_network.toml`'s, or empty, left out.
    pub fn of(variables: impl IntoIterator<Item = (String, String)>) -> Self {
        let known: Vec<&String> = names().every().collect();
        Self {
            variables: variables
                .into_iter()
                .filter(|(name, value)| !value.trim().is_empty() && known.contains(&name))
                .collect(),
        }
    }

    /// Without a proxy whose address carries a login: what's written
    /// where others may read it, such as a background service's
    /// definition, never holds one. A program behind such a proxy alone
    /// then reaches nothing, and says which proxy it couldn't use.
    pub fn without_logins(mut self) -> Self {
        self.variables.retain(|_, value| !value.contains('@'));
        self
    }

    /// The variables, by name, to hand a program its owner's network.
    pub fn variables(&self) -> &BTreeMap<String, String> {
        &self.variables
    }

    /// The first set of `names`.
    fn first(&self, names: &[String]) -> Option<&str> {
        names
            .iter()
            .find_map(|name| self.variables.get(name))
            .map(String::as_str)
    }

    /// The proxy a request of `scheme` (`https`, `http`) to `host` leaves
    /// through: the scheme's own (`HTTPS_PROXY`, `HTTP_PROXY`), else
    /// `ALL_PROXY`, unless `NO_PROXY` names `host`. None where it goes
    /// directly.
    pub fn proxy_for(&self, scheme: &str, host: &str) -> Option<&str> {
        let names = names();
        let own = match scheme {
            "https" => &names.https,
            _ => &names.http,
        };
        let proxy = self.first(own).or_else(|| self.first(&names.all))?;
        let bypass = self.first(&names.bypass).unwrap_or_default();
        (!proxy_bypassed(host, bypass)).then_some(proxy)
    }

    /// Where a proxy of Link's leaves from on this network: the owner's
    /// HTTPS proxy, handed each name to resolve itself, else directly
    /// ([`owner_upstream`]).
    pub fn upstream(&self) -> Upstream {
        owner_upstream(self.first(&names().https))
    }

    /// The certificate authority variables a sandboxed program is given:
    /// those naming the one file of authorities its sandbox lets it read
    /// (`SSL_CERT_FILE`'s), so Python's, Node's and curl's own variables
    /// trust the proxy that re-signs TLS too. None where that one isn't
    /// set. Every other variable of the owner's network stays outside: a
    /// sandboxed program leaves only through Link's proxy.
    pub fn sandboxed(&self) -> BTreeMap<String, String> {
        let Some(file) = self.variables.get(&names().sandbox_reads) else {
            return BTreeMap::new();
        };
        names()
            .authorities
            .iter()
            .filter(|name| self.variables.get(*name) == Some(file))
            .map(|name| (name.clone(), file.clone()))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn network(pairs: &[(&str, &str)]) -> OwnerNetwork {
        OwnerNetwork::of(pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())))
    }

    #[test]
    fn the_names_read() {
        let names = names();
        assert!(names.https.contains(&"HTTPS_PROXY".to_string()));
        assert!(names.authorities.contains(&"SSL_CERT_FILE".to_string()));
    }

    /// Only the network's variables are kept, never another of the
    /// owner's (a secret), nor an empty one.
    #[test]
    fn only_the_networks_variables_are_kept() {
        let owner = network(&[
            ("HTTPS_PROXY", "http://127.0.0.1:3128"),
            ("ANTHROPIC_API_KEY", "sk-ant-x"),
            ("NO_PROXY", " "),
        ]);
        assert_eq!(
            owner.variables().keys().collect::<Vec<_>>(),
            ["HTTPS_PROXY"]
        );
    }

    /// The owner's proxy is where a sandbox's proxy leaves from; none, or
    /// one with a login written away, leaves directly.
    #[test]
    fn the_upstream_is_the_owners_https_proxy() {
        let owner = network(&[("https_proxy", "http://127.0.0.1:3128")]);
        assert_eq!(owner.upstream().text(), "http://127.0.0.1:3128");
        assert_eq!(OwnerNetwork::default().upstream(), Upstream::Direct);
        let login = network(&[("HTTPS_PROXY", "http://me:pw@127.0.0.1:3128")]);
        assert!(login.clone().without_logins().variables().is_empty());
        assert_eq!(login.without_logins().upstream(), Upstream::Direct);
    }

    /// The decision carried in its one variable reads back the same.
    #[test]
    fn a_carried_decision_reads_back_the_same() {
        let owner = network(&[
            ("HTTPS_PROXY", "http://127.0.0.1:3128"),
            ("SSL_CERT_FILE", "/ca"),
        ]);
        let (name, text) = owner.carried();
        assert_eq!(name, OwnerNetwork::carried_name());
        let read: BTreeMap<String, String> = serde_json::from_str(&text).unwrap();
        assert_eq!(OwnerNetwork::of(read), owner);
    }

    /// A request leaves through its scheme's proxy, else `ALL_PROXY`'s,
    /// unless `NO_PROXY` names its host.
    #[test]
    fn a_request_takes_its_schemes_proxy_unless_bypassed() {
        let owner = network(&[
            ("HTTPS_PROXY", "http://s:1"),
            ("ALL_PROXY", "http://a:2"),
            ("NO_PROXY", "intranet.example"),
        ]);
        assert_eq!(owner.proxy_for("https", "example.com"), Some("http://s:1"));
        assert_eq!(owner.proxy_for("http", "example.com"), Some("http://a:2"));
        assert_eq!(owner.proxy_for("https", "wiki.intranet.example"), None);
        assert_eq!(
            OwnerNetwork::default().proxy_for("https", "example.com"),
            None
        );
    }

    /// A sandboxed program is given the authority variables naming the
    /// one file its sandbox lets it read, and no other, nor a proxy.
    #[test]
    fn a_sandboxed_program_gets_the_authorities_of_its_one_file() {
        let owner = network(&[
            ("SSL_CERT_FILE", "/etc/ca.pem"),
            ("REQUESTS_CA_BUNDLE", "/etc/ca.pem"),
            ("NODE_EXTRA_CA_CERTS", "/home/me/other.pem"),
            ("HTTPS_PROXY", "http://127.0.0.1:3128"),
        ]);
        assert_eq!(
            owner.sandboxed().keys().collect::<Vec<_>>(),
            ["REQUESTS_CA_BUNDLE", "SSL_CERT_FILE"]
        );
        let no_file = network(&[("REQUESTS_CA_BUNDLE", "/etc/ca.pem")]);
        assert!(no_file.sandboxed().is_empty());
    }
}
