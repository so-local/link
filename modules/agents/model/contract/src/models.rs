//! What Link knows of models: each one's window, its longest answer, how
//! it thinks, and what it costs. Facts, not opinions, so data, never
//! code: Link includes them as a file ([`LINK_MODELS`]), refreshed with the
//! models' current figures at every release, and yours
//! (`~/.lnk/safe/models/facts.toml`, [`path`]) adds a model or corrects one,
//! field by field, yours winning ([`facts`]), so a model released after
//! your Link is described without a new one.
//!
//! The harness module hands a harness the facts of its agent's model with
//! its settings (`Settings::model_facts`), so any harness reads them;
//! `lnk model show` prints them.

mod constants;
pub mod lint;
pub mod policy;
pub mod providers;
pub mod readers;
mod refresh;
mod report;
pub mod resolve;
pub mod retiring;
pub mod roles;
pub mod route;
pub mod selection;
pub mod show;
mod sourced;
pub mod stand_in;
pub mod table;

pub use retiring::retired;

use std::collections::BTreeMap;

use crate::chat::Tokens;
use anyhow::ensure;
use link_format::WithinExt;
use serde::{Deserialize, Serialize};

pub use refresh::{Families, admitted, head, plausible_change, print, refresh};
pub use report::report;
pub use sourced::{
    Country, Handling, Index, License, Licensed, Maker, Score, Source, Terms, Weights, day, today,
    today_day,
};

/// The model facts Link includes, refreshed at every release.
pub const LINK_MODELS: &str = include_str!("models/link.toml");

/// The largest models file Link reads: Link's own, refreshed, is about a
/// hundred kilobytes.
pub const MAX_BYTES: u64 = 1 << 20;

/// One model's facts, as a file writes them: each optional, so your file
/// may correct one field of Link's.
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Facts {
    /// Its whole window, the answer included, in tokens.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window: Option<u32>,
    /// The longest answer it writes, in tokens.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answer: Option<u32>,
    /// How it's asked to think.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thinking: Option<Thinks>,
    /// What it costs, in US dollars a million tokens.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub price: Option<Price>,
    /// Where its price jumps, lowest first: a prompt past a jump's
    /// `tokens`, the whole prompt, the cache's tokens included, costs
    /// that jump's price instead, as its provider charges.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub above: Vec<Jump>,
    /// What its provider's prompt cache offers, the one it keeps unasked
    /// first: each lifetime a request may ask its prompt kept, and what
    /// writing it costs ([`crate::caching`]). Empty: Link knows no cache
    /// of it, and chooses nothing of one.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cache: Vec<Offer>,
    /// Where `price`, `maker`, `weights`, `tools` and `released` were
    /// read, and when: the serving catalogue's listing of it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub listed: Option<Source>,
    /// Where `weights` was checked beyond the listing, by the maker's own
    /// page or the press, and when. A refresh that changes `weights` drops it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub weights_read: Option<Source>,
    /// The name a person reads, `Gemini Helium`, from the same listing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// The lab that made it, a key of the file's `maker` table.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub maker: Option<String>,
    /// Whether its weights are open or closed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub weights: Option<Weights>,
    /// Whether it can call tools. An agent can't run on a model that
    /// can't, so such a model is never offered.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tools: Option<bool>,
    /// The day it was released, `2026-12-21`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub released: Option<String>,
    /// What its terms allow, read from its maker's terms.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub license: Option<Licensed>,
    /// Its score on the file's pinned index.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub score: Option<Score>,
    /// Its id on OpenRouter, where that differs from its own name here.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub routed: Option<String>,
    /// The day the provider retires it, from the catalogue's expiration
    /// date: it is never recommended on that day or after.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires: Option<String>,
    /// Whether a newer model of its family replaced it: never
    /// recommended, its facts kept for an agent that names it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub superseded: bool,
}

/// One lifetime a provider's prompt cache offers (`cache`).
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Offer {
    /// How long a prompt written to it is kept from the request that
    /// wrote or last read it (`"5m"`, `"1h"`), as its provider writes it.
    pub lasts: String,
    /// What writing a token to it costs, as a multiple of the prompt's
    /// input price (`1.25`).
    pub write: f64,
}

