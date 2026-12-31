//! Sealing a bundle: its `install.sh`, `VERSION`, `COMMIT` and
//! `ADVISORIES.toml`, the sums of every file, and their two signatures,
//! Ed25519 (`SHA256SUMS.sig`) and ML-DSA-65 (`SHA256SUMS.ml-dsa.sig`, post-
//! quantum), each checked against the signer it was made for before
//! anything leaves the machine.

use std::path::{Path, PathBuf};

use anyhow::{Context, bail, ensure};

use link_core::release;

use crate::NAMESPACE;
use crate::cli::Build;
use crate::constants::{LINK, STAGING};

/// A signer: its allowed-signers lines and its ML-DSA-65 lines, where
/// they came from, and where its secrets are kept when the Safe keeps
/// them.
pub struct Signer {
    pub name: String,
    /// Its Ed25519 allowed-signers lines, which `ssh-keygen` reads.
    pub lines: String,
    /// Its ML-DSA-65 lines (`ml-dsa-65 <key> <name>`), which `lnk` reads.
    pub ml_dsa: String,
    /// `~/.lnk/safe/bundles/signers/<name>/secret`, for a signer named
    /// rather than given as a file.
    pub secret: Option<PathBuf>,
    /// `~/.lnk/safe/bundles/signers/<name>/ml-dsa-secret`, its ML-DSA-65
    /// half's, beside [`Signer::secret`].
    pub ml_dsa_secret: Option<PathBuf>,
    /// Whether this run made it.
    pub made: bool,
}

/// The folder a named signer is kept in: `~/.lnk/safe/bundles/signers/<name>`.
pub fn signer_dir(name: &str) -> anyhow::Result<PathBuf> {
    Ok(link_files::layout::Hidden::BundleSigners
        .try_path()?
        .join(name))
}

