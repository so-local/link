/// OpenRouter's catalogue, the source of its native model spellings.
pub(super) const ROUTER_MODELS: &str = "https://openrouter.ai/api/v1/models";

/// Each provider's own host. A host under it, such as a region's, is the
/// provider's too.
pub(super) const PROVIDER_HOSTS: &[(&str, &str)] = &[
    ("anthropic", "api.anthropic.com"),
    ("openai", "api.openai.com"),
    ("openrouter", "openrouter.ai"),
];
