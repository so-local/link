//! Which models Link may recommend: Link's default rules, narrowed by the
//! owner's filter. A policy only removes models; it never reorders them.

use anyhow::{Context, ensure};
use serde::Deserialize;

pub use crate::declared::{
    Choice, Data, Level, Recommendations as Policy, RecommendationsFilter as Filter,
};
use crate::{File, License, Maker, Weights};

mod sending;
pub use sending::{SENT_NOTHING, portless, refused, refused_for, service, service_at};

/// Link's rules, data beside this code.
const RULES: &str = include_str!("rules.toml");
const REGIONS: &str = include_str!("regions.toml");
const LICENSES: &str = include_str!("licenses.toml");

/// How Link ranks models, the same for everyone.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rules {
    /// Terms that keep a model from being recommended.
    pub excluded_license: License,
    /// A model is recommended only if released within this many months.
    pub recent_months: i64,
    /// Rows the default table shows.
    pub rows: usize,
    /// The lowest score of each level.
    pub score_floor: ScoreFloor,
}

/// The lowest score each level above `min` asks for, on the pinned index.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct ScoreFloor {
    pub low: f64,
    pub medium: f64,
    pub high: f64,
    pub max: f64,
}

impl Rules {
    /// The level a score reaches: the highest floor it is at or above, and
    /// `min` under them all.
    pub fn level_of(&self, score: f64) -> Level {
        let floors = &self.score_floor;
        [
            (Level::Max, floors.max),
            (Level::High, floors.high),
            (Level::Medium, floors.medium),
            (Level::Low, floors.low),
        ]
        .into_iter()
        .find(|(_, floor)| score >= *floor)
        .map_or(Level::Min, |(level, _)| level)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Regions {
    region: std::collections::BTreeMap<String, Vec<String>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Licenses {
    license: std::collections::BTreeMap<String, crate::Terms>,
}

/// Link's reading of each named license, parsed once.
pub fn licenses() -> &'static std::collections::BTreeMap<String, crate::Terms> {
    static PARSED: std::sync::LazyLock<std::collections::BTreeMap<String, crate::Terms>> =
        std::sync::LazyLock::new(|| {
            toml::from_str::<Licenses>(LICENSES)
                .expect("licenses.toml is checked by its test")
                .license
        });
    &PARSED
}

/// What `name` allows, by your reading of it or else Link's; none for a
/// license neither has read.
pub fn class_of(file: &File, name: &str) -> Option<License> {
    file.license
        .get(name)
        .or_else(|| licenses().get(name))
        .map(|terms| terms.class)
}

/// What a harness that names a level and not a model takes of it: yours,
/// else the recommended model.
pub fn pick(policy: &Policy) -> Choice {
    policy
        .filter
        .as_ref()
        .and_then(|filter| filter.pick)
        .unwrap_or(Choice::Recommended)
}

/// The data rule in force: yours, else Link's default, which refuses any
/// host that trains on your prompts.
pub fn data(policy: &Policy) -> Data {
    policy
        .filter
        .as_ref()
        .and_then(|filter| filter.data)
        .unwrap_or(Data::NoTraining)
}

/// The data rule a request that asks for `asked` goes under: that or the
/// owner's ([`data`]), whichever is stricter, so a caller may tighten the
/// owner's rule and never loosen it.
pub fn held(policy: &Policy, asked: Option<Data>) -> Data {
    let owner = data(policy);
    match (owner, asked.unwrap_or(owner)) {
        (Data::ZeroRetention, _) | (_, Data::ZeroRetention) => Data::ZeroRetention,
        (Data::NoTraining, _) | (_, Data::NoTraining) => Data::NoTraining,
        (Data::TrainingAllowed, Data::TrainingAllowed) => Data::TrainingAllowed,
    }
}

/// Whether the owner confirmed that `service`, a provider or a host of the
/// owner's, keeps none of their prompts.
fn agreed(policy: &Policy, service: &str) -> bool {
    policy
        .filter
        .as_ref()
        .and_then(|filter| filter.zero_retention_agreements.as_ref())
        .is_some_and(|agreed| agreed.iter().any(|named| named == service))
}

/// Why `service` can't be recommended under the data rule of `policy`, or
/// none. Under `training_allowed` every service passes. OpenRouter
/// passes: each request carries the rule, and the hosts that break it are
/// refused there. Any other service is judged by its own terms, which
/// Link has read: one whose terms Link has not read, or that let it
/// train on prompts, is refused, and so is one that keeps prompts under
/// `zero_retention`, unless the owner confirmed an agreement with it.
pub fn barred(file: &File, service: &str, policy: &Policy) -> Option<String> {
    let rule = data(policy);
    if service == "openrouter" || rule == Data::TrainingAllowed {
        return None;
    }
    let Some(terms) = file.handling.get(service) else {
        return Some(format!(
            "Link has not read {service}'s terms on your prompts, so it recommends no {service} model."
        ));
    };
    if terms.trains {
        return Some(format!(
            "{service}'s terms let it train on your prompts, which Link refuses."
        ));
    }
    if rule == Data::ZeroRetention && terms.keeps && !agreed(policy, service) {
        return Some(format!(
            "{service}'s terms let it keep your prompts, and your data rule is zero_retention."
        ));
    }
    None
}

/// Link's rules, parsed once.
pub fn rules() -> &'static Rules {
    static RULES_PARSED: std::sync::LazyLock<Rules> = std::sync::LazyLock::new(|| {
        toml::from_str(RULES).expect("rules.toml is checked by its test")
    });
    &RULES_PARSED
}

/// Every level in increasing order.
pub const LEVELS: [Level; 5] = [
    Level::Min,
    Level::Low,
    Level::Medium,
    Level::High,
    Level::Max,
];

impl Level {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Min => "min",
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
            Self::Max => "max",
        }
    }
}

