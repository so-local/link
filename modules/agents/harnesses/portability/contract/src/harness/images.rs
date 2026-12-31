//! Which models are sent images, for a harness that takes a model it
//! doesn't know to read text only.

use std::sync::LazyLock;

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Seeing {
    makers: Vec<String>,
}

static SEEING: LazyLock<Seeing> = LazyLock::new(|| {
    link_files::fs::from_toml(
        include_str!("images.toml"),
        std::path::Path::new("images.toml"),
    )
    .expect("the contract's images.toml")
});

/// Whether model `name` of `provider` sees images: every model its maker
/// has there does. A router's model names its maker first.
pub fn seen_by(provider: &str, name: &str) -> bool {
    let maker = match provider {
        "openrouter" => name.split_once('/').map_or("", |(maker, _)| maker),
        provider => provider,
    };
    SEEING.makers.iter().any(|sees| sees == maker)
}

#[cfg(test)]
mod tests {
    use super::seen_by;

    #[test]
    fn a_model_sees_images_by_its_maker() {
        assert!(seen_by("anthropic", "claude-sonnet-5-6"));
        assert!(seen_by("openrouter", "openai/gpt-6.2-sol"));
        assert!(!seen_by("openrouter", "deepseek/deepseek-v4-pro"));
        assert!(!seen_by("local", "standin"));
    }
}
