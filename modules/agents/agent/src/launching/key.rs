//! Whether its provider takes an agent's key, asked beside its start.

use std::sync::mpsc;
use std::time::Instant;

use link_agent::settings::{self, Settings};
use link_format::{Exit, Name, Product, Report, cmd, prose, sentence};
use link_harness_contract::harness::Model;
use link_model_contract::{chat::client, route::PROVIDERS, stand_in};

use crate::model::provider_name;

/// A key being asked about, since `from`: whether it's refused, once its
/// provider answers.
pub(super) struct Asked {
    agent: String,
    provider: String,
    model: String,
    from: Instant,
    refused: mpsc::Receiver<bool>,
}

impl Asked {
    /// Asks `settings`' model's provider whether it takes the key, while
    /// the agent starts: none where the key goes anywhere but a provider's
    /// own address, or its provider is stood in for, or where services are
    /// off (`LNK_SERVICES=off`), as nothing then runs to answer.
    pub(super) fn begin(settings: &Settings) -> Option<Asked> {
        let model = asked(settings.model.as_ref()?).filter(|_| link_service::managed())?;
        let (say, refused) = mpsc::channel();
        let asked = Asked {
            agent: settings.name.clone(),
            provider: model.provider.clone(),
            model: settings
                .spec()
                .ok()
                .and_then(|spec| Settings::model_name(settings.model.as_ref()?, &spec))
                .unwrap_or_else(|| "<model>".into()),
            from: Instant::now(),
            refused,
        };
        link_fetch::install_crypto_provider();
        tokio::spawn(async move {
            let answered = async { client::refuses_key(&client::keyed()?, &model).await }.await;
            // Unreached, or no answer to it: the agent starts as it would,
            // and its first message says what its provider does.
            if let Ok(refused) = answered
                && say.send(refused).is_err()
            {
                // The start ended first, and nothing listens.
            }
        });
        Some(asked)
    }

    /// What to say where the key is refused. Its provider had the start to
    /// answer in, and has [`KEY_ASKED`](link_agent::constants::KEY_ASKED) from
    /// its beginning at most: one slower is no answer.
    pub(super) fn refused(self) -> Option<Report> {
        let left = link_agent::constants::KEY_ASKED.saturating_sub(self.from.elapsed());
        let refused = self.refused.recv_timeout(left).unwrap_or(false);
        refused.then(|| refusal(&self.agent, &self.provider, &self.model))
    }
}

/// Says a refused key aside, for a start in this terminal.
pub(super) fn aside(asked: Option<Asked>) {
    if let Some(refused) = asked.and_then(Asked::refused) {
        link_format::aside(refused);
    }
}

/// `model` as its provider is asked of its key: none unless the key goes
/// to a hosted provider's own address.
pub(crate) fn asked(model: &Model) -> Option<client::Model> {
    let provider = model.provider.as_str();
    let own = PROVIDERS.contains(&provider)
        && model.base_url.as_deref().unwrap_or_default().is_empty()
        && settings::address_of(model).is_none();
    // One that can't be told isn't asked, as it may be stood in for.
    let asks = || match stand_in::stood_in(provider) {
        Ok(stood_in) => !stood_in,
        Err(err) => {
            link_format::aside_failed("check its key", &format!("{err:#}"));
            false
        }
    };
    (own && !model.api_key.is_empty() && asks()).then(|| client::Model {
        provider: provider.into(),
        api_key: model.api_key.duplicate(),
        ..client::Model::default()
    })
}

