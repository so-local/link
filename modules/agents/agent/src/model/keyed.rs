//! A key its provider refuses is never used: another is asked for where
//! one can be, else the command stops and says how to give one.

use std::future::Future;

use link_agent::settings;
use link_format::{Command, Exit, Note, Out, Product, Report, WithinExt, prose, sentence};
use link_harness_contract::harness::Model;
use link_model_contract::chat::client;
use link_secretive::Secret;

use super::provider_name;

/// How many keys are asked for in one command.
const ASKED: usize = 3;

/// `model` with a key its provider takes: its own unless `refused` says
/// so, else one `again` asks for, none where nothing can be asked. A key
/// never shows.
async fn settle<F: Future<Output = bool>>(
    model: &mut Model,
    typed: &Command,
    refused: impl Fn(&Model) -> Option<F>,
    mut again: impl FnMut(&Model) -> Result<Option<Secret>, Report>,
) -> Result<(), Report> {
    let mut asked = 0;
    loop {
        let Some(answer) = refused(model) else {
            return Ok(());
        };
        if !answer.await {
            return Ok(());
        }
        if asked == ASKED {
            break;
        }
        asked += 1;
        // The refused key again, from a variable or a kept one, ends it.
        let key = again(model)?;
        let Some(key) = key.filter(|key| !key.is_empty() && *key != model.api_key) else {
            break;
        };
        model.api_key = key;
    }
    let title = Product::new(provider_name(&model.provider));
    let variable = link_model_contract::selection::Provider::of_saved(&model.provider)
        .and_then(|provider| provider.variable())
        .unwrap_or("its provider's variable");
    let why = if in_variable(model) {
        prose!(
            "The key in {} is the refused one. Put one {} takes there, or unset it to be asked. It \
             wasn't saved.",
            variable,
            title.clone()
        )
    } else {
        prose!(
            "Put a key {} takes in {}, or run this at a terminal to be asked for one. It wasn't \
             saved.",
            title.clone(),
            variable
        )
    };
    Err(Report::error(sentence!("{} refuses that key.", title))
        .why(why)
        .next(typed.clone(), "use the right key")
        .exit(Exit::Refused))
}

/// Whether `model`'s key is the one its provider's variable holds.
fn in_variable(model: &Model) -> bool {
    settings::key_from_env(model).is_some_and(|key| key == model.api_key)
}

/// [`settle`], asking `model`'s provider and, at a terminal, the person.
pub(super) async fn accepted(out: &mut Out, model: &mut Model) -> Result<(), Report> {
    let typed = out.typed();
    let wanted = format!(
        "{}/{}",
        model.provider,
        model.name.as_deref().unwrap_or("<model>")
    );
    settle(model, &typed, ask_provider, |refused| {
        let provider = &refused.provider;
        // A variable answers its own question, so asking would repeat it.
        if !out.can_ask() || in_variable(refused) {
            return Ok(None);
        }
        out.block(Note(sentence!(
            "{} refuses that key.",
            Product::new(provider_name(provider))
        )));
        let key = super::asked_key(out, provider, &wanted)?;
        let key = key.expose_map(|key| key.trim().to_string());
        // What this command asks next, a team's next member, gets this one.
        super::answered::hand(provider, key.duplicate());
        Ok(Some(key))
    })
    .await
}

/// The key to hand a box for `provider`'s `model`: the one here, or one
/// asked for, that the provider takes.
pub(super) async fn there(out: &mut Out, provider: &str, model: &str) -> Result<Secret, Report> {
    let mut there = Model {
        provider: provider.into(),
        api_key: match settings::key_for_provider(provider, None) {
            Some(key) => key,
            None => super::ask_key(out, provider, model)?,
        },
        ..Model::default()
    };
    accepted(out, &mut there).await?;
    Ok(there.api_key)
}

/// Whether `model`'s provider refuses its key: none where it isn't asked
/// ([`asked`](crate::launching::key::asked)). One unreached, limiting or
/// silent is no refusal.
fn ask_provider(model: &Model) -> Option<impl Future<Output = bool> + use<>> {
    let asked = crate::launching::key::asked(model).filter(|_| link_service::managed())?;
    link_fetch::install_crypto_provider();
    Some(async move {
        let answer = async { client::refuses_key(&client::keyed()?, &asked).await };
        matches!(
            tokio::time::timeout(link_agent::constants::KEY_CHECKED, answer).await,
            Ok(Ok(true))
        )
    })
}

/// The key handed on this process's input (`--key-on-stdin`): its first
/// line, refused empty.
pub(super) fn handed_key() -> Result<Secret, Report> {
    use std::io::BufRead;
    let mut line = String::new();
    std::io::stdin()
        .lock()
        .read_line(&mut line)
        .within("reading the key handed on input")?;
    let key = line.trim();
    if key.is_empty() {
        return Err(Report::error(sentence!("No key came on input.")).exit(Exit::Usage));
    }
    Ok(Secret::from(key.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn model(provider: &str, key: &str) -> Model {
        Model {
            provider: provider.into(),
            api_key: key.to_string().into(),
            name: Some("some-model".into()),
            ..Model::default()
        }
    }

    fn typed() -> Command {
        Command::typed(["lnk", "agent", "model", "set", "x"].map(String::from))
    }

    fn refuses_all_but_good(model: &Model) -> Option<std::future::Ready<bool>> {
        Some(std::future::ready(model.api_key.expose() != "sk-good"))
    }

    #[tokio::test]
    async fn a_refused_key_is_asked_for_again_and_never_kept() {
        for provider in link_model_contract::route::PROVIDERS {
            let mut chosen = model(provider, "sk-mistyped");
            let mut answers = ["sk-still-bad", "sk-good"].into_iter();
            settle(&mut chosen, &typed(), refuses_all_but_good, |_| {
                Ok(answers.next().map(|key| key.to_string().into()))
            })
            .await
            .unwrap();
            assert_eq!(chosen.api_key.expose(), "sk-good", "{provider}");
        }
    }

    #[tokio::test]
    async fn with_nobody_to_ask_a_refused_key_fails_and_is_never_shown() {
        for provider in link_model_contract::route::PROVIDERS {
            let mut chosen = model(provider, "sk-mistyped");
            let report = settle(&mut chosen, &typed(), refuses_all_but_good, |_| Ok(None))
                .await
                .unwrap_err();
            let said = format!("{report:?}");
            let variable = link_model_contract::selection::Provider::of_saved(provider)
                .and_then(|p| p.variable())
                .unwrap();
            assert!(said.contains(variable), "{said}");
            assert!(said.contains("model"), "{said}");
            assert!(!said.contains("sk-mistyped"), "{said}");
        }
    }

    #[tokio::test]
    async fn the_same_refused_key_again_is_not_asked_about_twice() {
        let mut chosen = model("anthropic", "sk-in-the-variable");
        let mut asked = 0;
        settle(&mut chosen, &typed(), refuses_all_but_good, |_| {
            asked += 1;
            Ok(Some("sk-in-the-variable".to_string().into()))
        })
        .await
        .unwrap_err();
        assert_eq!(asked, 1);
    }

    #[tokio::test]
    async fn a_key_no_provider_is_asked_of_or_takes_is_left_alone() {
        for answer in [None, Some(false)] {
            let mut chosen = model("openai", "sk-kept");
            settle(
                &mut chosen,
                &typed(),
                |_| answer.map(std::future::ready),
                |_| panic!("asked for another key"),
            )
            .await
            .unwrap();
            assert_eq!(chosen.api_key.expose(), "sk-kept");
        }
    }
}