/// A name a signer is kept by: lowercase letters, digits and dashes.
fn a_name(named: &str) -> bool {
    !named.is_empty()
        && named
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

impl Signer {
    /// `link` and `staging` are Link's own signers, their public lines
    /// from the public source's `scripts/release/`. Any other name is a
    /// signer kept in the Safe, made there on first use. Anything else is
    /// a signers file, holding its ML-DSA-65 lines beside its allowed-
    /// signers lines. A named signer's secrets are kept beside it, so
    /// `--signing-secret` and `--ml-dsa-secret` are needed only for a
    /// file.
    pub fn read(named: &str, public: &Path) -> anyhow::Result<Self> {
        Self::read_given(named, public, None, None)
    }

    /// [`Signer::read`], with the secret a variable gave (`given`): a
    /// signer of your own that isn't kept here is that secret's, its one
    /// line made from its public half, and nothing is kept in the Safe.
    pub fn read_given(
        named: &str,
        public: &Path,
        given: Option<&link_secretive::openssh::Key>,
        given_ml_dsa: Option<&Path>,
    ) -> anyhow::Result<Self> {
        let (paths, dir, made) = match named {
            LINK | STAGING => (
                vec![
                    public.join(format!("scripts/release/{named}-signers")),
                    public.join(format!("scripts/release/{named}-ml-dsa")),
                ],
                Some(signer_dir(named)?),
                false,
            ),
            name if a_name(name) => {
                let dir = signer_dir(name)?;
                let kept = dir.join("signers").exists();
                if let (false, Some(key)) = (kept, given) {
                    // A signer given whole is kept nowhere: both its lines
                    // come from the halves given, its ML-DSA-65 one from
                    // `--ml-dsa-secret` when that's given too.
                    let mut line = format!(
                        "{NAMESPACE} namespaces=\"{NAMESPACE}\" {} {name}\n",
                        key.public()?
                    );
                    if let Some(path) = given_ml_dsa {
                        line.push_str(&ml_dsa_line(path, name)?);
                    }
                    return Self::of_lines(named, line, None, false, &dir.join("signers"));
                }
                if !kept {
                    make(name, &dir)?;
                } else if !dir.join(ML_DSA).exists() {
                    make_ml_dsa(name, &dir)?;
                }
                (
                    vec![dir.join("signers"), dir.join(ML_DSA)],
                    Some(dir),
                    !kept,
                )
            }
            other => (vec![PathBuf::from(other)], None, false),
        };
        let mut text = String::new();
        for path in &paths {
            text.push_str(
                &std::fs::read_to_string(path)
                    .with_context(|| format!("reading the signers {}", path.display()))?,
            );
            text.push('\n');
        }
        Self::of_lines(named, text, dir, made, &paths[0])
    }

    /// A signer named `named`, of the signers `text` read from `path`
    /// (its allowed-signers lines and ML-DSA-65 lines), its secrets kept
    /// in `dir`, checked.
    fn of_lines(
        named: &str,
        text: String,
        dir: Option<PathBuf>,
        made: bool,
        path: &Path,
    ) -> anyhow::Result<Self> {
        let kept: Vec<&str> = text
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty() && !l.starts_with('#'))
            .collect();
        let ml_dsa: String = kept
            .iter()
            .filter(|l| l.starts_with(release::ML_DSA))
            .map(|l| format!("{l}\n"))
            .collect();
        let lines: String = kept
            .iter()
            .filter(|l| !l.starts_with(release::ML_DSA))
            .map(|l| format!("{l}\n"))
            .collect();
        release::ml_dsa_keys(&ml_dsa)
            .with_context(|| format!("the ML-DSA lines of {}", path.display()))?;
        link_core::release::signer_keys(&lines)
            .with_context(|| format!("{} holds no Ed25519 signer", path.display()))?;
        ensure!(
            !lines.contains('\''),
            "{} holds a ', which install.sh can't hold",
            path.display()
        );
        Ok(Signer {
            name: named.to_string(),
            lines,
            ml_dsa,
            secret: dir.as_ref().map(|d| d.join("secret")),
            ml_dsa_secret: dir.as_ref().map(|d| d.join(ML_DSA_SECRET)),
            made,
        })
    }

    /// Whether it's one of Link's own signers, whose public line is
    /// committed and whose secret only Link's CI holds.
    pub fn links(&self) -> bool {
        [LINK, STAGING].contains(&self.name.as_str())
    }

    /// Its one line, as a dev or prod build's `lnk` is compiled to trust it.
    pub fn own_line(&self) -> anyhow::Result<&str> {
        let mut lines = self.lines.lines();
        let (Some(line), None) = (lines.next(), lines.next()) else {
            bail!("a dev or prod build's signer is one line, its own");
        };
        ensure!(
            line.starts_with("link-release namespaces=\"link-release\" ssh-ed25519 "),
            "a dev or prod build's signer reads link-release namespaces=\"link-release\" ssh-ed25519 <key> <name>"
        );
        Ok(line)
    }

    /// Its one ML-DSA-65 line, as a dev or prod build's `lnk` is compiled
    /// to trust it beside [`Signer::own_line`].
    pub fn own_ml_dsa(&self) -> anyhow::Result<&str> {
        let mut lines = self.ml_dsa.lines();
        let (Some(line), None) = (lines.next(), lines.next()) else {
            return Err(link_format::refused(anyhow::anyhow!(
                "signer {} has no one ML-DSA line: lnk bundle signer create {} makes its ML-DSA half",
                self.name,
                self.name
            )));
        };
        Ok(line)
    }
}

/// Where a signer's ML-DSA-65 line is kept, beside its `signers`.
const ML_DSA: &str = "ml-dsa";

/// Where a signer's ML-DSA-65 secret is kept, beside its `secret`.
pub const ML_DSA_SECRET: &str = "ml-dsa-secret";

/// What an ML-DSA-65 secret's text is: its 32-byte seed, base64, between
/// these two lines.
const SEED_BEGIN: &str = "-----BEGIN LINK ML-DSA-65 SEED-----";
const SEED_END: &str = "-----END LINK ML-DSA-65 SEED-----";

/// A signer kept in the Safe, as `lnk bundle signer show` shows it: its
/// folder, its allowed-signers file and the one line in it, and its
/// ML-DSA-65 line's file and line.
pub struct Kept {
    pub name: String,
    pub folder: PathBuf,
    pub signers: PathBuf,
    pub line: String,
    pub ml_dsa: PathBuf,
    pub ml_dsa_line: String,
}

/// Refuses a name no signer of your own is kept by: one not a signer's
/// name, or one of Link's own, whose lines are the public source's.
fn own_name(name: &str) -> anyhow::Result<()> {
    ensure!(
        a_name(name),
        "{name:?} isn't a signer's name: lowercase letters, digits and dashes"
    );
    ensure!(
        ![LINK, STAGING].contains(&name),
        "{name} is Link's own signer, its line in the public source's scripts/release/{name}-signers"
    );
    Ok(())
}

