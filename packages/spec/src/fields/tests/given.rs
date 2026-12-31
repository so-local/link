//! Reading a given spec file beside its flags.

use super::*;

/// A file names its schema, empty or not: an empty `--spec` file is
/// refused alone and under flags, as the kind's own reader refuses empty
/// text, while flags with no file are current.
#[test]
fn an_empty_spec_file_is_refused_and_flags_alone_are_current() {
    let dir = TempDir::new("empty-spec");
    let empty = dir.path().join("spec.toml");
    std::fs::write(&empty, "").unwrap();
    let named = flags(&["--spec.name", "b"]);
    for given in [&FieldFlags::default(), &named] {
        let refused = crate::fields::read_with::<Named>(Some(&empty), given).unwrap_err();
        assert!(format!("{refused:#}").contains("schema"), "{refused:#}");
    }
    assert!(crate::parse_spec::<Named>("").is_err());
    let alone = crate::fields::read_with::<Named>(None, &named).unwrap();
    assert_eq!(alone.spec.name.as_deref(), Some("b"));
}

/// Commas stand between a list's elements where none can hold one, as a
/// closed list's can't, and a word it doesn't take is refused with those
/// it does. One that may hold a comma stays whole, and a refusal of it
/// says to repeat the flag.
#[test]
fn commas_stand_between_elements_that_cant_hold_one() {
    #[derive(Deserialize, Serialize, JsonSchema, Debug, PartialEq, Default)]
    struct Lists {
        levels: Vec<Thinking>,
        ports: Vec<u16>,
        hosts: Vec<String>,
    }
    let schema = serde_json::to_value(schemars::schema_for!(Lists)).unwrap();
    let given = |word: &str| {
        let binding = Binding {
            schema: schema.clone(),
            format: Binding::of::<Agent>().format,
        };
        let (cwd, home) = here();
        split_from(args(&[word]), Some(&binding), None, &[], &cwd, &home)
            .map(|(flags, _)| flags.table().clone())
            .map_err(|err| format!("{err:#}"))
    };
    let list = |word: &str| given(word).unwrap().into_iter().next().unwrap().1;
    assert_eq!(
        list("--levels=low,high"),
        list("--levels=[\"low\", \"high\"]")
    );
    assert_eq!(list("--ports=80, 443"), list("--ports=[80, 443]"));
    assert_eq!(list("--hosts=a,b"), list("--hosts=[\"a,b\"]"));
    for bad in ["--levels=low,lots", "--levels=lots", "--levels=low,"] {
        let said = given(bad).unwrap_err();
        assert!(said.contains("--levels takes off, low or high"), "{said}");
    }
}

/// A list whose words may hold a comma keeps one whole, and the refusal
/// it then meets says to repeat the flag.
#[test]
fn a_refusal_of_a_value_with_a_comma_says_to_repeat_the_flag() {
    let given = flags(&["--files.write", "/a,/b", "--model.thinking", "lots"]);
    let said = format!("{:#}", read_with::<Agent>(None, &given).unwrap_err());
    assert!(
        said.contains("--files.write takes one value: repeat it"),
        "{said}"
    );
    let plain = flags(&["--files.write", "/a", "--model.thinking", "lots"]);
    let said = format!("{:#}", read_with::<Agent>(None, &plain).unwrap_err());
    assert!(!said.contains("repeat it"), "{said}");
}
