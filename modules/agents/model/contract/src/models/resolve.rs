//! Which models to offer a person who has chosen a service: every model
//! the service serves, the ones Link may recommend, and the rows worth
//! choosing between. Facts and policy in, rows out: no network, no clock
//! but the day it is given, and no preference for anyone.

use std::collections::BTreeMap;

use super::policy::{Filter, Level, Policy, Rules, Traits};
use super::{Facts, File, Weights, day, plain, selection};

/// One model a service serves, with each fact a column shows. A fact
/// Link doesn't hold is `None`, and a model missing one a recommendation
/// needs is never recommended.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    /// Its id as the service names it: what a route is built from.
    pub id: String,
    /// What a person reads, `Gemini Helium`.
    pub name: String,
    pub maker_key: Option<String>,
    pub maker: Option<String>,
    pub country: Option<String>,
    pub weights: Option<Weights>,
    /// Its license's name, as read.
    pub license: Option<String>,
    /// What that name allows, where a reading of it exists.
    pub class: Option<super::License>,
    /// Dollars a million tokens, input plus output.
    pub price: Option<f64>,
    /// Its listed score, on the pinned index.
    pub score: Option<f64>,
    /// A score placed for a model with none listed.
    pub placed: Option<Placed>,
    pub tools: Option<bool>,
    pub released: Option<String>,
    /// The day it is retired.
    pub expires: Option<String>,
}

/// How a score that is not listed was placed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum How {
    /// From a line through the maker's own listed scores.
    Estimated,
    /// From the scores of the models nearest in price, whoever made them.
    Guessed,
}

impl How {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Estimated => "estimated",
            Self::Guessed => "guessed",
        }
    }
}

/// A score placed for a model that has none listed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placed {
    pub value: f64,
    pub how: How,
}

impl Entry {
    /// The score its level comes from: the listed one, else the placed one.
    pub fn level_score(&self) -> Option<f64> {
        self.score.or(self.placed.map(|p| p.value))
    }

    /// The score a policy's `min_score` and the recommendation count:
    /// listed or estimated, never guessed.
    pub fn counted_score(&self) -> Option<f64> {
        self.score.or(self
            .placed
            .filter(|p| p.how == How::Estimated)
            .map(|p| p.value))
    }

    /// `listed`, `estimated`, `guessed`, or `none`: where its score is from.
    pub fn how(&self) -> &'static str {
        match (self.score, self.placed) {
            (Some(_), _) => "listed",
            (None, Some(placed)) => placed.how.as_str(),
            (None, None) => "none",
        }
    }
}

/// What a person asked for.
#[derive(Clone, Debug)]
pub struct Request<'a> {
    pub service: &'a str,
    pub level: Level,
    /// Only this maker's models, when the person chose one.
    pub maker: Option<&'a str>,
    /// Rows to show, at least one.
    pub rows: usize,
    /// Today, as `today_day` counts it.
    pub today: i64,
}

