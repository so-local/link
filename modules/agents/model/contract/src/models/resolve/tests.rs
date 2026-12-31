use super::*;
use crate::policy::{self, rules};

/// `(id, title, maker, price in+out, score, license, weights, released)`:
/// the plan's example, on OpenRouter. A score of 0 is none known.
type Row = (
    &'static str,
    &'static str,
    &'static str,
    f64,
    u32,
    &'static str,
    &'static str,
    &'static str,
);
const ROWS: [Row; 8] = [
    (
        "moonshotai/kimi-k3.1-pro",
        "Kimi K3.1 Pro",
        "moonshotai",
        8.3,
        43,
        "restricted",
        "open",
        "2026-11-01",
    ),
    (
        "google/gemini-helium",
        "Gemini Helium",
        "google",
        9.0,
        55,
        "permissive",
        "closed",
        "2026-11-02",
    ),
    (
        "openai/gpt-6.2-sol",
        "GPT-6.2 Sol",
        "openai",
        12.0,
        54,
        "permissive",
        "closed",
        "2026-11-20",
    ),
    (
        "anthropic/claude-sonnet-5.6",
        "Claude Sonnet 5.6",
        "anthropic",
        12.0,
        52,
        "permissive",
        "closed",
        "2026-10-04",
    ),
    (
        "google/gemini-4-neon",
        "Gemini 4 Neon",
        "google",
        18.0,
        59,
        "permissive",
        "closed",
        "2026-11-03",
    ),
    (
        "anthropic/claude-opus-5.6",
        "Claude Opus 5.6",
        "anthropic",
        24.0,
        55,
        "permissive",
        "closed",
        "2026-10-05",
    ),
    (
        "openai/gpt-6.3-astra",
        "GPT-6.3 Astra",
        "openai",
        48.0,
        62,
        "permissive",
        "closed",
        "2026-12-01",
    ),
    (
        "anthropic/claude-fable-5.2",
        "Fable 5.2",
        "anthropic",
        48.0,
        62,
        "permissive",
        "closed",
        "2026-12-02",
    ),
];

fn file_of(rows: &[Row]) -> File {
    let mut text = String::from(
        "schema = 1\n[index]\nname = \"Artificial Analysis Intelligence Index\"\nversion = \"v5.1\"\ndated = \"2026-12\"\n\
         [maker.moonshotai]\nname = \"Moonshot\"\ncountry = { value = \"CN\", source = \"s\", checked = \"2026-12-21\" }\n\
         [maker.google]\nname = \"Google\"\ncountry = { value = \"US\", source = \"s\", checked = \"2026-12-21\" }\n\
         [maker.anthropic]\nname = \"Anthropic\"\ncountry = { value = \"US\", source = \"s\", checked = \"2026-12-21\" }\n\
         [maker.openai]\nname = \"OpenAI\"\n",
    );
    for (id, title, maker, price, score, license, weights, released) in rows {
        text.push_str(&format!(
            "[model.\"{id}\"]\ntitle = \"{title}\"\nmaker = \"{maker}\"\nwindow = 200000\nprice = {{ input = {}, output = {} }}\n\
             weights = \"{weights}\"\ntools = true\nreleased = \"{released}\"\n\
             listed = {{ source = \"c\", checked = \"2026-12-21\" }}\n\
             license = {{ name = \"{}\", source = \"t\", checked = \"2026-12-21\" }}\n",
            price / 3.0,
            price * 2.0 / 3.0,
            if *license == "restricted" {
                "cc-by-nc-4.0"
            } else {
                "mit"
            }
        ));
        if *score > 0 {
            text.push_str(&format!(
                "score = {{ value = {score}.0, version = \"v5.1\", source = \"i\", checked = \"2026-12-21\" }}\n"
            ));
        }
    }
    crate::parse(&text).expect("the fixture is a facts file")
}

fn fixture() -> File {
    file_of(&ROWS)
}

