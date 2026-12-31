//! The variables Link knows in a harness's `.env`, `variables.toml`, and
//! what Link makes of each an install holds as it brings it in: said whole before it's
//! done, as a variable may be used other than its name says.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use link_harness_contract::harness::traces::Sent;
use link_secret_contract::Sealing;
use serde::Deserialize;

/// What a known variable becomes under Link.
#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "becomes", rename_all = "lowercase", deny_unknown_fields)]
pub enum Variable {
    /// A hosted model's key, the agent's model key.
    Model {
        provider: String,
        /// The provider's own hosts, where alone its key goes.
        hosts: Vec<String>,
        #[serde(default)]
        unless: Vec<String>,
    },
    /// A bot's token, handed to its connection's `connect` as `handed_as`.
    Connection {
        connection: String,
        handed_as: String,
    },
    /// A service's key, given to the agent sealed.
    Secret {
        sealed: Sealing,
        #[serde(default)]
        unless: Vec<String>,
    },
    /// An address, no secret: kept in the copy as it is, unless it may hold
    /// one ([`may_hold_a_key`]).
    Setting,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    /// The paths an address of a provider's usually has.
    paths: Vec<String>,
    variable: BTreeMap<String, Variable>,
}

/// Every variable Link knows, by its name.
pub fn known() -> &'static BTreeMap<String, Variable> {
    &file().variable
}

fn file() -> &'static File {
    static READ: OnceLock<File> = OnceLock::new();
    READ.get_or_init(|| {
        toml::from_str(include_str!("variables.toml")).expect("variables.toml reads")
    })
}

/// What Link makes of one variable of an install's `.env`, bringing it in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Made {
    /// The agent's model key, for its provider.
    Model { provider: String },
    /// Its connection's, handed to its `connect`.
    Connection { connection: String },
    /// Given to the agent sealed, for its host.
    Sealed(Sealing),
    /// Kept in the copy: no secret.
    Setting,
    /// Taken out of the copy and left in the original, and why.
    Left(Why),
}

/// Why a secret is left in the original rather than given.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Why {
    /// Link doesn't know what it's for or where it goes.
    Unknown,
    /// A variable beside it sends it elsewhere: that variable, and the
    /// host it names ([`host`]).
    Elsewhere { by: String, to: String },
    /// A model provider's variable whose value isn't that provider's key.
    NotItsKey,
    /// An address holding a login, a query or a path of its own, which may
    /// be a key.
    HoldsKey,
    /// The agent has its model key already, from this variable.
    SecondModel { first: String },
}

/// The maker a key with no name Link knows is certainly of: one whose
/// prefix no other maker uses. A bare `sk-` is many makers'.
fn certain_maker(key: &str) -> Option<&'static str> {
    ["sk-ant-", "sk-or-", "sk-proj-", "sk-svcacct-"]
        .iter()
        .any(|prefix| key.starts_with(prefix))
        .then(|| crate::settings::provider_of(key))
        .flatten()
}

impl Why {
    /// As the plan's step for agent `agent` ends its sentence.
    pub fn said(&self, agent: &str) -> String {
        match self {
            Why::Unknown => ", as Link doesn't know where it goes".into(),
            Why::Elsewhere { by, to } => format!(", as {by} sends it to {to}"),
            Why::NotItsKey => ", as it doesn't hold its provider's key".into(),
            Why::HoldsKey => {
                ", as its address holds a login, a query or an unusual path, which may be a key"
                    .into()
            }
            Why::SecondModel { first } => format!(", as {agent}'s model key is {first}"),
        }
    }

    /// As the plan's table lists it.
    pub fn listed(&self) -> String {
        match self {
            Why::Unknown => "unknown to Link".into(),
            Why::Elsewhere { by, to } => format!("{to}, by {by}"),
            Why::NotItsKey => "not its provider's key".into(),
            Why::HoldsKey => "an address that may hold a key".into(),
            Why::SecondModel { first } => format!("{first} is the model's key"),
        }
    }
}

