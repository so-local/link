//! Source and documentation measures shared by the survey and ratio check.

use super::held;
use crate::rust_source::Lines;
use crate::{Finding, Tree, fail};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

/// A package's code and its docs, in lines with words on them: the Rust
/// in its `src/`, and its README and `docs/` pages, without the
/// packages inside it or what the docs writer generates. The parts of a
/// [`whole`](crate::shape::whole) are measured together, with its docs.
#[derive(Debug, Clone, Default)]
pub struct Measure {
    pub package: PathBuf,
    pub rust: usize,
    pub docs: usize,
    pub pages: usize,
    pub production: usize,
    /// Of `production`, the lines its version 1 declarations hold.
    pub declared: usize,
    pub tests: usize,
    pub generated: usize,
    pub words: usize,
    pub terminal_examples: usize,
    pub supporting_pages: usize,
    pub problems: Vec<String>,
    pub example_problems: Vec<String>,
}

impl Measure {
    /// The docs lines its Rust predicts: its lines raised to the curve's
    /// exponent.
    pub fn expected(&self, exponent: f64) -> f64 {
        (self.rust as f64).powf(exponent)
    }

    /// How many times fewer docs lines it has than its Rust predicts: 1
    /// when it has as many or more, however many more.
    pub fn short_by(&self, exponent: f64) -> f64 {
        (self.expected(exponent) / self.docs.max(1) as f64).max(1.0)
    }
}

/// The workspace's packages, those under a `fixtures/` folder left out.
pub fn packages(tree: &Tree) -> Vec<PathBuf> {
    let mut packages: Vec<PathBuf> = crate::shape::packages(tree)
        .into_iter()
        .filter(|p| !p.components().any(|c| c.as_os_str() == "fixtures"))
        .collect();
    packages.extend(tree.files.iter().filter_map(|(path, text)| {
        if path.file_name().is_none_or(|name| name != "package.json")
            || path.components().any(|part| {
                matches!(
                    part.as_os_str().to_str(),
                    Some("fixtures" | "node_modules" | "vendor")
                )
            })
        {
            return None;
        }
        serde_json::from_str::<serde_json::Value>(text)
            .ok()?
            .get("name")?
            .as_str()?;
        Some(path.parent()?.to_path_buf())
    }));
    packages.sort();
    packages.dedup();
    packages
}

/// Whether `rel`, a Rust file's path in its package, is test code by
/// where it is or what it's named.
fn test_file(rel: &Path) -> bool {
    rel.components().any(|part| part.as_os_str() == "tests")
        || rel
            .file_stem()
            .is_some_and(|name| name.to_string_lossy().ends_with("_tests"))
}

/// Each file's lines counted, on every processor: parsing the workspace's
/// Rust one file at a time outlasted every other rule together.
fn counted<'a>(files: &[(&'a Path, &str, bool)]) -> BTreeMap<&'a Path, Result<Lines, String>> {
    let next = AtomicUsize::new(0);
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get().min(8));
    std::thread::scope(|scope| {
        let workers: Vec<_> = (0..threads)
            .map(|_| {
                scope.spawn(|| {
                    let mut mine = Vec::new();
                    while let Some((path, text, test)) =
                        files.get(next.fetch_add(1, Ordering::Relaxed))
                    {
                        mine.push((*path, crate::rust_source::lines(text, *test)));
                    }
                    mine
                })
            })
            .collect();
        workers
            .into_iter()
            .flat_map(|worker| {
                worker
                    .join()
                    .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
            })
            .collect()
    })
}