/// The rows of a table and what they leave out.
#[derive(Clone, Debug, PartialEq)]
pub struct Pick {
    /// The level's models, by price, as many as were asked for: the three
    /// labeled rows always among them.
    pub rows: Vec<Entry>,
    /// The lowest price in the level.
    pub cheapest: usize,
    /// The highest score for its price among models whose score is listed
    /// or estimated, else the cheapest.
    pub recommended: usize,
    /// The highest listed score in the level, when any model has one.
    pub top: Option<usize>,
    /// The models that pass the owner's filters and the maker, and are not
    /// among these rows.
    pub hidden: usize,
    /// The level the rows are for: the one asked for, or the nearest that
    /// has a model.
    pub level: Level,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Outcome {
    /// The service serves no model Link has facts of: a person names one.
    Unserved,
    /// The service breaks the data rule, or its terms are unread: why, in a
    /// sentence. No model of it is recommended.
    Barred(String),
    /// No model passes the owner's filters at all.
    Short {
        level: Level,
    },
    Picked(Pick),
}

/// The facts of `key`, and of every other entry of the same model under
/// another name (a router's), the first that holds each.
fn merged(file: &File, key: &str) -> Facts {
    let wanted = plain(key);
    let mut out = file.model.get(key).cloned().unwrap_or_default();
    for (name, facts) in &file.model {
        if name == key || plain(name) != wanted {
            continue;
        }
        out.maker = out.maker.or_else(|| facts.maker.clone());
        out.title = out.title.or_else(|| facts.title.clone());
        out.weights = out.weights.or(facts.weights);
        out.tools = out.tools.or(facts.tools);
        out.released = out.released.or_else(|| facts.released.clone());
        out.license = out.license.or_else(|| facts.license.clone());
        out.score = out.score.or_else(|| facts.score.clone());
        out.listed = out.listed.or_else(|| facts.listed.clone());
        out.weights_read = out.weights_read.or_else(|| facts.weights_read.clone());
    }
    out
}

/// A model's id on `service`, when it serves it.
fn served(service: &str, key: &str, facts: &Facts) -> Option<String> {
    // A first party serves its own models, by their own ids.
    if let Some(owner) = selection::owner(key)
        && owner.id() == service
    {
        return Some(key.to_string());
    }
    (service == "openrouter")
        .then(|| {
            facts.routed.clone().or_else(|| {
                (key.contains('/') && key != "openrouter/auto").then(|| key.to_string())
            })
        })
        .flatten()
}

/// Every model `service` serves that Link has facts of, each with the
/// facts it holds. A score from another version than the file's pinned
/// one counts as none. A superseded model is no entry: it's looked up by
/// its name, never chosen from a list.
pub fn entries(file: &File, service: &str) -> Vec<Entry> {
    let version = file.index.as_ref().map(|index| index.version.as_str());
    let mut out: BTreeMap<String, Entry> = BTreeMap::new();
    for (key, own) in &file.model {
        let Some(id) = served(service, key, own).filter(|_| !own.superseded) else {
            continue;
        };
        let facts = merged(file, key);
        let maker_key = facts.maker.clone();
        let maker = maker_key.as_deref().and_then(|k| file.maker.get(k));
        let entry = Entry {
            name: facts.title.clone().unwrap_or_else(|| id.clone()),
            id: id.clone(),
            maker: maker.map(|m| m.name.clone()),
            country: maker
                .and_then(|m| m.country.as_ref())
                .map(|c| c.value.clone()),
            maker_key,
            weights: facts.weights,
            license: facts.license.as_ref().map(|l| l.name.clone()),
            class: facts
                .license
                .as_ref()
                .and_then(|l| super::policy::class_of(file, &l.name)),
            price: facts.price.map(|p| cents(p.input + p.output)),
            score: facts
                .score
                .as_ref()
                .filter(|s| Some(s.version.as_str()) == version)
                .map(|s| s.value),
            placed: None,
            tools: facts.tools,
            released: facts.released.clone(),
            expires: facts.expires.clone(),
        };
        out.insert(id, entry);
    }
    let mut all: Vec<Entry> = out.into_values().collect();
    place(&mut all, &reference(file));
    all.sort_by(order);
    all
}

/// `log2` of a price, for placing a score along a line of prices.
fn log_price(entry: &Entry) -> Option<f64> {
    entry.price.filter(|p| *p > 0.0).map(f64::log2)
}

/// A model whose listed score places others: its log price, score, maker
/// and name.
type Point = (f64, f64, Option<String>, String);

/// Every held model with a listed score and a price, whatever service
/// serves it, once each, so a model is placed the same on every service.
fn reference(file: &File) -> Vec<Point> {
    let version = file.index.as_ref().map(|index| index.version.as_str());
    let mut seen = std::collections::BTreeSet::new();
    let mut out = Vec::new();
    for (key, own) in &file.model {
        if own.superseded || !seen.insert(plain(key)) {
            continue;
        }
        let facts = merged(file, key);
        let score = facts
            .score
            .as_ref()
            .filter(|s| Some(s.version.as_str()) == version)
            .map(|s| s.value);
        let price = facts.price.map(|p| cents(p.input + p.output));
        if let (Some(score), Some(price)) = (score, price)
            && price > 0.0
        {
            out.push((price.log2(), score, facts.maker.clone(), plain(key)));
        }
    }
    out
}

/// Places a score on every model that has none listed. Where its maker has
/// models with listed scores at two or more prices and its price is between
/// the cheapest and dearest of them, the score is read off a line through
/// them in the log of the price, models at one price averaged: estimated.
/// Otherwise it is the median of the four models with a listed score nearest
/// in price, whoever made them: guessed. A placed score is never listed.
fn place(all: &mut [Entry], listed: &[Point]) {
    let placed: Vec<Option<Placed>> = all
        .iter()
        .map(|e| {
            if e.score.is_some() {
                return None;
            }
            let at = log_price(e)?;
            // The maker's line: its listed scores, averaged at one price.
            let mut line: Vec<(f64, f64, usize)> = Vec::new();
            for (price, score, maker, _) in listed {
                if maker.is_none() || *maker != e.maker_key {
                    continue;
                }
                match line.iter_mut().find(|(p, _, _)| (p - price).abs() < 1e-9) {
                    Some((_, total, n)) => {
                        *total += score;
                        *n += 1;
                    }
                    None => line.push((*price, *score, 1)),
                }
            }
            let mut line: Vec<(f64, f64)> = line
                .into_iter()
                .map(|(p, total, n)| (p, total / n as f64))
                .collect();
            line.sort_by(|a, b| a.0.total_cmp(&b.0));
            if line.len() >= 2 && at >= line[0].0 - 1e-9 && at <= line[line.len() - 1].0 + 1e-9 {
                let below = line.iter().rev().find(|(p, _)| *p <= at + 1e-9)?;
                let above = line.iter().find(|(p, _)| *p >= at - 1e-9)?;
                let value = if (above.0 - below.0).abs() < 1e-9 {
                    below.1
                } else {
                    below.1 + (above.1 - below.1) * (at - below.0) / (above.0 - below.0)
                };
                return Some(Placed {
                    value,
                    how: How::Estimated,
                });
            }
            let mut near: Vec<&Point> = listed.iter().collect();
            near.sort_by(|a, b| {
                (a.0 - at)
                    .abs()
                    .total_cmp(&(b.0 - at).abs())
                    .then_with(|| a.0.total_cmp(&b.0))
                    .then_with(|| a.3.cmp(&b.3))
            });
            let mut nearest: Vec<f64> = near.iter().take(4).map(|n| n.1).collect();
            if nearest.is_empty() {
                return None;
            }
            nearest.sort_by(f64::total_cmp);
            let mid = nearest.len() / 2;
            let value = if nearest.len().is_multiple_of(2) {
                (nearest[mid - 1] + nearest[mid]) / 2.0
            } else {
                nearest[mid]
            };
            Some(Placed {
                value,
                how: How::Guessed,
            })
        })
        .collect();
    for (entry, placed) in all.iter_mut().zip(placed) {
        entry.placed = placed;
    }
}

/// `dollars` rounded to the millionth, so two sums that are one price
/// compare equal, as does a price and the floor it was set to.
fn cents(dollars: f64) -> f64 {
    (dollars * 1e6).round() / 1e6
}

/// By price, then the newer release, then the name; a model with no
/// price last. A score never orders rows.
fn order(a: &Entry, b: &Entry) -> std::cmp::Ordering {
    let price = |e: &Entry| e.price.unwrap_or(f64::MAX);
    price(a)
        .total_cmp(&price(b))
        .then_with(|| b.released.cmp(&a.released))
        .then_with(|| a.name.cmp(&b.name))
}

/// Whether Link may recommend `entry`: every required fact present, terms
/// that are not the excluded ones, tools, recent, and inside the policy. A
/// license, a score, weights and a country are optional, and an unknown
/// license is not an excluded one.
fn eligible(entry: &Entry, rules: &Rules, filter: &Filter, recent: i64, today: i64) -> bool {
    let (Some(_), Some(_), Some(released)) = (
        entry.price,
        entry.maker_key.as_deref(),
        entry.released.as_deref().and_then(day),
    ) else {
        return false;
    };
    entry.class != Some(rules.excluded_license)
        && entry.tools == Some(true)
        && today - released <= recent
        && released <= today
        && entry
            .expires
            .as_deref()
            .and_then(day)
            .is_none_or(|expires| expires > today)
        && filter.allows(&traits(entry))
}

/// What a filter may ask of `entry`, each fact as far as it is known.
fn traits(entry: &Entry) -> Traits<'_> {
    Traits {
        maker: entry.maker_key.as_deref(),
        country: entry.country.as_deref(),
        weights: entry.weights,
        license: entry.class,
        price: entry.price,
        score: entry.counted_score(),
    }
}