impl std::fmt::Display for Level {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        out.write_str(self.as_str())
    }
}

/// The world region of a country, from its two-letter code.
pub fn region(country: &str) -> Option<&'static str> {
    static TABLE: std::sync::LazyLock<Regions> = std::sync::LazyLock::new(|| {
        toml::from_str(REGIONS).expect("regions.toml is checked by its test")
    });
    TABLE
        .region
        .iter()
        .find(|(_, countries)| countries.iter().any(|c| c == country))
        .map(|(region, _)| region.as_str())
}

/// The days a window of `months` is: a month is a twelfth of a year.
pub fn window_days(months: i64) -> i64 {
    months * 365 / 12
}

/// The days a model may have been released ago to be recommended: the
/// owner's `window_months` where set, else Link's.
pub fn recent_days(policy: &Policy) -> i64 {
    let months = policy
        .filter
        .as_ref()
        .and_then(|filter| filter.window_months)
        .map_or(rules().recent_months, i64::from);
    window_days(months)
}

/// Every region name the table holds.
pub fn regions() -> Vec<&'static str> {
    static TABLE: std::sync::LazyLock<Regions> = std::sync::LazyLock::new(|| {
        toml::from_str(REGIONS).expect("regions.toml is checked by its test")
    });
    TABLE.region.keys().map(String::as_str).collect()
}

fn weights_of(weights: &crate::declared::RecommendationsFilterWeights) -> Weights {
    match weights {
        crate::declared::RecommendationsFilterWeights::Open => Weights::Open,
        crate::declared::RecommendationsFilterWeights::Closed => Weights::Closed,
    }
}

fn license_of(license: &crate::declared::RecommendationsFilterLicense) -> License {
    match license {
        crate::declared::RecommendationsFilterLicense::Permissive => License::Permissive,
    }
}

/// What a filter needs to know of a model: what a column of the full view
/// shows.
pub struct Traits<'a> {
    pub maker: Option<&'a str>,
    pub country: Option<&'a str>,
    pub weights: Option<Weights>,
    pub license: Option<License>,
    pub price: Option<f64>,
    pub score: Option<f64>,
}

