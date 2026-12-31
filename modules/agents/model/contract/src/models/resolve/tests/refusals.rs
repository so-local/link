//! What a request is refused with, and the full list the filters leave.

use super::*;

#[test]
fn a_refusal_names_the_filter_that_removed_everything() {
    let file = crate::link();
    let rules = rules();
    let ask = Request {
        service: "anthropic",
        level: Level::Low,
        maker: None,
        rows: 6,
        today: crate::today_day(),
    };
    let owner = |text: &str| policy::parse(text).unwrap();
    let said = blame(
        &file,
        rules,
        &owner("schema = 1\n[filter]\nregions = [\"Europe\"]\nweights = \"open\"\n"),
        &ask,
    );
    assert!(
        said.iter()
            .any(|s| s.contains("regions filter matches no model")),
        "{said:?}"
    );
    let said = blame(
        &file,
        rules,
        &owner("schema = 1\n[filter]\nmin_score = 90\n"),
        &ask,
    );
    assert!(
        said[0].contains("min_score filter matches no model"),
        "{said:?}"
    );
    assert!(blame(&file, rules, &policy::shipped(), &ask).is_empty());
}

#[test]
fn a_full_list_holds_what_the_filters_leave_and_a_maker_is_one_of_them() {
    let file = fixture();
    let today = day("2026-12-21").unwrap();
    let names = |policy: &Policy, maker: Option<&str>| -> Vec<String> {
        offered(&file, policy, "openrouter", maker, today)
            .into_iter()
            .map(|e| e.name)
            .collect()
    };
    let none = policy::shipped();
    let every = names(&none, None);
    assert_eq!(every.len(), entries(&file, "openrouter").len());
    let closed =
        policy::parse("schema = 1\n[filter]\nweights = \"closed\"\nmax_price = 20.0\n").unwrap();
    let left = names(&closed, None);
    assert!(left.contains(&"GPT-6.2 Sol".to_string()), "{left:?}");
    for gone in ["Kimi K3.1 Pro", "GPT-6.3 Astra"] {
        assert!(!left.contains(&gone.to_string()), "{gone} in {left:?}");
    }
    // A maker named alone and the same maker in a policy leave one list.
    let maker = entries(&file, "openrouter")
        .into_iter()
        .find_map(|e| e.maker_key)
        .unwrap();
    let by_policy =
        policy::parse(&format!("schema = 1\n[filter]\nmakers = [\"{maker}\"]\n")).unwrap();
    let by_flag = names(&none, Some(&maker));
    assert!(
        !by_flag.is_empty() && by_flag.len() < every.len(),
        "{by_flag:?}"
    );
    assert_eq!(by_flag, names(&by_policy, None));
    // A data rule the service's terms break leaves nothing.
    let link = crate::link();
    let strict = policy::parse("schema = 1\n[filter]\ndata = \"zero_retention\"\n").unwrap();
    assert!(offered(&link, &strict, "anthropic", None, today).is_empty());
    assert!(!offered(&link, &none, "anthropic", None, today).is_empty());
}

/// Two models by one maker, each a guess in the same level, nothing listed:
/// the filters leave them, and none can be recommended.
fn two_guesses_of_google() -> File {
    let mut file = placing(
        1.05,
        &[
            ("M One", "anthropic", 1.0, 10),
            ("M Two", "openai", 1.1, 20),
            ("M Three", "moonshotai", 1.2, 60),
            ("M Four", "openai", 1.3, 70),
        ],
    );
    let mut twin = file.model["google/unlisted"].clone();
    twin.title = Some("Twin".into());
    file.model.insert("google/twin".into(), twin);
    file
}

