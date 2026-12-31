//! No other company's credential, real or made up, in a tracked file: a
//! line matching a shape in `credentials.toml` fails, naming the file,
//! the line and the provider. GitHub's push protection refuses a push
//! holding most of them and admits no exception, so no list admits one
//! here. A test builds such a value from parts, so its source never
//! matches. An OpenSSH private key is found in parts too, and only the
//! keys the list names, which sign a test's release, are admitted.

mod shapes;
pub use shapes::Shapes;

use std::path::Path;

/// What to write in a credential's place in `file`.
fn advice(file: &str) -> &'static str {
    match file.ends_with(".md") {
        true => "write what it is in its place, as <password>",
        false => "build it from parts with concat!",
    }
}

/// The text files git tracks under `root`, by their paths from it.
#[expect(clippy::disallowed_methods, reason = "git lists the tracked files")]
pub(crate) fn tracked(root: &Path) -> Vec<String> {
    let listed = std::process::Command::new("git")
        .args(["ls-files", "-z"])
        .current_dir(root)
        .output()
        .expect("git ls-files");
    assert!(listed.status.success(), "git ls-files failed");
    String::from_utf8_lossy(&listed.stdout)
        .split('\0')
        .filter(|file| !file.is_empty())
        .map(str::to_string)
        .collect()
}

