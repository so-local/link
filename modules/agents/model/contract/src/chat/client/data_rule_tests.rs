//! What the owner's data rule lets reach a direct provider, asked of the
//! client itself, in a process of its own: the rule is read from its home.

use super::*;

/// Runs the calling test again alone, over a home of its own; true in
/// that run.
fn own_home() -> bool {
    const FIXTURE: &str = "LNK_TEST_DATA_RULE_FIXTURE";
    if std::env::var_os(FIXTURE).is_some() {
        return true;
    }
    let home = link_test_kit::TempDir::new("data-rule");
    let test = std::thread::current();
    let log = home.join("fixture.log");
    let mut command =
        link_test_kit::process::rerun(test.name().expect("a named test"), &home, &log).unwrap();
    command.env(FIXTURE, "1");
    let run = link_test_kit::ChildGroup::spawn(&mut command).unwrap();
    let status = link_test_kit::eventually(
        "the data rule's fixture",
        std::time::Duration::from_secs(30),
        || run.try_status().unwrap(),
    );
    assert!(
        status.success(),
        "{status}\n{}",
        link_test_kit::process::rerun_said(&log)
    );
    false
}

fn write(path: std::path::PathBuf, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

/// The owner's policy, its `[filter]` holding `filter`.
fn rule(filter: &str) {
    write(
        link_files::layout::Hidden::ModelPolicy.try_path().unwrap(),
        &format!("schema = 1\n[filter]\n{filter}\n"),
    );
}

/// What a chat with `provider` at `base_url` comes to.
async fn chat(provider: &str, base_url: Option<&str>) -> anyhow::Result<Answered> {
    chat_under(provider, base_url, None).await
}

/// [`chat`], asking for the data rule `data` itself.
async fn chat_under(
    provider: &str,
    base_url: Option<&str>,
    data: Option<crate::policy::Data>,
) -> anyhow::Result<Answered> {
    let messages = [Message {
        role: "user".into(),
        text: "Reply with exactly: here.".into(),
        ..Message::default()
    }];
    let prompt = Prompt {
        system: "s",
        messages: &messages,
        tools: &[],
        answer: 1000,
        window: 10_000,
        price: None,
        above: &[],
        thinking: Think::default(),
        fast: false,
        chat: None,
        spans: &[],
        parent: None,
        cache: Cache::Unasked,
        offers: &[],
        data,
    };
    let model = Model {
        provider: provider.into(),
        name: Some("m".into()),
        base_url: base_url.map(str::to_string),
        ..Model::default()
    };
    let (sender, _said) = mpsc::channel(32);
    let (_cancel, cancelled) = tokio::sync::watch::channel(false);
    link_fetch::install_crypto_provider();
    let client = reqwest::Client::new();
    answer(&client, &model, &prompt, &sender, false, cancelled).await
}

async fn refused(provider: &str, base_url: Option<&str>) -> String {
    let err = chat(provider, base_url).await.unwrap_err();
    assert!(err.is::<NoHost>(), "{provider}: {err:#}");
    err.to_string()
}

/// Both providers are stood in for here, so a prompt that passes the rule
/// is answered with no network. What leaves the machine is left out: a
/// refusal comes before either would be asked.
#[tokio::test]
async fn a_direct_provider_that_keeps_prompts_is_refused_until_its_agreement_is_confirmed() {
    if !own_home() {
        return;
    }
    write(
        link_files::layout::Home::Models.path(),
        "[[provider]]\nname = \"anthropic\"\nkind = \"stand-in\"\n\
         [[provider]]\nname = \"openai\"\nkind = \"stand-in\"\n",
    );
    // Every other rule sends as it did, no rule set among them.
    for provider in ["anthropic", "openai"] {
        chat(provider, None).await.unwrap();
        for data in ["no_training", "training_allowed"] {
            rule(&format!("data = \"{data}\""));
            chat(provider, None).await.unwrap();
        }
        std::fs::remove_file(link_files::layout::Hidden::ModelPolicy.try_path().unwrap()).unwrap();
    }
    rule("data = \"zero_retention\"");
    for provider in ["anthropic", "openai"] {
        let said = refused(provider, None).await;
        for part in [provider, "zero_retention", "OpenRouter"] {
            assert!(said.contains(part), "{provider}: {said}");
        }
    }
    // A voice note is a prompt too.
    let voice = Media::new("audio/ogg", None, b"OggS".to_vec()).unwrap();
    let model = Model {
        provider: "openai".into(),
        ..Model::default()
    };
    let unheard = heard::heard(&reqwest::Client::new(), &model, "whisper-1", &voice).await;
    assert!(unheard.unwrap_err().is::<NoHost>());
    // An address Link has not read the terms of can't be known to keep it.
    let said = refused("openai", Some("https://gw.example/v1")).await;
    assert!(said.contains("gw.example"), "{said}");
    // Nothing leaves for a model here: it's asked, and isn't there.
    let port = link_test_kit::Held::loopback().address().port();
    let here = chat("local", Some(&format!("http://127.0.0.1:{port}"))).await;
    assert!(!here.unwrap_err().is::<NoHost>());
    // An agreement holds for its own service alone.
    rule("data = \"zero_retention\"\nzero_retention_agreements = [\"anthropic\"]");
    chat("anthropic", None).await.unwrap();
    refused("openai", None).await;
    rule("data = \"zero_retention\"\nzero_retention_agreements = [\"openai\"]");
    chat("openai", None).await.unwrap();
    refused("anthropic", None).await;
    // A gateway is confirmed by its host, as is the address of a provider
    // that a module adds; nothing is asked of either here.
    let added = crate::providers::provided()[0].as_str();
    let declared = crate::providers::Declared {
        account_url: None,
        title: "Example Models".into(),
        base_url: "https://models.gw.example/v1".into(),
        speaks: "openai".into(),
        key_prefix: "ex_key_".into(),
    };
    assert!(crate::providers::declare(crate::providers::Providers {
        provider: [(added.to_string(), declared)].into(),
    }));
    let at = |provider: &str, base_url: Option<&str>| {
        let model = Model {
            provider: provider.into(),
            base_url: base_url.map(str::to_string),
            ..Model::default()
        };
        data_rule(&model, None)
    };
    let gateway = Some("https://gw.example/v1");
    for (host, gateway_sent) in [("gw.example", true), ("models.gw.example", false)] {
        rule(&format!(
            "data = \"zero_retention\"\nzero_retention_agreements = [\"{host}\"]"
        ));
        assert_eq!(at("openai", gateway).is_ok(), gateway_sent, "{host}");
        assert_eq!(at(added, None).is_ok(), !gateway_sent, "{host}");
    }
}

/// A request that asks for `zero_retention` is refused by a direct
/// provider that keeps prompts, though the owner's rule would send it, and
/// a looser one never loosens the owner's.
#[tokio::test]
async fn a_direct_provider_is_judged_by_the_requests_rule_where_its_stricter() {
    use crate::policy::Data::{NoTraining, TrainingAllowed, ZeroRetention};
    if !own_home() {
        return;
    }
    write(
        link_files::layout::Home::Models.path(),
        "[[provider]]\nname = \"anthropic\"\nkind = \"stand-in\"\n",
    );
    for owner in ["no_training", "training_allowed"] {
        rule(&format!("data = \"{owner}\""));
        for asked in [None, Some(NoTraining), Some(TrainingAllowed)] {
            chat_under("anthropic", None, asked).await.unwrap();
        }
        let strict = chat_under("anthropic", None, Some(ZeroRetention)).await;
        let err = strict.unwrap_err();
        assert!(err.is::<NoHost>(), "{owner}: {err:#}");
        let said = err.to_string();
        assert!(said.contains("asked for zero_retention"), "{said}");
    }
    rule("data = \"no_training\"\nzero_retention_agreements = [\"anthropic\"]");
    let agreed = chat_under("anthropic", None, Some(ZeroRetention)).await;
    agreed.unwrap();
    rule("data = \"zero_retention\"");
    let loosened = chat_under("anthropic", None, Some(TrainingAllowed)).await;
    assert!(loosened.unwrap_err().is::<NoHost>());
}
