/// The copy's progress counts the files of the stream as it passes,
/// in pieces of any size, and its bytes.
#[test]
fn the_copy_counts_its_files_as_they_pass() {
    let mut tar = tar::Builder::new(Vec::new());
    for (name, size) in [("a", 10usize), ("b", 0), ("c", 1000)] {
        let mut header = tar::Header::new_gnu();
        header.set_size(size as u64);
        header.set_mode(0o644);
        header.set_cksum();
        tar.append_data(&mut header, name, vec![7u8; size].as_slice())
            .unwrap();
    }
    let mut header = tar::Header::new_gnu();
    header.set_entry_type(tar::EntryType::Directory);
    header.set_size(0);
    header.set_cksum();
    tar.append_data(&mut header, "d", std::io::empty()).unwrap();
    let bytes = tar.into_inner().unwrap();
    for piece in [1, 7, 512, 4096] {
        let mut count = super::Count::default();
        for chunk in bytes.chunks(piece) {
            count.add(chunk);
        }
        assert_eq!(count.files, 3, "in pieces of {piece}");
        assert_eq!(count.bytes, bytes.len() as u64);
    }
    assert_eq!(super::human(999), "999 bytes");
    assert_eq!(super::human(4_200_000), "4.2 MB");
}

/// A move once ended on "vm deleted starter's settings, state and keys.":
/// the machine it left named by its installation's name, which the person
/// moving it never chose and may never have seen. The line names the agent
/// alone and says which machine in plain words.
#[test]
fn the_machine_an_agent_left_is_said_in_plain_words() {
    use link_format::Span;
    let done = super::leaving::left_done("starter");
    let said = done.success.expect("a success").done;
    let values: Vec<&Span> = said
        .spans()
        .iter()
        .filter(|span| matches!(span, Span::Value(_)))
        .collect();
    assert_eq!(values.len(), 1, "the agent's name alone: {said:?}");
    let text: String = said
        .spans()
        .iter()
        .filter_map(|span| match span {
            Span::Text(text) => Some(text.as_str()),
            Span::Value(_) => None,
        })
        .collect();
    assert_eq!(
        text, "Deleted 's settings, state and keys from the machine it left.",
        "{said:?}"
    );
}
