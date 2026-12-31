//! Creation keeps model defaults and guest staging isolated.

/// An agent with no model yet starts on the model its own spec names
/// (a readymade team's member), unasked; the supplied spec's comes
/// first, and an agent with a model keeps it.
#[test]
fn a_start_takes_its_own_specs_model_unasked() {
    let spec = |model: &str| -> link_agent_spec::Spec {
        toml::from_str(&format!("[model]\ndefault = \"{model}\"\n")).unwrap()
    };
    let own = spec("local/test-standin");
    let supplied = spec("anthropic/claude-haiku-5-5");
    assert_eq!(
        super::model_default(false, None, Some(&own)).as_deref(),
        Some("local/test-standin")
    );
    assert_eq!(
        super::model_default(false, Some(&supplied), Some(&own)).as_deref(),
        Some("anthropic/claude-haiku-5-5")
    );
    assert_eq!(super::model_default(true, None, Some(&own)), None);
    assert_eq!(
        super::model_default(false, None, Some(&link_agent_spec::Spec::default())),
        None
    );
}
