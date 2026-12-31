//! Offering what goes with a module: asked once, said once, and
//! remembered.

use link_format::{List, Note, Question};

use super::*;

/// What this machine refused of what goes with a module, and what it was
/// told of without a terminal (`~/.lnk/safe/link/modules/offers.toml`): neither is
/// offered again but by `lnk module add`.
#[derive(Default, serde::Serialize, serde::Deserialize)]
struct Offered {
    #[serde(default)]
    declined: Vec<String>,
    #[serde(default)]
    told: Vec<String>,
}

link_files::specification!(Offered, include_str!("offers.schema.toml"));

/// What an upgrade converts of `offers.toml`.
pub fn saved() -> link_files::upgrade::Saved {
    link_files::upgrade::Saved::of::<Offered>()
}

impl Offered {
    fn path() -> anyhow::Result<PathBuf> {
        link_files::layout::Hidden::ModuleOffers.try_path()
    }

    /// What's written down, nothing where nothing was yet.
    fn load() -> anyhow::Result<Offered> {
        let path = Self::path()?;
        match std::fs::read_to_string(&path) {
            Ok(text) => link_files::saved::parse(&text)
                .with_context(|| format!("reading {}", path.display())),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(Offered::default()),
            Err(err) => Err(err).with_context(|| format!("reading {}", path.display())),
        }
    }

    fn save(&self) -> anyhow::Result<()> {
        link_files::create_private_dir(&link_files::installation_dir())?;
        link_files::saved::write(&Self::path()?, self)?;
        Ok(())
    }
}

/// What [`offer_goes_with`] does with what goes with a module and isn't
/// installed (`left`).
#[derive(Debug, PartialEq)]
enum Offering<'a> {
    /// Asks, in a terminal, about these.
    Ask(Vec<&'a str>),
    /// Says, once, what adds these.
    Say(Vec<&'a str>),
    Nothing,
}

/// Of `left`, what's asked about in a `terminal` (all but the `declined`),
/// else said (all not `told` already).
fn offering<'a>(left: &[&'a str], offered: &Offered, terminal: bool) -> Offering<'a> {
    let not_in = |list: &[String]| -> Vec<&'a str> {
        left.iter()
            .copied()
            .filter(|p| !list.iter().any(|l| l == p))
            .collect()
    };
    let refused = not_in(&offered.declined);
    match terminal {
        true if !refused.is_empty() => Offering::Ask(refused),
        false => {
            let unsaid: Vec<&str> = refused
                .into_iter()
                .filter(|p| !offered.told.iter().any(|s| s == p))
                .collect();
            match unsaid.is_empty() {
                true => Offering::Nothing,
                false => Offering::Say(unsaid),
            }
        }
        true => Offering::Nothing,
    }
}

/// Offers what goes with `module` ([`goes_with`]) and isn't installed,
/// the first time a command of it is typed, a numbered line each with
/// what it is: in a terminal, you pick which (any, `all`, or `none`, what
/// Enter answers), and what you leave out is remembered as refused;
/// without one, the command that adds them, once, which isn't a refusal.
/// What the command's own `args` name (`gcp` in `lnk cloud connect gcp`)
/// isn't offered: the command installs it itself. Never for a module's
/// own `lnk` underneath.
pub(super) fn offer_goes_with(out: &mut Out, module: &str, args: &[String]) -> Result<(), Report> {
    if std::env::var_os(link_core::LNK_EXE).is_some() {
        return Ok(());
    }
    let left: Vec<&str> = goes_with(module)
        .iter()
        .map(|(p, _)| *p)
        .filter(|p| !args.iter().any(|a| a == p))
        .filter(|p| !link_core::module_present(p))
        .collect();
    if left.is_empty() {
        return Ok(());
    }
    // Offering nothing where what was refused can't be read: asking again
    // would write over it.
    let mut offered = match Offered::load() {
        Ok(offered) => offered,
        Err(err) => {
            link_format::aside_failed("read which modules were offered", &format!("{err:#}"));
            return Ok(());
        }
    };
    match offering(&left, &offered, out.can_ask()) {
        Offering::Ask(names) => {
            out.now(goes_with_section(module, &names));
            let numbers: Vec<String> = (1..=names.len()).map(|n| n.to_string()).collect();
            let wanted = loop {
                let answer = out.ask(
                    Question::text(sentence!(
                        "Install which ({}, all or none)?",
                        numbers.join(", ")
                    ))
                    .default("none"),
                )?;
                match picked(&answer, &names) {
                    Some(wanted) => break wanted,
                    None => out.block(Note(sentence!(
                        "Type the numbers or names of the ones to install, all, or none."
                    ))),
                }
            };
            if !wanted.is_empty() {
                let done = wait(add(out, &wanted))?;
                absorb(out, done);
            }
            let refused: Vec<&str> = names
                .iter()
                .copied()
                .filter(|n| !wanted.contains(n))
                .collect();
            if refused.is_empty() {
                return Ok(());
            }
            offered
                .declined
                .extend(refused.iter().map(|n| n.to_string()));
            offered.save()?;
            out.block(Note(sentence!(
                "Not asked again: {} adds {} later.",
                module_add(&refused),
                it_or_them(refused.len())
            )));
        }
        Offering::Say(names) => {
            out.now(goes_with_section(module, &names));
            out.block(Note(sentence!(
                "{} adds {}.",
                module_add(&names),
                it_or_them(names.len())
            )));
            offered.told.extend(names.iter().map(|n| n.to_string()));
            offered.save()?;
        }
        Offering::Nothing => {}
    }
    Ok(())
}

