use super::*;

#[test]
fn opinion_parentage_and_request_overrides_cannot_manufacture_permission() {
    let items = vec![QuestionItem {
        id: ItemId::new("format").unwrap(),
        prompt: "Which format?".into(),
        answer_shape: AnswerShape::Choice {
            options: vec![Choice {
                id: ChoiceId::new("brief").unwrap(),
                label: "Brief".into(),
                description: None,
                recommended: true,
            }],
            min_selected: 1,
            max_selected: 1,
            allow_other: true,
        },
        default_answer: None,
    }];
    let domain = DomainId::new("question").unwrap();
    let requested = EffectiveTimeout {
        after_secs: 9,
        item_fallbacks: BTreeMap::from([(items[0].id.clone(), Fallback::UseRecommended)]),
        policy_revision: "untrusted-suggestion".into(),
    };
    let fallback = std::time::Duration::from_secs(50);
    let mut opinions = InteractionOpinions::default();
    let initial =
        effective_timeout(&opinions, &domain, &items, Some(&requested), fallback).unwrap();
    assert_eq!(initial.after_secs, 50);
    assert!(initial.item_fallbacks.is_empty());
    opinions.domains.insert(
        domain.clone(),
        DomainOpinion {
            wait_secs: Some(20),
            choice: Some(Fallback::UseRecommended),
            ..Default::default()
        },
    );
    let fixed = effective_timeout(&opinions, &domain, &items, Some(&requested), fallback).unwrap();
    assert_eq!(fixed.after_secs, 20);
    assert_ne!(fixed.policy_revision, requested.policy_revision);
    opinions
        .domains
        .get_mut(&domain)
        .unwrap()
        .allow_request_overrides = Some(true);
    assert_eq!(
        effective_timeout(&opinions, &domain, &items, Some(&requested), fallback)
            .unwrap()
            .after_secs,
        9
    );
    let parent = DomainId::new("sandbox.permission").unwrap();
    let leaf = DomainId::new("sandbox.permission.network").unwrap();
    opinions.domains.insert(
        parent.clone(),
        DomainOpinion {
            wait_secs: Some(30),
            ..Default::default()
        },
    );
    assert_eq!(
        effective_timeout(&opinions, &leaf, &items, None, fallback)
            .unwrap()
            .after_secs,
        30
    );
    opinions.domains.get_mut(&parent).unwrap().choice = Some(Fallback::UseRecommended);
    assert!(effective_timeout(&opinions, &leaf, &items, None, fallback).is_err());
    let unknown = DomainId::new("sandbox.permission.unknown").unwrap();
    assert!(effective_timeout(&opinions, &unknown, &items, None, fallback).is_err());
}
