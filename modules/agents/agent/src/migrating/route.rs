//! Where `lnk agent migrate` takes an agent: from one place to another,
//! a place being Link or a harness installed outside it, and the stages
//! that take it there. Link is the one place that also swaps an agent's
//! harness, so a move between two other places passes through it.

use super::HARNESSES;

/// Where an agent lives: under Link, or in a harness's own install.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Place {
    Link,
    Native(String),
}

impl Place {
    /// The place named `name`: `link`, or a harness Link migrates.
    pub fn named(name: &str) -> anyhow::Result<Self> {
        match name {
            "link" => Ok(Self::Link),
            h if HARNESSES.contains(&h) => Ok(Self::Native(h.to_string())),
            other => anyhow::bail!("{other} isn't a place Link migrates between"),
        }
    }
}

/// One stage of a migration, in the order a route runs them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stage {
    /// An install of `harness` outside Link copied under Link.
    In { harness: String },
    /// The agent's harness swapped under Link, as `lnk agent harness set`.
    Switch { to: String },
    /// The agent under Link written out as an install of `harness`.
    Out { harness: String },
}

/// Why a pair of places has no route.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refused {
    /// From and to are one place.
    Same(Place),
}

/// The stages from `from` to `to`, for an agent under Link running
/// `running` when it comes from Link. A move between two harnesses' own
/// installs passes through Link, its agent there only in passing.
pub fn stages(from: &Place, to: &Place, running: Option<&str>) -> Result<Vec<Stage>, Refused> {
    if from == to {
        return Err(Refused::Same(from.clone()));
    }
    let mut stages = Vec::new();
    let mut harness = running.map(str::to_string);
    if let Place::Native(h) = from {
        stages.push(Stage::In { harness: h.clone() });
        harness = Some(h.clone());
    }
    if let Place::Native(h) = to {
        if harness.as_deref() != Some(h.as_str()) {
            stages.push(Stage::Switch { to: h.clone() });
        }
        stages.push(Stage::Out { harness: h.clone() });
    }
    Ok(stages)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn native(h: &str) -> Place {
        Place::Native(h.to_string())
    }

    #[test]
    fn coming_in_keeps_the_harness() {
        assert_eq!(
            stages(&native("hermes"), &Place::Link, None),
            Ok(vec![Stage::In {
                harness: "hermes".into()
            }])
        );
    }

    #[test]
    fn leaving_on_the_same_harness_only_writes_it_out() {
        assert_eq!(
            stages(&Place::Link, &native("hermes"), Some("hermes")),
            Ok(vec![Stage::Out {
                harness: "hermes".into()
            }])
        );
    }

    #[test]
    fn leaving_on_another_harness_switches_first() {
        assert_eq!(
            stages(&Place::Link, &native("hermes"), Some("link")),
            Ok(vec![
                Stage::Switch {
                    to: "hermes".into()
                },
                Stage::Out {
                    harness: "hermes".into()
                },
            ])
        );
    }

    #[test]
    fn moving_between_installs_passes_through_link() {
        assert_eq!(
            stages(&native("openclaw"), &native("hermes"), None),
            Ok(vec![
                Stage::In {
                    harness: "openclaw".into()
                },
                Stage::Switch {
                    to: "hermes".into()
                },
                Stage::Out {
                    harness: "hermes".into()
                },
            ])
        );
    }

    #[test]
    fn one_place_to_itself_is_refused() {
        assert_eq!(
            stages(&Place::Link, &Place::Link, Some("link")),
            Err(Refused::Same(Place::Link))
        );
        assert_eq!(
            stages(&native("hermes"), &native("hermes"), None),
            Err(Refused::Same(native("hermes")))
        );
    }

    #[test]
    fn places_are_link_and_the_harnesses_migrated() {
        assert_eq!(Place::named("link").ok(), Some(Place::Link));
        for h in HARNESSES {
            assert_eq!(Place::named(h).ok(), Some(native(h)));
        }
        assert!(Place::named("mini").is_err());
    }
}