impl Filter {
    /// Whether every field set holds for `of`. A maker with no known
    /// country, or a model with no known weights, score, maker or price,
    /// matches no filter on it, and holds against no other.
    pub fn allows(&self, of: &Traits<'_>) -> bool {
        self.weights
            .as_ref()
            .is_none_or(|w| Some(weights_of(w)) == of.weights)
            && self
                .license
                .as_ref()
                .is_none_or(|l| Some(license_of(l)) == of.license)
            && self
                .makers
                .as_ref()
                .is_none_or(|m| of.maker.is_some_and(|own| m.iter().any(|m| m == own)))
            && self
                .not_makers
                .as_ref()
                .is_none_or(|m| !of.maker.is_some_and(|own| m.iter().any(|m| m == own)))
            && self
                .countries
                .as_ref()
                .is_none_or(|c| of.country.is_some_and(|own| c.iter().any(|c| c == own)))
            && self.regions.as_ref().is_none_or(|r| {
                of.country
                    .and_then(region)
                    .is_some_and(|own| r.iter().any(|r| r == own))
            })
            && self
                .not_countries
                .as_ref()
                .is_none_or(|c| !of.country.is_some_and(|own| c.iter().any(|c| c == own)))
            && self.not_regions.as_ref().is_none_or(|r| {
                !of.country
                    .and_then(region)
                    .is_some_and(|own| r.iter().any(|r| r == own))
            })
            && self
                .max_price
                .is_none_or(|max| of.price.is_some_and(|price| price <= max))
            && self
                .min_score
                .is_none_or(|min| of.score.is_some_and(|score| score >= min))
    }

    /// Whether anything is set: a question names it when so.
    pub fn is_set(&self) -> bool {
        self.narrows() || self.pick.is_some_and(|pick| pick != Choice::Recommended)
    }

    /// Whether anything is set that removes models, which `pick` does not.
    pub fn narrows(&self) -> bool {
        // `no_training` is Link's own rule, so setting it changes nothing.
        let mut set = self.clone();
        set.data = set.data.filter(|data| *data != Data::NoTraining);
        set.zero_retention_agreements = None;
        set.pick = None;
        set != Filter::default()
    }

    /// `open weights only`, `US or FR`: what is set, in words, for a
    /// question to name.
    pub fn describe(&self) -> Vec<String> {
        let mut said = Vec::new();
        if let Some(weights) = &self.weights {
            said.push(format!("{} weights only", weights_of(weights).as_str()));
        }
        match self.data {
            Some(Data::ZeroRetention) => said.push("hosts that keep nothing only".to_string()),
            Some(Data::TrainingAllowed) => said.push("hosts may train on prompts".to_string()),
            _ => {}
        }
        if self.data == Some(Data::ZeroRetention)
            && let Some(agreed) = &self.zero_retention_agreements
            && !agreed.is_empty()
        {
            said.push(format!("zero retention agreed with {}", agreed.join(", ")));
        }
        match self.pick {
            Some(Choice::Cheapest) => said.push("the cheapest model of a level".to_string()),
            Some(Choice::Top) => said.push("the top score of a level".to_string()),
            _ => {}
        }
        if let Some(license) = &self.license {
            said.push(format!("{} license only", license_of(license).as_str()));
        }
        for (key, list) in [
            ("makers", &self.makers),
            ("not makers", &self.not_makers),
            ("regions", &self.regions),
            ("countries", &self.countries),
            ("not regions", &self.not_regions),
            ("not countries", &self.not_countries),
        ] {
            if let Some(list) = list {
                said.push(format!("{key}: {}", list.join(", ")));
            }
        }
        if let Some(months) = self.window_months {
            said.push(format!("released within {months} months"));
        }
        if let Some(max) = self.max_price {
            said.push(format!("at most ${max} per million tokens"));
        }
        if let Some(min) = self.min_score {
            said.push(format!("score at least {min}"));
        }
        said
    }
}

/// Strictly parses a policy file.
pub fn parse(text: &str) -> anyhow::Result<Policy> {
    link_spec::parse_spec::<Policy>(text)
}

pub fn saved() -> link_files::upgrade::Saved {
    link_files::upgrade::Saved::of::<Policy>()
}

/// Checks a policy against what Link knows: a maker named must exist, a
/// country is a two-letter code, a price is not nothing.
pub(crate) fn check(policy: &Policy) -> anyhow::Result<()> {
    let Some(filter) = &policy.filter else {
        return Ok(());
    };
    let known = crate::link().maker;
    for (field, makers) in [
        ("makers", &filter.makers),
        ("not_makers", &filter.not_makers),
    ] {
        for maker in makers.iter().flatten() {
            ensure!(
                known.contains_key(maker),
                "{field} names {:?}, a maker Link doesn't know",
                link_format::clean(maker)
            );
        }
    }
    for named in filter.zero_retention_agreements.iter().flatten() {
        sending::check(named)?;
    }
    for (field, list) in [
        ("regions", &filter.regions),
        ("not_regions", &filter.not_regions),
    ] {
        for region in list.iter().flatten() {
            ensure!(
                regions().contains(&region.as_str()),
                "{field} names {:?}, which is none of {}",
                link_format::clean(region),
                regions().join(", ")
            );
        }
    }
    for country in filter
        .countries
        .iter()
        .chain(&filter.not_countries)
        .flatten()
    {
        ensure!(
            country.len() == 2
                && country.bytes().all(|c| c.is_ascii_uppercase())
                && region(country).is_some(),
            "countries holds known two-letter codes (ISO 3166, as GB for the United Kingdom), not {:?}",
            link_format::clean(country)
        );
    }
    Ok(())
}