impl Offer {
    /// How long it keeps a prompt.
    pub fn lifetime(&self) -> Option<std::time::Duration> {
        crate::caching::duration(&self.lasts)
    }
}

/// A price a model charges for a long prompt (`above`): past `tokens`
/// of prompt, the whole call costs `price`.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Jump {
    /// The prompt's size past which its price applies, in tokens.
    pub tokens: u32,
    pub price: Price,
}

impl Facts {
    /// What a call with a prompt of `prompt` tokens costs a million
    /// tokens: the price of the last jump it's past, else `price`.
    pub fn price_at(&self, prompt: u64) -> Option<Price> {
        self.price.map(|price| price_at(price, &self.above, prompt))
    }

    /// The largest prompt priced as `price`, in tokens: the first jump's,
    /// where there is one.
    pub fn first_jump(&self) -> Option<u32> {
        self.above.first().map(|jump| jump.tokens)
    }
}

/// `price`, or the price of the last of `above` a prompt of `prompt`
/// tokens is past.
pub fn price_at(price: Price, above: &[Jump], prompt: u64) -> Price {
    above
        .iter()
        .rev()
        .find(|jump| prompt > u64::from(jump.tokens))
        .map_or(price, |jump| jump.price)
}

/// How a model is asked to think, as its provider documents it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Thinks {
    /// Not at all, or not in a way Link knows.
    #[default]
    No,
    /// Anthropic's adaptive thinking, at an effort.
    Adaptive,
    /// Anthropic's thinking within a budget of tokens.
    Budget,
    /// Reasoning at an effort, as OpenAI and OpenRouter ask it.
    Effort,
}

/// What a model costs, in US dollars a million tokens, each kind of
/// token its provider prices apart at its own price. Writes to its
/// cache are priced by its facts' offers ([`Offer::write`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Price {
    /// A million tokens of the prompt, neither read from the cache nor
    /// written to it.
    pub input: f64,
    /// A million tokens of the answer that aren't its thinking.
    pub output: f64,
    /// A million tokens of the prompt read from the provider's cache;
    /// left out, as `input`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cached: Option<f64>,
    /// A million tokens of the answer's thinking; left out, as `output`,
    /// as every provider Link knows charges it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thinking: Option<f64>,
}

/// A kind of token a [`Price`] has no price for: what leaves a cost
/// unknown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unpriced(pub String);

impl std::fmt::Display for Unpriced {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "no price for {}", self.0)
    }
}

impl std::error::Error for Unpriced {}

impl Price {
    /// A million tokens read from the cache.
    pub fn cache_read(&self) -> f64 {
        // not an error: the facts leave it out where it's the input's
        self.cached.unwrap_or(self.input)
    }

    /// A million tokens of thinking.
    pub fn thinking(&self) -> f64 {
        // not an error: the facts leave it out where it's the output's
        self.thinking.unwrap_or(self.output)
    }

    /// A million tokens written to a cache that keeps them `lasts`, at
    /// `cache`'s offer for it; none where `cache` offers no such
    /// lifetime.
    pub fn cache_write(&self, lasts: &str, cache: &[Offer]) -> Option<f64> {
        cache
            .iter()
            .find(|offer| offer.lasts == lasts)
            .map(|offer| self.input * offer.write)
    }

    /// A million tokens written to the cache at a lifetime its provider
    /// didn't say: the one price every one of `cache`'s offers shares,
    /// else none.
    pub fn cache_write_unsaid(&self, cache: &[Offer]) -> Option<f64> {
        let first = cache.first()?;
        cache
            .iter()
            .all(|offer| offer.write == first.write)
            .then_some(self.input * first.write)
    }

