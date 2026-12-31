//! The words of the first screen, plain `lnk` and `lnk --help`, from
//! `screen.toml`.

use std::collections::BTreeMap;

use serde::Deserialize;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Screen {
    /// What Link is.
    pub(crate) about: String,
    /// What each of Link's groups is for, by its word.
    pub(crate) groups: BTreeMap<String, String>,
    /// What each of the core's own commands is for, by its word.
    pub(crate) core: BTreeMap<String, String>,
}

pub(crate) fn screen() -> Screen {
    toml::from_str(include_str!("screen.toml")).expect("the first screen's words are valid")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Whoever types `lnk` first reads one line for each word it offers,
    /// whole on an 80 column terminal, naming no program of Link's.
    #[test]
    fn every_word_offered_says_what_its_for_on_one_line() {
        let screen = screen();
        let shown: Vec<&str> = crate::GROUPS
            .iter()
            .filter(|(group, owner)| !crate::registry::REGISTRY[*owner].commands[*group].hidden)
            .map(|(group, _)| *group)
            .collect();
        for group in screen.groups.keys() {
            assert!(shown.contains(&group.as_str()), "{group} isn't offered");
        }
        for word in shown {
            assert!(screen.groups.contains_key(word), "{word} says nothing");
        }
        for word in crate::CORE {
            assert!(screen.core.contains_key(*word), "{word} says nothing");
        }
        for (word, about) in screen.groups.iter().chain(&screen.core) {
            let line = format!("  lnk uninstall  {about}");
            assert!(line.len() <= 80, "{word}: {} long", line.len());
            assert!(!about.contains("lnk-") && !about.ends_with('.'), "{word}");
        }
    }
}