/// Link's default, which narrows nothing.
pub fn shipped() -> Policy {
    parse("schema = 1\n").expect("the default policy parses")
}

/// The owner's policy over Link's default; the default when there's no
/// file. A file that doesn't read is refused with its path.
pub fn load() -> anyhow::Result<Policy> {
    let path = link_files::layout::Hidden::ModelPolicy.try_path()?;
    let text = match std::fs::metadata(&path) {
        Ok(meta) => {
            ensure!(
                meta.len() <= super::MAX_BYTES,
                "model policy file is too large: {}",
                path.display()
            );
            std::fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))?
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(shipped()),
        Err(err) => return Err(err).with_context(|| format!("reading {}", path.display())),
    };
    parse_file(&text, &path.display().to_string())
}

/// The line and its text where a value `check` refused is written: the first
/// line holding the quoted value at or after the line that opens the key.
fn located(text: &str, said: &str) -> Option<(usize, String)> {
    // A range check says `filter.key: 0 is below 1`; a name check says
    // `key names "value"`.
    let (key, quoted) = match said.strip_prefix("filter.") {
        Some(rest) => {
            let (key, after) = rest.split_once(": ")?;
            (key, after.split_whitespace().next()?.to_string())
        }
        None => {
            let value = said.split('"').nth(1).filter(|v| !v.is_empty())?;
            (said.split_whitespace().next()?, format!("\"{value}\""))
        }
    };
    // Only the country check names no field, as it reads both lists.
    let keys: Vec<String> = match key {
        "countries" if said.starts_with("countries holds") => {
            vec!["countries".to_string(), "not_countries".to_string()]
        }
        _ => vec![key.to_string()],
    };
    let lines: Vec<&str> = text.lines().collect();
    let opens = |l: &str| {
        let l = l.trim_start();
        keys.iter().any(|k| {
            l.strip_prefix(k.as_str())
                .is_some_and(|rest| rest.trim_start().starts_with('='))
        })
    };
    let start = lines
        .iter()
        .position(|l| opens(l) && l.contains(&quoted))
        .or_else(|| {
            let open = lines.iter().position(|l| opens(l))?;
            (open..lines.len()).find(|&at| lines[at].contains(&quoted))
        })?;
    let at = (start..lines.len()).find(|&at| lines[at].contains(&quoted))?;
    Some((at + 1, lines[at].trim().to_string()))
}

/// A policy file's text, or a refusal that names the file, the line, the
/// key and its bad value, and what is allowed: what a person gave, never
/// a fault of Link's.
pub fn parse_file(text: &str, path: &str) -> anyhow::Result<Policy> {
    parse(text).map_err(|err| {
        // The parser's text: "... at line N, column M", a pointer, then its message.
        let full = format!("{err:#}");
        let line = full
            .split("at line ")
            .nth(1)
            .and_then(|rest| rest.split(',').next())
            .and_then(|n| n.trim().parse::<usize>().ok());
        let said = match (line, full.lines().last()) {
            (Some(line), Some(message)) if full.contains("TOML parse error") => {
                let source = text.lines().nth(line - 1).unwrap_or_default().trim();
                format!(
                    "{path}, line {line}, {source}: {}",
                    link_format::clean(&message.trim().replace('`', "\""))
                )
            }
            _ => match located(text, &full) {
                Some((line, source)) => format!(
                    "{path}, line {line}, {source}: {}",
                    link_format::clean(&full)
                ),
                None => format!("{path}: {}", link_format::clean(&full)),
            },
        };
        link_files::refused(anyhow::anyhow!(said))
    })
}