    /// What `tokens` cost, in US dollars, each bucket at its own price,
    /// writes to the cache at `cache`'s offers: [`Unpriced`] where a
    /// bucket holding tokens has no price. A bucket its provider didn't
    /// report costs nothing here, as nothing was reported of it.
    pub fn of(&self, tokens: &Tokens, cache: &[Offer]) -> Result<f64, Unpriced> {
        let million = 1_000_000.0;
        let at = |count: Option<u64>, price: f64| count.unwrap_or(0) as f64 * price / million;
        let mut dollars = at(tokens.uncached, self.input)
            + at(tokens.cache_read, self.cache_read())
            + at(tokens.output, self.output)
            + at(tokens.thinking, self.thinking());
        for (lasts, &count) in &tokens.cache_write {
            if count == 0 {
                continue;
            }
            let price = self
                .cache_write(lasts, cache)
                .ok_or_else(|| Unpriced(format!("writes to a cache kept {lasts}")))?;
            dollars += at(Some(count), price);
        }
        if let Some(count) = tokens.cache_write_unsaid.filter(|count| *count > 0) {
            let price = self.cache_write_unsaid(cache).ok_or_else(|| {
                Unpriced("writes to the cache at a lifetime its provider didn't say".into())
            })?;
            dollars += at(Some(count), price);
        }
        Ok(dollars)
    }
}

/// A models file: Link's or yours.
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct File {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<u32>,
    /// Each model's facts, by the provider's or a router's name for it.
    #[serde(default)]
    pub model: BTreeMap<String, Facts>,
    /// The one index every score is from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub index: Option<Index>,
    /// Each maker, by the key its models name.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub maker: BTreeMap<String, Maker>,
    /// Your reading of a named license, over Link's own (`licenses.toml`).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub license: BTreeMap<String, Terms>,
    /// What each direct service's own terms say of your prompts, by the
    /// service's id. Link's to read: your file cannot hold it.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub handling: BTreeMap<String, Handling>,
}

/// A model's facts as Link and you know them, and which are yours.
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
pub struct Known {
    /// The model, as asked.
    pub name: String,
    #[serde(flatten)]
    pub facts: Facts,
    /// The fields your file set (`window`), which win over anything Link
    /// knows or a runtime reports.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub yours: Vec<String>,
}

link_files::specification!(File, include_str!("models.schema.toml"));

/// The model facts, which an upgrade converts.
pub fn facts_saved() -> link_files::upgrade::Saved {
    link_files::upgrade::Saved::of::<File>()
}

/// Parses `text` as a models file, strictly, its values checked.
pub fn parse(text: &str) -> anyhow::Result<File> {
    let file: File = link_files::saved::parse(text)?;
    for (name, facts) in &file.model {
        check(name, facts).within(format!("in [model.{:?}]", link_format::clean(name)))?;
    }
    check_file(&file)?;
    Ok(file)
}

/// Checks one model's facts: a name a provider could give, figures a
/// model could have.
pub fn check(name: &str, facts: &Facts) -> anyhow::Result<()> {
    ensure!(
        !name.is_empty() && name.len() <= 128 && !name.chars().any(char::is_control),
        "{:?} isn't a model's name",
        link_format::clean(name)
    );
    if let Some(window) = facts.window {
        ensure!(window >= 1024, "window is at least 1024 tokens");
    }
    if let Some(answer) = facts.answer {
        ensure!(answer >= 256, "answer is at least 256 tokens");
    }
    let jumps = facts.above.iter().map(|jump| ("above.price", &jump.price));
    for (name, price) in facts.price.iter().map(|p| ("price", p)).chain(jumps) {
        for (key, value) in [
            ("input", Some(price.input)),
            ("output", Some(price.output)),
            ("cached", price.cached),
            ("thinking", price.thinking),
        ] {
            if let Some(value) = value {
                ensure!(
                    value.is_finite() && value >= 0.0,
                    "{name}.{key} is dollars a million tokens, not {value}"
                );
            }
        }
    }
    if !facts.above.is_empty() {
        ensure!(facts.price.is_some(), "above needs a price to jump from");
    }
    let mut longest = std::time::Duration::ZERO;
    for offer in &facts.cache {
        let lasts = offer.lifetime().filter(|lasts| *lasts > longest);
        ensure!(
            lasts.is_some(),
            "cache's lifetimes are durations, each longer than the last, not {:?}",
            link_format::clean(&offer.lasts)
        );
        longest = lasts.unwrap_or_default();
        ensure!(
            offer.write.is_finite() && offer.write >= 1.0,
            "cache's write is a multiple of the input price, at least 1, not {}",
            offer.write
        );
    }
    check_sourced(facts)?;
    let mut last = 0;
    for jump in &facts.above {
        ensure!(
            jump.tokens > last,
            "above's jumps are each past the last, lowest first, not {}",
            jump.tokens
        );
        if let Some(window) = facts.window {
            ensure!(
                jump.tokens < window,
                "above's {} tokens are within the window, {window}",
                jump.tokens
            );
        }
        last = jump.tokens;
    }
    Ok(())
}