fn on(day_text: &str, level: Level, maker: Option<&'static str>) -> Request<'static> {
    Request {
        service: "openrouter",
        level,
        maker,
        rows: 6,
        today: day(day_text).unwrap(),
    }
}

#[test]
fn a_maker_and_the_same_policy_filter_are_refused_in_the_same_true_words() {
    let file = two_guesses_of_google();
    let by_flag = on("2026-12-21", Level::Low, Some("google"));
    let by_policy = on("2026-12-21", Level::Low, None);
    let flag_owner = policy::shipped();
    let file_owner = policy::parse("schema = 1\n[filter]\nmakers = [\"google\"]\n").unwrap();
    assert!(matches!(
        resolve(&file, rules(), &flag_owner, &by_flag),
        Outcome::Short { .. }
    ));
    assert!(matches!(
        resolve(&file, rules(), &file_owner, &by_policy),
        Outcome::Short { .. }
    ));
    let flag = blame(&file, rules(), &flag_owner, &by_flag);
    assert_eq!(flag, blame(&file, rules(), &file_owner, &by_policy));
    let said = flag.join("; ");
    assert!(!said.contains("match no model"), "{said}");
    assert!(
        said.contains("2 models") && said.contains("guess"),
        "{said}"
    );
}

#[test]
fn a_refusal_names_a_window_you_set() {
    let file = fixture();
    let ask = on("2027-03-01", Level::Low, None);
    let owner = policy::parse("schema = 1\n[filter]\nwindow_months = 1\n").unwrap();
    assert!(matches!(
        resolve(&file, rules(), &owner, &ask),
        Outcome::Short { .. }
    ));
    let said = blame(&file, rules(), &owner, &ask);
    assert_eq!(said.len(), 1, "{said:?}");
    assert!(
        said[0].contains("window_months filter matches no model"),
        "{said:?}"
    );
    let plain = blame(&file, rules(), &policy::shipped(), &ask);
    assert!(plain.is_empty(), "{plain:?}");
}

/// The full list for `text`, as the names of what it holds.
fn listed(file: &File, text: &str, maker: Option<&str>) -> Vec<String> {
    let owner = policy::parse(text).unwrap();
    offered(
        file,
        &owner,
        "openrouter",
        maker,
        day("2026-12-21").unwrap(),
    )
    .into_iter()
    .map(|e| e.name)
    .collect()
}

#[test]
fn a_filter_drops_a_model_only_for_a_fact_it_needs() {
    for fact in ["price", "maker"] {
        let mut file = fixture();
        let facts = file.model.get_mut("google/gemini-helium").unwrap();
        match fact {
            "price" => facts.price = None,
            _ => facts.maker = None,
        }
        let held = |text: &str| listed(&file, text, None).contains(&"Gemini Helium".to_string());
        // Neither fact is needed to hold a model to these.
        for text in [
            "schema = 1\n[filter]\nwindow_months = 12\n",
            "schema = 1\n[filter]\ndata = \"training_allowed\"\n",
            "schema = 1\n[filter]\nweights = \"closed\"\n",
        ] {
            assert!(held(text), "{fact} without {text}");
        }
        // A maker is needed by `makers` alone, and a price by `max_price`.
        assert_eq!(
            held("schema = 1\n[filter]\nmakers = [\"google\"]\n"),
            fact == "price"
        );
        assert!(held("schema = 1\n[filter]\nnot_makers = [\"openai\"]\n"));
        assert_eq!(
            held("schema = 1\n[filter]\nmax_price = 100.0\n"),
            fact == "maker"
        );
        assert_eq!(
            listed(&file, "schema = 1\n", Some("google")).contains(&"Gemini Helium".to_string()),
            fact == "price"
        );
    }
}

#[test]
fn a_window_you_set_drops_a_model_with_no_release_date_as_the_short_table_does() {
    let mut file = fixture();
    file.model.get_mut("google/gemini-helium").unwrap().released = None;
    assert!(listed(&file, "schema = 1\n", None).contains(&"Gemini Helium".to_string()));
    assert!(
        !listed(&file, "schema = 1\n[filter]\nwindow_months = 12\n", None)
            .contains(&"Gemini Helium".to_string())
    );
    let pick = picked(ask(&file, &policy::shipped(), Level::Min, 6));
    assert!(!names(&pick).contains(&"Gemini Helium"));
}

#[test]
fn the_full_list_and_the_short_table_both_refuse_a_barred_service_under_the_default_rule() {
    let mut file = crate::link();
    let today = crate::today_day();
    let shipped = policy::shipped();
    file.handling.get_mut("anthropic").unwrap().trains = true;
    assert!(offered(&file, &shipped, "anthropic", None, today).is_empty());
    let ask = Request {
        service: "anthropic",
        level: Level::Low,
        maker: None,
        rows: 6,
        today,
    };
    assert!(matches!(
        resolve(&file, rules(), &shipped, &ask),
        Outcome::Barred(_)
    ));
}

#[test]
fn a_window_you_set_does_not_blame_the_other_filters_you_set() {
    let file = fixture();
    let ask = |maker| on("2027-03-01", Level::Low, maker);
    for (text, maker) in [
        ("max_price = 100.0\n", None),
        ("makers = [\"google\"]\n", None),
        ("", Some("google")),
        ("weights = \"closed\"\n", None),
    ] {
        let owner =
            policy::parse(&format!("schema = 1\n[filter]\nwindow_months = 1\n{text}")).unwrap();
        let said = blame(&file, rules(), &owner, &ask(maker));
        assert_eq!(said.len(), 1, "{text:?} {maker:?}: {said:?}");
        assert!(
            said[0].contains("window_months filter matches no model"),
            "{text:?} {maker:?}: {said:?}"
        );
    }
}

#[test]
fn a_cause_names_no_flag_of_any_command() {
    let file = two_guesses_of_google();
    let owner = policy::parse("schema = 1\n[filter]\nmakers = [\"google\"]\n").unwrap();
    let said = blame(&file, rules(), &owner, &on("2026-12-21", Level::Low, None)).join("; ");
    assert!(said.contains("2 models qualify"), "{said}");
    assert!(!said.contains("--"), "{said}");
}

#[test]
fn a_maker_outside_your_policys_makers_is_refused_as_that() {
    let file = fixture();
    let owner = policy::parse("schema = 1\n[filter]\nmakers = [\"google\"]\n").unwrap();
    let said = blame(
        &file,
        rules(),
        &owner,
        &on("2026-12-21", Level::Low, Some("openai")),
    );
    assert_eq!(said.len(), 1, "{said:?}");
    assert!(
        said[0].contains("OpenAI") && said[0].contains("not among your policy's makers"),
        "{said:?}"
    );
    assert!(!said[0].contains("filter matches no model"), "{said:?}");
    // A maker the policy allows is not refused for it.
    let said = blame(
        &file,
        rules(),
        &owner,
        &on("2026-12-21", Level::Low, Some("google")),
    );
    assert!(said.is_empty(), "{said:?}");
}

#[test]
fn a_maker_is_found_by_key_or_by_name_in_any_case_and_an_unknown_one_lists_the_makers() {
    let file = fixture();
    let held = entries(&file, "openrouter");
    for named in [
        "moonshotai",
        "Moonshotai",
        "Moonshot",
        "moonshot",
        "MOONSHOT",
    ] {
        assert_eq!(
            maker_key(&held, named).as_deref(),
            Ok("moonshotai"),
            "{named}"
        );
    }
    let makers = maker_key(&held, "nobody").unwrap_err();
    assert_eq!(makers, ["anthropic", "google", "moonshotai", "openai"]);
}

/// A maker named is the same as that maker in your policy on every service,
/// for every maker Link holds: the models offered, the table or its
/// refusal, and why.
#[test]
fn every_makers_name_and_policy_give_one_answer() {
    let file = crate::link();
    let today = crate::today_day();
    let shipped = policy::shipped();
    let service = "openrouter";
    let level = Level::Low;
    let mut makers: Vec<String> = entries(&file, service)
        .into_iter()
        .filter_map(|e| e.maker_key)
        .collect();
    makers.sort();
    makers.dedup();
    let mut checked = 0;
    for maker in makers {
        let owner =
            policy::parse(&format!("schema = 1\n[filter]\nmakers = [\"{maker}\"]\n")).unwrap();
        let request = |maker| Request {
            service,
            level,
            maker,
            rows: 6,
            today,
        };
        let named = request(Some(&maker));
        let set = request(None);
        assert_eq!(
            resolve(&file, rules(), &shipped, &named),
            resolve(&file, rules(), &owner, &set),
            "{maker}"
        );
        assert_eq!(
            blame(&file, rules(), &shipped, &named),
            blame(&file, rules(), &owner, &set),
            "{maker}"
        );
        // The full list is one filter over the same entries.
        if checked % 4 == 0 || maker == "liquid" {
            assert_eq!(
                offered(&file, &shipped, service, Some(&maker), today),
                offered(&file, &owner, service, None, today),
                "{maker}"
            );
        }
        checked += 1;
    }
    assert!(checked > 20, "{checked}");
    // Liquid's models are all guesses: its table is refused the same way.
    let low = Request {
        service: "openrouter",
        level: Level::Low,
        maker: Some("liquid"),
        rows: 6,
        today,
    };
    assert!(matches!(
        resolve(&file, rules(), &shipped, &low),
        Outcome::Short { .. }
    ));
}

#[test]
fn a_refusal_advises_loosening_filters_only_where_one_is_set() {
    let none = policy::shipped();
    let set = policy::parse("schema = 1\n[filter]\nweights = \"open\"\n").unwrap();
    for listable in [false, true] {
        let said = advice(&none, None, listable);
        assert!(
            !said.contains("loosen"),
            "no filter, listable {listable}: {said}"
        );
        assert!(said.contains("another service"), "{said}");
        assert_eq!(said.contains("--all"), listable, "{said}");
        for said in [
            advice(&set, None, listable),
            advice(&none, Some("google"), listable),
        ] {
            assert!(said.contains("loosen your filters"), "{said}");
        }
    }
}
