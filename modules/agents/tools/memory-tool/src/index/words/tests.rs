use super::*;

#[test]
fn a_querys_words_are_the_indexs() {
    let dir = link_test_kit::TempDir::new("words-terms");
    let db = Connection::open_in_memory().unwrap();
    db.execute_batch("CREATE TABLE meta (key TEXT PRIMARY KEY, value INTEGER NOT NULL)")
        .unwrap();
    let words = Words::open(&dir.join("index.sqlite"), &db).unwrap();
    let got = words.terms("Planting tomatoes? NEAR(a* \"plant\" Café");
    assert_eq!(got, ["plant", "tomato", "near", "a", "cafe"]);
    assert!(words.terms(" *()\" ").is_empty());
}

#[test]
fn a_word_of_the_longest_length_is_kept_and_one_longer_is_not() {
    let dir = link_test_kit::TempDir::new("words-longest");
    let db = Connection::open_in_memory().unwrap();
    db.execute_batch("CREATE TABLE meta (key TEXT PRIMARY KEY, value INTEGER NOT NULL)")
        .unwrap();
    let words = Words::open(&dir.join("index.sqlite"), &db).unwrap();
    // A full git commit hash is 40 characters and is searched by.
    let longest = "7".repeat(LONGEST_WORD);
    assert_eq!(words.terms(&longest), std::slice::from_ref(&longest));
    assert!(words.terms(&format!("{longest}7")).is_empty());
}

/// Words naming an ID past any an index makes aren't used, since what's
/// kept for each ID up to it would take the memory every agent shares.
#[test]
fn words_naming_an_id_past_any_are_refused() {
    let most = crate::limits::limits().copy_id_max;
    for (case, passage, document, whole) in [
        ("near", most, 1, true),
        ("passage", 1 << 60, 1, false),
        ("below", -1, 1, false),
        ("document", 1, 1 << 60, false),
    ] {
        let dir = link_test_kit::TempDir::new("words-far-id");
        let mut db = Connection::open_in_memory().unwrap();
        db.execute_batch("CREATE TABLE meta (key TEXT PRIMARY KEY, value INTEGER NOT NULL)")
            .unwrap();
        let words = Words::open(&dir.join("index.sqlite"), &db).unwrap();
        let mut changes = Changes::default();
        changes.push(Change::Passage {
            passage,
            document,
            text: "sails".into(),
        });
        words.commit(db.transaction().unwrap(), changes).unwrap();
        assert_eq!(check_copy(&words.folder).is_ok(), whole, "{case}");
    }
}

/// The checksum each of the words' files ends with.
fn crc32(bytes: &[u8]) -> u32 {
    !bytes.iter().fold(!0u32, |crc, byte| {
        (0..8).fold(crc ^ u32::from(*byte), |crc, _| {
            (crc >> 1) ^ (0xedb8_8320 & (crc & 1).wrapping_neg())
        })
    })
}

/// A file whose header says its IDs are small while they're past any is
/// refused by what it holds, as a copy and as it's read.
#[test]
fn words_that_hide_an_id_past_any_are_refused() {
    let dir = link_test_kit::TempDir::new("words-hidden-id");
    let mut db = Connection::open_in_memory().unwrap();
    crate::schema::create(&db).unwrap();
    let words = Words::open(&dir.join("index.sqlite"), &db).unwrap();
    let mut changes = Changes::default();
    // Half of them small, in blocks of their own: the file keeps each
    // block apart, and says the span of them all in its header.
    const HALF: i64 = 2048;
    for passage in (0..HALF).chain((0..HALF).map(|n| (1 << 60) + n)) {
        changes.push(Change::Passage {
            passage,
            document: 1,
            text: "sails".into(),
        });
    }
    words.commit(db.transaction().unwrap(), changes).unwrap();
    let mut hidden = 0;
    for file in std::fs::read_dir(&words.folder).unwrap() {
        let path = file.unwrap().path();
        if path.extension().is_none_or(|kind| kind != "fast") {
            continue;
        }
        let mut bytes = std::fs::read(&path).unwrap();
        // The span, 2^60 and what's after it as a variable length number,
        // is said to be only what's after it, in as many bytes.
        let span = [0x7f, 0x0f, 0, 0, 0, 0, 0, 0, 0x90];
        let at = bytes.windows(span.len()).position(|held| held == span);
        let Some(at) = at else { continue };
        bytes[at + 8] = 0x80;
        // The checksum of all but the footer, which names it.
        let end = bytes.len() - 8;
        let long = u32::from_le_bytes(bytes[end..end + 4].try_into().unwrap()) as usize;
        let mut footer: serde_json::Value =
            serde_json::from_slice(&bytes[end - long..end]).unwrap();
        footer["crc"] = crc32(&bytes[..end - long]).into();
        bytes.truncate(end - long);
        let footer = footer.to_string();
        bytes.extend(footer.as_bytes());
        bytes.extend((footer.len() as u32).to_le_bytes());
        bytes.extend(1337_u32.to_le_bytes());
        let aside = path.with_extension("aside");
        std::fs::write(&aside, bytes).unwrap();
        std::fs::rename(&aside, &path).unwrap();
        hidden += 1;
    }
    assert!(hidden > 0, "no file holds them so");
    let again = open_index(&words.folder, &schema().0).unwrap();
    assert!(again.validate_checksum().unwrap().is_empty());
    let searcher = again.reader().unwrap().searcher();
    let said = searcher.segment_readers().iter();
    let said = said.map(|segment| segment.fast_fields().u64("passage").unwrap().max_value());
    assert!(said.max().unwrap() < 1 << 20, "the header says them");
    let why = check_copy(&words.folder).unwrap_err().to_string();
    assert!(why.contains("a passage past"), "{why}");
    // Opened all the same, it's refused as it's read.
    drop(words);
    let words = Words::open(&dir.join("index.sqlite"), &db).unwrap();
    let why = words.reconcile(&mut db).unwrap_err().to_string();
    assert!(why.contains("a passage past"), "{why}");
}

#[test]
fn the_best_keeps_each_document_once_by_its_best() {
    let mut top = Top::new(2);
    top.offer(1, 10, 1.0);
    top.offer(1, 11, 3.0);
    top.offer(2, 20, 2.0);
    // One more than asked is kept, to know more match.
    assert_eq!(top.threshold(), Score::MIN);
    top.offer(3, 30, 2.5);
    assert_eq!(top.threshold(), 2.0);
    top.offer(4, 40, 2.2);
    assert_eq!(top.threshold(), 2.2);
    let best = top.into_best(false, 5);
    let kept: Vec<(i64, i64)> = best.found.iter().map(|f| (f.document, f.passage)).collect();
    assert_eq!(kept, [(1, 11), (3, 30)]);
    assert!(best.beyond);
}

#[test]
fn bits_say_what_one_set_holds_and_another_doesnt() {
    let (mut a, mut b) = (Bits::default(), Bits::default());
    for id in [1, 64, 200] {
        a.set(id);
    }
    b.set(64);
    assert!(a.has(200) && !a.has(2));
    assert_eq!(a.minus(&b).collect::<Vec<_>>(), [1, 200]);
}
