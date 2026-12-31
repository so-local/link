//! A guest's folder for an agent's inputs is one nobody else made.

/// An agent's inputs in a guest go in a folder `mktemp -d` made new,
/// read back as one: never a path named after the agent, nor one
/// that ends a shell's quotes.
#[test]
fn an_agent_made_on_a_box_stages_in_a_folder_of_its_own() {
    assert!(super::STAGING.contains("mktemp -d"));
    let made = format!("{}a1B2c3D4e5", super::STAGED);
    assert_eq!(super::staged_path(&format!("{made}\n")).unwrap(), made);
    let named = super::STAGED.replace('.', "-");
    for bad in [
        String::new(),
        format!("{named}main"),
        format!("{}x'y", super::STAGED),
        super::STAGED.to_string(),
    ] {
        assert!(super::staged_path(&bad).is_err(), "{bad:?}");
    }
}
