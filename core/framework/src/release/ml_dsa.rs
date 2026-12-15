//! A release's second signature, ML-DSA-65 (FIPS 204, post-quantum): the
//! signers' public lines each build trusts ([`TRUSTED_ML_DSA`]), and the
//! check of [`ML_DSA_SIG`] over `SHA256SUMS` ([`verify_ml_dsa`]).

use anyhow::ensure;
use aws_lc_rs::signature;
use base64::Engine;
use link_format::WithinExt;

use super::NAMESPACE;

/// What an ML-DSA-65 signer's public line starts with: `ml-dsa-65 <key>
/// [comment]`, its key base64.
pub const ML_DSA: &str = "ml-dsa-65";

/// A release's ML-DSA-65 signature of `SHA256SUMS`, base64 on one line.
pub const ML_DSA_SIG: &str = "SHA256SUMS.ml-dsa.sig";

/// The ML-DSA-65 public keys in `signers`, each an [`ML_DSA`] line's.
pub fn ml_dsa_keys(signers: &str) -> anyhow::Result<Vec<Vec<u8>>> {
    let mut keys = Vec::new();
    for line in signers.lines().map(str::trim) {
        let mut fields = line.split_whitespace();
        if fields.next() != Some(ML_DSA) {
            continue;
        }
        let key = fields.next().within("an ml-dsa-65 line holds no key")?;
        keys.push(
            base64::engine::general_purpose::STANDARD
                .decode(key)
                .within("an ml-dsa-65 key isn't base64")?,
        );
    }
    Ok(keys)
}

/// What an ML-DSA signature of a release covers: [`NAMESPACE`], a zero
/// byte and `SHA256SUMS`, so it's no signature of anything else.
pub fn ml_dsa_message(sums: &[u8]) -> Vec<u8> {
    [NAMESPACE.as_bytes(), b"\0", sums].concat()
}

/// Checks `text` (an ML-DSA-65 signature, base64) over `sums` against
/// `keys`: it holds when any one of them signed it.
pub fn verify_ml_dsa(sums: &[u8], text: &str, keys: &[Vec<u8>]) -> anyhow::Result<()> {
    let sig = base64::engine::general_purpose::STANDARD
        .decode(text.trim())
        .within("the release's ML-DSA signature is not valid base64")?;
    let message = ml_dsa_message(sums);
    ensure!(
        keys.iter().any(|key| {
            signature::UnparsedPublicKey::new(&signature::ML_DSA_65, key)
                .verify(&message, &sig)
                .is_ok()
        }),
        "the release's ML-DSA signature isn't by a key lnk trusts"
    );
    Ok(())
}

/// Link's signer's ML-DSA-65 half, its [`ML_DSA`] line: what every build
/// that trusts Link's signer trusts beside it.
pub const LINK_ML_DSA: &str = include_str!("../../../../scripts/release/link-ml-dsa");

/// The staging signer's ML-DSA-65 half, read only where a staging build's
/// trust is chosen, as [`super::TRUSTED_SIGNERS`] is.
const STAGING_BUILD_ML_DSA: &str = concat!(
    include_str!("../../../../scripts/release/link-ml-dsa"),
    include_str!("../../../../scripts/release/staging-ml-dsa")
);

/// A dev build's own signer's ML-DSA-65 line, read from `LNK_DEV_ML_DSA`
/// as it's compiled (`lnk bundle create --build dev` sets it, as it sets
/// `LNK_DEV_SIGNER`). A dev build without one doesn't compile.
const DEV_ML_DSA: &str = match (crate::BUILD, option_env!("LNK_DEV_ML_DSA")) {
    (crate::Build::Dev, Some(line)) => ml_dsa_line(line),
    (crate::Build::Dev, None) => panic!(
        "LNK_BUILD=dev needs LNK_DEV_ML_DSA: the ML-DSA line of the signer the dev build is \
         signed with (lnk bundle create --build dev sets it)"
    ),
    _ => "",
};

/// A prod build's signer's ML-DSA-65 line, read from `LNK_PROD_ML_DSA` as
/// it's compiled (`lnk bundle` sets it). A prod build without one doesn't
/// compile, so every released `lnk` requires a release's ML-DSA signature.
const PROD_ML_DSA: &str = match (crate::BUILD, option_env!("LNK_PROD_ML_DSA")) {
    (crate::Build::Prod, Some(line)) => ml_dsa_line(line),
    (crate::Build::Prod, None) => panic!(
        "LNK_BUILD=prod needs LNK_PROD_ML_DSA: the ML-DSA line of the signer the prod build \
         is signed with (lnk bundle sets it)"
    ),
    _ => "",
};