/// The key of the maker `named` names among `held`'s: its key or the name
/// the table prints, in any case. Where none is, the keys `held` has, sorted.
pub fn maker_key(held: &[Entry], named: &str) -> Result<String, Vec<String>> {
    let found = held.iter().find_map(|e| {
        let key = e.maker_key.as_deref()?;
        (key == named
            || key.eq_ignore_ascii_case(named)
            || e.maker
                .as_deref()
                .is_some_and(|name| name.eq_ignore_ascii_case(named)))
        .then(|| key.to_string())
    });
    found.ok_or_else(|| {
        let mut have: Vec<String> = held.iter().filter_map(|e| e.maker_key.clone()).collect();
        have.sort_unstable();
        have.dedup();
        have
    })
}

/// The filter a request holds a model to: your policy's, with the maker you
/// name as one more of its makers. A maker is a filter like any other, so a
/// maker named and the same maker in your policy are one thing everywhere.
pub fn effective(policy: &Policy, maker: Option<&str>) -> Filter {
    let mut filter = policy.filter.clone().unwrap_or_default();
    if let Some(maker) = maker {
        filter.makers = Some(match filter.makers.take() {
            Some(held) => held.into_iter().filter(|m| m == maker).collect(),
            None => vec![maker.to_string()],
        });
    }
    filter
}

