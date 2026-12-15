//! Embeds the module's declarations, and writes its command line, output
//! types and the call a model makes from them.

fn main() -> anyhow::Result<()> {
    link_component_build::embed();
    let manifest = std::path::PathBuf::from(std::env::var("CARGO_MANIFEST_DIR")?);
    let out = std::path::PathBuf::from(std::env::var("OUT_DIR")?);
    link_actions_build::write(
        &manifest,
        &out.join("declared.rs"),
        link_actions_build::Parts::Program,
    )?;
    // The one call a model makes, as `serve` offers it.
    link_actions_build::write_tools(&manifest, &out.join("tools.json"))
}