/// Each package's [`Measure`].
pub fn measures(tree: &Tree) -> Vec<Measure> {
    let packages = packages(tree);
    let owner = |path: &Path| {
        packages
            .iter()
            .filter(|p| path.starts_with(p))
            .max_by_key(|p| p.as_os_str().len())
    };
    // What each package is measured as: itself, or the whole it's a part of.
    let measured: BTreeMap<&Path, &Path> = packages
        .iter()
        .map(|p| (p.as_path(), crate::shape::whole(tree, p).unwrap_or(p)))
        .collect();
    let mut out: BTreeMap<&Path, Measure> = measured
        .values()
        .map(|p| {
            let measure = Measure {
                package: p.to_path_buf(),
                ..Measure::default()
            };
            (*p, measure)
        })
        .collect();
    let lines = |text: &str| text.lines().filter(|l| !l.trim().is_empty()).count();
    let mut rust = Vec::new();
    // Each Rust file, the package it's measured in, and if it's in `src/`.
    let mut sources = Vec::new();
    for (path, text) in &tree.files {
        let within = || out.keys().copied().find(|whole| path.starts_with(whole));
        let Some(package) = owner(path).map(PathBuf::as_path).or_else(within) else {
            continue;
        };
        let as_one = measured.get(package).copied().unwrap_or(package);
        let measure = out.get_mut(as_one).expect("a package's measure");
        let rel = path.strip_prefix(package).expect("in its package");
        if path.extension().is_some_and(|e| e == "rs")
            && (rel.starts_with("src") || rel.starts_with("tests"))
        {
            if tree.limits.generated.contains(&tree.shown(path))
                || text
                    .lines()
                    .next()
                    .is_some_and(|line| line.starts_with("// @generated"))
            {
                measure.generated += lines(text);
                continue;
            }
            rust.push((path.as_path(), text.as_str(), test_file(rel)));
            sources.push((path.as_path(), as_one, rel.starts_with("src")));
        } else if ["actions.toml", "types.toml", "variables.toml"]
            .iter()
            .any(|name| rel == Path::new(name))
            && text.lines().any(|line| line.trim() == "schema = 1")
        {
            // A module's version 1 declarations are its source: its
            // command line and shapes are generated from them.
            let declared = text
                .lines()
                .filter(|l| !l.trim().is_empty() && !l.trim_start().starts_with('#'))
                .count();
            measure.production += declared;
            measure.declared += declared;
            measure.rust += declared;
        } else if (rel == Path::new("README.md")
            || (rel.starts_with("docs") && path.extension().is_some_and(|e| e == "md")))
            // A generated reference is its declarations' text, counted there.
            && !crate::generated_reference(text)
        {
            let text = crate::navigation::explanations(text);
            measure.docs += lines(&text);
            measure.words += text
                .split_whitespace()
                .filter(|word| word.chars().any(char::is_alphanumeric))
                .count();
            let examples = crate::examples::terminal_commands(&text);
            measure.terminal_examples += examples.invocations.len();
            measure.example_problems.extend(
                examples
                    .problems
                    .into_iter()
                    .map(|problem| format!("{}: {problem}", tree.shown(path))),
            );
            let name = path.file_stem().unwrap_or_default().to_string_lossy();
            measure.supporting_pages += usize::from(
                ["security", "decisions", "troubleshooting"]
                    .iter()
                    .any(|kind| name == *kind || name.ends_with(&format!("-{kind}"))),
            );
            measure.pages += 1;
        }
    }
    let mut counts = counted(&rust);
    for (path, package, in_src) in sources {
        let measure = out.get_mut(package).expect("a package's measure");
        match counts.remove(path).expect("every Rust file is counted") {
            Ok(count) => {
                measure.production += count.production;
                measure.tests += count.tests;
                if in_src {
                    measure.rust += count.source;
                }
            }
            Err(error) => measure
                .problems
                .push(format!("{}: {error}", tree.shown(path))),
        }
    }
    out.into_values()
        .map(|mut measure| {
            // A test-only package's implementation is its maintained test program,
            // not a crate-level comment in an otherwise empty library stub,
            // with what it declares (a suite's variables) beside it.
            if measure.production == measure.declared {
                measure.rust = measure.tests + measure.declared;
            }
            measure
        })
        .collect()
}

