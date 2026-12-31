//! Checks both of a signer's secrets without building a bundle, as
//! `.github/workflows/check-signer.yml` does: signs a list of nothing as
//! sealing does, which checks each signature against the lines committed
//! for the signer.
//!
//! ```sh
//! cargo run -p link-bundle --example check-signer -- link <secret> <ml-dsa-secret> <folder>
//! ```
//!
//! It keeps and prints nothing of either secret.

use std::path::{Path, PathBuf};

#[derive(clap::Parser)]
struct Cli {
    signer: String,
    secret: PathBuf,
    ml_dsa_secret: PathBuf,
    /// An empty folder to sign in.
    folder: PathBuf,
}

fn main() -> anyhow::Result<()> {
    let cli: Cli = link_spec::entry::plain();
    let signer = link_bundle::seal::Signer::read(&cli.signer, Path::new("."))?;
    std::fs::write(cli.folder.join("SHA256SUMS"), "")?;
    // `ssh-keygen` runs in the folder it signs in.
    let whole = |path: PathBuf| std::path::absolute(path);
    link_bundle::seal::sign(
        &cli.folder,
        &signer,
        &whole(cli.secret)?,
        &whole(cli.ml_dsa_secret)?,
    )?;
    println!("Both secrets sign as {} is trusted to.", signer.name);
    Ok(())
}
