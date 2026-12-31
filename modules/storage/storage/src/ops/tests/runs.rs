//! A push of many files, sent a run at a time.

use super::*;
use crate::constants::RUN_FILES;
use crate::ops::pushing::{Source, sent_in_runs};

/// What each cloud's checks found, over all the runs.
pub(super) fn sent(
    engine: &Fake,
    gathered: Gathered,
    sending: &[Sending],
    seen: &[Local],
) -> Vec<Vec<(String, Found)>> {
    let mut found: Vec<_> = sending.iter().map(|_| Vec::new()).collect();
    let source = Source::Copies(gathered);
    sent_in_runs(engine, source, sending, seen, &mut |at, sent| {
        found[at].extend(sent.checked?);
        Ok(())
    })
    .unwrap();
    found
}

#[test]
fn a_push_in_parts_answers_for_every_file() {
    let s = setup("in-parts");
    let all = paths(&["notes.txt", "photos/2019/a.jpg", "photos/2019/b.jpg"]);
    let to = |cloud, files: &[String]| Sending {
        cloud,
        files: files.to_vec(),
        upload: Upload::default(),
    };
    let sending = [to(&s.clouds[0], &all), to(&s.clouds[1], &all[1..2])];
    let runs = link_test_kit::TempDir::new("ops-in-parts-runs");
    let gathered = Gathered::copying(runs.join("files"), &s.root, 1).unwrap();
    let next = link_format::cmd!("lnk storage push <folder>");
    let seen = locals(&s.root, &paths(&[""]), next).unwrap();
    let sent = sent(&s.engine, gathered, &sending, &seen);
    let same = |checked: &Vec<(String, Found)>| -> Vec<String> {
        assert!(checked.iter().all(|(_, found)| *found == Found::Same));
        checked.iter().map(|(path, _)| path.clone()).collect()
    };
    assert_eq!(same(&sent[0]), all);
    assert_eq!(same(&sent[1]), all[1..2]);
    assert!(s.engine.has("aws", "notes.txt") && !s.engine.has("drive", "notes.txt"));
}

/// Each run is recorded and saved before the next is sent, so a push
/// stopped then goes on from there.
#[test]
fn each_run_of_a_push_is_saved_before_the_next() {
    let mut s = setup("runs");
    std::fs::create_dir_all(s.root.join("many")).unwrap();
    for n in 0..RUN_FILES * 2 + 1 {
        std::fs::write(s.root.join(format!("many/{n:05}")), "m").unwrap();
    }
    let kept = std::cell::RefCell::new(Vec::new());
    let mut pushed = |stop_at: usize| {
        push(
            &s.engine,
            &s.root,
            &mut s.manifest,
            &s.clouds[..1],
            &paths(&["many"]),
            &Push::default(),
            &|manifest| {
                let mut kept = kept.borrow_mut();
                kept.push(manifest.files.len());
                anyhow::ensure!(kept.len() < stop_at, "stopped");
                Ok(())
            },
        )
    };
    assert!(pushed(1).is_err());
    let rest = pushed(usize::MAX).unwrap();
    assert_eq!(rest[0].unchanged, RUN_FILES);
    assert_eq!(rest[0].same.len(), RUN_FILES + 1);
    let each = [RUN_FILES, RUN_FILES * 2, RUN_FILES * 2 + 1];
    assert_eq!(kept.into_inner(), each);
}