/// What Link makes of each variable of `env`, bringing it in, an install's `.env`, in
/// its order.
pub fn made(env: &[(String, link_secretive::Secret)]) -> Vec<(String, Made)> {
    made_with(env, &[], &[])
}

/// What Link makes of each variable an install holds, bringing it in: its
/// `.env`'s `env`, then `stored`, those a store of its harness's own keeps.
/// A store holds keys alone, so a stored key whose name Link doesn't know
/// is a hosted model's key where its value's prefix is one maker's alone,
/// as its provider's variable would be. A stored key the `.env` holds too is said once, as
/// the `.env`'s.
pub fn made_with(
    env: &[(String, link_secretive::Secret)],
    stored: &[(String, link_secretive::Secret)],
    sent: &[Sent],
) -> Vec<(String, Made)> {
    (made_at(env, stored, sent).into_iter())
        .map(|(_, name, made)| (name, made))
        .collect()
}

/// The value of `name` that [`made_with`] makes the model key: an install may
/// hold another by that name too.
pub fn model_value<'a>(
    name: &str,
    env: &'a [(String, link_secretive::Secret)],
    stored: &'a [(String, link_secretive::Secret)],
    sent: &[Sent],
) -> Option<&'a link_secretive::Secret> {
    let (at, ..) = (made_at(env, stored, sent).into_iter())
        .find(|(_, n, made)| n == name && matches!(made, Made::Model { .. }))?;
    env.iter().chain(stored).nth(at).map(|(_, value)| value)
}

/// [`made_with`], each with where its value is in `env` then `stored`.
fn made_at(
    env: &[(String, link_secretive::Secret)],
    stored: &[(String, link_secretive::Secret)],
    sent: &[Sent],
) -> Vec<(usize, String, Made)> {
    let stored_from = env.len();
    let all: Vec<&(String, link_secretive::Secret)> = env.iter().chain(stored).collect();
    let env = all;
    let set = |name: &str| {
        env.iter()
            .find(|(n, v)| n == name && !v.expose().trim().is_empty())
            .map(|(_, v)| v)
    };
    let elsewhere = |unless: &[String]| {
        unless.iter().find_map(|by| {
            set(by).map(|to| Why::Elsewhere {
                by: by.clone(),
                to: host(to.expose().trim()),
            })
        })
    };
    // An address beside a key in a `.env` sends it there too.
    let beside = env.iter().filter_map(|(name, value)| {
        let of = ["_BASE_URL", "_API_BASE", "_API_URL"]
            .iter()
            .find_map(|end| name.strip_suffix(end))?;
        (!value.expose().trim().is_empty()).then(|| Sent {
            name: format!("{of}_API_KEY"),
            to: value.expose_owned().trim().to_string(),
        })
    });
    let sent: Vec<Sent> = sent.iter().cloned().chain(beside).collect();
    // The one rule: a key is its maker's alone only where nothing in the
    // install sends its name anywhere else.
    let away = |name: &str, own: &[String]| {
        sent.iter()
            .filter(|s| s.name == name || s.name == "*")
            .find(|s| !own.contains(&host(&s.to)))
            .map(|s| match s.to.as_str() {
                // A tool's or a server's own key, whosever it looks.
                "" => Why::Unknown,
                _ => Why::Elsewhere {
                    by: "its configuration".into(),
                    to: match s.name.as_str() {
                        "*" => s.to.clone(),
                        _ => host(&s.to),
                    },
                },
            })
    };
    let mut model: Option<String> = None;
    let mut found = Vec::new();
    for (at, (name, value)) in env.iter().map(|v| (&v.0, &v.1)).enumerate() {
        // A store's copy of a key its `.env` holds too is that one.
        if at >= stored_from && env[..stored_from].iter().any(|(_, v)| v == value) {
            continue;
        }
        // Whose hosted model's key the value is, if any's.
        let text = value.expose();
        let key_of = crate::settings::provider_of(text);
        let made = match known().get(name) {
            None if at >= stored_from => match certain_maker(text) {
                None => Made::Left(Why::Unknown),
                Some(_) if model.is_some() => Made::Left(Why::SecondModel {
                    first: model.clone().unwrap_or_default(),
                }),
                Some(provider) => match away(name, hosts_of(provider)) {
                    Some(why) => Made::Left(why),
                    None => {
                        model = Some(name.clone());
                        Made::Model {
                            provider: provider.to_string(),
                        }
                    }
                },
            },
            None => Made::Left(Why::Unknown),
            Some(Variable::Setting) if may_hold_a_key(text) => Made::Left(Why::HoldsKey),
            Some(Variable::Setting) => Made::Setting,
            Some(Variable::Connection { connection, .. }) => Made::Connection {
                connection: connection.clone(),
            },
            Some(Variable::Secret { sealed, unless }) => {
                match elsewhere(unless).or_else(|| away(name, std::slice::from_ref(&sealed.host))) {
                    Some(why) => Made::Left(why),
                    None => Made::Sealed(sealed.clone()),
                }
            }
            Some(Variable::Model {
                provider,
                hosts,
                unless,
            }) => {
                if let Some(why) = elsewhere(unless).or_else(|| away(name, hosts)) {
                    Made::Left(why)
                } else if key_of != Some(provider.as_str()) {
                    Made::Left(Why::NotItsKey)
                } else if let Some(first) = &model {
                    Made::Left(Why::SecondModel {
                        first: first.clone(),
                    })
                } else {
                    model = Some(name.clone());
                    Made::Model {
                        provider: provider.clone(),
                    }
                }
            }
        };
        found.push((at, name.clone(), made));
    }
    found
}