/// The schema a models file is written in now: `models.schema.toml`'s
/// `current`, as its test holds.
const SCHEMA: i64 = 1;

/// The facts the models file `text` gives the model `name`, by its own
/// name or its [`plain`] one, read for that model alone: none where the
/// file doesn't name it. The file is read in its current shape, every
/// model's facts typed and the found one's values checked, without the
/// format's reader, which takes about a megabyte to set up once: what a
/// process that reads one model's facts at a time, never the file whole,
/// reads. A file of an older schema is refused, since [`parse`] reads it.
pub fn one(text: &str, name: &str) -> anyhow::Result<Option<Facts>> {
    let mut table: toml::Table = text.parse().within("reading a models file")?;
    let schema = table
        .remove("schema")
        .and_then(|schema| schema.as_integer());
    ensure!(
        schema == Some(SCHEMA),
        "a models file of schema {SCHEMA} is read for one model, not one of schema {schema:?}"
    );
    let file = File::deserialize(table).within("reading a models file")?;
    let Some(facts) = file.find(name) else {
        return Ok(None);
    };
    check(name, facts).within(format!("in [model.{:?}]", link_format::clean(name)))?;
    Ok(Some(facts.clone()))
}

/// Checks the facts a recommendation rests on: each value one a model
/// could have, each source whole.
fn check_sourced(facts: &Facts) -> anyhow::Result<()> {
    if let Some(listed) = &facts.listed {
        ensure!(
            listed.is_whole(),
            "listed names a source and the day it was read"
        );
    }
    if let Some(read) = &facts.weights_read {
        ensure!(
            read.is_whole(),
            "weights_read names a source and the day it was read"
        );
    }
    if let Some(maker) = &facts.maker {
        sourced::check_key(maker)?;
    }
    if let Some(released) = &facts.released {
        ensure!(
            day(released).is_some(),
            "released is a day, 2026-12-21, not {:?}",
            link_format::clean(released)
        );
    }
    if let Some(expires) = &facts.expires {
        ensure!(
            day(expires).is_some(),
            "expires is a day, 2026-12-21, not {:?}",
            link_format::clean(expires)
        );
    }
    if let Some(license) = &facts.license {
        anyhow::ensure!(
            !license.name.trim().is_empty()
                && license.name.len() <= 80
                && !license.name.contains('\n'),
            "license is named, in one line"
        );
        ensure!(
            license.from.is_whole(),
            "license names a source and the day it was read"
        );
    }
    if let Some(score) = &facts.score {
        ensure!(
            score.value.is_finite() && (0.0..=100.0).contains(&score.value),
            "score is from 0 to 100, not {}",
            score.value
        );
        ensure!(
            !score.version.trim().is_empty() && score.from.is_whole(),
            "score names its index version, a source and the day it was read"
        );
    }
    if let Some(routed) = &facts.routed {
        ensure!(
            routed.contains('/') && !routed.chars().any(char::is_control),
            "routed is an OpenRouter id, maker/model"
        );
    }
    Ok(())
}