/// The signer of your own kept as `name`: an error when none is.
pub fn kept(name: &str) -> anyhow::Result<Kept> {
    own_name(name)?;
    let folder = signer_dir(name)?;
    let signers = folder.join("signers");
    if !signers.is_file() {
        return Err(link_format::refused(anyhow::anyhow!(
            "no signer {name} is kept in {}: lnk bundle signer create {name} makes it",
            folder.display()
        )));
    }
    let signer = Signer::read(name, Path::new("."))?;
    let line = signer.own_line()?.to_string();
    let ml_dsa_line = signer.own_ml_dsa()?.to_string();
    Ok(Kept {
        name: name.to_string(),
        ml_dsa: folder.join(ML_DSA),
        folder,
        signers,
        line,
        ml_dsa_line,
    })
}

/// Makes the signer of your own `name`, refused when one is kept already.
/// For Link's own signers, `link` and `staging`, whose Ed25519 lines are
/// committed, it makes the ML-DSA-65 half alone, in its folder here,
/// refused when one is kept already: its line goes in the public
/// source's `scripts/release/<name>-ml-dsa` and its secret in the signing
/// environment.
pub fn create(name: &str) -> anyhow::Result<Kept> {
    if [LINK, STAGING].contains(&name) {
        let folder = signer_dir(name)?;
        if folder.join(ML_DSA).exists() {
            return Err(link_format::refused(anyhow::anyhow!(
                "{name}'s ML-DSA half is kept already, in {}",
                folder.display()
            )));
        }
        make_ml_dsa(name, &folder)?;
        let ml_dsa = folder.join(ML_DSA);
        let ml_dsa_line = std::fs::read_to_string(&ml_dsa)?.trim().to_string();
        return Ok(Kept {
            name: name.to_string(),
            signers: PathBuf::from(format!("scripts/release/{name}-signers")),
            line: match name {
                LINK => release::LINK_SIGNER.trim().to_string(),
                _ => String::new(),
            },
            folder,
            ml_dsa,
            ml_dsa_line,
        });
    }
    own_name(name)?;
    let folder = signer_dir(name)?;
    if folder.join("signers").exists() {
        return Err(link_format::refused(anyhow::anyhow!(
            "a signer {name} is kept already, in {}: lnk bundle signer show {name}",
            folder.display()
        )));
    }
    make(name, &folder)?;
    kept(name)
}

/// A new signer kept in `dir`: its Ed25519 secret, which only its owner
/// reads, its ML-DSA-65 half ([`make_ml_dsa`]), and its one allowed-
/// signers line, written last, so a signer is kept once its line is. What
/// an interrupted run left before it, a secret nothing trusts yet, is
/// removed and the signer made again.
fn make(name: &str, dir: &Path) -> anyhow::Result<()> {
    std::fs::create_dir_all(dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
    }
    let secret = dir.join("secret");
    for left in [secret.clone(), dir.join("secret.pub")] {
        match std::fs::remove_file(&left) {
            Err(err) if err.kind() != std::io::ErrorKind::NotFound => {
                return Err(err).with_context(|| format!("removing {}", left.display()));
            }
            _ => {}
        }
    }
    crate::run(
        "ssh-keygen",
        &[
            "-q",
            "-t",
            "ed25519",
            "-N",
            "",
            "-C",
            &format!("lnk-bundle-{name}"),
            "-f",
            &secret.to_string_lossy(),
        ],
        dir,
    )
    .context("making the signer")?;
    let public = std::fs::read_to_string(dir.join("secret.pub"))?;
    let key: Vec<&str> = public.split_whitespace().take(2).collect();
    ensure!(key.len() == 2, "ssh-keygen wrote no public half");
    std::fs::remove_file(dir.join("secret.pub"))?;
    make_ml_dsa(name, dir)?;
    let partial = dir.join("signers.partial");
    std::fs::write(
        &partial,
        format!(
            "{NAMESPACE} namespaces=\"{NAMESPACE}\" {} {} {name}\n",
            key[0], key[1]
        ),
    )?;
    std::fs::rename(&partial, dir.join("signers"))?;
    Ok(())
}