/// A package's docs lines are at most `docs-ratio`'s factor short of what
/// its Rust predicts: a minimum, with no maximum.
pub(super) fn docs_ratio(tree: &Tree) -> Vec<Finding> {
    let limit = &tree.limits.limit["docs-ratio"];
    let exponent = limit.exponent.expect("docs-ratio's exponent");
    let factor = limit.at_most;
    let mut found = Vec::new();
    for measure in measures(tree) {
        if !measure.problems.is_empty() {
            found.extend(measure.problems.into_iter().map(fail));
            continue;
        }
        if measure.rust == 0 {
            continue;
        }
        let short = measure.short_by(exponent);
        let ok = short <= factor;
        found.extend(held(
            tree,
            "docs-ratio",
            &tree.shown(&measure.package),
            ok,
            || {
                format!(
                    "{}: {} docs lines for {} Rust lines, {short:.1} times short of the {:.0} expected",
                    tree.shown(&measure.package),
                    measure.docs,
                    measure.rust,
                    measure.expected(exponent)
                )
            },
        ));
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_programs_supply_the_ratio_without_counting_nested_owners_twice() {
        let root = link_test_kit::TempDir::new("owner-measures");
        for (name, text) in [
            ("large.toml", "[lines]\n"),
            (
                "suite/Cargo.toml",
                "[package]\nname='suite'\nversion='0.1.0'\n",
            ),
            ("suite/src/lib.rs", "//! Test program.\n"),
            ("suite/tests/check.rs", "#[test]\nfn checks() {}\n"),
            (
                "suite/child/Cargo.toml",
                "[package]\nname='child'\nversion='0.1.0'\n",
            ),
            ("suite/child/src/lib.rs", "pub fn child() {}\n"),
            ("site/package.json", "{\"name\":\"site\"}"),
            ("site/README.md", "# Site\n\nThe reader's guide.\n"),
        ] {
            let path = root.join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        let tree = Tree::read(&root, false, &root.join("large.toml"));
        let measures = measures(&tree);
        let suite = measures
            .iter()
            .find(|m| m.package.ends_with("suite"))
            .unwrap();
        assert_eq!((suite.rust, suite.production, suite.tests), (2, 0, 2));
        let child = measures
            .iter()
            .find(|m| m.package.ends_with("child"))
            .unwrap();
        assert_eq!((child.rust, child.production, child.tests), (1, 1, 0));
        let site = measures
            .iter()
            .find(|m| m.package.ends_with("site"))
            .unwrap();
        assert_eq!((site.rust, site.pages), (0, 1));
    }

    /// A whole's parts are measured as one, against the docs it keeps for
    /// all of them, and a part's own page isn't asked for.
    #[test]
    fn a_whole_is_measured_with_its_parts() {
        let read = |readme: &str| {
            let root = link_test_kit::TempDir::new("whole-measures");
            for (name, text) in [
                ("large.toml", "[lines]\n"),
                ("shop/README.md", "# Shop\n\nWhat it sells.\n"),
                ("shop/docs/rules.md", "# Rules\n\nFive of them.\n"),
                (
                    "shop/packages/one/Cargo.toml",
                    "[package]\nname='one'\nversion='0.1.0'\n",
                ),
                ("shop/packages/one/README.md", readme),
                ("shop/packages/one/src/lib.rs", "pub fn one() {}\n"),
                (
                    "shop/packages/two/Cargo.toml",
                    "[package]\nname='two'\nversion='0.1.0'\n",
                ),
                (
                    "shop/packages/two/README.md",
                    "# Two\n\n[Rules](../../docs/rules.md)\n",
                ),
                ("shop/packages/two/src/lib.rs", "pub fn two() {}\n"),
            ] {
                let path = root.join(name);
                std::fs::create_dir_all(path.parent().unwrap()).unwrap();
                std::fs::write(path, text).unwrap();
            }
            let tree = Tree::read(&root, false, &root.join("large.toml"));
            let said: Vec<_> = crate::shape::crate_page(&tree)
                .into_iter()
                .map(|one| format!("{one:?}"))
                .collect();
            (measures(&tree), said)
        };
        let (measures, pages) = read("# One\n\n[Rules](../../docs/rules.md)\n");
        assert_eq!(measures.len(), 1, "{measures:?}");
        assert!(measures[0].package.ends_with("shop"));
        assert_eq!((measures[0].rust, measures[0].docs), (2, 8));
        assert_eq!(pages, Vec::<String>::new());
        // One whose README leads nowhere has no page.
        let (_, pages) = read("# One\n\nNothing more.\n");
        assert!(pages.len() == 1 && pages[0].contains("shop/packages/one"));
    }

    /// A test-only package that declares the variables its tests read is
    /// still measured by its test program, its declarations beside it.
    #[test]
    fn a_suite_s_declarations_add_to_its_test_program() {
        let root = link_test_kit::TempDir::new("suite-declarations");
        for (name, text) in [
            ("large.toml", "[lines]\n"),
            (
                "suite/Cargo.toml",
                "[package]\nname='suite'\nversion='0.1.0'\n",
            ),
            ("suite/tests/check.rs", "#[test]\nfn checks() {}\n"),
            (
                "suite/variables.toml",
                "schema = 1\n\n[defines.SUITE_URL]\ntype = \"string\"\n",
            ),
        ] {
            let path = root.join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        let tree = Tree::read(&root, false, &root.join("large.toml"));
        let suite = measures(&tree)
            .into_iter()
            .find(|m| m.package.ends_with("suite"))
            .unwrap();
        assert_eq!((suite.rust, suite.production, suite.tests), (5, 3, 2));
    }

    /// A reference written from a module's declarations is counted as
    /// those declarations, never again as its docs.
    #[test]
    fn a_generated_reference_is_no_docs_lines() {
        let root = link_test_kit::TempDir::new("generated-reference");
        let reference = format!(
            "<!-- {} -->\n# Mod Commands\n\nEvery command.\n",
            link_actions_surfaces::marker()
        );
        for (name, text) in [
            ("large.toml", "[lines]\n".to_string()),
            (
                "module/Cargo.toml",
                "[package]\nname='module'\nversion='0.1.0'\n".to_string(),
            ),
            ("module/src/lib.rs", "pub fn module() {}\n".to_string()),
            (
                "module/README.md",
                "# Module\n\nWhat it does.\n".to_string(),
            ),
            ("module/docs/more/reference/modules/module.md", reference),
        ] {
            let path = root.join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        let tree = Tree::read(&root, false, &root.join("large.toml"));
        let module = measures(&tree)
            .into_iter()
            .find(|m| m.package.ends_with("module"))
            .unwrap();
        assert_eq!((module.docs, module.pages), (2, 1));
    }

    /// The rule's findings on a package of 1,000 Rust lines, which
    /// predict 126 docs lines, with `docs` docs lines.
    fn findings(docs: usize) -> Vec<String> {
        let root = link_test_kit::TempDir::new("docs-minimum");
        std::fs::create_dir_all(root.join("package/src")).unwrap();
        for (name, text) in [
            ("large.toml", "[lines]\n".to_string()),
            (
                "package/Cargo.toml",
                "[package]\nname='package'\nversion='0.1.0'\n".to_string(),
            ),
            (
                "package/src/lib.rs",
                (0..1000)
                    .map(|n| format!("const C{n}: u8 = 0;\n"))
                    .collect(),
            ),
            ("package/README.md", "What it does.\n".repeat(docs)),
        ] {
            std::fs::write(root.join(name), text).unwrap();
        }
        let tree = Tree::read(&root, false, &root.join("large.toml"));
        let measured = &measures(&tree)[0];
        assert_eq!((measured.rust, measured.docs), (1000, docs));
        docs_ratio(&tree).into_iter().map(|f| f.text).collect()
    }

    #[test]
    fn a_package_may_have_any_amount_of_docs() {
        assert_eq!(findings(20_000), Vec::<String>::new());
    }

    /// 126 expected lines over the 3.5 times allowed is just under 36.
    #[test]
    fn a_package_needs_its_minimum_of_docs() {
        assert_eq!(findings(36), Vec::<String>::new());
        let found = findings(35);
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0].contains("35 docs lines for 1000 Rust lines"));
    }
}
