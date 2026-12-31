//! A sealed secret: the hosts it may be sent to and how it's put on a
//! request ([`Sealing`]).

use super::*;

/// How a sealed secret is given, set with its value: the one host it's
/// sent to, over HTTPS, with its port where that isn't HTTPS's own, the header it goes in, and that header's value.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Sealing {
    pub host: String,
    /// `Authorization`, or one named for an API key (`X-Api-Key`).
    #[serde(default = "authorization")]
    pub header: String,
    /// The header's value, `{}` where the secret goes; none, `Bearer {}`
    /// for `Authorization` (`Basic {}` with `basic`) and `{}` for any other.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub format: Option<String>,
    /// A user: `{}` is then HTTP Basic's credentials, the base64 of
    /// `<user>:<secret>`, as git over HTTPS takes a token
    /// (`x-access-token` for GitHub).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub basic: Option<String>,
}

fn authorization() -> String {
    "Authorization".into()
}

impl Sealing {
    /// `host`'s, checked: one host's name, a header that may hold a
    /// secret, and a format with `{}` once.
    pub fn new(
        host: &str,
        header: Option<&str>,
        format: Option<&str>,
        basic: Option<&str>,
    ) -> anyhow::Result<Sealing> {
        let sealing = Sealing {
            host: crate::net::https_host(host)?,
            header: header.map_or_else(authorization, String::from),
            format: format.map(String::from),
            basic: basic.map(String::from),
        };
        if let Some(user) = &sealing.basic {
            ensure!(
                sealing.header.eq_ignore_ascii_case("authorization"),
                "Basic's credentials go in Authorization, not {:?}",
                link_format::clean(&sealing.header)
            );
            ensure!(
                !user.is_empty()
                    && user.len() <= 64
                    && user
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b)),
                "{:?} isn't a user for Basic: letters, digits, ., _ and -",
                link_format::clean(user)
            );
        }
        let lower = sealing.header.to_ascii_lowercase();
        ensure!(
            (lower == "authorization" || lower.ends_with("api-key"))
                && sealing
                    .header
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-'),
            "a sealed secret goes in Authorization, or a header named for an API key \
             (X-Api-Key), not {:?}",
            link_format::clean(&sealing.header)
        );
        let format = sealing.format();
        ensure!(
            format.matches("{}").count() == 1
                && !format.contains("{secret}")
                && format.bytes().all(|b| (0x20..0x7f).contains(&b)),
            "the format {:?} needs {{}} once, where the secret goes",
            link_format::clean(&format)
        );
        Ok(sealing)
    }

    /// The header's value, `{}` where the secret goes.
    pub fn format(&self) -> String {
        match &self.format {
            Some(format) => format.clone(),
            None if self.basic.is_some() => "Basic {}".into(),
            None if self.header.eq_ignore_ascii_case("authorization") => "Bearer {}".into(),
            None => "{}".into(),
        }
    }

    /// The flags `lnk secret create` keeps it by, as a shell reads them:
    /// `--internet-host <host>`, then its header, format and Basic user
    /// where they aren't the defaults.
    pub fn flags(&self) -> String {
        let mut flags = format!("--internet-host {}", self.host);
        if !self.header.eq_ignore_ascii_case("authorization") {
            flags.push_str(&format!(" --header {}", self.header));
        }
        if let Some(format) = &self.format {
            // Printable ASCII with no quote of its own ([`Sealing::new`]
            // checks the first), so single quotes hold it whole.
            flags.push_str(&format!(" --format '{}'", format.replace('\'', "'\\''")));
        }
        if let Some(user) = &self.basic {
            flags.push_str(&format!(" --basic-user {user}"));
        }
        flags
    }

    /// The proxy's rule for it: its header, for its one host, on any path
    /// and the methods a call makes; what the proxy adds it by.
    pub fn rule(&self) -> crate::secrets::route::SecretRule {
        use crate::secrets::route::{SecretHeader, SecretPath, SecretRest, SecretRule};
        SecretRule {
            host: self.host.clone(),
            paths: vec![SecretPath {
                prefix: String::new(),
                rest: SecretRest::Path,
            }],
            header: Some(SecretHeader {
                name: self.header.clone(),
                value: self.format().replace("{}", "{secret}"),
                basic: self.basic.clone(),
            }),
            methods: ["GET", "HEAD", "POST", "PUT", "PATCH", "DELETE"]
                .map(String::from)
                .to_vec(),
            ..Default::default()
        }
    }

    /// Checked again as it's read: the settings file is only text.
    pub(super) fn checked(&self) -> anyhow::Result<Sealing> {
        Sealing::new(
            &self.host,
            Some(&self.header),
            self.format.as_deref(),
            self.basic.as_deref(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn basic_is_authorizations_and_its_format_basics() {
        let git = Sealing::new("GitHub.com", None, None, Some("x-access-token")).unwrap();
        assert_eq!(git.host, "github.com");
        assert_eq!(git.format(), "Basic {}");
        assert!(Sealing::new("github.com", Some("X-Api-Key"), None, Some("x")).is_err());
        assert!(Sealing::new("github.com", None, None, Some("a:b")).is_err());
        assert!(Sealing::new("*.github.com", None, None, None).is_err());
        let own = Sealing::new("Git.Example:8443", None, None, None).unwrap();
        assert_eq!(own.flags(), "--internet-host git.example:8443");
        own.rule().check().unwrap();
        assert_eq!(
            Sealing::new("api.stripe.com", None, None, None)
                .unwrap()
                .format(),
            "Bearer {}"
        );
    }

    /// Its flags keep it again as it is: only what isn't a default.
    #[test]
    fn its_flags_are_create_s() {
        assert_eq!(
            Sealing::new("httpbin.org", None, None, None)
                .unwrap()
                .flags(),
            "--internet-host httpbin.org"
        );
        assert_eq!(
            Sealing::new("api.x.com", Some("X-Api-Key"), Some("Key {}"), None)
                .unwrap()
                .flags(),
            "--internet-host api.x.com --header X-Api-Key --format 'Key {}'"
        );
        assert_eq!(
            Sealing::new("github.com", None, None, Some("x-access-token"))
                .unwrap()
                .flags(),
            "--internet-host github.com --basic-user x-access-token"
        );
    }
}