/// A signer's ML-DSA-65 half kept in `dir`: its seed in
/// [`ML_DSA_SECRET`], which only its owner reads, then its public line in
/// [`ML_DSA`], written last.
fn make_ml_dsa(name: &str, dir: &Path) -> anyhow::Result<()> {
    use aws_lc_rs::signature::KeyPair;
    let pair =
        aws_lc_rs::signature::PqdsaKeyPair::generate(&aws_lc_rs::signature::ML_DSA_65_SIGNING)
            .map_err(|_| anyhow::anyhow!("making an ML-DSA-65 key"))?;
    let seed = pair
        .seed()
        .map_err(|_| anyhow::anyhow!("reading an ML-DSA-65 key's seed"))?;
    let b64 = base64::engine::general_purpose::STANDARD;
    let secret = link_secretive::Secret::new(format!(
        "{SEED_BEGIN}\n{}\n{SEED_END}\n",
        base64::Engine::encode(&b64, seed.as_ref())
    ));
    link_files::write_private(&dir.join(ML_DSA_SECRET), secret.expose().as_bytes())
        .context("keeping the ML-DSA secret")?;
    let public = base64::Engine::encode(&b64, pair.public_key().as_ref());
    let partial = dir.join("ml-dsa.partial");
    std::fs::write(&partial, format!("{} {public} {name}\n", release::ML_DSA))?;
    std::fs::rename(&partial, dir.join(ML_DSA))?;
    Ok(())
}

/// The ML-DSA-65 line, `ml-dsa-65 <key> <name>`, that trusts the key an
/// [`ML_DSA_SECRET`] file holds.
fn ml_dsa_line(path: &Path, name: &str) -> anyhow::Result<String> {
    use aws_lc_rs::signature::KeyPair;
    let pair = ml_dsa_pair(path)?;
    let public = base64::Engine::encode(
        &base64::engine::general_purpose::STANDARD,
        pair.public_key().as_ref(),
    );
    Ok(format!("{} {public} {name}\n", release::ML_DSA))
}

/// The ML-DSA-65 key an [`ML_DSA_SECRET`] file holds.
fn ml_dsa_pair(path: &Path) -> anyhow::Result<aws_lc_rs::signature::PqdsaKeyPair> {
    private_file(path, "ML-DSA secret")?;
    let text = link_secretive::Secret::new(
        std::fs::read_to_string(path)
            .with_context(|| format!("reading the ML-DSA secret {}", path.display()))?,
    );
    let body: String = {
        let lines: Vec<&str> = text.expose().lines().map(str::trim).collect();
        ensure!(
            lines.first() == Some(&SEED_BEGIN) && lines.last() == Some(&SEED_END),
            "the ML-DSA secret {} isn't one: it starts {SEED_BEGIN} and ends {SEED_END}",
            path.display()
        );
        lines[1..lines.len() - 1].concat()
    };
    let seed = link_secretive::Secret::new(
        base64::Engine::decode(&base64::engine::general_purpose::STANDARD, body)
            .with_context(|| format!("the ML-DSA secret {} isn't base64", path.display()))?,
    );
    aws_lc_rs::signature::PqdsaKeyPair::from_seed(
        &aws_lc_rs::signature::ML_DSA_65_SIGNING,
        seed.expose(),
    )
    .map_err(|_| {
        anyhow::anyhow!(
            "the ML-DSA secret {} holds no ML-DSA-65 seed",
            path.display()
        )
    })
}