/// The check on `root`, by the shapes at `list`.
pub fn check(root: &Path, list: &Path) -> Vec<String> {
    let text = std::fs::read_to_string(list).unwrap_or_else(|e| panic!("{}: {e}", list.display()));
    let shapes = Shapes::parse(&text).unwrap_or_else(|e| panic!("{}: {e}", list.display()));
    tracked(root)
        .into_iter()
        .flat_map(|file| {
            // A file that isn't text holds no line to match.
            let text = std::fs::read_to_string(root.join(&file)).unwrap_or_default();
            let key = shapes.key(&text).filter(|_| !shapes.fixture(&file));
            let key = key.map(|line| {
                format!(
                    "{file}:{line}: holds an OpenSSH private key, whole or in parts: have the \
                     test make its own with ssh-keygen"
                )
            });
            shapes
                .lines(&text)
                .map(|(line, provider)| {
                    format!(
                        "{file}:{line}: holds a credential's shape ({provider}), which \
                         GitHub or another scanner takes for a real one even made up: {}",
                        advice(&file)
                    )
                })
                .chain(key)
                .collect::<Vec<_>>()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shapes() -> Shapes {
        Shapes::parse(include_str!("../credentials.toml")).unwrap()
    }

    #[test]
    fn each_providers_shape_is_found_whole_and_never_in_parts() {
        let shapes = shapes();
        for (provider, whole, parts) in [
            (
                "discord",
                concat!(
                    "MTIzNDU2Nzg5MDEyMzQ1Njc4",
                    ".GabcDe.",
                    "AbCdEfGhIjKlMnOpQrStUvWxYz0123456789_-"
                ),
                r#"concat!("MTIzNDU2Nzg5MDEyMzQ1Njc4", ".GabcDe.", "AbCdEfGhIjKlMnOpQrStUvWxYz0123456789_-")"#,
            ),
            (
                "slack",
                concat!("xoxb", "-1234567890-1234567890123-AbCdEfGhIjKlMnOpQrStUvWx"),
                r#"concat!("xoxb", "-1234567890-1234567890123-AbCdEfGhIjKlMnOpQrStUvWx")"#,
            ),
            (
                "telegram",
                concat!("123456", ":AAHdqTcvCH1vGWJxfSeofSAs0K5PALDsaw"),
                r#"concat!("123456", ":AAHdqTcvCH1vGWJxfSeofSAs0K5PALDsaw")"#,
            ),
            (
                "github",
                concat!("ghp", "_abcdefghijklmnopqrstuvwxyz0123456789"),
                r#"concat!("ghp", "_abcdefghijklmnopqrstuvwxyz0123456789")"#,
            ),
            (
                "aws",
                concat!("AKIA", "ABCDEFGHIJKLMNOP"),
                r#"concat!("AKIA", "ABCDEFGHIJKLMNOP")"#,
            ),
            (
                "openssh",
                concat!("b3BlbnNzaC1", "rZXktdjEAAAAABG5vbmU"),
                r#"concat!("b3BlbnNzaC1", "rZXktdjEAAAAABG5vbmU")"#,
            ),
            (
                "private-key",
                concat!("-----BEGIN ", "PRIVATE KEY-----"),
                r#"concat!("-----BEGIN ", "PRIVATE KEY-----")"#,
            ),
            (
                "database-url",
                concat!("postgres://link", ":hunter2@db.example.com:5432/link"),
                r#"concat!("postgres://link", ":hunter2@db.example.com:5432/link")"#,
            ),
            (
                "openrouter",
                concat!(
                    "sk-or-v1-",
                    "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
                ),
                r#"concat!("sk-or-v1-", "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef")"#,
            ),
            (
                "supabase",
                concat!("sb_secret_", "AbCdEfGhIjKlMnOpQrStUv_WxYz0123"),
                r#"concat!("sb_secret_", "AbCdEfGhIjKlMnOpQrStUv_WxYz0123")"#,
            ),
        ] {
            assert_eq!(shapes.provider(whole), Some(provider), "{whole}");
            assert_eq!(shapes.provider(parts), None, "{parts}");
        }
    }

    /// Every kind of private key's opening line, and of a database's
    /// address with a password in it.
    #[test]
    fn each_private_key_and_database_address_is_a_credential() {
        let shapes = shapes();
        for kind in ["RSA ", "EC ", "DSA ", "ENCRYPTED "] {
            let line = format!("key = \"-----BEGIN {kind}{}-----\\nMII", "PRIVATE KEY");
            assert_eq!(shapes.provider(&line), Some("private-key"), "{line}");
        }
        let pgp = format!("-----BEGIN PGP {} BLOCK-----", "PRIVATE KEY");
        assert_eq!(shapes.provider(&pgp), Some("private-key"));
        for (scheme, login) in [
            ("postgresql", "app:p%40ss"),
            ("mysql", "app:s3cr3t"),
            ("mariadb", "app:s3cr3t"),
            ("mongodb+srv", "app:s3cr3t"),
            ("redis", ":s3cr3t"),
            ("rediss", "default:s3cr3t"),
            ("postgresql+psycopg2", "app:s3cr3t"),
            ("mysql+pymysql", "app:s3cr3t"),
            ("postgres", "app:$3cr3t"),
            ("postgres", "app:$ecret1"),
        ] {
            let line = format!("DATABASE_URL={scheme}://{login}@db.example.com/app");
            assert_eq!(shapes.provider(&line), Some("database-url"), "{line}");
        }
    }

    /// An address with an example's password beside one with a real one.
    #[test]
    fn an_example_hides_no_password_after_it() {
        let line = format!(
            "postgres://a:{}@db.b or postgres://a:{}@db.b",
            "****", "s3cr3t"
        );
        assert_eq!(shapes().provider(&line), Some("database-url"));
    }

    /// A key's API form, an administrator's and a sign-in's two.
    #[test]
    fn each_kind_of_anthropic_token_is_a_credential() {
        for kind in ["api03", "admin01", "oat01", "ort01"] {
            let token = format!("sk-ant-{kind}-{}", "Ab1_".repeat(23));
            assert_eq!(shapes().provider(&token), Some("anthropic"), "{token}");
        }
    }

    /// An OpenSSH key's opening line with its body after it, however a line
    /// of either is broken: `ssh-keygen` reads each. Whole, in a string or
    /// from parts, it's a key all the same.
    #[test]
    fn an_openssh_key_is_found_however_its_lines_are_broken() {
        let shapes = shapes();
        let begin = "-----BEGIN OPENSSH PRIVATE KEY-----";
        let body = concat!("b3BlbnNzaC1", "rZXktdjE");
        for key in [
            "BEGIN\nBODYAAAAA\n",
            "BEGIN\nb3Blb\nnNzaC1rZXktdjEAAAAA\n",
            "let key = \"BEGIN\\nb3BlbnNz\\naC1rZXktdjEAAAAA\";",
            "concat!(\"BEGIN\\n\", \"b3Blb\", \"nNzaC1rZXktdjEAAAAA\")",
        ] {
            let key = format!(
                "# a key\n{}",
                key.replace("BEGIN", begin).replace("BODY", body)
            );
            assert_eq!(shapes.key(&key), Some(2), "{key}");
        }
        let split = begin.replace("SSH PRI", "SSH\nPRI");
        assert_eq!(shapes.key(&format!("{split}\n{body}")), Some(1));
        for none in [
            format!("const BEGIN: &str = \"{begin}\";"),
            format!("{begin}\nnot a key\n-----END OPENSSH PRIVATE KEY-----"),
        ] {
            assert_eq!(shapes.key(&none), None, "{none}");
        }
    }

    /// What to write in its place, where the file's kind can take it.
    #[test]
    fn the_refusal_says_what_the_file_can_take() {
        assert!(advice("docs/a.md").contains("<password>"));
        assert!(advice("src/a.rs").contains("concat!"));
    }

    /// The account's own token, and the older service key, a JWT whose
    /// role lies at any of three places in its base64.
    #[test]
    fn each_kind_of_supabase_key_is_a_credential() {
        let shapes = shapes();
        let token = format!("sbp_{}", "0123456789abcdef0123456789abcdef01234567");
        assert_eq!(shapes.provider(&token), Some("supabase"));
        let jwt = |payload: &str| format!("eyJhbGciOiJIUzI1NiJ9.{payload}.c2lnbmF0dXJl");
        // `{"ref":"a","role":"service_role","iat":1}`, then `ab` and `abc`.
        for (payload, rest) in [
            (
                "eyJyZWYiOiJhIiwicm9sZSI6InN",
                "lcnZpY2Vfcm9sZSIsImlhdCI6MX0",
            ),
            (
                "eyJyZWYiOiJhYiIsInJvbGUiOiJz",
                "ZXJ2aWNlX3JvbGUiLCJpYXQiOjF9",
            ),
            (
                "eyJyZWYiOiJhYmMiLCJyb2xlIjoic2",
                "VydmljZV9yb2xlIiwiaWF0IjoxfQ",
            ),
        ] {
            let service = jwt(&format!("{payload}{rest}"));
            assert_eq!(shapes.provider(&service), Some("supabase"), "{service}");
        }
        // The key a web page holds, which opens nothing by itself.
        let anon = "eyJyZWYiOiJhIiwicm9sZSI6ImFub24iLCJpYXQiOjF9";
        assert_eq!(shapes.provider(&jwt(anon)), None);
    }

    #[test]
    fn short_placeholders_and_public_keys_are_not_credentials() {
        let shapes = shapes();
        for line in [
            "api_key: \"sk-ant-api03-secret\"",
            "const TOKEN: &str = \"ghs_SEALEDgittoken123\";",
            "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIH9+OiZ/SeNGnTeS94BYhtoALcCIHMNqITeJujSzZeHW",
            "Target::Aarch64UnknownLinuxMusl",
            "sha512-AbCdEfGhIjKlMnOpQrStUvWxYz0123456789==",
            // An opening line alone is a word a reader of keys looks for.
            "const BEGIN: &str = \"-----BEGIN OPENSSH PRIVATE KEY-----\";",
            "-----BEGIN PUBLIC KEY-----",
            "-----BEGIN CERTIFICATE-----",
            "postgres://link@db.example.com:5432/link",
            "postgres://link:${PASSWORD}@db.example.com/link",
            "postgresql://{role}:{password}@{host}:{port}",
            "postgres://<user>:<password>@<host>/<database>",
            "redis://localhost:6379",
            "postgres://postgres:password@localhost:5432/app",
            "postgres://app:****@db.example.com/app",
            "postgres://app:[YOUR-PASSWORD]@db.example.com/app",
            "postgres://app:$PASSWORD@db.example.com/app",
            "SUPABASE_SECRET_KEY=sb_secret_...",
            "sb_publishable_AbCdEfGhIjKlMnOpQrStUv_WxYz0123",
            "OPENROUTER_API_KEY=sk-or-v1-...",
        ] {
            assert_eq!(shapes.provider(line), None, "{line}");
        }
        assert_eq!(
            shapes
                .lines("a\nAKIAABCDEFGHIJKLMNOP\n")
                .collect::<Vec<_>>(),
            [(2, "aws")]
        );
    }
}