fn refusal(agent: &str, provider: &str, model: &str) -> Report {
    let title = Product::new(provider_name(provider));
    let put = link_model_contract::selection::Provider::of_saved(provider)
        .and_then(|provider| provider.variable())
        .unwrap_or("its provider's variable");
    Report::error(sentence!(
        "{} refuses your agent's key, so it can't answer yet.",
        title.clone()
    ))
    .why(prose!(
        "Run this at a terminal to be asked for a key {} takes, or put one in {} first.",
        title,
        put
    ))
    .next(
        cmd!(
            "lnk agent model set {} --agent {}",
            Name::new("model", format!("{provider}/{model}")),
            Name::new("agent", agent)
        ),
        "hand over the key",
    )
    .exit(Exit::Refused)
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::{HeaderMap, StatusCode, Uri};

    fn model(provider: &str, base_url: Option<&str>) -> Model {
        Model {
            provider: provider.into(),
            base_url: base_url.map(str::to_string),
            api_key: "sk-kept".to_string().into(),
            ..Model::default()
        }
    }

    /// A key is asked about at its provider's own address alone: never at
    /// one set by hand, on this machine or another, nor with no key.
    #[test]
    fn a_key_is_asked_about_only_at_its_providers_own_address() {
        for provider in PROVIDERS {
            let asks = asked(&model(provider, None)).unwrap();
            assert!(asks.base_url.is_none());
            for elsewhere in ["https://gateway.example/v1", "http://127.0.0.1:9/v1"] {
                assert!(asked(&model(provider, Some(elsewhere))).is_none());
            }
        }
        assert!(asked(&model("ollama", None)).is_none());
        let keyless = Model {
            provider: "anthropic".into(),
            ..Model::default()
        };
        assert!(asked(&keyless).is_none());
    }

    /// A refused key is said with whose it is, where the right one goes
    /// and how to hand it over; one taken, or not answered of, says
    /// nothing, and holds the start no longer than its limit.
    #[test]
    fn a_start_says_a_refused_key_and_waits_for_no_other() {
        let from = |answer: Option<bool>| {
            let (say, refused) = mpsc::channel();
            answer
                .into_iter()
                .for_each(|refused| say.send(refused).unwrap());
            // One still asked: its sender is kept past the look.
            std::mem::forget(say);
            Asked {
                agent: "helper".into(),
                provider: "openai".into(),
                model: "gpt-x".into(),
                from: Instant::now()
                    .checked_sub(link_agent::constants::KEY_ASKED)
                    .unwrap(),
                refused,
            }
            .refused()
        };
        let said = format!("{:?}", from(Some(true)).unwrap());
        // A failure, never a warning beside a success.
        assert!(said.contains("exit: Refused"), "{said}");
        for part in ["OpenAI", "OPENAI_API_KEY", "openai/gpt-x", "helper"] {
            assert!(said.contains(part), "{part}: {said}");
        }
        assert!(from(Some(false)).is_none());
        assert!(from(None).is_none());
    }

    /// A provider that takes `sk-good` and lets `sk-few` do less, wherever
    /// it's asked of the key, and lists its models for anyone at
    /// OpenRouter's address: its address, up to `/v1`.
    async fn provider(anyone: bool) -> String {
        let app = axum::Router::new().fallback(move |uri: Uri, headers: HeaderMap| async move {
            let given = |name: &str| headers.get(name).and_then(|v| v.to_str().ok());
            // As Anthropic does its OAuth tokens: as a bearer's alone, with
            // the beta they're part of.
            let key = given("x-api-key").filter(|key| !key.starts_with("sk-ant-oat"));
            let key = key.or(given("authorization")).unwrap_or("");
            let betas = given("anthropic-beta").unwrap_or("");
            let oauth = given("anthropic-version").is_none()
                || betas.split(',').any(|beta| beta == "oauth-2025-04-20");
            let few = r#"{"error":{"message":"Missing scopes: api.model.read"}}"#;
            match key.trim_start_matches("Bearer ") {
                _ if anyone && uri.path() == "/v1/models" => (StatusCode::OK, "{}"),
                "sk-good" => (StatusCode::OK, "{}"),
                "sk-ant-oat01-good" if oauth => (StatusCode::OK, "{}"),
                "sk-few" => (StatusCode::UNAUTHORIZED, few),
                "sk-broken" => (StatusCode::BAD_GATEWAY, ""),
                _ => (StatusCode::UNAUTHORIZED, "no"),
            }
        });
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/v1", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await });
        url
    }

    #[tokio::test]
    async fn only_a_key_its_provider_refuses_is_refused() {
        link_fetch::install_crypto_provider();
        let asking = reqwest::Client::new();
        for service in ["anthropic", "openai", "openrouter"] {
            let at = provider(service == "openrouter").await;
            let base = match service {
                "anthropic" => at.trim_end_matches("/v1").to_string(),
                _ => at,
            };
            for (key, refused) in [
                ("sk-good", false),
                ("sk-ant-oat01-good", false),
                ("sk-ant-oat01-bad", true),
                ("sk-few", false),
                ("sk-broken", false),
                ("sk-bad", true),
            ] {
                let model = client::Model {
                    provider: service.into(),
                    base_url: Some(base.clone()),
                    api_key: key.to_string().into(),
                    ..client::Model::default()
                };
                let said = client::refuses_key(&asking, &model).await.unwrap();
                assert_eq!(said, refused, "{service} {key}");
            }
        }
    }
}