/// What a refusal says to do next, from where the person can act: whether
/// `--all` would list models that qualify, and whether any filter (your
/// policy's or the maker named) is set. Loosening filters is advised only
/// where one is set.
pub fn advice(policy: &Policy, maker: Option<&str>, listable: bool) -> String {
    let filters = effective(policy, maker).narrows();
    match (listable, filters) {
        (true, true) => "List the models that qualify with --all, choose another service, or loosen your filters (--maker or your policy file).",
        (true, false) => "List the models that qualify with --all, or choose another service.",
        (false, false) => "Choose another service.",
        (false, true) => "Choose another service, or loosen your filters (--maker or your policy file).",
    }
    .to_string()
}

/// Every model of `service` that passes the filters you set: your policy's
/// and the maker you name, which are one thing. Link's own rules, such as
/// its license and tools rules and its window unless you set `window_months`,
/// are not filters here, so a full list shows what they would remove. A filter
/// drops a model only for a fact it needs, so a model with no price or maker
/// stays unless a filter asks for one, and a window you set drops a model with
/// no release date, as the short table does. Empty where the service's terms
/// break the data rule, Link's own `no_training` included, as the short table
/// is.
pub fn offered(
    file: &File,
    policy: &Policy,
    service: &str,
    maker: Option<&str>,
    today: i64,
) -> Vec<Entry> {
    if super::policy::barred(file, service, policy).is_some() {
        return Vec::new();
    }
    let filter = effective(policy, maker);
    let recent = super::policy::recent_days(policy);
    entries(file, service)
        .into_iter()
        .filter(|e| filter.allows(&traits(e)))
        .filter(|e| {
            filter.window_months.is_none()
                || e.released
                    .as_deref()
                    .and_then(day)
                    .is_some_and(|released| today - released <= recent)
        })
        .collect()
}

/// The filters, from your policy and the maker you name, that alone leave
/// no model of the request's service, each with why where Link knows: so a
/// refusal can say which of your settings removed everything, or that models
/// are left but none can be recommended.
pub fn blame(file: &File, rules: &Rules, policy: &Policy, request: &Request<'_>) -> Vec<String> {
    let set = effective(policy, request.maker);
    let held = entries(file, request.service);
    // Each filter is tried under Link's own window, or yours where it is
    // wider, so a window that empties the list blames only itself.
    let own = super::policy::window_days(rules.recent_months);
    let recent = super::policy::recent_days(policy);
    let own = own.max(recent);
    let none_with = |only: Filter| {
        !held
            .iter()
            .any(|e| eligible(e, rules, &only, own, request.today))
    };
    let no_country = held.iter().all(|e| e.country.is_none());
    let no_score = held.iter().all(|e| e.counted_score().is_none());
    let mut said = Vec::new();
    macro_rules! only {
        ($field:ident, $name:expr, $why:expr) => {
            if set.$field.is_some()
                && none_with(Filter {
                    $field: set.$field.clone(),
                    ..Filter::default()
                })
            {
                said.push(format!("your {} filter matches no model{}", $name, $why));
            }
        };
    }
    let country = if no_country {
        ", because no maker's country is known yet"
    } else {
        ""
    };
    only!(weights, "weights", "");
    only!(license, "license", "");
    // A maker you name outside your policy's makers leaves none of them.
    let outside = request.maker.filter(|maker| {
        policy
            .filter
            .as_ref()
            .and_then(|f| f.makers.as_ref())
            .is_some_and(|makers| !makers.iter().any(|m| m == maker))
    });
    match outside {
        Some(maker) => said.push(format!(
            "the maker {} is not among your policy's makers",
            super::policy::maker_name(file, maker)
        )),
        None => only!(makers, "makers", ""),
    }
    only!(regions, "regions", country);
    only!(countries, "countries", country);
    only!(max_price, "max_price", "");
    only!(
        min_score,
        "min_score",
        if no_score {
            ", because no model has a score yet"
        } else {
            ""
        }
    );
    // A window you set removes what Link's own window would have left.
    if set.window_months.is_some()
        && !held
            .iter()
            .any(|e| eligible(e, rules, &Filter::default(), recent, request.today))
        && !none_with(Filter::default())
    {
        said.push(
            "your window_months filter matches no model, because every one is older".to_string(),
        );
    }
    if said.is_empty() {
        let left = held
            .iter()
            .filter(|e| eligible(e, rules, &set, recent, request.today))
            .count();
        if left > 0 {
            // Models qualify, so nothing is chosen only where the level
            // search found none: two or more guesses in each level.
            if matches!(resolve(file, rules, policy, request), Outcome::Short { .. }) {
                said.push(format!(
                    "{left} models qualify, but every score is a guess and no level holds just one, so none can be chosen"
                ));
            }
        } else if !none_with(Filter::default()) && set.narrows() {
            // Together they leave nothing, though each alone leaves some.
            said.push("your filters together match no model".to_string());
        }
    }
    said
}

