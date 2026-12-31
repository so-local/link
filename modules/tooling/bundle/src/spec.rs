//! A bundle's spec: a built-in bundle or its file, with the spec's field
//! flags over it, every path absolute.

use std::path::{Path, PathBuf};

use anyhow::Context;
use link_spec::FieldFlags;

use crate::absolute;
use crate::cli::{Bundle, BundleCreateArgs};

/// What `lnk bundle create` makes: its spec, the name it's kept by and
/// the secret that signs it.
#[derive(Debug)]
pub struct Merged {
    /// The built-in bundle's name or its spec file's, else `bundle`.
    pub name: String,
    pub fields: Bundle,
    /// The signer's secret, as `--signing-secret` or
    /// `--signing-secret-variable` gives it.
    pub given: Option<Given>,
    /// The signer's ML-DSA-65 secret file, as `--ml-dsa-secret` gives it.
    pub ml_dsa_secret: Option<PathBuf>,
}

/// The signer's secret, as the flags give it.
#[derive(Debug)]
pub enum Given {
    /// A file (`--signing-secret`).
    File(PathBuf),
    /// A variable's OpenSSH key (`--signing-secret-variable`), read as
    /// the command starts and written to a file only while it signs.
    Variable {
        name: String,
        key: link_secretive::openssh::Key,
    },
}

impl Given {
    /// The variable `name`'s OpenSSH key, refused naming the variable
    /// alone when it's unset or isn't one.
    pub fn variable(name: &str) -> anyhow::Result<Given> {
        Self::held(name, link_secretive::Secret::from_env(name))
    }

    /// [`Given::variable`], with what the variable held.
    fn held(name: &str, held: Option<link_secretive::Secret>) -> anyhow::Result<Given> {
        let held = held.with_context(|| {
            format!("{name} isn't set, or is empty: it holds the signer's secret")
        })?;
        let key =
            link_secretive::openssh::Key::read(&held).with_context(|| format!("reading {name}"))?;
        Ok(Given::Variable {
            name: name.to_string(),
            key,
        })
    }

    /// The variable's key, for a signer made from it.
    pub fn key(&self) -> Option<&link_secretive::openssh::Key> {
        match self {
            Given::File(_) => None,
            Given::Variable { key, .. } => Some(key),
        }
    }

    /// The secret's file while what's returned lives: a variable's key
    /// written in OpenSSH's form, removed once it's dropped.
    pub fn file(&self) -> anyhow::Result<SecretFile> {
        Ok(match self {
            Given::File(path) => SecretFile::Given(path.clone()),
            Given::Variable { name, key } => SecretFile::Written(
                key.write()
                    .with_context(|| format!("writing {name}'s signer to a file"))?,
            ),
        })
    }
}

/// A signer's secret as a file `ssh-keygen` reads.
pub enum SecretFile {
    Given(PathBuf),
    Written(link_secretive::openssh::Written),
}

impl SecretFile {
    pub fn path(&self) -> &Path {
        match self {
            SecretFile::Given(path) => path,
            SecretFile::Written(written) => written.path(),
        }
    }
}

