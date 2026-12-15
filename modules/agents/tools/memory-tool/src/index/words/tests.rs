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