/// Which signer each build may be signed by: staging by the staging
/// signer its own source names in `scripts/release/staging-signers`,
/// which its `lnk` is compiled to trust, by whatever name it's kept here
/// (a source of your own may name a signer of yours there); a dev build by a signer of your own, neither Link's nor
/// the staging signer, so no released or staging `lnk` installs it; a prod
/// build by any but the staging signer, Link's for Link's public release.
pub fn check_signer(build: Build, signer: &Signer, public: &Path) -> anyhow::Result<()> {
    // Link's own keys, none where a file holds none yet (the staging
    // signer before it's made).
    let keys = |named: &str| -> anyhow::Result<Vec<[u8; 32]>> {
        let file = public.join(format!("scripts/release/{named}-signers"));
        let text = std::fs::read_to_string(&file)
            .with_context(|| format!("reading {}", file.display()))?;
        if !text
            .lines()
            .any(|l| l.contains("ssh-ed25519 ") && !l.trim_start().starts_with('#'))
        {
            return Ok(Vec::new());
        }
        link_core::release::signer_keys(&text)
    };
    let own = link_core::release::signer_keys(&signer.lines)?;
    let none_of = |link: Vec<[u8; 32]>| own.iter().all(|k| !link.contains(k));
    match build {
        Build::Staging => {
            let staging = keys(STAGING)?;
            ensure!(
                signer.name == STAGING || own.iter().all(|k| staging.contains(k)),
                "a staging build is signed by the staging signer its source's scripts/release/staging-signers names: --signer {STAGING}"
            );
        }
        Build::Dev => ensure!(
            none_of(keys(LINK)?.into_iter().chain(keys(STAGING)?).collect()),
            "a dev build is signed by a signer of your own, never Link's or the staging signer"
        ),
        Build::Prod => ensure!(
            none_of(keys(STAGING)?),
            "a prod build is never signed by the staging signer: --signer {LINK} for Link's, or one of your own"
        ),
    }
    Ok(())
}

/// What a sealed bundle says beside its programs.
pub struct Seal<'a> {
    pub version: &'a str,
    pub releases: Option<&'a str>,
    pub commit: &'a str,
    pub public: &'a Path,
    pub signer: &'a Signer,
    pub secret: &'a Path,
    /// Its ML-DSA-65 secret ([`ML_DSA_SECRET`]).
    pub ml_dsa_secret: &'a Path,
    pub files: &'a [PathBuf],
}

/// Seals the programs in `dist`: writes the release's own files, sums
/// every file and signs the sums with `seal.secret`, checked against
/// `seal.signer`.
pub fn seal(dist: &Path, seal: &Seal) -> anyhow::Result<()> {
    if let Some(source) = seal.releases {
        source
            .parse::<release::Source>()
            .map_err(anyhow::Error::msg)?;
        ensure!(
            !source.contains(['\'', '\n', '\r']),
            "a release source contains a quote or a line break"
        );
    }
    let install = std::fs::read_to_string(seal.public.join("core/cli/install.sh"))
        .context("reading core/cli/install.sh")?;
    let mut replaced = 0;
    let install: String = install
        .lines()
        .map(|line| {
            if line.starts_with("RELEASE_SIGNERS=") {
                replaced += 1;
                format!("RELEASE_SIGNERS='{}'", seal.signer.lines.trim_end())
            } else if line == "MIN_VERSION=''" {
                format!("MIN_VERSION='{}'", seal.version)
            } else if let Some(source) = seal.releases
                && line.starts_with("RELEASES=")
            {
                format!("RELEASES='{source}'")
            } else if line.trim() == "version=${LNK_VERSION:-latest}" && seal.releases.is_some() {
                format!("    version=${{LNK_VERSION:-{}}}", seal.version)
            } else {
                line.to_string()
            }
        })
        .map(|l| l + "\n")
        .collect();
    ensure!(
        replaced == 1,
        "install.sh has no one RELEASE_SIGNERS line to replace"
    );
    let write = |name: &str, text: &[u8]| -> anyhow::Result<()> {
        let path = dist.join(name);
        ensure!(
            !path.exists(),
            "{name} is made by sealing, and a bundle already holds one"
        );
        std::fs::write(&path, text).with_context(|| format!("writing {}", path.display()))
    };
    write("install.sh", install.as_bytes())?;
    write("VERSION", format!("{}\n", seal.version).as_bytes())?;
    write("COMMIT", format!("{}\n", seal.commit).as_bytes())?;
    write(
        "ADVISORIES.toml",
        &std::fs::read(seal.public.join("scripts/release/advisories.toml"))
            .context("reading scripts/release/advisories.toml")?,
    )?;
    for file in seal.files {
        let name = file
            .file_name()
            .with_context(|| format!("{} names no file", file.display()))?
            .to_string_lossy();
        write(
            &name,
            &std::fs::read(file).with_context(|| format!("reading {}", file.display()))?,
        )?;
    }
    let mut sums = String::new();
    for name in crate::files(dist)? {
        let sum = link_digest::sha256_of(std::fs::File::open(dist.join(&name))?)?;
        sums.push_str(&format!("{sum}  {name}\n"));
    }
    std::fs::write(dist.join("SHA256SUMS"), &sums)?;
    sign(dist, seal.signer, seal.secret, seal.ml_dsa_secret)
}

