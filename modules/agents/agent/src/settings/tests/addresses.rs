//! A model at an HTTPS address of its own. A provider's a module adds: its key goes on a hosted route of its own for that one
//! host, inference alone, never on the provider's route, which would send
//! it to its provider's own address. A `base_url` of its settings': no key.

use super::*;

const KEY: &str = "ex_key_the-real-one";

fn at_address(url: &str) -> Model {
    Model {
        provider: "openai".into(),
        name: Some("gpt-6-luna".into()),
        api_key: KEY.to_string().into(),
        base_url: Some(url.into()),
        ..Model::default()
    }
}

/// A model of a provider a module adds, as `lnk agent start
/// --model.default link/auto` saves it: tagged `link`, no address of its
/// own.
fn declared_model() -> Model {
    example_models();
    Model {
        provider: "link".into(),
        name: Some("auto".into()),
        api_key: KEY.to_string().into(),
        ..Model::default()
    }
}

/// A declared provider's key on the wire: a route of its own to its declared host
/// alone, the harness handed that route, OpenAI's API and a placeholder;
/// never the provider's route, which sends a key to OpenAI, and never the
/// key.
#[test]
fn a_declared_providers_key_never_reaches_openai() {
    if !own_config() {
        return;
    }
    let declared = example_models();
    let host = declared
        .base_url
        .strip_prefix("https://")
        .unwrap()
        .split('/')
        .next()
        .unwrap();
    let mut agent = Settings::new("main");
    agent.harness = Some(DEFAULT_HARNESS.into());
    agent.model = Some(declared_model());
    // Nothing on the provider's route.
    assert!(agent.wired_model().unwrap().is_none());
    assert_eq!(agent.wire_key().unwrap(), None);
    let [key] = agent.address_keys().unwrap().try_into().ok().unwrap();
    assert_eq!(key.key, link_model_contract::route::HostedKey::Model);
    assert_eq!(key.provider, declared.speaks);
    let at = key.at.as_ref().unwrap();
    assert_eq!(at.host, host);
    assert_ne!(host, "api.openai.com");
    assert_eq!(at.root, "");
    assert_eq!(
        key.mounted(),
        ("model-at", link_model_contract::route::HOSTED_AT)
    );
    let handed = agent.for_harness(&Rules::new()).unwrap();
    assert_eq!(handed.model.provider, declared.speaks);
    assert_eq!(handed.model.name.as_deref(), Some("auto"));
    assert_eq!(
        handed.model.base_url,
        Some(format!(
            "http://127.0.0.1:{}/_link/model-at/v1",
            agent.proxy_port()
        ))
    );
    assert_eq!(handed.model.api_key, key.placeholder);
    let all = serde_json::to_string(&handed).unwrap();
    assert!(!all.contains(KEY), "{all}");
    // No typed model actions: those are the provider's route's.
    assert_eq!(handed.model.actions_url, None);
}

/// Beside a hosted fallback, each keeps its own way: the fallback the
/// model route's one key, the model its own secret.
#[test]
fn a_hosted_fallback_keeps_the_model_route() {
    if !own_config() {
        return;
    }
    let mut agent = Settings::new("main");
    agent.harness = Some(DEFAULT_HARNESS.into());
    agent.model = Some(declared_model());
    agent.fallback = Some(Model {
        provider: "anthropic".into(),
        api_key: "sk-ant-api03-secret".to_string().into(),
        name: Some("claude-haiku-5-5".into()),
        ..Model::default()
    });
    assert_eq!(
        agent.wire_key().unwrap().unwrap().key,
        link_model_contract::route::HostedKey::Fallback
    );
    assert_eq!(agent.fallback_unwired().unwrap(), None);
    assert_eq!(agent.address_keys().unwrap().len(), 1);
    let handed = agent.for_harness(&Rules::new()).unwrap();
    assert!(handed.model.base_url.unwrap().contains("/_link/model-at/"));
    assert_eq!(
        handed.fallback.unwrap().base_url,
        link_model_contract::route::url("anthropic", agent.proxy_port())
    );

    // A fallback at a declared address too: a route of its own, by its key.
    agent.fallback = Some(declared_model());
    let mounted: Vec<_> = agent
        .address_keys()
        .unwrap()
        .iter()
        .map(|key| key.mounted().0)
        .collect();
    assert_eq!(mounted, ["model-at", "model-at-fallback"]);
    assert_eq!(agent.wire_key().unwrap(), None);
    let fallback = agent.for_harness(&Rules::new()).unwrap().fallback.unwrap();
    assert_eq!(
        fallback.base_url,
        Some(format!(
            "http://127.0.0.1:{}/_link/model-at-fallback/v1",
            agent.proxy_port()
        ))
    );
    assert_ne!(fallback.api_key.expose(), KEY);
}