fn ask(file: &File, policy: &Policy, level: Level, rows: usize) -> Outcome {
    resolve(
        file,
        rules(),
        policy,
        &Request {
            service: "openrouter",
            level,
            maker: None,
            rows,
            today: day("2026-12-21").unwrap(),
        },
    )
}

fn names(pick: &Pick) -> Vec<&str> {
    pick.rows.iter().map(|e| e.name.as_str()).collect()
}

fn picked(outcome: Outcome) -> Pick {
    match outcome {
        Outcome::Picked(pick) => pick,
        other => panic!("not a pick: {other:?}"),
    }
}

fn recommended(file: &File, level: Level) -> (String, Level) {
    let pick = picked(ask(file, &policy::shipped(), level, 6));
    (pick.rows[pick.recommended].name.clone(), pick.level)
}

#[test]
fn a_restricted_license_is_never_recommended_whoever_made_it() {
    let file = fixture();
    let kimi = entries(&file, "openrouter")
        .into_iter()
        .find(|e| e.name == "Kimi K3.1 Pro")
        .unwrap();
    assert!(!eligible(
        &kimi,
        rules(),
        &Filter::default(),
        183,
        day("2026-12-21").unwrap()
    ));
    let pick = picked(ask(&file, &policy::shipped(), Level::Min, 6));
    assert!(!names(&pick).contains(&"Kimi K3.1 Pro"));
}

#[test]
fn a_missing_required_fact_means_no_recommendation_and_a_blank_in_the_full_view() {
    for fact in ["price", "tools", "released", "maker"] {
        let mut file = fixture();
        let facts = file.model.get_mut("google/gemini-helium").unwrap();
        match fact {
            "price" => facts.price = None,
            "tools" => facts.tools = None,
            "released" => facts.released = None,
            _ => facts.maker = None,
        }
        let pick = picked(ask(&file, &policy::shipped(), Level::Min, 6));
        assert!(!names(&pick).contains(&"Gemini Helium"), "{fact}");
        assert!(
            entries(&file, "openrouter")
                .iter()
                .any(|e| e.name == "Gemini Helium"),
            "{fact}"
        );
    }
}

#[test]
fn a_score_from_another_index_version_counts_as_none() {
    let mut file = fixture();
    file.model
        .get_mut("google/gemini-4-neon")
        .unwrap()
        .score
        .as_mut()
        .unwrap()
        .version = "v5.0".into();
    let neon = entries(&file, "openrouter")
        .into_iter()
        .find(|e| e.name == "Gemini 4 Neon")
        .unwrap();
    assert_eq!(neon.score, None);
}

#[test]
fn a_model_older_than_the_window_or_without_tools_is_not_recommended() {
    let mut file = fixture();
    file.model.get_mut("openai/gpt-6.3-astra").unwrap().released = Some("2026-01-01".into());
    file.model.get_mut("google/gemini-4-neon").unwrap().tools = Some(false);
    let pick = picked(ask(&file, &policy::shipped(), Level::Min, 6));
    assert!(!names(&pick).contains(&"Gemini 4 Neon") && !names(&pick).contains(&"GPT-6.3 Astra"));
    assert!(
        entries(&file, "openrouter")
            .iter()
            .any(|e| e.name == "GPT-6.3 Astra")
    );
}

#[test]
fn a_service_with_no_models_of_facts_has_nothing_to_offer() {
    let file = fixture();
    let request = Request {
        service: "acme",
        level: Level::Low,
        maker: None,
        rows: 6,
        today: day("2026-12-21").unwrap(),
    };
    assert_eq!(
        resolve(&file, rules(), &policy::shipped(), &request),
        Outcome::Unserved
    );
}

#[test]
fn a_chosen_maker_narrows_the_rows() {
    let file = fixture();
    let request = Request {
        service: "openrouter",
        level: Level::Min,
        maker: Some("anthropic"),
        rows: 6,
        today: day("2026-12-21").unwrap(),
    };
    let pick = picked(resolve(&file, rules(), &policy::shipped(), &request));
    assert!(
        pick.rows
            .iter()
            .all(|e| e.maker.as_deref() == Some("Anthropic"))
    );
}