/// The own hosts of model provider `provider`.
fn hosts_of(provider: &str) -> &'static [String] {
    known()
        .values()
        .find_map(|variable| match variable {
            Variable::Model {
                provider: of,
                hosts,
                ..
            } if of == provider => Some(hosts.as_slice()),
            _ => None,
        })
        .unwrap_or_default()
}

/// Whether address `value` may hold a secret of its own: a login, a query
/// or fragment, or any path but a provider's usual ones, as a gateway may
/// take its key there. Told from its characters, so one that doesn't parse
/// is held to it too.
fn may_hold_a_key(value: &str) -> bool {
    let value = value.trim();
    let rest = value.split_once("://").map_or(value, |(_, rest)| rest);
    let path = rest.find('/').map_or("", |at| &rest[at..]);
    let path = path.trim_end_matches('/');
    value.contains(['@', '?', '#']) || !(path.is_empty() || file().paths.iter().any(|p| p == path))
}

/// The host of address `value`, all of it that's shown: its path, login and
/// query may each hold a key.
fn host(value: &str) -> String {
    reqwest::Url::parse(value)
        .ok()
        .and_then(|url| url.host_str().map(str::to_string))
        .unwrap_or_else(|| "another address".into())
}

/// The variable that hands `.env` variable `name`'s token to connection
/// `connection`'s connect, if it's that connection's.
pub fn handed_as(name: &str, connection: &str) -> Option<&'static str> {
    match known().get(name)? {
        Variable::Connection {
            connection: c,
            handed_as,
        } if c == connection => Some(handed_as.as_str()),
        _ => None,
    }
}

