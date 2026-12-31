//! An agent's portrait carried as bounded image bytes, never executable markup.
//! The archive or move admits the file; image adapters decode the returned SVG/PNG.
use anyhow::{Context, ensure};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde::{Deserialize, Serialize};
use std::sync::LazyLock;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Limits {
    max_bytes: usize,
    file_stem: String,
}
static LIMITS: LazyLock<Limits> =
    LazyLock::new(|| toml::from_str(include_str!("picture.toml")).expect("checked picture.toml"));

/// The configured image bound, also used before reading a local file.
pub fn max_bytes() -> u64 {
    LIMITS.max_bytes as u64
}

/// Image formats supported by the archive and the app's image adapter.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum MediaType {
    #[serde(rename = "image/svg+xml")]
    Svg,
    #[serde(rename = "image/png")]
    Png,
}
impl MediaType {
    /// Every format, in the order a folder is read for its picture.
    pub const ALL: [MediaType; 2] = [MediaType::Svg, MediaType::Png];

    /// The picture's file in an agent's own folder in this format
    /// (`picture.svg`), as `picture.toml` names it.
    pub fn file_name(self) -> String {
        format!("{}.{}", LIMITS.file_stem, self.extension())
    }

    pub fn extension(self) -> &'static str {
        match self {
            Self::Svg => "svg",
            Self::Png => "png",
        }
    }
}

/// The picture's exact bytes in settings and move manifests. No source name is inferred.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Picture {
    pub media_type: MediaType,
    pub data: String,
}
/// A small stable descriptor for lists. The image is read separately under the owner's token.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Info {
    pub media_type: MediaType,
    pub revision: String,
    pub size: u64,
}
impl Picture {
    pub fn from_file(path: &str, bytes: &[u8]) -> anyhow::Result<Self> {
        ensure!(
            !bytes.is_empty() && bytes.len() <= LIMITS.max_bytes,
            "the agent picture is empty or larger than {} bytes",
            LIMITS.max_bytes
        );
        let media_type = match std::path::Path::new(path)
            .extension()
            .and_then(|e| e.to_str())
        {
            Some("svg") => MediaType::Svg,
            Some("png") => MediaType::Png,
            _ => anyhow::bail!("an agent picture is SVG or PNG"),
        };
        Ok(Self {
            media_type,
            data: STANDARD.encode(bytes),
        })
    }
    pub fn bytes(&self) -> anyhow::Result<Vec<u8>> {
        ensure!(
            self.data.len() <= LIMITS.max_bytes.div_ceil(3) * 4,
            "the agent picture is too large"
        );
        let bytes = STANDARD
            .decode(&self.data)
            .context("the agent picture isn't base64")?;
        ensure!(
            !bytes.is_empty() && bytes.len() <= LIMITS.max_bytes,
            "the agent picture is empty or too large"
        );
        Ok(bytes)
    }
    pub fn info(&self) -> anyhow::Result<Info> {
        let bytes = self.bytes()?;
        Ok(Info {
            media_type: self.media_type,
            revision: link_digest::sha256(&bytes),
            size: bytes.len() as u64,
        })
    }
}
/// An optional portrait from the agent's durable settings record.
pub fn in_settings(settings: &[(String, String)]) -> anyhow::Result<Option<Picture>> {
    let Some((_, text)) = settings.iter().find(|(name, _)| name == "settings.toml") else {
        return Ok(None);
    };
    let table: toml::Table = toml::from_str(text).context("reading agent picture metadata")?;
    let picture = table
        .get("picture")
        .cloned()
        .map(toml::Value::try_into::<Picture>)
        .transpose()
        .context("reading agent picture metadata")?;
    if let Some(picture) = &picture {
        picture.bytes()?;
    }
    Ok(picture)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn svg_and_binary_png_roundtrip_with_stable_byte_identity() {
        for (file, bytes) in [
            (
                "picture.svg",
                b"<svg xmlns=\"http://www.w3.org/2000/svg\"/>".as_slice(),
            ),
            ("picture.png", b"\x89PNG\r\n\x1a\n\0\xff".as_slice()),
        ] {
            let picture = Picture::from_file(file, bytes).unwrap();
            assert_eq!(picture.bytes().unwrap(), bytes);
            let before = picture.info().unwrap();
            let text = format!(
                "harness = \"link\"\n[picture]\n{}",
                toml::to_string(&picture).unwrap()
            );
            let read = in_settings(&[("settings.toml".into(), text)])
                .unwrap()
                .unwrap();
            assert_eq!(read, picture);
            assert_eq!(read.info().unwrap(), before);
        }
    }
    #[test]
    fn absent_metadata_is_absent_and_invalid_or_oversized_payloads_are_refused() {
        assert!(
            in_settings(&[("settings.toml".into(), "harness = \"link\"".into())])
                .unwrap()
                .is_none()
        );
        assert!(Picture::from_file("picture.html", b"<svg/>").is_err());
        assert!(Picture::from_file("picture.svg", b"").is_err());
        assert!(Picture::from_file("picture.svg", &vec![0; LIMITS.max_bytes + 1]).is_err());
        assert!(
            Picture {
                media_type: MediaType::Png,
                data: "not base64!".into()
            }
            .bytes()
            .is_err()
        );
    }
}