/// `line`, when it's one [`ML_DSA`] line with a key; anything else doesn't
/// compile.
const fn ml_dsa_line(line: &str) -> &str {
    const PREFIX: &[u8] = b"ml-dsa-65 ";
    let bytes = line.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\n' || bytes[i] == b'\r' || (i < PREFIX.len() && bytes[i] != PREFIX[i]) {
            panic!("the build's ML-DSA signer isn't one line: ml-dsa-65 <key> [comment]");
        }
        i += 1;
    }
    if bytes.len() <= PREFIX.len() {
        panic!("the build's ML-DSA signer holds no key");
    }
    line
}

/// The ML-DSA-65 lines this `lnk` trusts, chosen once when it's built as
/// [`super::TRUSTED_SIGNERS`] is: the same signers' post-quantum halves.
pub const TRUSTED_ML_DSA: &str = match crate::BUILD {
    crate::Build::Prod => PROD_ML_DSA,
    crate::Build::Staging => STAGING_BUILD_ML_DSA,
    crate::Build::Dev => DEV_ML_DSA,
    crate::Build::Source => LINK_ML_DSA,
};

#[cfg(test)]
mod tests {
    use super::*;

    /// `packages/test-kit/fixtures/test-release-key.pub`, a key used only in tests.
    const TEST_SIGNERS: &str = "link-release namespaces=\"link-release\" ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIH9+OiZ/SeNGnTeS94BYhtoALcCIHMNqITeJujSzZeHW test\n";
    const MESSAGE: &[u8] = b"SHA-256 checksums\n";

    /// The tests' ML-DSA-65 key's line, and a signature of `sums` by it.
    fn ml_dsa_signed(sums: &[u8]) -> (String, String) {
        let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../packages/test-kit/fixtures");
        let text = std::fs::read_to_string(fixtures.join("test-release-ml-dsa-secret")).unwrap();
        let body: String = text.lines().filter(|l| !l.starts_with("-----")).collect();
        let seed = base64::engine::general_purpose::STANDARD
            .decode(body)
            .unwrap();
        let pair =
            signature::PqdsaKeyPair::from_seed(&signature::ML_DSA_65_SIGNING, &seed).unwrap();
        let mut sig = vec![0; signature::ML_DSA_65_SIGNING.signature_len()];
        let len = pair.sign(&ml_dsa_message(sums), &mut sig).unwrap();
        let line = std::fs::read_to_string(fixtures.join("test-release-ml-dsa")).unwrap();
        (
            line,
            base64::engine::general_purpose::STANDARD.encode(&sig[..len]),
        )
    }

    /// A release's ML-DSA-65 signature holds over its own `SHA256SUMS`, by
    /// a trusted key, and nothing else does: an edited list, another key,
    /// or what isn't a signature.
    #[test]
    fn an_ml_dsa_signature_holds_only_over_its_sums_by_a_trusted_key() {
        let (line, sig) = ml_dsa_signed(MESSAGE);
        let keys = ml_dsa_keys(&format!("{TEST_SIGNERS}{line}")).unwrap();
        assert_eq!(keys.len(), 1);
        verify_ml_dsa(MESSAGE, &sig, &keys).unwrap();
        let err = verify_ml_dsa(b"SHA-256 checksums (edited)\n", &sig, &keys).unwrap_err();
        assert!(
            err.to_string().contains("isn't by a key lnk trusts"),
            "{err}"
        );
        let other = signature::PqdsaKeyPair::generate(&signature::ML_DSA_65_SIGNING).unwrap();
        let other = vec![signature::KeyPair::public_key(&other).as_ref().to_vec()];
        assert!(verify_ml_dsa(MESSAGE, &sig, &other).is_err());
        assert!(verify_ml_dsa(MESSAGE, "garbage", &keys).is_err());
        assert!(verify_ml_dsa(MESSAGE, "", &keys).is_err());
        assert!(ml_dsa_keys(TEST_SIGNERS).unwrap().is_empty());
    }

    /// A release is installed only with its ML-DSA-65 signature where its
    /// trust names an ML-DSA key, and with its Ed25519 one alone where it
    /// names none (an outside module's).
    #[tokio::test]
    async fn a_release_needs_its_ml_dsa_signature_where_its_trust_names_one() {
        let Some(releases) = link_test_kit::release::serve("release-ml-dsa", &[]) else {
            return;
        };
        let base = format!("{}/latest/download", releases.url);
        let both = std::fs::read_to_string(&releases.signers).unwrap();
        assert!(!ml_dsa_keys(&both).unwrap().is_empty());
        super::super::Release::fetch(&base, &both).await.unwrap();
        let ed25519: String = both
            .lines()
            .filter(|l| !l.starts_with(ML_DSA))
            .collect::<Vec<_>>()
            .join("\n");
        std::fs::remove_file(releases.root.join("latest/download").join(ML_DSA_SIG)).unwrap();
        let err = super::super::Release::fetch(&base, &both)
            .await
            .err()
            .unwrap();
        assert!(
            format!("{err:#}").contains("no ML-DSA signature"),
            "{err:#}"
        );
        super::super::Release::fetch(&base, &ed25519).await.unwrap();
    }
}