/// A key is its provider's, for its provider's own address: a model or a
/// fallback whose settings name another address is sent none, on the wire or
/// in the harness, whatever that address is.
#[test]
fn an_address_set_by_hand_is_sent_no_key() {
    if !own_config() {
        return;
    }
    let mut agent = Settings::new("main");
    agent.harness = Some(DEFAULT_HARNESS.into());
    for url in [
        "https://models.gw.example/v1",
        "http://models.gw.example/v1",
        "https://models.gw.example/openai",
    ] {
        for wired in [true, false] {
            agent.wire_keys = Some(wired);
            agent.model = Some(at_address(url));
            agent.fallback = Some(at_address(url));
            assert_eq!(agent.wire_key().unwrap(), None);
            assert!(!agent.adds_model_key().unwrap());
            let routes = agent.address_keys().unwrap();
            let handed = agent.for_harness(&Rules::new()).unwrap();
            let fallback = handed.fallback.as_ref().unwrap();
            let all = serde_json::to_string(&(&handed, &routes)).unwrap();
            assert!(!all.contains(KEY), "{url}: {all}");
            // The proxy reaches the first alone, and adds no key there.
            if wired && url == "https://models.gw.example/v1" {
                let [model, other] = routes.try_into().ok().unwrap();
                assert!(model.at.as_ref().unwrap().keyless);
                assert!(other.at.as_ref().unwrap().keyless);
                assert_eq!(handed.model.base_url, model.url(agent.proxy_port()));
                assert_eq!(fallback.base_url, other.url(agent.proxy_port()));
                continue;
            }
            assert_eq!(routes, []);
            assert_eq!(handed.model.base_url.as_deref(), Some(url));
            assert_eq!(handed.model.api_key.expose(), "none");
            assert_eq!(fallback.api_key.expose(), "none");
        }
    }
    // Back at its provider's own address, its key is its own again.
    agent.fallback = None;
    agent.wire_keys = Some(true);
    agent.model.as_mut().unwrap().base_url = None;
    assert!(agent.wire_key().unwrap().is_some());
    // The declared provider's, with keys in the harness: at its declared address.
    agent.wire_keys = Some(false);
    agent.model = Some(declared_model());
    let handed = agent.for_harness(&Rules::new()).unwrap();
    let declared = example_models();
    assert_eq!(handed.model.provider, declared.speaks);
    assert_eq!(handed.model.base_url.as_ref(), Some(&declared.base_url));
    assert_eq!(handed.model.api_key.expose(), KEY);
}