#[test]
fn a_first_party_model_is_served_directly_and_through_a_router_by_its_routed_id() {
    let file = crate::parse(
        "schema = 1\n[model.\"claude-sonnet-5-6\"]\nrouted = \"anthropic/claude-sonnet-5.6\"\nwindow = 200000\n\
         [model.\"google/x\"]\nwindow = 200000\n",
    )
    .unwrap();
    let ids = |service| {
        entries(&file, service)
            .into_iter()
            .map(|e| e.id)
            .collect::<Vec<_>>()
    };
    assert_eq!(ids("anthropic"), ["claude-sonnet-5-6"]);
    assert_eq!(ids("openai"), Vec::<String>::new());
    assert_eq!(
        ids("openrouter"),
        ["anthropic/claude-sonnet-5.6", "google/x"]
    );
}

#[test]
fn an_unknown_license_is_recommended_and_a_restricted_one_is_not() {
    let mut file = fixture();
    file.model.get_mut("google/gemini-helium").unwrap().license = None;
    let pick = picked(ask(&file, &policy::shipped(), Level::High, 6));
    assert!(names(&pick).contains(&"Gemini Helium"), "unknown license");
    assert!(
        !names(&pick).contains(&"Kimi K3.1 Pro"),
        "restricted license"
    );
}

#[test]
fn a_license_name_nobody_has_read_is_recommended_and_your_reading_wins() {
    let mut file = fixture();
    file.model.get_mut("google/gemini-helium").unwrap().license = Some(crate::Licensed {
        name: "their-own-terms".into(),
        from: crate::Source {
            source: "s".into(),
            checked: "2026-12-21".into(),
        },
    });
    let pick = picked(ask(&file, &policy::shipped(), Level::High, 6));
    assert!(names(&pick).contains(&"Gemini Helium"), "unclassified");
    // Your reading of a name classifies it, and a restricted one is out.
    file.license.insert(
        "their-own-terms".into(),
        crate::Terms {
            class: crate::License::Restricted,
            reading: "mine".into(),
        },
    );
    let pick = picked(ask(&file, &policy::shipped(), Level::High, 6));
    assert!(
        !names(&pick).contains(&"Gemini Helium"),
        "restricted by you"
    );
    // Your reading of a name Link has read wins over Link's.
    file.license.insert(
        "mit".into(),
        crate::Terms {
            class: crate::License::Restricted,
            reading: "mine".into(),
        },
    );
    assert_eq!(
        policy::class_of(&file, "mit"),
        Some(crate::License::Restricted)
    );
}

#[test]
fn every_license_link_names_is_read_but_the_ones_listed_unread() {
    // Named from a model card with no text Link could read.
    let unread = ["openmdw-1.1"];
    for (key, facts) in &crate::link().model {
        if let Some(license) = &facts.license {
            assert!(
                policy::licenses().contains_key(&license.name)
                    || unread.contains(&license.name.as_str()),
                "{key} names a license Link has no reading of: {}",
                license.name
            );
        }
    }
    for (name, terms) in policy::licenses() {
        assert!(!terms.reading.trim().is_empty(), "{name} has no reading");
    }
}