/// The connection whose token `.env` variable `name` is, if it's one.
pub fn connection_of(name: &str) -> Option<&'static str> {
    match known().get(name)? {
        Variable::Connection { connection, .. } => Some(connection.as_str()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env(pairs: &[(&str, &str)]) -> Vec<(String, link_secretive::Secret)> {
        pairs
            .iter()
            .map(|(n, v)| (n.to_string(), v.to_string().into()))
            .collect()
    }

    /// A name the `.env` and a store both hold, with different values: the
    /// model key is the one that is its provider's, not the first by name.
    #[test]
    fn a_model_key_is_the_value_made_one() {
        let dotenv = env(&[("ANTHROPIC_API_KEY", "sk-not-that-providers")]);
        let stored = env(&[("ANTHROPIC_API_KEY", "sk-ant-1")]);
        let key = model_value("ANTHROPIC_API_KEY", &dotenv, &stored, &[]).unwrap();
        assert_eq!(key.expose(), "sk-ant-1");
        assert!(model_value("ANTHROPIC_API_KEY", &dotenv, &[], &[]).is_none());
    }

    #[test]
    fn every_variable_reads_and_each_unless_is_a_setting() {
        assert!(known().contains_key("ANTHROPIC_API_KEY"));
        for (name, variable) in known() {
            let unless = match variable {
                Variable::Model { unless, .. } | Variable::Secret { unless, .. } => unless,
                _ => continue,
            };
            for by in unless {
                assert!(
                    matches!(known().get(by), Some(Variable::Setting)),
                    "{name}'s unless names {by}, which isn't a setting here"
                );
            }
            if let Variable::Secret { sealed, .. } = variable {
                Sealing::new(
                    &sealed.host,
                    Some(&sealed.header),
                    sealed.format.as_deref(),
                    sealed.basic.as_deref(),
                )
                .unwrap_or_else(|e| panic!("{name}'s sealing: {e}"));
            }
        }
    }

    #[test]
    fn each_variable_is_made_what_it_is_unless_it_goes_elsewhere() {
        let made = made(&env(&[
            ("ANTHROPIC_API_KEY", "sk-ant-1"),
            ("OPENROUTER_API_KEY", "sk-or-2"),
            ("OPENAI_API_KEY", "not-a-key"),
            ("GITHUB_TOKEN", "ghp_3"),
            ("TELEGRAM_BOT_TOKEN", "1:b"),
            ("GMAIL_MCP_TOKEN", "ya29.4"),
        ]));
        let of = |name: &str| made.iter().find(|(n, _)| n == name).unwrap().1.clone();
        assert_eq!(
            of("ANTHROPIC_API_KEY"),
            Made::Model {
                provider: "anthropic".into()
            }
        );
        assert_eq!(
            of("OPENROUTER_API_KEY"),
            Made::Left(Why::SecondModel {
                first: "ANTHROPIC_API_KEY".into()
            })
        );
        assert_eq!(of("OPENAI_API_KEY"), Made::Left(Why::NotItsKey));
        assert!(matches!(of("GITHUB_TOKEN"), Made::Sealed(s) if s.host == "api.github.com"));
        assert_eq!(
            of("TELEGRAM_BOT_TOKEN"),
            Made::Connection {
                connection: "telegram".into()
            }
        );
        assert_eq!(of("GMAIL_MCP_TOKEN"), Made::Left(Why::Unknown));
    }

    #[test]
    fn a_key_sent_elsewhere_is_left_and_says_where() {
        let made = made(&env(&[
            ("OPENAI_API_KEY", "sk-proj-1"),
            ("OPENAI_BASE_URL", "https://api.groq.com/openai/v1"),
        ]));
        assert_eq!(
            made[0].1,
            Made::Left(Why::Elsewhere {
                by: "OPENAI_BASE_URL".into(),
                to: "api.groq.com".into()
            })
        );
        assert_eq!(made[1].1, Made::Setting);
    }

    /// An address may hold a login of its own, or a key in its query or its
    /// path: it's a secret then, and the plan names only its host.
    #[test]
    fn an_address_that_may_hold_a_key_is_a_secret() {
        for address in [
            "https://ada:MadeUpPassword@gw.example/v1",
            "https://gw.example/v1?key=MadeUpPassword",
            "https://MadeUpPassword@gw.example",
            "https://gw.example/v1#MadeUpPassword",
            "https://gw.example/v1/MadeUpPassword/openai",
            "https://gw.example/MadeUpPassword",
            "https://gw.example//v1/MadeUpPassword",
        ] {
            let made = made(&env(&[
                ("OPENAI_API_KEY", "sk-proj-1"),
                ("OPENAI_BASE_URL", address),
            ]));
            assert_eq!(
                made[0].1,
                Made::Left(Why::Elsewhere {
                    by: "OPENAI_BASE_URL".into(),
                    to: "gw.example".into()
                }),
                "{address}"
            );
            assert_eq!(made[1].1, Made::Left(Why::HoldsKey), "{address}");
        }
        // Not an address: nothing of it is shown.
        let made = made(&env(&[
            ("OPENAI_API_KEY", "sk-proj-1"),
            ("OPENAI_BASE_URL", "ada:MadeUpPassword@gw.example"),
        ]));
        assert_eq!(
            made[0].1,
            Made::Left(Why::Elsewhere {
                by: "OPENAI_BASE_URL".into(),
                to: "another address".into()
            })
        );
        assert_eq!(made[1].1, Made::Left(Why::HoldsKey));
    }

    /// An address of a provider's usual path is a setting, however it ends.
    #[test]
    fn an_address_of_a_usual_path_is_a_setting() {
        for address in [
            "https://gw.example",
            "https://gw.example/",
            "http://localhost:11434/v1",
            "https://openrouter.ai/api/v1/",
            "https://api.groq.com/openai/v1",
            "https://github.example/api/v3",
            "gw.example:8080/v1",
        ] {
            let made = made(&env(&[("OPENAI_BASE_URL", address)]));
            assert_eq!(made[0].1, Made::Setting, "{address}");
        }
    }

    /// A key a harness's own store keeps is the agent's model key, as a
    /// `.env`'s would be; the same key in the `.env` too is said once.
    #[test]
    fn a_stored_key_is_made_once() {
        let stored = env(&[("ANTHROPIC_API_KEY", "sk-ant-1")]);
        assert_eq!(
            made_with(&[], &stored, &[]),
            [(
                "ANTHROPIC_API_KEY".to_string(),
                Made::Model {
                    provider: "anthropic".into()
                }
            )]
        );
        let both = made_with(&env(&[("ANTHROPIC_API_KEY", "sk-ant-1")]), &stored, &[]);
        assert_eq!(both.len(), 1, "{both:?}");
    }

    /// Many makers' keys start `sk-`, so a bare one places no key: it's
    /// named to the person, never sent to a maker it may not be of.
    #[test]
    fn a_stored_key_of_no_certain_maker_is_never_guessed() {
        for name in ["LNK_MODEL_CREDENTIAL", "MOONSHOT_API_KEY"] {
            let made = made_with(&[], &env(&[(name, "sk-0123456789abcdef")]), &[]);
            assert_eq!(made[0].1, Made::Left(Why::Unknown), "{name}");
        }
        let made = made_with(
            &[],
            &env(&[("DEEPSEEK_API_KEY", "sk-0123456789abcdef")]),
            &[],
        );
        assert!(
            matches!(&made[0].1, Made::Sealed(s) if s.host == "api.deepseek.com"),
            "{made:?}"
        );
    }

    #[test]
    fn an_address_beside_a_key_or_a_tool_s_own_key_is_never_the_maker_s() {
        for address in ["ANTHROPIC_API_BASE", "DEEPSEEK_BASE_URL"] {
            let key = address
                .replace("_API_BASE", "_API_KEY")
                .replace("_BASE_URL", "_API_KEY");
            let held = env(&[
                (&key, "sk-ant-api03-0123456789"),
                (address, "https://gw.example.test/v1"),
            ]);
            let made = made_with(&held, &[], &[]);
            assert!(
                matches!(made[0].1, Made::Left(Why::Elsewhere { .. })),
                "{address}"
            );
        }
        let name = "AGENTS_DEFAULTS_MEMORY_SEARCH_REMOTE_API_KEY";
        let sent = [Sent {
            name: name.into(),
            to: String::new(),
        }];
        let made = made_with(&[], &env(&[(name, "sk-proj-0123456789abcdef")]), &sent);
        assert!(matches!(made[0].1, Made::Left(Why::Unknown)));
    }
}