/// A maker's name for a person, else its key.
pub fn maker_name<'a>(file: &'a File, key: &'a str) -> &'a str {
    file.maker
        .get(key)
        .map_or(key, |maker: &Maker| maker.name.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines_before_tests(text: &str) -> &str {
        text.split("#[cfg(test)]").next().unwrap_or(text)
    }

    /// No shipped rule names a maker, country, region or kind of weights:
    /// the rules, the resolver and the policy's code are read for each.
    #[test]
    fn no_shipped_rule_names_a_maker_a_country_a_region_or_weights() {
        let mut named: Vec<String> = [
            "anthropic",
            "openai",
            "google",
            "deepseek",
            "qwen",
            "alibaba",
            "z-ai",
            "zhipu",
            "mistral",
            "moonshot",
            "minimax",
            "x-ai",
            "xai",
            "meta",
            "amazon",
            "cohere",
            "nvidia",
            "stepfun",
            "bytedance",
            "xiaomi",
            "microsoft",
            "baidu",
            "tencent",
        ]
        .map(str::to_string)
        .to_vec();
        for (key, maker) in &crate::link().maker {
            named.push(key.to_lowercase());
            named.push(maker.name.to_lowercase());
        }
        named.extend(regions().iter().map(|r| r.to_lowercase()));
        let rules = include_str!("rules.toml");
        let sources = [
            ("rules.toml", rules),
            ("policy.rs", lines_before_tests(include_str!("policy.rs"))),
            ("resolve.rs", lines_before_tests(include_str!("resolve.rs"))),
            ("table.rs", lines_before_tests(include_str!("table.rs"))),
            ("refresh.rs", lines_before_tests(include_str!("refresh.rs"))),
            (
                "selecting.rs",
                lines_before_tests(include_str!("../../../../agent/src/model/selecting.rs")),
            ),
            (
                "main.rs",
                lines_before_tests(include_str!("../../../src/main.rs")),
            ),
            (
                "answered.rs",
                lines_before_tests(include_str!("../../../../agent/src/model/answered.rs")),
            ),
        ];
        for (file, text) in sources {
            let lower = text.to_lowercase();
            // The agent's picker names the built-in services, which are
            // plumbing and not a preference: only the rules and the model
            // contract's own code are scanned for makers.
            let services = file == "selecting.rs" || file == "answered.rs";
            for name in named.iter().filter(|_| !services) {
                assert!(
                    !lower.contains(&format!("\"{name}\""))
                        && !lower.contains(&format!("= {name}")),
                    "{file} names {name}"
                );
            }
            for word in ["open", "closed"] {
                assert!(
                    !lower.contains(&format!("\"{word}\"")),
                    "{file} names {word} weights"
                );
            }
            // A quoted two-letter capital is a country code.
            for part in text.split('"').skip(1).step_by(2) {
                assert!(
                    !(part.len() == 2 && part.bytes().all(|b| b.is_ascii_uppercase())),
                    "{file} names a country, {part}"
                );
            }
        }
        assert!(
            rules
                .lines()
                .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
                .count()
                == 8,
            "the rules are score floors, a window, a row count and a license, nothing else"
        );
    }

    #[test]
    fn an_unknown_maker_region_or_country_names_its_line_and_key() {
        for (line, key, value) in [
            ("not_makers = [\"nobody\"]", "not_makers", "nobody"),
            ("makers = [\"anthropic\", \"nobody\"]", "makers", "nobody"),
            ("regions = [\"Atlantis\"]", "regions", "Atlantis"),
            ("not_regions = [\"Atlantis\"]", "not_regions", "Atlantis"),
            ("countries = [\"XX\"]", "countries", "XX"),
            ("not_countries = [\"xx\"]", "not_countries", "xx"),
        ] {
            let text = format!("schema = 1\n[filter]\n{line}\n");
            let err = parse_file(&text, "policy.toml").unwrap_err();
            assert!(err.chain().any(|c| c.is::<link_files::Refused>()), "{key}");
            let said = format!("{err:#}");
            for part in ["policy.toml, line 3", key, value] {
                assert!(said.contains(part), "{key}: {said}");
            }
        }
    }

    #[test]
    fn a_number_out_of_range_names_its_line_key_and_value() {
        for (line, key, value) in [
            ("window_months = 0", "window_months", "0"),
            ("window_months = 99", "window_months", "99"),
            ("max_price = -1", "max_price", "-1"),
            ("min_score = 101", "min_score", "101"),
        ] {
            let text = format!("schema = 1\n[filter]\n{line}\n");
            let err = parse_file(&text, "policy.toml").unwrap_err();
            let said = format!("{err:#}");
            for part in ["policy.toml, line 3", key, value] {
                assert!(said.contains(part), "{line}: {said}");
            }
        }
    }

    #[test]
    fn a_key_is_matched_exactly_when_a_value_is_located() {
        let text = "schema = 1\n[filter]\nnot_makers = [\"nobody\"]\nmakers = [\"nobody\"]\n";
        let err = parse_file(text, "policy.toml").unwrap_err();
        let said = format!("{err:#}");
        // The check reads `makers` first, so its refusal is for line 4.
        assert!(said.contains("line 4, makers = "), "{said}");
        assert!(said.contains("makers names"), "{said}");
    }

    #[test]
    fn a_policy_value_nobody_allows_is_refused_by_file_line_key_and_value() {
        for (line, key, value, allowed) in [
            ("pick = \"best\"", "pick", "best", "cheapest"),
            ("data = \"bogus\"", "data", "bogus", "zero_retention"),
            ("license = \"weird\"", "license", "weird", "permissive"),
        ] {
            let err =
                parse_file(&format!("schema = 1\n[filter]\n{line}\n"), "policy.toml").unwrap_err();
            assert!(err.chain().any(|c| c.is::<link_files::Refused>()), "{key}");
            let said = format!("{err:#}");
            for part in ["policy.toml", "line 3", key, value, allowed] {
                assert!(said.contains(part), "{key}: {said}");
            }
            assert!(!said.contains("TOML parse error"), "{said}");
        }
    }

    #[test]
    fn the_rules_and_the_region_table_read_and_a_country_has_one_region() {
        assert_eq!(rules().rows, 6);
        assert_eq!(rules().excluded_license, License::Restricted);
        let mut seen = std::collections::BTreeSet::new();
        for (region, countries) in &toml::from_str::<Regions>(REGIONS).unwrap().region {
            for country in countries {
                assert!(
                    seen.insert(country.clone()),
                    "{country} is in two regions, one is {region}"
                );
                assert_eq!(country.len(), 2);
            }
        }
        assert_eq!(region("FR"), Some("Europe"));
        assert_eq!(region("ZZ"), None);
    }

    #[test]
    fn the_declared_policy_specification_matches_its_reader() {
        let mut problems = link_spec::check_shape::<Policy>();
        problems.extend(link_spec::check_roundtrip::<Policy>());
        problems.extend(link_spec::check_type_refusals::<Policy>());
        problems.extend(link_spec::check_structural_types::<Policy>());
        problems.extend(link_spec::check_container_type_refusals::<Policy>());
        problems.extend(link_spec::check_required_refusals::<Policy>());
        problems.extend(link_spec::check_omissions::<Policy>());
        assert!(problems.is_empty(), "{}", problems.join("\n"));
    }

    #[test]
    fn a_bad_owner_policy_is_refused_and_a_good_one_reads() {
        for text in [
            "schema = 2\n",
            "schema = 1\n[filter]\nweights = \"heavy\"\n",
            "schema = 1\n[filter]\nmax_price = -1.0\n",
            "schema = 1\n[filter]\nmin_score = 101.0\n",
            "schema = 1\n[filter]\nregions = [\"Atlantis\"]\n",
            "schema = 1\n[filter]\ncountries = [\"usa\"]\n",
            "schema = 1\n[filter]\nmakers = [\"no-such-maker\"]\n",
            "schema = 1\n[filter]\nprefer = \"cheap\"\n",
            "schema = 1\nendpoint = \"https://elsewhere.example\"\n",
        ] {
            assert!(parse(text).is_err(), "accepted {text}");
        }
        let ok = parse("schema = 1\n[filter]\nweights = \"open\"\nregions = [\"Americas\", \"Europe\"]\ncountries = [\"US\", \"FR\"]\nmax_price = 20.0\nmin_score = 50\n").unwrap();
        let filter = ok.filter.unwrap();
        assert!(filter.is_set());
        assert!(!shipped().filter.unwrap_or_default().is_set());
        assert_eq!(filter.describe()[0], "open weights only");
    }

    #[test]
    fn a_filter_combines_as_and() {
        let filter = parse(
            "schema = 1\n[filter]\nweights = \"open\"\ncountries = [\"US\"]\nmax_price = 10.0\n",
        )
        .unwrap()
        .filter
        .unwrap();
        let of = |weights, country, price| Traits {
            maker: Some("acme"),
            country,
            weights: Some(weights),
            license: None,
            price: Some(price),
            score: Some(50.0),
        };
        assert!(filter.allows(&of(Weights::Open, Some("US"), 9.0)));
        assert!(!filter.allows(&of(Weights::Closed, Some("US"), 9.0)));
        assert!(!filter.allows(&of(Weights::Open, Some("FR"), 9.0)));
        assert!(
            !filter.allows(&of(Weights::Open, None, 9.0)),
            "no known country matches none"
        );
        assert!(!filter.allows(&of(Weights::Open, Some("US"), 11.0)));
    }

    #[test]
    fn an_owner_license_filter_matches_only_a_known_license() {
        let filter = parse("schema = 1\n[filter]\nlicense = \"permissive\"\n")
            .unwrap()
            .filter
            .unwrap();
        let of = |license| Traits {
            maker: Some("acme"),
            country: None,
            weights: None,
            license,
            price: Some(9.0),
            score: None,
        };
        assert!(filter.allows(&of(Some(License::Permissive))));
        assert!(!filter.allows(&of(Some(License::Restricted))));
        assert!(!filter.allows(&of(None)), "an unknown license matches none");
    }

    #[test]
    fn not_countries_and_not_regions_remove_only_makers_known_to_be_there() {
        let filter =
            parse("schema = 1\n[filter]\nnot_countries = [\"CN\"]\nnot_regions = [\"Europe\"]\n")
                .unwrap()
                .filter
                .unwrap();
        let of = |country| Traits {
            maker: Some("acme"),
            country,
            weights: None,
            license: None,
            price: Some(9.0),
            score: None,
        };
        assert!(!filter.allows(&of(Some("CN"))));
        assert!(!filter.allows(&of(Some("FR"))), "France is in Europe");
        assert!(filter.allows(&of(Some("US"))));
        assert!(filter.allows(&of(None)), "an unknown country stays");
        assert!(parse("schema = 1\n[filter]\nnot_regions = [\"Atlantis\"]\n").is_err());
        assert!(parse("schema = 1\n[filter]\nnot_countries = [\"china\"]\n").is_err());
    }

    #[test]
    fn the_data_rule_defaults_to_no_training_and_zero_retention_is_named() {
        assert_eq!(data(&shipped()), Data::NoTraining);
        let kept = parse("schema = 1\n[filter]\ndata = \"zero_retention\"\n").unwrap();
        assert_eq!(data(&kept), Data::ZeroRetention);
        let said = kept.filter.unwrap();
        assert!(said.is_set());
        assert_eq!(said.describe(), ["hosts that keep nothing only"]);
        // Link's own rule, said again, changes nothing.
        let same = parse("schema = 1\n[filter]\ndata = \"no_training\"\n").unwrap();
        assert!(!same.filter.unwrap().is_set());
        // Only the owner's own word lifts it.
        let lifted = parse("schema = 1\n[filter]\ndata = \"training_allowed\"\n").unwrap();
        assert_eq!(data(&lifted), Data::TrainingAllowed);
        assert_eq!(
            lifted.filter.unwrap().describe(),
            ["hosts may train on prompts"]
        );
        assert!(parse("schema = 1\n[filter]\ndata = \"allow_training\"\n").is_err());
    }

    /// The owner's policy with only the data rule `data`.
    pub(super) fn ruled(data: Data) -> Policy {
        let mut policy = shipped();
        policy.filter.get_or_insert_default().data = Some(data);
        policy
    }

    /// The owner's policy under `zero_retention`, agreed with `agreed`.
    pub(super) fn agreeing(agreed: &str) -> Policy {
        parse(&format!(
            "schema = 1\n[filter]\ndata = \"zero_retention\"\nzero_retention_agreements = [{agreed}]\n"
        ))
        .unwrap()
    }

    #[test]
    fn an_agreement_names_a_provider_or_a_host_and_narrows_nothing() {
        let write = "write one of them, or the host alone";
        for (wrong, says) in [
            ("antropic", write),
            ("no-such-service", write),
            ("https://gw.example/v1", write),
            ("gw.example/v1", write),
            ("gw.example:8443", write),
            ("*.gw.example", write),
            ("GW.example", write),
            ("gw.example.", write),
            ("gw..example", write),
            ("-gw.example", write),
            ("192.0.2.300", write),
            // Named by its provider, whose hosts are one service.
            ("api.openai.com", "write \"openai\""),
            ("eu.api.anthropic.com", "write \"anthropic\""),
            ("openrouter", "needs no agreement"),
            ("openrouter.ai", "needs no agreement"),
        ] {
            let text = format!("schema = 1\n[filter]\nzero_retention_agreements = [\"{wrong}\"]\n");
            let said = format!("{:#}", parse_file(&text, "policy.toml").unwrap_err());
            for part in ["policy.toml", "line 3", wrong, says] {
                assert!(said.contains(part), "{part}: {said}");
            }
        }
        for host in ["gw.example", "gpu_1.gw.example", "192.0.2.7", "2001:db8::7"] {
            agreeing(&format!("\"{host}\""));
        }
        let alone = parse("schema = 1\n[filter]\nzero_retention_agreements = [\"openai\"]\n");
        let filter = alone.unwrap().filter.unwrap();
        assert!(!filter.is_set());
        assert!(filter.describe().is_empty());
        assert_eq!(
            agreeing("\"openai\"").filter.unwrap().describe()[1],
            "zero retention agreed with openai"
        );
    }

    #[test]
    fn a_request_goes_under_the_stricter_of_its_rule_and_the_owners() {
        use Data::{NoTraining, TrainingAllowed, ZeroRetention};
        for (owner, asked, goes) in [
            // Asked for none, the owner's.
            ("training_allowed", None, TrainingAllowed),
            ("no_training", None, NoTraining),
            ("zero_retention", None, ZeroRetention),
            // The caller is stricter.
            ("training_allowed", Some(NoTraining), NoTraining),
            ("training_allowed", Some(ZeroRetention), ZeroRetention),
            ("no_training", Some(ZeroRetention), ZeroRetention),
            // The owner is stricter.
            ("no_training", Some(TrainingAllowed), NoTraining),
            ("zero_retention", Some(TrainingAllowed), ZeroRetention),
            ("zero_retention", Some(NoTraining), ZeroRetention),
        ] {
            let set = format!("schema = 1\n[filter]\ndata = \"{owner}\"\n");
            let policy = parse(&set).unwrap();
            assert_eq!(held(&policy, asked), goes, "{owner}, asked {asked:?}");
        }
        assert_eq!(held(&shipped(), None), NoTraining);
    }

    #[test]
    fn a_direct_service_is_judged_by_the_terms_link_read() {
        let file = crate::link();
        assert_eq!(barred(&file, "anthropic", &ruled(Data::NoTraining)), None);
        assert_eq!(barred(&file, "openai", &ruled(Data::NoTraining)), None);
        // Their terms keep prompts, so zero retention refuses them.
        assert!(
            barred(&file, "anthropic", &ruled(Data::ZeroRetention))
                .unwrap()
                .contains("keep your prompts")
        );
        // A service Link has not read is refused, whatever you set.
        for rule in [Data::NoTraining, Data::ZeroRetention] {
            assert!(
                barred(&file, "no-such-service", &ruled(rule))
                    .unwrap()
                    .contains("has not read")
            );
        }
        // A confirmed host may be sent prompts, and is still not one Link
        // recommends: it has read no terms of it.
        assert!(barred(&file, "gw.example", &agreeing("\"gw.example\"")).is_some());
        // Lifted, even a service Link has not read passes.
        assert_eq!(
            barred(&file, "no-such-service", &ruled(Data::TrainingAllowed)),
            None
        );
        // OpenRouter is held to the rule on each request instead.
        assert_eq!(
            barred(&file, "openrouter", &ruled(Data::ZeroRetention)),
            None
        );
        // Terms that let a service train refuse it, and only Link's reading counts.
        let mut training = file.clone();
        let mut terms = training.handling["anthropic"].clone();
        terms.trains = true;
        training.handling.insert("anthropic".into(), terms);
        assert!(
            barred(&training, "anthropic", &ruled(Data::NoTraining))
                .unwrap()
                .contains("train")
        );
    }
}
