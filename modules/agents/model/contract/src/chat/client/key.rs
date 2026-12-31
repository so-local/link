//! A key on its way to its provider, and whether that refuses it, asked
//! for free.

use super::{Model, bounded, models_url, openai_base};
use crate::models::route::KeyHeader;
use reqwest::header::HeaderValue;
use serde_json::Value;

/// `request` with `model`'s key, as its provider takes it
/// ([`KeyHeader`]), where it has one, and the `betas` of Anthropic's it
/// asks for.
pub fn authorized(
    mut request: reqwest::RequestBuilder,
    model: &Model,
    betas: Option<&str>,
) -> reqwest::RequestBuilder {
    if model.provider == "anthropic" {
        request = request.header("anthropic-version", "2023-06-01");
    }
    if let Some(betas) = KeyHeader::betas(&model.provider, &model.api_key, betas) {
        request = request.header("anthropic-beta", betas);
    }
    if model.api_key.is_empty() {
        return request;
    }
    match KeyHeader::of(&model.provider, &model.api_key) {
        KeyHeader::ApiKey => match HeaderValue::from_str(model.api_key.expose()) {
            Ok(mut key) => {
                key.set_sensitive(true);
                request.header("x-api-key", key)
            }
            // One no header can hold: refused as the request is built.
            Err(_) => request.header("x-api-key", "\n"),
        },
        KeyHeader::Bearer => request.bearer_auth(model.api_key.expose()),
    }
}

/// Where `model`'s provider says whether it takes a key, spending
/// nothing: its list of models, or OpenRouter's page of the key itself,
/// since its list is anyone's.
fn asks(model: &Model) -> anyhow::Result<String> {
    match model.provider.as_str() {
        "openrouter" => Ok(format!("{}/key", openai_base(model)?)),
        _ => models_url(model),
    }
}

/// Whether `model`'s provider refuses its key. A key it takes that may not
/// list models, as OpenAI lets a person make one, isn't refused: it may
/// still answer.
pub async fn refuses_key(client: &reqwest::Client, model: &Model) -> anyhow::Result<bool> {
    let request = authorized(client.get(asks(model)?), model, None);
    let mut response = request.send().await.map_err(reqwest::Error::without_url)?;
    if response.status() != reqwest::StatusCode::UNAUTHORIZED {
        return Ok(false);
    }
    // One that isn't JSON says nothing more than its status.
    let said: Value = serde_json::from_slice(&bounded(&mut response).await?).unwrap_or_default();
    let why = said["error"]["message"].as_str().unwrap_or_default();
    Ok(!why.contains("Missing scopes"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An OAuth token goes with its beta, in one header with those the
    /// request asks for; an API key with those alone.
    #[test]
    fn an_oauth_token_goes_with_its_beta() {
        link_fetch::install_crypto_provider();
        for (key, asked, sent) in [
            ("sk-ant-oat01-x", None, Some("oauth-2025-04-20")),
            (
                "sk-ant-oat01-x",
                Some("a-1,b-2"),
                Some("a-1,b-2,oauth-2025-04-20"),
            ),
            ("sk-ant-api03-x", Some("a-1,b-2"), Some("a-1,b-2")),
            ("sk-ant-api03-x", None, None),
        ] {
            let model = Model {
                provider: "anthropic".into(),
                api_key: key.to_string().into(),
                ..Model::default()
            };
            let request = reqwest::Client::new().get("https://api.anthropic.com/v1/models");
            let built = authorized(request, &model, asked).build().unwrap();
            let betas: Vec<_> = built.headers().get_all("anthropic-beta").iter().collect();
            assert_eq!(betas, Vec::from_iter(sent), "{key} {asked:?}");
        }
    }

    /// Whichever header a key goes in, it's never printed with the request,
    /// and one no header can hold fails the request.
    #[test]
    fn a_key_is_never_printed_with_its_request() {
        link_fetch::install_crypto_provider();
        for (key, header) in [
            ("sk-ant-api03-made-up", "x-api-key"),
            ("sk-ant-oat01-made-up", "authorization"),
            ("sk-ant-api03-made\nup", ""),
        ] {
            let model = Model {
                provider: "anthropic".into(),
                api_key: key.to_string().into(),
                ..Model::default()
            };
            let request = reqwest::Client::new().get("https://api.anthropic.com/v1/models");
            let built = authorized(request, &model, None).build();
            assert!(!format!("{built:?}").contains("made"), "{header}");
            match header {
                "" => assert!(built.is_err()),
                _ => assert!(built.unwrap().headers()[header].is_sensitive(), "{header}"),
            }
        }
    }
}
