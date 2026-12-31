//! The provider tests declare as a module would.

/// A provider a module adds, declared for this test process as a fixture
/// under the name only a module provides (`link`), the module's answer
/// never asked.
pub(crate) fn example_models() -> &'static link_model_contract::providers::Declared {
    use link_model_contract::providers::{Declared, Providers, declare, declared};
    use link_model_contract::route::account::AccountUrl;
    declare(Providers {
        provider: std::collections::BTreeMap::from([(
            "link".into(),
            Declared {
                title: "Example Models".into(),
                base_url: "https://models.gw.example/v1".into(),
                speaks: "openai".into(),
                key_prefix: "ex_key_".into(),
                account_url: AccountUrl::new("https://models.gw.example/more").ok(),
            },
        )]),
    });
    declared("link").expect("the example provider is declared")
}
