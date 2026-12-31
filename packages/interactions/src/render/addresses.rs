//! Addresses written to look like another's, with letters of an alphabet
//! whose letters look like those of the one around them.
use crate::QuestionSet;
use std::collections::BTreeSet;

/// The most addresses pointed out in one question.
const MOST: usize = 5;
/// The fewest letters of a label that may pose as a name.
const SHORTEST: usize = 3;

/// An alphabet with letters that look like another's here.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Alphabet {
    Latin,
    Greek,
    Cyrillic,
    Armenian,
    Cherokee,
}

fn alphabet(c: char) -> Option<Alphabet> {
    Some(match c {
        'a'..='z' | 'A'..='Z' | '\u{00C0}'..='\u{024F}' | '\u{1E00}'..='\u{1EFF}' => {
            Alphabet::Latin
        }
        '\u{0370}'..='\u{03FF}' | '\u{1F00}'..='\u{1FFF}' => Alphabet::Greek,
        '\u{0400}'..='\u{052F}' | '\u{1C80}'..='\u{1C8F}' | '\u{A640}'..='\u{A69F}' => {
            Alphabet::Cyrillic
        }
        '\u{0530}'..='\u{058F}' => Alphabet::Armenian,
        '\u{13A0}'..='\u{13FF}' | '\u{AB70}'..='\u{ABBF}' => Alphabet::Cherokee,
        _ => return None,
    })
}

fn mixes(text: &str) -> bool {
    text.chars()
        .filter_map(alphabet)
        .collect::<BTreeSet<_>>()
        .len()
        > 1
}

/// Whether every letter of `label` looks like a Latin one and none is, as
/// in a name written whole to look like another. Most words of a language
/// that writes in that alphabet have a letter no Latin one looks like, and
/// the shortest are left alone.
fn poses(label: &str) -> bool {
    let letters = || label.chars().filter(|c| c.is_alphabetic());
    letters().count() >= SHORTEST && letters().all(looks_latin)
}

/// Whether `c`, of another alphabet, looks like a Latin letter.
fn looks_latin(c: char) -> bool {
    matches!(c,
        // Greek.
        '\u{0391}' | '\u{0392}' | '\u{0395}'..='\u{0397}' | '\u{0399}' | '\u{039A}' | '\u{039C}'
        | '\u{039D}' | '\u{039F}' | '\u{03A1}' | '\u{03A4}' | '\u{03A5}' | '\u{03A7}' | '\u{03B1}'
        | '\u{03B9}' | '\u{03BD}' | '\u{03BF}' | '\u{03C1}' | '\u{03C5}' | '\u{03F2}' | '\u{03F3}'
        // Cyrillic.
        | '\u{0405}' | '\u{0406}' | '\u{0408}' | '\u{0410}' | '\u{0412}' | '\u{0415}' | '\u{041A}'
        | '\u{041C}'..='\u{041E}' | '\u{0420}'..='\u{0423}' | '\u{0425}' | '\u{0430}' | '\u{0435}'
        | '\u{043A}' | '\u{043E}' | '\u{0440}' | '\u{0441}' | '\u{0443}' | '\u{0445}' | '\u{0455}'
        | '\u{0456}' | '\u{0458}' | '\u{04AE}' | '\u{04AF}' | '\u{04BB}' | '\u{04C0}' | '\u{04CF}'
        | '\u{0501}' | '\u{051A}'..='\u{051D}'
        // Armenian.
        | '\u{0555}' | '\u{0561}' | '\u{0563}' | '\u{0566}' | '\u{0570}' | '\u{0578}' | '\u{057D}'
        | '\u{0581}' | '\u{0584}' | '\u{0585}')
        || alphabet(c) == Some(Alphabet::Cherokee)
}

/// The addresses in `q` whose letters are of more than one alphabet, at
/// most [`MOST`], and how many more there are: a host in a link, either
/// side of an email address's `@`, and a bare name. Of a bare name, which
/// may be a file's, a label counts that mixes them, or that [`poses`]
/// beside one of another alphabet.
pub(super) fn mixed(q: &QuestionSet) -> (Vec<String>, usize) {
    let review = q.review.iter();
    let texts = review
        .flat_map(|r| {
            [&r.capability, &r.exact_operation]
                .into_iter()
                .chain(&r.requester_reason)
        })
        .chain([&q.title])
        .chain(q.questions.iter().map(|item| &item.prompt));
    let mut seen = BTreeSet::new();
    let mut found = Vec::new();
    for text in texts.filter(|t| !t.is_ascii()) {
        let mut at = 0;
        let in_name = |c: char| c.is_alphanumeric() || matches!(c, '.' | '-' | '_' | '+');
        for name in text.split(|c: char| !in_name(c)) {
            let start = at + text[at..].find(name).unwrap_or_default();
            at = start + name.len();
            let host = text[..start].ends_with("://") || text[..start].ends_with('@');
            let address = host || text[at..].starts_with('@');
            let labels = || name.split(['.', '-', '_', '+']);
            let bare = name.contains('.') && (labels().any(mixes) || labels().any(poses));
            if (address || bare) && mixes(name) && seen.insert(name) && seen.len() <= MOST {
                found.push(name.to_owned());
            }
        }
    }
    (found, seen.len().saturating_sub(MOST))
}