/// An address takes the secret its owner names for it, sealed for its host
/// and granted to the agent: its proxy adds it there alone, and nothing the
/// agent runs is handed it, whoever holds the other keys.
#[test]
fn an_address_is_sent_the_secret_named_for_it() {
    use link_secret_contract::{Grantee, Sealing, add};
    if !own_config() {
        return;
    }
    let mut agent = blank("main");
    agent.save().unwrap();
    let to = agent.secret_agent().unwrap();
    let keep = |host: &str, header: Option<&str>, to: Vec<Grantee>| {
        let sealed = Sealing::new(host, header, None, None).unwrap();
        let value = "the-gateways-own".to_string().into();
        add("GATEWAY_KEY", &value, Some(sealed), to).unwrap();
    };
    agent.model = Some(Model {
        secret: Some("GATEWAY_KEY".into()),
        ..at_address("https://models.gw.example/v1")
    });
    let refused = |agent: &Settings, why: &str| {
        let said = format!("{:#}", agent.for_harness(&Rules::new()).unwrap_err());
        assert!(said.contains(why), "{why}: {said}");
        assert!(
            !said.contains("the-gateways-own") && !said.contains(KEY),
            "{said}"
        );
    };
    refused(
        &agent,
        "lnk secret create GATEWAY_KEY --internet-host models.gw.example",
    );
    keep("models.gw.example", None, Vec::new());
    refused(&agent, "lnk secret add GATEWAY_KEY --to agent:main");
    keep("other.example", None, vec![to.clone()]);
    refused(&agent, "sealed for other.example");
    keep("models.gw.example", Some("X-Api-Key"), vec![to.clone()]);
    refused(&agent, "sealed for another header");
    keep("models.gw.example", None, vec![to.clone()]);
    for wired in [true, false] {
        agent.wire_keys = Some(wired);
        let [key] = agent.address_keys().unwrap().try_into().ok().unwrap();
        let at = key.at.as_ref().unwrap();
        assert_eq!(at.host, "models.gw.example");
        assert_eq!(at.secret.as_deref(), Some("GATEWAY_KEY"));
        assert_eq!(agent.wire_key().unwrap(), None);
        // What the agent runs can't use it.
        assert!(agent.sealed_variables().unwrap().is_empty());
        let handed = agent.for_harness(&Rules::new()).unwrap();
        assert_eq!(handed.model.base_url, key.url(agent.proxy_port()));
        assert_eq!(handed.model.api_key, key.placeholder);
        let all = serde_json::to_string(&handed).unwrap();
        for hidden in ["the-gateways-own", KEY, "GATEWAY_KEY"] {
            assert!(!all.contains(hidden), "{hidden}: {all}");
        }
    }
    // Back at its provider's, the secret is the agent's to use again.
    agent.model.as_mut().unwrap().base_url = None;
    assert_eq!(agent.sealed_variables().unwrap().len(), 1);
    // An address the proxy can't hold it to is refused.
    for url in [
        "http://models.gw.example/v1",
        "https://models.gw.example:8443/v1",
        "https://models.gw.example/openai",
    ] {
        agent.model.as_mut().unwrap().base_url = Some(url.into());
        assert!(agent.address_keys().is_err(), "{url}");
    }
    // One on a port of its own takes a secret sealed for it there alone.
    keep("models.gw.example:8443", None, vec![to]);
    let url = "https://models.gw.example:8443/v1";
    agent.model.as_mut().unwrap().base_url = Some(url.into());
    let [key] = agent.address_keys().unwrap().try_into().ok().unwrap();
    assert_eq!(key.at.as_ref().unwrap().host, "models.gw.example:8443");
    agent.model.as_mut().unwrap().base_url = Some("https://models.gw.example/v1".into());
    refused(&agent, "sealed for models.gw.example:8443");
}