#[test]
fn a_service_that_breaks_the_data_rule_recommends_nothing() {
    let file = crate::link();
    let ask = |service: &'static str| Request {
        service,
        level: Level::Low,
        maker: None,
        rows: 6,
        today: crate::today_day(),
    };
    let owner = |text: &str| super::super::policy::parse(text).unwrap();
    let shipped = super::super::policy::shipped();
    let rules = super::super::policy::rules();
    assert!(matches!(
        resolve(&file, rules, &shipped, &ask("anthropic")),
        Outcome::Picked(_)
    ));
    assert!(matches!(
        resolve(
            &file,
            rules,
            &owner("schema = 1\n[filter]\ndata = \"zero_retention\"\n"),
            &ask("anthropic")
        ),
        Outcome::Barred(_)
    ));
    // An agreement the owner confirmed recommends its service again, alone.
    let agreed = owner(
        "schema = 1\n[filter]\ndata = \"zero_retention\"\nzero_retention_agreements = [\"anthropic\"]\n",
    );
    assert!(matches!(
        resolve(&file, rules, &agreed, &ask("anthropic")),
        Outcome::Picked(_)
    ));
    assert!(matches!(
        resolve(&file, rules, &agreed, &ask("openai")),
        Outcome::Barred(_)
    ));
    // Terms Link has not read refuse the service whatever the owner sets.
    let mut unread = file.clone();
    unread.handling.clear();
    assert!(matches!(
        resolve(&unread, rules, &shipped, &ask("anthropic")),
        Outcome::Barred(_)
    ));
}

#[test]
fn a_model_is_not_recommended_on_or_after_its_expires_day() {
    let mut file = fixture();
    let before = recommended(&file, Level::High).0;
    assert_eq!(before, "Gemini Helium");
    file.model.get_mut("google/gemini-helium").unwrap().expires = Some("2026-12-21".into());
    let after = recommended(&file, Level::High).0;
    assert_ne!(after, before, "an expiry of today excludes the model");
    file.model.get_mut("google/gemini-helium").unwrap().expires = Some("2099-01-01".into());
    assert_eq!(recommended(&file, Level::High).0, before);
}

#[test]
fn country_filters_return_real_picks_on_openrouter() {
    let file = crate::link();
    let ask = |text: &str, level| {
        let policy = policy::parse(text).unwrap();
        match resolve(
            &file,
            rules(),
            &policy,
            &Request {
                service: "openrouter",
                level,
                maker: None,
                rows: 6,
                today: crate::today_day(),
            },
        ) {
            Outcome::Picked(pick) => pick,
            other => panic!("{text}: {other:?}"),
        }
    };
    let china = ask(
        "schema = 1\n[filter]\ncountries = [\"CN\"]\n",
        Level::Medium,
    );
    for row in &china.rows {
        assert_eq!(row.country.as_deref(), Some("CN"), "{row:?}");
    }
    let rest = ask(
        "schema = 1\n[filter]\nnot_countries = [\"US\"]\n",
        Level::Medium,
    );
    for row in &rest.rows {
        assert_ne!(row.country.as_deref(), Some("US"), "{row:?}");
    }
}

#[test]
fn each_level_offers_three_picks_by_score_floor() {
    let pick = picked(ask(&fixture(), &policy::shipped(), Level::High, 6));
    // Kimi is a restricted license. High holds Helium 55, Neon 59, Opus 55.
    assert_eq!(pick.level, Level::High);
    assert_eq!(pick.rows[pick.cheapest].name, "Gemini Helium");
    assert_eq!(pick.rows[pick.recommended].name, "Gemini Helium");
    assert_eq!(pick.rows[pick.top.unwrap()].name, "Gemini 4 Neon");
    let medium = picked(ask(&fixture(), &policy::shipped(), Level::Medium, 6));
    assert_eq!(names(&medium), ["GPT-6.2 Sol", "Claude Sonnet 5.6"]);
    let max = picked(ask(&fixture(), &policy::shipped(), Level::Max, 6));
    assert_eq!(
        names(&max),
        ["Fable 5.2", "GPT-6.3 Astra"],
        "newer first at one price and score"
    );
}

#[test]
fn a_level_with_no_model_shows_the_nearest_level_that_has_one() {
    let file = fixture();
    // Nothing scores under 50 but Kimi, and its license is restricted.
    assert_eq!(recommended(&file, Level::Min).1, Level::Medium);
    assert_eq!(recommended(&file, Level::Low).1, Level::Medium);
    let only_high = file_of(&[ROWS[1]]);
    assert_eq!(
        recommended(&only_high, Level::Max).1,
        Level::High,
        "look down when nothing is above"
    );
    assert_eq!(
        recommended(&only_high, Level::Medium).1,
        Level::High,
        "look up first"
    );
    let none = file_of(&[ROWS[0]]);
    assert_eq!(
        ask(&none, &policy::shipped(), Level::Min, 6),
        Outcome::Short { level: Level::Min }
    );
}