/// Signs `dist`'s `SHA256SUMS` with both halves of a signer, its Ed25519
/// `secret` and its ML-DSA-65 `ml_dsa_secret`, each signature checked
/// against `signer`'s own lines.
pub fn sign(
    dist: &Path,
    signer: &Signer,
    secret: &Path,
    ml_dsa_secret: &Path,
) -> anyhow::Result<()> {
    private(secret)?;
    crate::run(
        "ssh-keygen",
        &[
            "-q",
            "-Y",
            "sign",
            "-n",
            NAMESPACE,
            "-f",
            &secret.to_string_lossy(),
            "SHA256SUMS",
        ],
        dist,
    )
    .context("signing SHA256SUMS")?;
    let sums = std::fs::read(dist.join("SHA256SUMS"))?;
    let signature = std::fs::read_to_string(dist.join("SHA256SUMS.sig"))?;
    let keys = link_core::release::signer_keys(&signer.lines)?;
    link_core::release::verify(&sums, &signature, &keys).with_context(|| {
        format!(
            "{} didn't sign it as the signer {} expects",
            secret.display(),
            signer.name
        )
    })?;
    let pair = ml_dsa_pair(ml_dsa_secret)?;
    let mut sig = vec![0; aws_lc_rs::signature::ML_DSA_65_SIGNING.signature_len()];
    let len = pair
        .sign(&release::ml_dsa_message(&sums), &mut sig)
        .map_err(|_| anyhow::anyhow!("signing SHA256SUMS with ML-DSA-65"))?;
    let text = base64::Engine::encode(&base64::engine::general_purpose::STANDARD, &sig[..len]);
    std::fs::write(dist.join(release::ML_DSA_SIG), format!("{text}\n"))?;
    let post_quantum = release::ml_dsa_keys(&signer.ml_dsa)?;
    if post_quantum.is_empty() {
        return Err(link_format::refused(anyhow::anyhow!(
            "the signer {} has no ML-DSA line: lnk bundle signer create {} makes its ML-DSA half",
            signer.name,
            signer.name
        )));
    }
    release::verify_ml_dsa(&sums, &text, &post_quantum).with_context(|| {
        format!(
            "{} didn't sign it as the signer {}'s ML-DSA line expects",
            ml_dsa_secret.display(),
            signer.name
        )
    })
}

/// A secret's file only its owner reads, a plain file.
fn private_file(key: &Path, what: &str) -> anyhow::Result<()> {
    let meta = std::fs::symlink_metadata(key)
        .with_context(|| format!("reading the {what} {}", key.display()))?;
    ensure!(
        meta.is_file(),
        "the {what} {} isn't a plain file",
        key.display()
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        ensure!(
            meta.permissions().mode() & 0o077 == 0,
            "the {what} {} can be read by others: chmod 600 it",
            key.display()
        );
    }
    Ok(())
}

/// A signing secret's file only its owner reads.
fn private(key: &Path) -> anyhow::Result<()> {
    private_file(key, "signing secret")?;
    let text = std::fs::read_to_string(key)
        .with_context(|| format!("reading the signing secret {}", key.display()))?;
    shaped(&text).with_context(|| format!("the signing secret {}", key.display()))
}

/// Refuses a secret ssh-keygen can't read, by what's wrong with it, before
/// ssh-keygen answers every such file with "No such file or directory".
/// Nothing of the secret is said.
fn shaped(text: &str) -> anyhow::Result<()> {
    const BEGIN: &str = "-----BEGIN OPENSSH PRIVATE KEY-----";
    const END: &str = "-----END OPENSSH PRIVATE KEY-----";
    ensure!(
        !text.trim().is_empty(),
        "is empty: nothing reached it (in a workflow, the job's SIGNING_SECRET is empty or unset)"
    );
    ensure!(
        !text.contains('\r'),
        "has Windows line endings: copy it again from the file itself"
    );
    ensure!(
        !text.trim_start().starts_with("ssh-"),
        "is a public line: give the secret, the file without .pub"
    );
    ensure!(
        text.contains(BEGIN),
        "isn't an OpenSSH secret: it has no {BEGIN} line"
    );
    ensure!(
        text.starts_with(BEGIN),
        "has a blank line or spaces before its first line: it must start with {BEGIN}"
    );
    let lines: Vec<&str> = text.lines().collect();
    let end = lines.iter().position(|l| l.trim() == END);
    ensure!(
        matches!(end, Some(e) if lines[0].trim() == BEGIN && e > 1),
        "lost its line breaks, or its end: copy the whole file again, one line per line (gh secret set reads a file from standard input whole)"
    );
    ensure!(
        lines.iter().all(|l| *l == l.trim()),
        "has spaces around its lines: copy it again from the file itself"
    );
    Ok(())
}