/// A model its harness asks for by itself is refused under a list that
/// leaves it out, which its start says, and never one of another provider.
#[test]
fn a_harnesss_own_small_model_off_the_list_is_named() {
    if !own_config() {
        return;
    }
    let mut agent = Settings::new("main");
    agent.model = Some(Model {
        provider: "anthropic".into(),
        name: Some("mine".into()),
        ..Model::default()
    });
    let small = ["anthropic/small-1-5", "openai/other"].map(String::from);
    let named = |agent: &Settings| agent.small_refused(&agent.spec().unwrap(), &small);
    assert!(named(&agent).is_empty());
    let allow = |agent: &mut Settings, names: &[&str]| {
        agent.behavior = Some(link_agent_spec::Spec {
            model: Some(link_agent_spec::Model {
                allow: Some(names.iter().map(|name| (*name).into()).collect()),
                ..Default::default()
            }),
            ..Default::default()
        });
    };
    allow(&mut agent, &["mine"]);
    assert_eq!(named(&agent), ["small-1-5"]);
    allow(&mut agent, &["mine", "small-1.5"]);
    assert!(named(&agent).is_empty());
}

/// Each model route an agent has is held to its specification's list, its
/// own model and its fallback on it, whichever kind of model it is.
#[test]
fn every_model_route_is_held_to_the_owners_list() {
    if !own_config() {
        return;
    }
    let model = |provider: &str, name: &str, base_url: Option<&str>| Model {
        provider: provider.into(),
        name: Some(name.into()),
        api_key: match provider {
            "ollama" => Default::default(),
            _ => "sk-proj-example".to_string().into(),
        },
        base_url: base_url.map(str::to_owned),
        ..Model::default()
    };
    let mut agent = Settings::new("main");
    agent.harness = Some(DEFAULT_HARNESS.into());
    agent.model = Some(model("openai", "mine", None));
    let held = |agent: &Settings| agent.wire_key().unwrap().unwrap().models.unwrap();
    // With no list, what it names is known and nothing is refused.
    assert_eq!(
        (held(&agent).own.as_str(), held(&agent).allow),
        ("mine", None)
    );
    agent.behavior = Some(link_agent_spec::Spec {
        model: Some(link_agent_spec::Model {
            allow: Some(["small", "mine", "other"].map(String::from).into()),
            ..Default::default()
        }),
        ..Default::default()
    });
    agent.fallback = Some(model("openai", "other", None));
    let hosted = held(&agent);
    assert_eq!(hosted.own, "mine");
    assert_eq!(hosted.allow.unwrap(), ["mine", "other", "small"]);
    agent.model = Some(declared_model());
    let at = agent.address_keys().unwrap().remove(0).models.unwrap();
    assert_eq!(at.allow.unwrap(), ["auto", "small", "mine", "other"]);
    agent.model = Some(model("ollama", "mine", Some("http://127.0.0.1:11434")));
    let local = agent.local_models().unwrap();
    assert_eq!(local[&11434], ["mine", "small", "other"]);
}

/// A list that names a model with who serves it holds every route to that
/// model, by the name the route is asked for it: what the start allows, its
/// bridge does.
#[test]
fn a_list_that_names_who_serves_a_model_holds_its_routes() {
    if !own_config() {
        return;
    }
    let mut agent = Settings::new("main");
    agent.harness = Some(DEFAULT_HARNESS.into());
    let allow = |agent: &mut Settings, name: &str| {
        agent.behavior = Some(link_agent_spec::Spec {
            model: Some(link_agent_spec::Model {
                allow: Some(vec![name.into()]),
                ..Default::default()
            }),
            ..Default::default()
        });
    };
    agent.model = Some(declared_model());
    allow(&mut agent, "link/other");
    let at = agent.address_keys().unwrap().remove(0);
    let models = at.models.unwrap();
    assert!(models.allows(&at.provider, "other"), "{models:?}");
    assert!(!models.allows(&at.provider, "another"), "{models:?}");
    let local = Model {
        provider: "ollama".into(),
        name: Some("mine".into()),
        base_url: Some("http://127.0.0.1:11434".into()),
        ..Model::default()
    };
    allow(&mut agent, "ollama/other");
    let api = agent.model_api(&local, false).unwrap().unwrap();
    for name in ["mine", "other"] {
        api.name(Some(name)).unwrap();
    }
    assert!(api.name(Some("another")).is_err());
}