#[test]
fn every_model_passing_the_policy_is_listed_and_none_is_hidden_as_beaten() {
    let pick = picked(ask(&fixture(), &policy::shipped(), Level::High, 6));
    assert_eq!(
        names(&pick),
        ["Gemini Helium", "Gemini 4 Neon", "Claude Opus 5.6"]
    );
    let capped = picked(ask(&fixture(), &policy::shipped(), Level::High, 2));
    assert_eq!(capped.rows.len(), 2);
    assert_eq!(capped.hidden, 5, "models passing the policy and not shown");
    for at in [capped.cheapest, capped.recommended, capped.top.unwrap()] {
        assert!(at < capped.rows.len());
    }
}

#[test]
fn the_pick_setting_chooses_which_row_is_recommended() {
    let file = fixture();
    let ask_with = |text: &str| {
        let pick = picked(ask(&file, &policy::parse(text).unwrap(), Level::High, 6));
        pick.rows[pick.at(policy::pick(&policy::parse(text).unwrap()))]
            .name
            .clone()
    };
    assert_eq!(ask_with("schema = 1\n"), "Gemini Helium");
    assert_eq!(
        ask_with("schema = 1\n[filter]\npick = \"top\"\n"),
        "Gemini 4 Neon"
    );
    assert_eq!(
        ask_with("schema = 1\n[filter]\npick = \"cheapest\"\n"),
        "Gemini Helium"
    );
}

#[test]
fn an_owner_filter_only_removes() {
    let file = fixture();
    let capped = policy::parse("schema = 1\n[filter]\nmax_price = 20.0\n").unwrap();
    let pick = picked(ask(&file, &capped, Level::Max, 6));
    assert_eq!(pick.level, Level::High, "nothing under $20 reaches max");
    assert!(pick.rows.iter().all(|e| e.price.unwrap() <= 20.0));
    let scored = policy::parse("schema = 1\n[filter]\nmin_score = 58.0\n").unwrap();
    let pick = picked(ask(&file, &scored, Level::Min, 6));
    assert!(pick.rows.iter().all(|e| e.score.unwrap() >= 58.0));
    let europe = policy::parse("schema = 1\n[filter]\nregions = [\"Europe\"]\n").unwrap();
    assert_eq!(
        ask(&file, &europe, Level::Min, 6),
        Outcome::Short { level: Level::Min }
    );
}

#[test]
fn a_model_with_no_listed_score_is_placed_and_marked() {
    let mut file = file_of(&[ROWS[1], ROWS[2], ROWS[4], ROWS[7]]);
    // Strip Sol's score: its maker has one other model, so it is guessed
    // from the four nearest in price.
    file.model.get_mut("openai/gpt-6.2-sol").unwrap().score = None;
    let sol = entries(&file, "openrouter")
        .into_iter()
        .find(|e| e.name == "GPT-6.2 Sol")
        .unwrap();
    assert_eq!(sol.how(), "guessed");
    assert!(sol.score.is_none() && sol.level_score().is_some());
    // A guessed model never counts toward min_score.
    assert!(sol.counted_score().is_none());
}

fn how_of(file: &File, name: &str) -> (&'static str, Option<f64>) {
    let e = entries(file, "openrouter")
        .into_iter()
        .find(|e| e.name == name)
        .unwrap();
    (e.how(), e.level_score())
}

