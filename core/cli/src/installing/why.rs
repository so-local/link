//! Why `lnk up` and `lnk module add` install each module: the use
//! chosen, a module that requires it, or one it's recommended with,
//! with the reason its `module.toml` gives.

use super::*;

/// Why `lnk up` or `lnk module add` installs a module.
#[derive(Debug, PartialEq)]
enum Why {
    /// It's of a use the person chose: the use's name and what it's for.
    Chosen { by: &'static str },
    /// The command names it: a person's, or one of Link's that needs it.
    Named,
    /// Another module being installed can't run without it.
    Required { by: &'static str },
    /// It goes with another module of the use chosen.
    Recommended { with: &'static str },
}

impl Why {
    /// Why `module` is installed, of `wanted`, each module asked for
    /// with the use it's of, if any, and `closure`, them and all they need.
    fn of(module: &str, wanted: &[(&str, Option<usize>)], closure: &[&str]) -> Why {
        match wanted.iter().find(|(m, _)| *m == module) {
            Some((_, Some(i))) => {
                let with = registry::reasons(module, registry::Edge::Recommends)
                    .into_iter()
                    .find(|(r, _)| *r != module && wanted.contains(&(*r, Some(*i))));
                match with {
                    Some((with, _)) => Why::Recommended { with },
                    None => Why::Chosen { by: USES[*i].0 },
                }
            }
            Some((_, None)) => Why::Named,
            None => closure
                .iter()
                .filter(|by| **by != module)
                .find_map(|by| {
                    registry::reasons(by, registry::Edge::Requires)
                        .into_iter()
                        .find(|(r, _)| *r == module)?;
                    let by = registry::REGISTRY.get_key_value(*by)?.0.as_str();
                    Some(Why::Required { by })
                })
                .unwrap_or(Why::Named),
        }
    }

    /// Who wants it, in a few words: "required by agent".
    fn wanted_by(&self) -> Value {
        Value::from(match self {
            Why::Chosen { by } => format!("you chose {by}"),
            Why::Named => "asked for".to_string(),
            Why::Required { by } => format!("required by {by}"),
            Why::Recommended { with } => format!("goes with {with}"),
        })
    }
}

/// What installing `wanted` installs, a row each: the module and who
/// wants it, in one screen. `lnk module show` says what each one does.
/// None when only what the command names is installed: the step that
/// installs each says as much.
pub(super) fn installing(
    wanted: &[(&str, Option<usize>)],
    installing: &[&str],
) -> anyhow::Result<Option<Section>> {
    if installing
        .iter()
        .all(|module| wanted.contains(&(*module, None)))
    {
        return Ok(None);
    }
    let title = match installing.len() {
        1 => phrase!("Installing 1 Module"),
        many => phrase!("Installing {} Modules", many),
    };
    Ok(Some(Section::new(title).with(reasons(wanted, installing)?)))
}

/// [`installing`]'s rows.
fn reasons(wanted: &[(&str, Option<usize>)], installing: &[&str]) -> anyhow::Result<Table> {
    let roots: Vec<&str> = wanted.iter().map(|(m, _)| *m).collect();
    let closure = with_needs(&roots)?;
    let mut table = Table::new(["Module", "For"], sentence!("Nothing to install."));
    for module in installing {
        let why = Why::of(module, wanted, &closure);
        table.row([Value::from(module_name(module)), why.wanted_by()]);
    }
    Ok(table)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every module's `requires` and `recommends` say why, in a person's
    /// sentence, so whoever reads a `module.toml` knows why each edge is
    /// there.
    #[test]
    fn every_requirement_says_why() {
        let mut said = 0;
        for (module, _) in MODULES.iter() {
            for edge in [registry::Edge::Requires, registry::Edge::Recommends] {
                for (other, why) in registry::reasons(module, edge) {
                    let why = why.unwrap_or_else(|| {
                        panic!("{module}'s module.toml {edge:?} {other} with no why")
                    });
                    assert!(
                        why.starts_with(char::is_uppercase)
                            && why.ends_with('.')
                            && !why.contains('`'),
                        "{module}'s why for {other} is a plain sentence: {why:?}"
                    );
                    said += 1;
                }
            }
        }
        assert!(said > 10, "only {said} reasons read");
    }

    /// A module Link installs because a command needs it (`lnk agent
    /// start`, its `mcp`) is never said to be one the person named, and
    /// alone it has no table: its step says it. What it needs is told apart.
    #[test]
    fn a_module_the_command_names_is_never_said_to_be_the_persons_choice() {
        assert!(installing(&[("mcp", None)], &["mcp"]).unwrap().is_none());
        let (mut out, captured) = Out::capture(false, &["lnk", "module", "add"]);
        out.now(
            installing(&[("agent", None)], &["sandbox", "agent"])
                .unwrap()
                .unwrap(),
        );
        let shown = format!("{}{}", captured.stdout(), captured.stderr());
        assert!(shown.contains("Installing 2 Modules"), "{shown}");
        assert!(shown.contains("required by agent"), "{shown}");
        assert!(shown.contains("asked for"), "{shown}");
        assert!(!shown.contains("you named"), "{shown}");
        let (mut out, captured) = Out::capture(false, &["lnk", "module", "add"]);
        out.now(
            installing(&[("agent", None)], &["sandbox"])
                .unwrap()
                .unwrap(),
        );
        let shown = format!("{}{}", captured.stdout(), captured.stderr());
        assert!(shown.contains("Installing 1 Module\n"), "{shown}");
    }

    /// Each module a use installs says who wants it, on one line: what the
    /// use chose, what a chosen module requires, and what only goes with
    /// one, told apart.
    #[test]
    fn each_module_up_installs_says_who_wants_it() {
        for (i, (_, _, modules, _)) in USES.iter().enumerate() {
            let wanted: Vec<(&str, Option<usize>)> =
                modules.iter().map(|m| (*m, Some(i))).collect();
            let installing = with_needs(modules).unwrap();
            let (mut out, captured) = Out::capture(false, &["lnk", "up"]);
            out.now(reasons(&wanted, &installing).unwrap());
            let shown = format!("{}{}", captured.stdout(), captured.stderr());
            for module in &installing {
                let row = shown
                    .lines()
                    .find(|line| line.split_whitespace().next() == Some(module))
                    .unwrap_or_else(|| panic!("no row for {module}: {shown}"));
                assert!(
                    row.split_whitespace().count() > 2,
                    "{module} says no one wants it: {row}"
                );
            }
        }
        let agents = USES
            .iter()
            .position(|(name, ..)| *name == "agents")
            .unwrap();
        let wanted: Vec<(&str, Option<usize>)> =
            USES[agents].2.iter().map(|m| (*m, Some(agents))).collect();
        let closure = with_needs(USES[agents].2).unwrap();
        assert!(matches!(
            Why::of("agent", &wanted, &closure),
            Why::Chosen { by: "agents", .. }
        ));
        assert!(matches!(
            Why::of("sandbox", &wanted, &closure),
            Why::Required { by: "agent", .. }
        ));
        assert!(matches!(
            Why::of("file-tool", &wanted, &closure),
            Why::Recommended { with: "agent", .. }
        ));
    }
}