/// Of two models, the better one by score, then the better kind of score, then the newer release, then
/// the earlier name: the order every tie is broken in.
fn tie(a: &Entry, b: &Entry) -> std::cmp::Ordering {
    // At one score a listed one beats an estimated one, and that a guessed.
    let rank = |e: &Entry| match e.how() {
        "listed" => 0,
        "estimated" => 1,
        _ => 2,
    };
    let score = |e: &Entry| e.level_score().unwrap_or(f64::MIN);
    score(b)
        .total_cmp(&score(a))
        .then_with(|| rank(a).cmp(&rank(b)))
        .then_with(|| b.released.cmp(&a.released))
        .then_with(|| a.name.cmp(&b.name))
}

impl Pick {
    /// The row `choice` names: a level without a listed score has no top
    /// score, and offers the recommended row instead.
    pub fn at(&self, choice: super::policy::Choice) -> usize {
        use super::policy::Choice;
        match choice {
            Choice::Cheapest => self.cheapest,
            Choice::Top => self.top.unwrap_or(self.recommended),
            Choice::Recommended => self.recommended,
        }
    }
}

/// What `request` is offered, from `file`'s facts under `rules` and `policy`.
///
/// Every model that passes the policy has a level, the highest score floor
/// its score reaches, placed where it lists none. The table is the asked
/// level's models, or where it has none the nearest level that has one,
/// looking up first and then down, with three labeled rows: the cheapest,
/// the recommended (the most score for its price among those whose score is
/// listed or estimated) and the top score (the highest listed one).
pub fn resolve(file: &File, rules: &Rules, policy: &Policy, request: &Request<'_>) -> Outcome {
    let all = entries(file, request.service);
    if all.is_empty() {
        return Outcome::Unserved;
    }
    if let Some(why) = super::policy::barred(file, request.service, policy) {
        return Outcome::Barred(why);
    }
    let filter = effective(policy, request.maker);
    let today = request.today;
    let recent = super::policy::recent_days(policy);
    let shown: Vec<Entry> = all
        .iter()
        .filter(|e| eligible(e, rules, &filter, recent, today))
        .cloned()
        .collect();
    let level_of = |e: &Entry| e.level_score().map_or(Level::Min, |s| rules.level_of(s));
    let levels = super::policy::LEVELS;
    let asked = levels
        .iter()
        .position(|l| *l == request.level)
        .unwrap_or_default();
    // Nearest above first, one with a listed or estimated model; then a
    // guess alone in its level, which nothing listed sits above; then the
    // nearest below that has either.
    let has = |l: Level| {
        shown
            .iter()
            .any(|e| level_of(e) == l && e.counted_score().is_some())
    };
    let alone = |l: Level| shown.iter().filter(|e| level_of(e) == l).count() == 1;
    let up = || (asked..levels.len()).map(|at| levels[at]);
    let down = || (0..asked).rev().map(|at| levels[at]);
    let level = up()
        .find(|l| has(*l))
        .or_else(|| up().find(|l| alone(*l)))
        .or_else(|| down().find(|l| has(*l) || alone(*l)));
    let Some(level) = level else {
        return Outcome::Short {
            level: request.level,
        };
    };
    let price = |e: &Entry| e.price.unwrap_or(f64::MAX);
    let mut inside: Vec<Entry> = shown
        .iter()
        .filter(|e| level_of(e) == level)
        .cloned()
        .collect();
    inside.sort_by(|a, b| price(a).total_cmp(&price(b)).then_with(|| tie(a, b)));
    let cheapest = inside[0].id.clone();
    let value = |e: &Entry| e.counted_score().map(|s| s / price(e));
    let recommended = inside
        .iter()
        .filter(|e| value(e).is_some_and(f64::is_finite))
        .max_by(|a, b| {
            value(a)
                .unwrap_or_default()
                .total_cmp(&value(b).unwrap_or_default())
                .then_with(|| tie(b, a))
        })
        .map_or_else(|| cheapest.clone(), |e| e.id.clone());
    let top = inside
        .iter()
        .filter(|e| e.score.is_some() || (inside.len() == 1 && e.how() == "guessed"))
        .min_by(|a, b| tie(a, b))
        .map(|e| e.id.clone());
    // At most `rows`, in price order, the three labeled rows always among
    // them.
    let limit = request.rows.max(1);
    let must = |e: &Entry| e.id == cheapest || e.id == recommended || Some(&e.id) == top.as_ref();
    let mut keep = inside;
    if keep.len() > limit {
        let mut room = limit.saturating_sub(keep.iter().filter(|e| must(e)).count());
        keep.retain(|e| {
            must(e) || {
                let taken = room > 0;
                room = room.saturating_sub(1);
                taken
            }
        });
    }
    let hidden = shown.len() - keep.len();
    let at = |id: &str| {
        keep.iter()
            .position(|e| e.id == id)
            .expect("a labeled row is kept")
    };
    Outcome::Picked(Pick {
        cheapest: at(&cheapest),
        recommended: at(&recommended),
        top: top.as_deref().map(at),
        rows: keep,
        hidden,
        level,
    })
}