/// An address over HTTPS that takes no key has a route of its own too, so
/// the owner's list holds there and what the agent runs needs no way to it.
#[test]
fn an_address_without_a_key_is_held_to_the_owners_list() {
    if !own_config() {
        return;
    }
    let mut agent = Settings::new("main");
    agent.harness = Some(DEFAULT_HARNESS.into());
    agent.wire_keys = Some(true);
    agent.model = Some(at_address("https://models.gw.example/v1"));
    agent.behavior = Some(link_agent_spec::Spec {
        model: Some(link_agent_spec::Model {
            allow: Some(vec!["gpt-6-luna".into()]),
            ..Default::default()
        }),
        ..Default::default()
    });
    let [route] = agent.address_keys().unwrap().try_into().ok().unwrap();
    assert_eq!(route.at.as_ref().unwrap().host, "models.gw.example");
    assert!(!route.models.as_ref().unwrap().allows("openai", "dear"));
    let handed = agent.for_harness(&Rules::new()).unwrap();
    assert_eq!(handed.model.base_url, route.url(agent.proxy_port()));
    assert_eq!(handed.model.api_key, route.placeholder);
    let all = serde_json::to_string(&(&handed, &route)).unwrap();
    assert!(!all.contains(KEY), "{all}");
}

/// The command a refused secret names seals it as the address takes it.
#[test]
fn an_anthropic_gateways_secret_is_sealed_for_its_header() {
    if !own_config() {
        return;
    }
    let mut agent = blank("main");
    agent.save().unwrap();
    agent.model = Some(Model {
        provider: "anthropic".into(),
        secret: Some("CLAUDE_GATEWAY".into()),
        ..at_address("https://models.gw.example")
    });
    let said = format!("{:#}", agent.for_harness(&Rules::new()).unwrap_err());
    let seal = "lnk secret create CLAUDE_GATEWAY --internet-host models.gw.example \
                --header X-Api-Key";
    assert!(said.contains(seal), "{said}");
}

/// The page an owner is told to buy more at is their settings', and none
/// where a fallback billed elsewhere may be the one refused.
#[test]
fn the_page_to_buy_more_at_is_its_settings() {
    let page = |url| link_model_contract::route::account::AccountUrl::new(url).ok();
    let mut agent = Settings::new("main");
    let mut model = at_address("https://gw.example/v1");
    agent.model = Some(model.duplicate());
    assert_eq!(agent.account_url(), None);
    model.account_url = page("https://gw.example/more");
    agent.model = Some(model.duplicate());
    assert_eq!(agent.account_url(), page("https://gw.example/more"));
    agent.fallback = Some(model.duplicate());
    assert_eq!(agent.account_url(), page("https://gw.example/more"));
    model.account_url = page("https://other.example/more");
    agent.fallback = Some(model);
    assert_eq!(agent.account_url(), None);
}

/// A refused key is named as its settings do: its provider, its model and
/// the agent. None where the key isn't the agent's own, or where a fallback
/// of another provider may be the one refused.
#[test]
fn a_refused_key_is_its_settings_to_name() {
    let hosted = |provider: &str| Model {
        provider: provider.into(),
        name: Some("gpt-6.2-sol".into()),
        ..Model::default()
    };
    let mut agent = Settings::new("work");
    assert_eq!(agent.keyed(), None);
    agent.model = Some(hosted("openai"));
    let keyed = agent.keyed().unwrap();
    assert_eq!(
        (&*keyed.provider, &*keyed.model, &*keyed.agent),
        ("openai", "gpt-6.2-sol", "work")
    );
    agent.fallback = Some(hosted("openai"));
    assert_eq!(agent.keyed(), Some(keyed));
    agent.fallback = Some(hosted("anthropic"));
    assert_eq!(agent.keyed(), None);
    agent.fallback = None;
    agent.model = Some(at_address("https://gw.example/v1"));
    assert_eq!(agent.keyed(), None);
}