/// Which of `names` an `answer` picks: numbers from the list (from 1) or
/// names, by spaces or commas, `all`, or nothing for `none` (or `no`) and
/// an empty answer. None when a word is none of those.
fn picked<'a>(answer: &str, names: &[&'a str]) -> Option<Vec<&'a str>> {
    let words: Vec<&str> = answer.split([' ', ',']).filter(|w| !w.is_empty()).collect();
    match words[..] {
        [] | ["none" | "no" | "n"] => return Some(Vec::new()),
        ["all"] => return Some(names.to_vec()),
        _ => {}
    }
    let mut wanted = Vec::new();
    for word in words {
        let name = match word.parse::<usize>() {
            Ok(n) if (1..=names.len()).contains(&n) => names[n - 1],
            _ => *names.iter().find(|n| **n == word)?,
        };
        if !wanted.contains(&name) {
            wanted.push(name);
        }
    }
    Some(wanted)
}

/// Those of `names` that go with `module`, a bullet each with what it
/// is, under a heading naming `module`.
fn goes_with_section(module: &str, names: &[&str]) -> Section {
    let mut list = List::new(sentence!("Nothing goes with it."));
    for (i, p) in names.iter().enumerate() {
        let about = goes_with(module)
            .iter()
            .find(|(q, _)| q == p)
            .map_or("", |(_, about)| *about);
        list = list.item(prose!(
            "{}. {}: {}.",
            Value::from(i + 1),
            module_name(p),
            Value::from(about.to_string())
        ));
    }
    Section::new(phrase!("What goes with the {} module", module_name(module))).with(list)
}

/// "it" for one module, "them" for more.
pub(super) fn it_or_them(n: usize) -> &'static str {
    match n {
        1 => "it",
        _ => "them",
    }
}

/// Whether this `lnk` was typed, by a person or their script, with no
/// terminal to ask in: what it needs is then installed unasked, as the
/// command named the feature. One a module runs (it has `LNK_EXE`) is
/// only said: a module installs what it needs itself
/// (`link_core::ensure`), and a check it makes installs nothing.
pub(super) fn typed_unasked() -> bool {
    let terminal = std::io::stdin().is_terminal() && link_format::streams::stderr_is_terminal();
    !terminal && std::env::var_os(link_core::LNK_EXE).is_none()
}

/// When `lnk <group>`'s module is missing: offers to install it, with
/// only what it needs, in a terminal. What goes with it is picked one by
/// one afterwards ([`offer_goes_with`]), never installed with this yes.
/// Whether it was installed.
pub(super) fn offer(out: &mut Out, group: &str, module: &str) -> Result<bool, Report> {
    if !out.can_ask() {
        return Ok(false);
    }
    let prompt = sentence!(
        "{} is part of the {} module, which isn't installed. Install {}?",
        lnk_command([group]),
        module_name(module),
        modules_value(&missing(&[module])?)
    );
    if !out.ask(Question::confirm(prompt, true))? {
        return Ok(false);
    }
    let done = wait(add(out, &[module]))?;
    absorb(out, done);
    Ok(true)
}

#[cfg(test)]
mod tests {

    #[test]
    fn you_pick_what_goes_with_a_module_one_by_one() {
        use super::picked;
        let names = ["aws", "gcp", "box"];
        // Enter, or none, installs nothing.
        assert_eq!(picked("", &names), Some(vec![]));
        assert_eq!(picked("none", &names), Some(vec![]));
        assert_eq!(picked("all", &names), Some(names.to_vec()));
        // By number or name, in any mix, without repeats.
        assert_eq!(picked("2", &names), Some(vec!["gcp"]));
        assert_eq!(picked("gcp, 3 2", &names), Some(vec!["gcp", "box"]));
        // Anything else is asked again.
        assert_eq!(picked("4", &names), None);
        assert_eq!(picked("no", &names), Some(vec![]));
        assert_eq!(picked("maybe", &names), None);
        assert_eq!(picked("all 1", &names), None);
    }

    #[test]
    fn what_goes_with_a_module_is_asked_once_and_said_once() {
        use super::{Offered, Offering, offering};
        let left = ["storage", "sandbox"];
        let none = Offered::default();
        assert_eq!(
            offering(&left, &none, true),
            Offering::Ask(vec!["storage", "sandbox"])
        );
        assert_eq!(
            offering(&left, &none, false),
            Offering::Say(vec!["storage", "sandbox"])
        );
        // Refused: never asked again, nor said.
        let refused = Offered {
            declined: vec!["storage".into()],
            told: Vec::new(),
        };
        assert_eq!(
            offering(&left, &refused, true),
            Offering::Ask(vec!["sandbox"])
        );
        assert_eq!(
            offering(&left, &refused, false),
            Offering::Say(vec!["sandbox"])
        );
        // Said without a terminal: not said again, still asked in one.
        let said = Offered {
            declined: Vec::new(),
            told: vec!["storage".into(), "sandbox".into()],
        };
        assert_eq!(offering(&left, &said, false), Offering::Nothing);
        assert_eq!(
            offering(&left, &said, true),
            Offering::Ask(vec!["storage", "sandbox"])
        );
    }
}