/// `create`'s spec, a built-in bundle by name or its file, with `flags`
/// over it, read once through the spec's reader. A file's relative paths
/// are its folder's, a built-in bundle's and a flag's the folder it's run
/// in, `here`.
pub fn merged(create: BundleCreateArgs, flags: &FieldFlags, here: &Path) -> anyhow::Result<Merged> {
    let BundleCreateArgs {
        name,
        spec,
        signing_secret,
        signing_secret_variable,
        ml_dsa_secret,
    } = create;
    let given = match (signing_secret, signing_secret_variable) {
        (Some(path), _) => Some(Given::File(absolute(&path, here))),
        (None, Some(name)) => Some(Given::variable(&name)?),
        (None, None) => None,
    };
    let ml_dsa_secret = ml_dsa_secret.map(|path| absolute(&path, here));
    let (mut fields, dir) = match (&name, &spec) {
        (Some(_), Some(_)) => {
            anyhow::bail!("it takes a built-in bundle by name or a spec file (--spec), never both")
        }
        (Some(name), None) => (link_spec::over(&named(name)?, flags)?, here.to_path_buf()),
        (None, Some(path)) => {
            let made = link_spec::read_with::<Bundle>(Some(&absolute(path, here)), flags)?;
            (made.spec, made.dir)
        }
        (None, None) => (
            link_spec::over(&Bundle::default(), flags)?,
            here.to_path_buf(),
        ),
    };
    // A signer the flags named is the folder it's run in's.
    let dir = match flags.get(&["signer"]) {
        Some(_) => here.to_path_buf(),
        None => dir,
    };
    rooted(&mut fields, &dir);
    if let Some(source) = fields.releases.as_mut() {
        let parsed = source
            .parse::<link_core::release::Source>()
            .map_err(anyhow::Error::msg)?;
        anyhow::ensure!(
            !source.contains(['\'', '\n', '\r']),
            "a release source contains a quote or a line break"
        );
        *source = parsed.to_string();
    }
    let name = name
        .or_else(|| {
            spec.as_ref()
                .and_then(|s| s.file_stem())
                .map(|s| s.to_string_lossy().into_owned())
        })
        .filter(|s| s != "bundle")
        .unwrap_or_else(|| "bundle".to_string());
    Ok(Merged {
        name,
        fields,
        given,
        ml_dsa_secret,
    })
}

/// A built-in bundle's spec, by its name (`lnk bundle spec show devbox`),
/// its paths as written.
pub fn named(name: &str) -> anyhow::Result<Bundle> {
    let text = shipped(name).with_context(|| {
        let names: Vec<&str> = SHIPPED.iter().map(|(n, _)| *n).collect();
        format!(
            "no bundle is named {name}: it comes with {}, and a spec file is --spec FILE",
            names.join(", ")
        )
    })?;
    read(text).with_context(|| format!("the built-in bundle {name} isn't a bundle spec"))
}

/// A bundle spec file's text, read strictly.
pub fn read(text: &str) -> anyhow::Result<Bundle> {
    link_spec::parse_spec(text)
}

/// The bundles the module comes with, by name, each a spec file in `bundles/`.
pub const SHIPPED: &[(&str, &str)] = &[
    ("devbox", include_str!("../bundles/devbox.toml")),
    ("link", include_str!("../bundles/link.toml")),
    ("prodbox", include_str!("../bundles/prodbox.toml")),
    ("staging", include_str!("../bundles/staging.toml")),
];

/// A built-in bundle's spec, by its name.
pub fn shipped(name: &str) -> Option<&'static str> {
    SHIPPED
        .iter()
        .find(|(n, _)| *n == name)
        .map(|(_, text)| *text)
}