/// Checks what a file's tables say alone: a maker's name and country.
fn check_file(file: &File) -> anyhow::Result<()> {
    for (service, handling) in &file.handling {
        sourced::check_key(service)?;
        ensure!(
            !handling.reading.trim().is_empty()
                && handling.reading.len() <= 300
                && !handling.reading.contains('\n'),
            "[handling.{service}] reads its clause in one line"
        );
        ensure!(
            handling.from.is_whole(),
            "[handling.{service}] names a source and the day it was read"
        );
    }
    for (key, maker) in &file.maker {
        sourced::check_key(key)?;
        ensure!(!maker.name.trim().is_empty(), "[maker.{key}] has no name");
        if let Some(country) = &maker.country {
            ensure!(
                country.value.len() == 2 && country.value.bytes().all(|c| c.is_ascii_uppercase()),
                "[maker.{key}] country is a two-letter code, not {:?}",
                link_format::clean(&country.value)
            );
            ensure!(
                country.from.is_whole(),
                "[maker.{key}] country names a source and the day it was read"
            );
        }
    }
    Ok(())
}

impl File {
    /// What is wrong with the whole file, one line each: a score not from
    /// the pinned index, a model naming a maker the file lacks, or a fact last read more than
    /// `window` days before `today`. Link's own file passes before it
    /// ships; yours is not held to it.
    pub fn audit(&self, today: &str, window: i64) -> Vec<String> {
        let mut problems = Vec::new();
        let now = day(today);
        let stale = |from: &Source| match (now, day(&from.checked)) {
            (Some(now), Some(then)) => now - then > window,
            _ => true,
        };
        let version = self.index.as_ref().map(|index| index.version.as_str());
        for (name, facts) in &self.model {
            if let Some(score) = &facts.score {
                if Some(score.version.as_str()) != version {
                    problems.push(format!(
                        "{name}: its score is from {}, not the pinned index",
                        score.version
                    ));
                }
                if stale(&score.from) {
                    problems.push(format!("{name}: its score was read too long ago"));
                }
            }
            if let (Some(expires), Some(now)) = (facts.expires.as_deref().and_then(day), now)
                && expires <= now
            {
                problems.push(format!(
                    "{name}: it is past its expiry, {}",
                    facts.expires.as_deref().unwrap_or_default()
                ));
            }
            if let Some(license) = &facts.license
                && stale(&license.from)
            {
                problems.push(format!("{name}: its license was read too long ago"));
            }
            if let Some(read) = &facts.weights_read
                && stale(read)
            {
                problems.push(format!("{name}: its weights were checked too long ago"));
            }
            if let Some(listed) = &facts.listed
                && stale(listed)
            {
                problems.push(format!("{name}: its listing was read too long ago"));
            }
            if let Some(maker) = &facts.maker
                && !self.maker.contains_key(maker)
            {
                problems.push(format!("{name}: maker {maker} is not in the maker table"));
            }
        }
        for (key, maker) in &self.maker {
            if let Some(country) = &maker.country
                && stale(&country.from)
            {
                problems.push(format!("maker {key}: its country was read too long ago"));
            }
        }
        problems
    }
}

/// Link's facts, parsed once.
pub fn link() -> File {
    linked().clone()
}

/// [`link`], where it's only read.
pub(crate) fn linked() -> &'static File {
    // Checked by a test, and by the release before it ships a refreshed
    // file: Link's own always parses.
    static LINK: std::sync::LazyLock<File> =
        std::sync::LazyLock::new(|| parse(LINK_MODELS).unwrap_or_default());
    &LINK
}

/// Where your models file is: `~/.lnk/safe/models/facts.toml`.
pub fn path() -> anyhow::Result<std::path::PathBuf> {
    link_files::layout::Hidden::ModelFacts.try_path()
}