/// `(title, maker, price, score)` rows of one kind, for placement tests.
fn placing(unlisted: f64, others: &[(&'static str, &'static str, f64, u32)]) -> File {
    let mut rows: Vec<Row> = others
        .iter()
        .map(|(t, m, p, s)| {
            (
                Box::leak(format!("{m}/{}", t.to_lowercase().replace(' ', "-")).into_boxed_str())
                    as &'static str,
                *t,
                *m,
                *p,
                *s,
                "permissive",
                "closed",
                "2026-11-01",
            )
        })
        .collect();
    rows.push((
        "google/unlisted",
        "Unlisted",
        "google",
        unlisted,
        0,
        "permissive",
        "closed",
        "2026-11-01",
    ));
    file_of(&rows)
}

#[test]
fn a_score_is_estimated_along_its_makers_line_in_the_log_of_the_price() {
    let line = [
        ("Low One", "google", 8.0, 40),
        ("High One", "google", 32.0, 60),
    ];
    // $16 is halfway between $8 and $32 in log2.
    let (how, score) = how_of(&placing(16.0, &line), "Unlisted");
    assert_eq!((how, score), ("estimated", Some(50.0)));
    // At the price of a listed model, that model's score.
    let (how, score) = how_of(&placing(8.0, &line), "Unlisted");
    assert_eq!((how, score), ("estimated", Some(40.0)));
}

#[test]
fn a_price_outside_its_makers_line_or_a_maker_with_one_price_is_guessed() {
    let line = [
        ("Low One", "google", 8.0, 40),
        ("High One", "google", 32.0, 60),
        ("Near A", "openai", 60.0, 30),
        ("Near B", "openai", 70.0, 50),
        ("Near C", "anthropic", 80.0, 54),
        ("Near D", "anthropic", 90.0, 58),
    ];
    // Above its maker's dearest model: the median of the four nearest.
    let (how, score) = how_of(&placing(64.0, &line), "Unlisted");
    assert_eq!((how, score), ("guessed", Some(52.0)));
    let one_price = [("Only A", "google", 8.0, 40), ("Only B", "google", 8.0, 60)];
    assert_eq!(how_of(&placing(8.0, &one_price), "Unlisted").0, "guessed");
}

#[test]
fn a_level_with_only_a_guessed_model_is_skipped_and_the_guess_is_never_recommended() {
    let file = placing(
        1.05,
        &[
            ("M One", "anthropic", 1.0, 10),
            ("M Two", "openai", 1.1, 20),
            ("M Three", "moonshotai", 1.2, 60),
            ("M Four", "openai", 1.3, 70),
        ],
    );
    assert_eq!(how_of(&file, "Unlisted"), ("guessed", Some(40.0)));
    let mut file = file;
    let mut twin = file.model["google/unlisted"].clone();
    twin.title = Some("Twin".into());
    file.model.insert("google/twin".into(), twin);
    let pick = picked(ask(&file, &policy::shipped(), Level::Low, 6));
    assert_eq!(
        pick.level,
        Level::High,
        "low holds only guesses, so step up"
    );
    assert!(!names(&pick).contains(&"Unlisted"));
    let pick = picked(ask(&file, &policy::shipped(), Level::Medium, 6));
    assert_eq!(pick.level, Level::High);
    // Where the level has other candidates the guess may be the cheapest.
    let cheap = placing(
        0.5,
        &[
            ("M One", "anthropic", 1.0, 56),
            ("M Two", "openai", 1.1, 57),
            ("M Three", "moonshotai", 1.2, 58),
            ("M Four", "openai", 1.3, 59),
        ],
    );
    let pick = picked(ask(&cheap, &policy::shipped(), Level::High, 6));
    assert_eq!(pick.rows[pick.cheapest].name, "Unlisted");
    assert_ne!(pick.rows[pick.recommended].name, "Unlisted");
}

#[test]
fn a_model_is_placed_the_same_on_every_service() {
    let file = crate::link();
    let level = |service: &str| {
        entries(&file, service)
            .into_iter()
            .find(|e| e.name == "GPT-5.6 Cyber")
            .map(|e| (e.how(), e.level_score()))
    };
    assert_eq!(level("openrouter"), level("openai"));
}