/// Every path of `spec` made absolute against `dir`. A signer by its
/// name stays a name.
fn rooted(spec: &mut Bundle, dir: &Path) {
    for list in [
        &mut spec.source,
        &mut spec.components,
        &mut spec.outside,
        &mut spec.file,
        &mut spec.from,
        &mut spec.archives,
    ] {
        for path in list.iter_mut().flatten() {
            *path = absolute(path, dir);
        }
    }
    if let Some(out) = &mut spec.out {
        *out = absolute(out, dir);
    }
    // A signer by name (`link`, `dev`) stays a name; one with a path's
    // marks is a signers file.
    if let Some(signer) = &mut spec.signer
        && signer.contains(['/', '.', '~'])
    {
        *signer = absolute(Path::new(signer), dir)
            .to_string_lossy()
            .into_owned();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The field flags `words` give `lnk bundle create`.
    fn flags(words: &[&str]) -> FieldFlags {
        let args = std::iter::once("lnk")
            .chain(words.iter().copied())
            .map(Into::into);
        let binding = link_spec::Binding::of::<Bundle>();
        let (flags, rest) = link_spec::split(args, Some(&binding), None).unwrap();
        assert_eq!(rest.len(), 1, "{rest:?}");
        flags
    }

    /// `lnk bundle create <name>`.
    fn shipped_one(name: &str) -> BundleCreateArgs {
        BundleCreateArgs {
            name: Some(name.into()),
            ..BundleCreateArgs::default()
        }
    }

    /// `lnk bundle create --spec <file>`.
    fn from_file(spec: impl Into<std::path::PathBuf>) -> BundleCreateArgs {
        BundleCreateArgs {
            spec: Some(spec.into()),
            ..BundleCreateArgs::default()
        }
    }

    #[test]
    fn a_flag_takes_its_fields_place() {
        let dir = link_test_kit::temp::TempDir::new("bundle-spec");
        let spec = dir.path().join("public.toml");
        std::fs::write(
            &spec,
            "schema = 1\nsource = [\"work\"]\nprogram = [\"lnk\", \"lnk-measure\"]\nbuild = \"prod\"\nsigner = \"link\"\n",
        )
        .unwrap();
        let given = flags(&[
            "--target",
            "x86_64-unknown-linux-musl",
            "--build",
            "staging",
        ]);
        let merged = merged(from_file(&spec), &given, Path::new("/work")).unwrap();
        assert_eq!(merged.name, "public");
        let merged = merged.fields;
        assert_eq!(
            merged.program.as_deref().unwrap_or_default(),
            ["lnk", "lnk-measure"]
        );
        assert_eq!(
            merged.target.as_deref().unwrap_or_default(),
            [crate::cli::Target::X8664UnknownLinuxMusl]
        );
        assert_eq!(merged.build, Some(crate::cli::Build::Staging));
        assert_eq!(merged.signer.as_deref(), Some("link"));
        assert_eq!(
            merged.source.as_deref().unwrap_or_default(),
            [dir.path().join("work")]
        );
    }

    #[test]
    fn every_shipped_bundle_is_a_spec() {
        for (name, text) in SHIPPED {
            let spec = read(text).unwrap_or_else(|e| panic!("{name}: {e:#}"));
            assert!(spec.signer.is_some(), "{name} names its signer");
        }
    }

    #[test]
    fn every_bundle_with_agents_carries_the_readymade_ones() {
        // An `lnk` reads `--from`'s agents from the release its bundle
        // names, so a bundle holding the agent module holds them too, as
        // Link's own release does: a box made from a release met one that
        // didn't.
        let mut lacking = Vec::new();
        for (name, text) in SHIPPED {
            let spec = read(text).unwrap();
            let agents = spec
                .program
                .as_deref()
                .is_none_or(|programs| programs.iter().any(|p| p == "lnk-agent"));
            let carried = spec
                .archives
                .as_deref()
                .unwrap_or_default()
                .iter()
                .any(|folder| folder.ends_with("agents/readymade"));
            if agents && !carried {
                lacking.push(*name);
            }
        }
        assert!(
            lacking.is_empty(),
            "hold lnk-agent without the readymade agents: {lacking:?}"
        );
    }

    #[test]
    fn a_shipped_name_reads_its_spec() {
        let dir = link_test_kit::temp::TempDir::new("bundle-shipped");
        let merged = merged(shipped_one("devbox"), &flags(&[]), dir.path()).unwrap();
        assert_eq!(merged.name, "devbox");
        assert_eq!(merged.fields.build, Some(crate::cli::Build::Dev));
        assert!(
            merged
                .fields
                .program
                .as_deref()
                .unwrap_or_default()
                .contains(&"lnk-box".to_string())
        );
    }

    #[test]
    fn an_unknown_name_is_refused_with_the_shipped_ones() {
        let error = merged(shipped_one("nope"), &flags(&[]), Path::new("/work")).unwrap_err();
        assert!(format!("{error:#}").contains("devbox"), "{error:#}");
    }

    /// A spec file that says `field = ...`, read as `lnk bundle create` does.
    fn refused(field: &str) -> String {
        let dir = link_test_kit::temp::TempDir::new("bundle-spec");
        let spec = dir.path().join("bad.toml");
        std::fs::write(&spec, format!("schema = 1\n{field} = \"x\"\n")).unwrap();
        let error = merged(from_file(spec), &flags(&[]), Path::new("/work"))
            .expect_err("a field no spec has was read");
        format!("{error:#}")
    }

    #[test]
    fn a_dev_box_holds_what_an_agent_moved_there_runs() {
        let dir = link_test_kit::temp::TempDir::new("bundle-devbox");
        let merged = merged(shipped_one("devbox"), &flags(&[]), dir.path()).unwrap();
        // lnk agent move adds agent, secret and model there, the agent's
        // start its harness, and agent requires sandbox, mcp, which
        // requires manual, and model, which serves its model calls.
        for program in [
            "lnk-agent",
            "lnk-secret",
            "lnk-model",
            "lnk-harness",
            "lnk-sandbox",
            "lnk-mcp",
            "lnk-manual",
        ] {
            assert!(
                merged
                    .fields
                    .program
                    .as_deref()
                    .unwrap_or_default()
                    .contains(&program.to_string()),
                "devbox holds {program}"
            );
        }
    }

    /// A bundle packs its archives with its own `lnk archive export`, so a
    /// bundle that names its programs and packs archives holds the archive
    /// module: without it the pack refuses and no bundle is made.
    #[test]
    fn a_bundle_that_packs_archives_holds_the_archive_module() {
        for (name, text) in SHIPPED {
            let spec = read(text).unwrap();
            let Some(programs) = spec.program.as_deref() else {
                continue;
            };
            if spec.archives.as_deref().unwrap_or_default().is_empty() {
                continue;
            }
            assert!(
                programs.iter().any(|program| program == "lnk-archive"),
                "{name} packs archives but holds no lnk-archive: {programs:?}"
            );
        }
    }

    #[test]
    fn a_target_link_never_releases_is_refused_from_a_file_or_a_flag() {
        let dir = link_test_kit::temp::TempDir::new("bundle-target");
        let spec = dir.path().join("odd.toml");
        std::fs::write(
            &spec,
            "schema = 1\ntarget = [\"riscv64gc-unknown-linux-gnu\"]\n",
        )
        .unwrap();
        let error = merged(from_file(&spec), &flags(&[]), Path::new("/work")).unwrap_err();
        assert!(format!("{error:#}").contains("riscv64gc"), "{error:#}");
        let args = ["lnk", "--target", "riscv64gc-unknown-linux-gnu"]
            .into_iter()
            .map(Into::into);
        let binding = link_spec::Binding::of::<Bundle>();
        let refused = link_spec::split(args, Some(&binding), None)
            .and_then(|(given, _)| merged(shipped_one("devbox"), &given, Path::new("/work")));
        let error = refused.expect_err("an unknown target was read");
        assert!(format!("{error:#}").contains("riscv64gc"), "{error:#}");
    }

    #[test]
    fn an_unknown_field_is_refused() {
        assert!(refused("programs").contains("programs"));
    }

    #[test]
    fn a_spec_file_never_names_a_spec() {
        let refused = refused("spec");
        assert!(refused.contains("unknown field `spec`"), "{refused}");
    }

    #[test]
    fn a_spec_file_never_holds_the_signing_secret() {
        assert!(refused("signing_secret").contains("signing_secret"));
    }

    #[test]
    fn the_signing_secret_is_the_flags_alone() {
        let dir = link_test_kit::temp::TempDir::new("bundle-shipped");
        let create = BundleCreateArgs {
            signing_secret: Some("secret".into()),
            ..shipped_one("devbox")
        };
        let merged = merged(create, &flags(&[]), dir.path()).unwrap();
        assert!(
            matches!(&merged.given, Some(Given::File(path)) if *path == dir.path().join("secret")),
            "{:?}",
            merged.given
        );
    }

    /// A variable holding a signer's key on one line, as a cloud session's
    /// does, gives a signer of your own that's never kept, made from its
    /// public half, and the key's file in OpenSSH's form, there only while
    /// it's held; one unset, or holding no key, is refused naming the
    /// variable and nothing of what it held.
    #[test]
    fn a_signer_from_a_variable_signs_and_is_never_kept() {
        let refused = Given::held("LNK_TEST_SIGNER", None).unwrap_err();
        assert!(
            format!("{refused:#}").contains("LNK_TEST_SIGNER isn't set"),
            "{refused:#}"
        );
        let junk = link_secretive::Secret::new("not a key at all".to_string());
        let refused = Given::held("LNK_TEST_SIGNER", Some(junk)).unwrap_err();
        let said = format!("{refused:#}");
        assert!(
            said.contains("reading LNK_TEST_SIGNER") && !said.contains("not a key"),
            "{said}"
        );
        // The tests' own release key, on one line as a variable holds it.
        let fixtures =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../packages/test-kit/fixtures");
        let file = std::fs::read_to_string(fixtures.join("test-release-key")).unwrap();
        let public = std::fs::read_to_string(fixtures.join("test-release-key.pub")).unwrap();
        let dir = link_test_kit::temp::TempDir::new("bundle-variable");
        let given = Given::held(
            "LNK_TEST_SIGNER",
            Some(link_secretive::Secret::new(file.replace('\n', " "))),
        )
        .unwrap();
        let name = "bundle-test-variable-signer";
        let signer = crate::seal::Signer::read_given(name, dir.path(), given.key(), None).unwrap();
        let key: Vec<&str> = public.split_whitespace().take(2).collect();
        assert_eq!(
            signer.lines,
            format!(
                "link-release namespaces=\"link-release\" {} {} {name}\n",
                key[0], key[1]
            )
        );
        assert!(signer.secret.is_none() && !signer.made);
        assert!(!crate::seal::signer_dir(name).unwrap().exists());
        // Its file is the key in OpenSSH's form, which ssh-keygen signs
        // with (the secretive package's openssh tests sign with one).
        let held = given.file().unwrap();
        let path = held.path().to_path_buf();
        // The committed key breaks its first line in two, so it matches no
        // credential's shape. OpenSSH's form doesn't.
        let opening = concat!("b3BlbnNzaC1", "\n");
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            file.replace(opening, opening.trim_end())
        );
        drop(held);
        assert!(!path.exists());
    }

    /// A signer given by a variable, with its ML-DSA-65 secret given as a
    /// file, trusts both halves given, and is still never kept.
    #[test]
    fn a_signer_from_a_variable_takes_its_given_ml_dsa_half() {
        let fixtures =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../packages/test-kit/fixtures");
        let file = std::fs::read_to_string(fixtures.join("test-release-key")).unwrap();
        let dir = link_test_kit::temp::TempDir::new("bundle-variable-ml-dsa");
        let ml_dsa_secret = dir.path().join("ml-dsa-secret");
        std::fs::copy(fixtures.join("test-release-ml-dsa-secret"), &ml_dsa_secret).unwrap();
        std::fs::set_permissions(
            &ml_dsa_secret,
            std::os::unix::fs::PermissionsExt::from_mode(0o600),
        )
        .unwrap();
        let given = Given::held(
            "LNK_TEST_SIGNER",
            Some(link_secretive::Secret::new(file.replace('\n', " "))),
        )
        .unwrap();
        let name = "bundle-test-variable-ml-dsa";
        let signer =
            crate::seal::Signer::read_given(name, dir.path(), given.key(), Some(&ml_dsa_secret))
                .unwrap();
        let public = std::fs::read_to_string(fixtures.join("test-release-ml-dsa")).unwrap();
        let key = public.split_whitespace().nth(1).unwrap();
        assert_eq!(signer.ml_dsa, format!("ml-dsa-65 {key} {name}\n"));
        assert!(signer.own_ml_dsa().is_ok());
        assert!(signer.secret.is_none() && !signer.made);
        assert!(!crate::seal::signer_dir(name).unwrap().exists());
    }
}