/// Your facts; none when there's no file.
pub fn yours() -> anyhow::Result<File> {
    let path = path()?;
    let text = match std::fs::metadata(&path) {
        Ok(meta) => {
            ensure!(
                meta.len() <= MAX_BYTES,
                "{} is more than {MAX_BYTES} bytes",
                path.display()
            );
            std::fs::read_to_string(&path).within(format!("reading {}", path.display()))?
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(File::default()),
        Err(err) => return Err(err).within(format!("reading {}", path.display())),
    };
    let file = parse(&text).within(format!("in {}", path.display()))?;
    ensure!(
        file.handling.is_empty(),
        "{} holds [handling]: Link reads each service's terms on your prompts itself, and yours cannot loosen them",
        path.display()
    );
    Ok(file)
}

/// `name` as Link's files match it: its own, after a router's prefix
/// (`anthropic/claude-sonnet-5.6`), without a dated snapshot's suffix
/// (Anthropic's `-20251001`, OpenAI's `-2024-08-06`), lowercase, `.` read
/// as `-`.
pub fn plain(name: &str) -> String {
    let name = name.rsplit('/').next().unwrap_or(name);
    let plain = name.to_ascii_lowercase().replace('.', "-");
    // `-` then the date's shape, `d` a digit.
    for shape in ["-dddddddd", "-dddd-dd-dd"] {
        let Some(at) = plain.len().checked_sub(shape.len()) else {
            continue;
        };
        let dated = plain.as_bytes()[at..]
            .iter()
            .zip(shape.bytes())
            .all(|(b, s)| {
                if s == b'd' {
                    b.is_ascii_digit()
                } else {
                    *b == s
                }
            });
        if at > 0 && dated {
            return plain[..at].to_string();
        }
    }
    plain
}

impl File {
    /// `name`'s entry: by its own name, else by its [`plain`] one.
    pub fn find(&self, name: &str) -> Option<&Facts> {
        if let Some(facts) = self.model.get(name) {
            return Some(facts);
        }
        let wanted = plain(name);
        self.model
            .iter()
            .find(|(known, _)| plain(known) == wanted)
            .map(|(_, facts)| facts)
    }
}

/// `name`'s facts: Link's (`link`), each field yours where `yours` sets
/// it. None when neither knows the model.
pub fn facts(name: &str, link: &File, yours: &File) -> Option<Known> {
    let theirs = link.find(name);
    let mine = yours.find(name);
    if theirs.is_none() && mine.is_none() {
        return None;
    }
    let theirs = theirs.cloned().unwrap_or_default();
    let mine = mine.cloned().unwrap_or_default();
    let mut set = Vec::new();
    for (key, is) in [
        ("window", mine.window.is_some()),
        ("answer", mine.answer.is_some()),
        ("thinking", mine.thinking.is_some()),
        ("price", mine.price.is_some()),
        ("above", !mine.above.is_empty()),
        ("cache", !mine.cache.is_empty()),
        ("listed", mine.listed.is_some()),
        ("weights_read", mine.weights_read.is_some()),
        ("title", mine.title.is_some()),
        ("maker", mine.maker.is_some()),
        ("weights", mine.weights.is_some()),
        ("tools", mine.tools.is_some()),
        ("released", mine.released.is_some()),
        ("license", mine.license.is_some()),
        ("score", mine.score.is_some()),
        ("routed", mine.routed.is_some()),
        ("expires", mine.expires.is_some()),
        ("superseded", mine.superseded),
    ] {
        if is {
            set.push(key.to_string());
        }
    }
    Some(Known {
        name: name.to_string(),
        facts: Facts {
            window: mine.window.or(theirs.window),
            answer: mine.answer.or(theirs.answer),
            thinking: mine.thinking.or(theirs.thinking),
            price: mine.price.or(theirs.price),
            above: match mine.above.is_empty() {
                true => theirs.above,
                false => mine.above,
            },
            cache: match mine.cache.is_empty() {
                true => theirs.cache,
                false => mine.cache,
            },
            listed: mine.listed.or(theirs.listed),
            weights_read: mine.weights_read.or(theirs.weights_read),
            title: mine.title.or(theirs.title),
            maker: mine.maker.or(theirs.maker),
            weights: mine.weights.or(theirs.weights),
            tools: mine.tools.or(theirs.tools),
            released: mine.released.or(theirs.released),
            license: mine.license.or(theirs.license),
            score: mine.score.or(theirs.score),
            routed: mine.routed.or(theirs.routed),
            expires: mine.expires.or(theirs.expires),
            superseded: mine.superseded || theirs.superseded,
        },
        yours: set,
    })
}

/// `name`'s facts as this machine knows them: Link's, and yours.
pub fn known(name: &str) -> anyhow::Result<Option<Known>> {
    Ok(facts(name, &link(), &yours()?))
}

#[cfg(test)]
mod tests;