#[test]
fn at_one_price_and_score_a_listed_score_beats_an_estimated_one() {
    let file = fixture();
    let listed = entries(&file, "openrouter")
        .into_iter()
        .find(|e| e.name == "GPT-6.2 Sol")
        .unwrap();
    let mut placed = listed.clone();
    placed.name = "A Earlier Name".into();
    placed.placed = Some(Placed {
        value: listed.score.unwrap(),
        how: How::Estimated,
    });
    placed.score = None;
    assert_eq!(tie(&listed, &placed), std::cmp::Ordering::Less);
    // The same kind of score: the newer release, then the earlier name.
    let mut newer = listed.clone();
    newer.released = Some("2026-12-31".into());
    assert_eq!(tie(&newer, &listed), std::cmp::Ordering::Less);
}

#[test]
fn a_score_lands_on_the_level_whose_floor_it_reaches() {
    let r = rules();
    for (score, level) in [
        (23.99, Level::Min),
        (24.0, Level::Low),
        (49.99, Level::Low),
        (50.0, Level::Medium),
        (54.99, Level::Medium),
        (55.0, Level::High),
        (60.99, Level::High),
        (61.0, Level::Max),
    ] {
        assert_eq!(r.level_of(score), level, "{score}");
    }
}

#[test]
fn a_guessed_model_alone_in_its_level_takes_every_pick_and_two_do_not() {
    let rows = [
        ("M One", "anthropic", 1.0, 10),
        ("M Two", "openai", 1.1, 20),
        ("M Three", "moonshotai", 1.2, 60),
        ("M Four", "openai", 1.3, 70),
    ];
    let file = placing(1.05, &rows);
    // The guess (40, low) is the only low model, but listed models sit
    // above it, so low steps up to them.
    let pick = picked(ask(&file, &policy::shipped(), Level::Low, 6));
    assert_eq!(pick.level, Level::High);
    assert!(!names(&pick).contains(&"Unlisted"));
    // With none of them left under the owner's filters, the lone guess is
    // the level's choice, and takes every pick.
    let alone = policy::parse("schema = 1\n[filter]\nmakers = [\"google\"]\n").unwrap();
    let pick = picked(ask(&file, &alone, Level::Low, 6));
    assert_eq!(pick.level, Level::Low);
    assert_eq!(names(&pick), ["Unlisted"]);
    assert_eq!(pick.cheapest, pick.recommended);
    assert_eq!(pick.top, Some(pick.recommended));
    // Asked for a level above it, the lone guess is the nearest below.
    let pick = picked(ask(&file, &alone, Level::Max, 6));
    assert_eq!(pick.level, Level::Low);
    // A second guess in the level leaves it empty, so it steps up.
    let mut two = placing(1.05, &rows);
    let mut twin = two.model["google/unlisted"].clone();
    twin.title = Some("Twin".into());
    two.model.insert("google/twin".into(), twin);
    let pick = picked(ask(&two, &policy::shipped(), Level::Low, 6));
    assert_eq!(pick.level, Level::High);
    // A level with one listed model is unchanged.
    let listed = picked(ask(&file, &policy::shipped(), Level::Max, 6));
    assert_eq!(names(&listed), ["M Four"]);
    assert_eq!(listed.top, Some(listed.recommended));
}

#[test]
fn a_lone_estimated_model_is_recommended_but_is_not_the_top_listed_score() {
    let file = placing(
        16.0,
        &[
            ("Low One", "google", 8.0, 20),
            ("High One", "google", 32.0, 60),
        ],
    );
    assert_eq!(how_of(&file, "Unlisted"), ("estimated", Some(40.0)));
    let pick = picked(ask(&file, &policy::shipped(), Level::Low, 6));
    assert_eq!(names(&pick), ["Unlisted"]);
    assert_eq!(pick.rows[pick.recommended].name, "Unlisted");
    assert_eq!(pick.top, None, "top score is the highest listed score");
}

mod refusals;
