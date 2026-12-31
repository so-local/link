//! The facts a recommendation rests on besides price and window: each
//! one says where it was read and when, and a fact without both is
//! absent ([`crate::Facts::complete`]).

use anyhow::ensure;
use serde::{Deserialize, Serialize};

/// Where a fact was read, and the day it was.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Source {
    /// The address or document it was read from.
    pub source: String,
    /// The day it was read, `2026-12-21`.
    pub checked: String,
}

impl Source {
    /// Whether it names a source and a real day.
    pub fn is_whole(&self) -> bool {
        !self.source.trim().is_empty() && day(&self.checked).is_some()
    }
}

/// What a model's terms allow: `permissive` when they allow commercial
/// use with no further grant needed, `restricted` for any special license
/// that limits it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum License {
    Permissive,
    Restricted,
}

impl License {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Permissive => "permissive",
            Self::Restricted => "restricted",
        }
    }
}

/// Whether anyone may download a model's weights.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Weights {
    Open,
    Closed,
}

impl Weights {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Closed => "closed",
        }
    }
}

/// A model's license, by name (`mit`, `apache-2.0`, a maker's own named
/// terms), read from where its maker published it. What the name allows
/// is [`Terms`]' to say.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Licensed {
    pub name: String,
    #[serde(flatten)]
    pub from: Source,
}

/// Link's reading of one named license: whether it allows commercial use
/// with no further grant, and in a sentence why.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Terms {
    pub class: License,
    pub reading: String,
}

/// What a direct service's own terms say of a person's prompts, read at
/// `from`: the fact Link needs to recommend the service under the data
/// rule. Link reads it, and yours cannot loosen it.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Handling {
    /// Whether the terms let the service train on prompts.
    pub trains: bool,
    /// Whether the terms let it keep prompts: false only where they
    /// promise it keeps nothing.
    pub keeps: bool,
    /// The clause, in a sentence.
    pub reading: String,
    #[serde(flatten)]
    pub from: Source,
}

/// A model's score on the pinned index, at its highest reported effort.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Score {
    pub value: f64,
    /// The index version it is from; the file's `index` names the one
    /// version every score must be from.
    pub version: String,
    #[serde(flatten)]
    pub from: Source,
}

/// The one index every score is from, named once for the whole file.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Index {
    /// Its name, `Artificial Analysis Intelligence Index`.
    pub name: String,
    /// Its version, `v5.1`.
    pub version: String,
    /// The month it dates from, `2026-12`.
    pub dated: String,
}

/// A maker, by the key models name it with.
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Maker {
    /// The name a person reads, `Google`.
    pub name: String,
    /// The country of its legal home, a two-letter code (`US`), from its
    /// own registration or filing. Absent until read from one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub country: Option<Country>,
}

/// A maker's country and where it was read.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Country {
    pub value: String,
    #[serde(flatten)]
    pub from: Source,
}

/// The day `text` (`2026-12-21`) is, counted from 1970-01-01; none when
/// it isn't a date.
pub fn day(text: &str) -> Option<i64> {
    let bytes = text.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return None;
    }
    let year: i64 = text[..4].parse().ok()?;
    let month: i64 = text[5..7].parse().ok()?;
    let day: i64 = text[8..].parse().ok()?;
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    // Howard Hinnant's days_from_civil.
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Some(era * 146_097 + doe - 719_468)
}

/// Today, counted as [`day`] counts a date. The clock is after 1970.
pub fn today_day() -> i64 {
    let since = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("the clock is after 1970");
    i64::try_from(since.as_secs() / 86_400).expect("a day count fits")
}

/// Today's date, `2026-12-21`.
pub fn today() -> String {
    link_format::time::date(std::time::SystemTime::now())
}

/// Checks a maker's key: lowercase letters, digits and `-`.
pub(crate) fn check_key(key: &str) -> anyhow::Result<()> {
    ensure!(
        !key.is_empty()
            && key
                .bytes()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-'),
        "{:?} isn't a maker's key",
        link_format::clean(key)
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_day_is_counted_from_1970() {
        assert_eq!(day("1970-01-01"), Some(0));
        assert_eq!(day("2026-12-21"), Some(20_808));
        for bad in ["2026-13-01", "2026-1-01", "26-12-21", "2026/12/21", ""] {
            assert_eq!(day(bad), None, "{bad}");
        }
    }

    #[test]
    fn a_source_without_an_address_or_a_day_is_not_whole() {
        let whole = |source: &str, checked: &str| {
            Source {
                source: source.into(),
                checked: checked.into(),
            }
            .is_whole()
        };
        assert!(whole("https://example.test", "2026-12-21"));
        assert!(!whole("", "2026-12-21"));
        assert!(!whole("https://example.test", "soon"));
    }
}