/// Checks every file `dir`'s `SHA256SUMS` lists against its sum, and that
/// it lists every file there but itself and its signatures.
pub fn check_sums(dir: &Path) -> anyhow::Result<Vec<(String, String)>> {
    let text = std::fs::read_to_string(dir.join("SHA256SUMS"))
        .with_context(|| format!("{} has no SHA256SUMS", dir.display()))?;
    let mut listed = Vec::new();
    for line in text.lines() {
        let (sum, name) = line
            .split_once("  ")
            .with_context(|| format!("SHA256SUMS has a line it can't read: {line:?}"))?;
        let actual = link_digest::sha256_of(
            std::fs::File::open(dir.join(name))
                .with_context(|| format!("{name} is listed and missing"))?,
        )?;
        ensure!(
            actual.eq_ignore_ascii_case(sum),
            "{name} doesn't match its sum"
        );
        listed.push((name.to_string(), sum.to_string()));
    }
    for name in crate::files(dir)? {
        ensure!(
            name == "SHA256SUMS"
                || name == "SHA256SUMS.sig"
                || name == release::ML_DSA_SIG
                || listed.iter().any(|(n, _)| *n == name),
            "{name} is in the bundle and not in its SHA256SUMS"
        );
    }
    Ok(listed)
}

#[cfg(test)]
mod tests {
    use super::*;

    const LINK_LINE: &str = "link-release namespaces=\"link-release\" ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIH9+OiZ/SeNGnTeS94BYhtoALcCIHMNqITeJujSzZeHW link\n";

    /// A release signer's line for the testing kit's public key `name`,
    /// so no key but a test's is written in this file.
    fn line(name: &str) -> String {
        let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../packages/test-kit/fixtures");
        let public = std::fs::read_to_string(fixtures.join(format!("{name}.pub"))).unwrap();
        format!(
            "link-release namespaces=\"link-release\" {}\n",
            public.trim()
        )
    }

    fn source(staging: &str) -> link_test_kit::TempDir {
        let public = link_test_kit::TempDir::new("bundle-signers");
        let release = public.join("scripts/release");
        std::fs::create_dir_all(&release).unwrap();
        std::fs::write(release.join("link-signers"), LINK_LINE).unwrap();
        std::fs::write(release.join("staging-signers"), staging).unwrap();
        public
    }

    fn named(name: &str, lines: &str) -> Signer {
        Signer {
            name: name.into(),
            lines: lines.into(),
            ml_dsa: String::new(),
            secret: None,
            ml_dsa_secret: None,
            made: false,
        }
    }

    /// A secret ssh-keygen can't read is refused by what's wrong with it,
    /// and none of it is repeated.
    #[test]
    fn a_secret_ssh_keygen_cant_read_is_refused_by_what_is_wrong() {
        let good =
            "-----BEGIN OPENSSH PRIVATE KEY-----\nAAAA\nBBBB\n-----END OPENSSH PRIVATE KEY-----\n";
        shaped(good).unwrap();
        shaped(good.trim_end()).unwrap();
        let refused = |text: &str| shaped(text).unwrap_err().to_string();
        assert!(refused("").contains("is empty"));
        assert!(refused("\n").contains("is empty"));
        assert!(refused(&good.replace('\n', "\r\n")).contains("Windows"));
        assert!(refused(&good.replace('\n', " ")).contains("line breaks"));
        assert!(refused("-----BEGIN OPENSSH PRIVATE KEY-----\n").contains("line breaks"));
        assert!(refused("ssh-ed25519 AAAA link\n").contains("public line"));
        assert!(refused("hello\n").contains("isn't an OpenSSH secret"));
        assert!(refused(&format!("\n{good}")).contains("before its first line"));
        assert!(refused(&format!("  {good}")).contains("before its first line"));
        assert!(refused(&good.replace("\nAAAA", "\n  AAAA")).contains("spaces around"));
        assert!(!refused(&good.replace('\n', " ")).contains("AAAA"));
    }