/// The line that says a table is for another level than the one asked,
/// naming your filters where you set any, a maker named among them.
pub fn stepped(
    asked: Level,
    shown: Level,
    service: &str,
    policy: &Policy,
    maker: Option<&str>,
) -> String {
    let limited = effective(policy, maker).narrows();
    format!(
        "No {asked} model through {service}{}, so showing {shown}.",
        if limited { " under your filters" } else { "" }
    )
}

/// What a level offers on a service, the pick your policy names: the model,
/// if one is. How an agent that names a level and not a model is answered.
pub fn recommend(
    file: &File,
    rules: &Rules,
    policy: &Policy,
    request: &Request<'_>,
) -> Option<Entry> {
    match resolve(file, rules, policy, request) {
        Outcome::Picked(pick) => Some(pick.rows[pick.at(super::policy::pick(policy))].clone()),
        _ => None,
    }
}

/// Link's facts with yours over them, as every model chooser reads them.
pub fn facts_file() -> anyhow::Result<File> {
    let link = super::link();
    let yours = super::yours()?;
    let mut file = link.clone();
    for key in yours.model.keys() {
        if let Some(known) = super::facts(key, &link, &yours) {
            file.model.insert(key.clone(), known.facts);
        }
    }
    file.maker.extend(yours.maker);
    file.license.extend(yours.license);
    file.index = yours.index.or(file.index);
    Ok(file)
}

/// What each level recommends on `service`, by level name: the levels
/// with a model, the others left out.
pub fn names(
    file: &File,
    rules: &Rules,
    policy: &Policy,
    service: &str,
    maker: Option<&str>,
    today: i64,
) -> BTreeMap<String, String> {
    super::policy::LEVELS
        .into_iter()
        .filter_map(|level| {
            let request = Request {
                service,
                level,
                maker,
                rows: rules.rows,
                today,
            };
            Some((
                level.to_string(),
                recommend(file, rules, policy, &request)?.id,
            ))
        })
        .collect()
}

/// The level whose name `name` is, if it is one.
pub fn level(name: &str) -> Option<Level> {
    super::policy::LEVELS
        .into_iter()
        .find(|level| level.as_str() == name)
}

#[cfg(test)]
mod tests;
