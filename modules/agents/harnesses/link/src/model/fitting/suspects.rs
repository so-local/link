//! Which of a chat's files its model's provider refuses a request over. It
//! names none, and a request it takes is already the answer. So files are
//! left out, the locked ones first and then the latest, twice as many each
//! time: when it's taken, one of the last left out was at fault. The
//! requests after split those in halves, so the good ones are soon sent
//! again.

use crate::event::Part;

/// Files a request was taken without, one of each group at least refused.
pub type Groups = Vec<Vec<Suspect>>;

/// A file that may be why a request was refused.
#[derive(Clone, Debug, PartialEq)]
pub struct Suspect {
    part: Part,
    locked: bool,
}

/// A file left out of a request, and why.
#[derive(Clone, Debug, PartialEq)]
pub struct Refused {
    pub part: Part,
    pub why: &'static str,
}

/// Why one is left out, by whether it's the file at fault.
const AMONG: &str = "the model's provider refused the request with it and others in, and it's \
                     tried again later";
const ALONE: &str = "the model's provider refused the request with it in, as it does a file \
                     that's broken or of a kind it doesn't read";
const LOCKED: &str = "it's a locked PDF, and the model's provider refused the request with it in: \
                      a copy saved without its password can be read";

/// Which of the groups found before a request leaves out.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Step {
    /// All but the second half of the one at this place.
    First(usize),
    /// All but the first half of the one at this place.
    Second(usize),
    /// All of them, the one at this place refused by either half: taken now,
    /// each half has one at fault, and otherwise a file in no group is.
    Both(usize),
    /// All of them.
    All,
}

/// The search for them, through one answer's requests.
#[derive(Debug)]
pub struct Search {
    groups: Groups,
    step: Step,
    /// Those left out since: each more than the last, and one of the last at
    /// fault once a request is taken without it.
    since: Groups,
}

impl Search {
    /// One that starts from `groups`, found before: the first with more than
    /// one file is split.
    pub fn of(groups: Groups) -> Self {
        let split = groups.iter().position(|group| group.len() > 1);
        Self {
            groups,
            step: split.map_or(Step::All, Step::First),
            since: Vec::new(),
        }
    }

    /// The files the next request leaves out.
    pub fn without(&self) -> Vec<Refused> {
        let before = self.groups.iter().enumerate().map(|(at, group)| {
            let (first, second) = group.split_at(group.len() / 2);
            match self.step {
                Step::First(split) if split == at => first,
                Step::Second(split) if split == at => second,
                _ => group.as_slice(),
            }
        });
        let before = before.map(|group| (group, group.len() == 1));
        let since = self.since.iter();
        let since =
            since.map(|group| (group.as_slice(), group.len() == 1 && self.since.len() == 1));
        let refused = |(group, alone): (&[Suspect], bool)| {
            let refused = group.iter().map(|suspect| Refused {
                part: suspect.part.clone(),
                why: match (suspect.locked, alone) {
                    (true, _) => LOCKED,
                    (false, true) => ALONE,
                    (false, false) => AMONG,
                },
            });
            refused.collect::<Vec<_>>()
        };
        before.chain(since).flat_map(refused).collect()
    }

    /// The request was refused, `held` the files it had, the latest first,
    /// and whether each is locked: whether to ask again, with other files
    /// left out. No when it had none, so they aren't why.
    pub fn refused(&mut self, held: Vec<(Part, bool)>) -> bool {
        if held.is_empty() {
            return false;
        }
        match self.step {
            Step::First(at) => self.step = Step::Second(at),
            Step::Second(at) => self.step = Step::Both(at),
            Step::Both(_) | Step::All => {
                self.step = Step::All;
                let held = held.into_iter();
                let held = held.map(|(part, locked)| Suspect { part, locked });
                let (locked, open): (Vec<_>, Vec<_>) = held.partition(|suspect| suspect.locked);
                let next = match locked.is_empty() {
                    true => {
                        let more = self.since.last().map_or(1, |last| last.len() * 2);
                        open.into_iter().take(more).collect()
                    }
                    false => locked,
                };
                self.since.push(next);
            }
        }
        true
    }

    /// The request was taken: the groups to keep, where it says anything new
    /// of them. Those left out before the last are sent again, as nothing
    /// says they're at fault.
    pub fn taken(mut self) -> Option<Groups> {
        match self.step {
            Step::First(at) => {
                let half = self.groups[at].len() / 2;
                self.groups[at].truncate(half);
            }
            Step::Second(at) => {
                let half = self.groups[at].len() / 2;
                self.groups[at].drain(..half);
            }
            Step::Both(at) => {
                let half = self.groups[at].len() / 2;
                let second = self.groups[at].split_off(half);
                self.groups.push(second);
            }
            Step::All => self.groups.push(self.since.pop()?),
        }
        Some(self.groups)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn part(name: usize) -> Part {
        Part {
            kind: link_model_contract::chat::media::Kind::Document,
            media: "application/pdf".into(),
            name: None,
            file: format!("parts/{name}.pdf"),
            bytes: 1,
        }
    }

    /// One answer's requests over files `0..of`, 0 the latest, `bad` those
    /// it's refused with: the files it was taken without, how many requests
    /// were refused, and what's kept.
    fn answer(groups: Groups, of: usize, bad: &[usize]) -> (Vec<Refused>, usize, Groups) {
        let mut search = Search::of(groups.clone());
        for refusals in 0..20 {
            let out = search.without();
            let sent: Vec<usize> = (0..of)
                .filter(|n| !out.iter().any(|refused| refused.part == part(*n)))
                .collect();
            if !sent.iter().any(|n| bad.contains(n)) {
                return (out, refusals, search.taken().unwrap_or(groups));
            }
            assert!(search.refused(sent.into_iter().map(|n| (part(n), false)).collect()));
        }
        panic!("it never ends");
    }

    /// A bad file that came before many good ones is found in a few answers, the
    /// good ones all sent again, and no good one is called the file at fault.
    #[test]
    fn only_the_file_at_fault_stays_out() {
        for bad in [vec![0], vec![9], vec![19], vec![3, 14], vec![9, 10]] {
            let (mut groups, mut out) = (Vec::new(), Vec::new());
            for _ in 0..12 {
                let refusals;
                (out, refusals, groups) = answer(groups, 20, &bad);
                assert!(refusals <= 8, "{bad:?}: {refusals}");
                for refused in &out {
                    let at_fault = bad.iter().any(|n| refused.part == part(*n));
                    assert!(at_fault || refused.why == AMONG, "{bad:?}: {refused:?}");
                }
            }
            let left: Vec<Part> = out.iter().map(|refused| refused.part.clone()).collect();
            assert_eq!(left.len(), bad.len(), "{bad:?}: {left:?}");
            assert!(out.iter().all(|refused| refused.why == ALONE), "{out:?}");
            assert_eq!(answer(groups, 20, &bad).1, 0, "{bad:?}");
        }
    }

    /// The locked PDFs go first, and a refusal with no file in is no file's.
    #[test]
    fn a_locked_pdf_is_the_first_suspect() {
        let mut search = Search::of(Vec::new());
        assert!(search.refused(vec![(part(0), false), (part(1), true)]));
        let out = search.without();
        assert_eq!((&out[0].part, out[0].why), (&part(1), LOCKED));
        assert_eq!(out.len(), 1);

        let mut none = Search::of(Vec::new());
        assert!(!none.refused(Vec::new()));
        assert_eq!(none.taken(), None);
    }
}