    /// A signer of your own is made once, then shown by its name: its
    /// folder, its file and its one line, and its ML-DSA-65 half beside
    /// them; made again it's refused, and one never made isn't shown.
    /// Link's own signers get their ML-DSA-65 halves alone, once each.
    #[test]
    fn a_signer_of_your_own_is_made_once_and_shown_by_its_name() {
        // ssh-keygen has no flag that only answers, so it's found by name.
        if !link_test_kit::gate::program("sh", &["-c", "command -v ssh-keygen"]) {
            return;
        }
        let missing = kept("seal-test-never").err().expect("none was made");
        assert!(missing.to_string().contains("signer create"), "{missing}");
        let made = create("seal-test").unwrap();
        assert_eq!(made.folder, signer_dir("seal-test").unwrap());
        assert_eq!(made.signers, made.folder.join("signers"));
        assert!(made.folder.join("secret").is_file());
        assert!(
            made.line
                .starts_with("link-release namespaces=\"link-release\" ssh-ed25519 ")
                && made.line.ends_with(" seal-test"),
            "{}",
            made.line
        );
        assert!(
            made.ml_dsa_line.starts_with("ml-dsa-65 ") && made.ml_dsa_line.ends_with(" seal-test"),
            "{}",
            made.ml_dsa_line
        );
        let ml_dsa_secret = made.folder.join(ML_DSA_SECRET);
        ml_dsa_pair(&ml_dsa_secret).unwrap();
        let shown = kept("seal-test").unwrap();
        assert_eq!(shown.line, made.line);
        assert_eq!(shown.ml_dsa_line, made.ml_dsa_line);
        let again = create("seal-test").err().expect("made twice");
        assert!(again.to_string().contains("kept already"), "{again}");
        assert!(create("Not-A-Name").is_err());
        for refused in [LINK, STAGING, "Not-A-Name"] {
            assert!(kept(refused).is_err(), "{refused}");
        }
        for own in [LINK, STAGING] {
            let made = create(own).unwrap();
            assert!(
                made.ml_dsa_line.starts_with("ml-dsa-65 "),
                "{}",
                made.ml_dsa_line
            );
            assert!(!made.folder.join("secret").exists());
            let again = create(own).err().expect("an ML-DSA half made twice");
            assert!(again.to_string().contains("kept already"), "{again}");
        }
        // A run interrupted before its line was written is made again.
        let left = signer_dir("seal-test-left").unwrap();
        std::fs::create_dir_all(&left).unwrap();
        for file in ["secret", "secret.pub", "signers.partial"] {
            std::fs::write(left.join(file), "left by an interrupted run\n").unwrap();
        }
        let redone = create("seal-test-left").unwrap();
        assert!(redone.line.ends_with(" seal-test-left"), "{}", redone.line);
        assert!(!left.join("secret.pub").exists());
        assert!(!left.join("signers.partial").exists());
    }

    /// A source of your own may name a signer of yours its staging
    /// signer, and a staging build of it is signed by that signer, kept
    /// under any name; a signer the source doesn't name is refused.
    #[test]
    fn a_staging_build_is_signed_by_the_staging_signer_its_source_names() {
        let (ours, other) = (line("test-staging-key"), line("test-release-key"));
        let public = source(&format!("# the staging signer\n{ours}"));
        check_signer(Build::Staging, &named("test", &ours), &public).unwrap();
        let refused = check_signer(Build::Staging, &named("test", &other), &public).unwrap_err();
        assert!(refused.to_string().contains("staging-signers"), "{refused}");
        let both = format!("{ours}{other}");
        assert!(check_signer(Build::Staging, &named("test", &both), &public).is_err());
        // A dev build is never signed by the source's staging signer.
        assert!(check_signer(Build::Dev, &named("test", &ours), &public).is_err());
        // A source naming no staging signer yet takes only Link's by name.
        let unnamed = source("# none yet\n");
        assert!(check_signer(Build::Staging, &named("test", &ours), &unnamed).is_err());
    }
}
