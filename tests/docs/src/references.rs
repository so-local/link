//! The workspace's generated references: each module's command reference,
//! spec pages and tool functions page, the variable index and `lnk`'s shell
//! completion, written by `link-actions-surfaces` from the modules'
//! declarations and held fresh here. `lnk-docs-tree --write` writes each
//! absent or stale one, each tool's section page links its functions
//! page in its opening, and its quickstart starts an agent and adds that
//! tool.

use std::path::Path;

use link_actions::Catalog;
use link_actions_surfaces::{Files, completion, modules, reference};
use serde::Deserialize;

use crate::{Check, Finding, Rule, Scope, Tree, fail};

pub const RULES: &[Rule] = &[
    Rule {
        id: "references",
        scope: Scope::Site,
        fix: "a generated reference is absent, stale, or edited by hand: change the module's \
              declarations, then run lnk-docs-tree --write",
        check: Check::Whole(check),
    },
    Rule {
        id: "functions",
        scope: Scope::Site,
        fix: "a tool's section page links its functions page, what the model receives, in its \
              opening above its first ## heading: run lnk-docs-tree --write to write the page, \
              and link it in one sentence under the opening paragraph",
        check: Check::Whole(functions),
    },
    Rule {
        id: "tool-quickstart",
        scope: Scope::Site,
        fix: "a tool's section page opens its quickstart with lnk agent start, then lnk agent \
              tool add <its name>, the module's id less -tool, then follows tool-outline.toml: \
              each subject a ## heading under its <!-- tool:<subject> --> marker, in order, \
              and its limits section holds its generated <!-- inventory:tool-limits:<tool> --> \
              block (run lnk-docs-inventories --write); listing and removing tools is Manage \
              Tools' alone, so the page never shows lnk agent tool list",
        check: Check::Whole(tool_quickstart),
    },
    Rule {
        id: "tool-context",
        scope: Scope::Site,
        fix: "a tool's calls offer a model more than its limit, which rides in every conversation: \
              shorten their descriptions, and teach the rest through the manual and --help",
        check: Check::Whole(tool_context),
    },
];

/// What lists an agent's tools, which only Manage Tools shows.
const TOOL_LIST: &str = "lnk agent tool list";

/// The outline a tool's section page follows below its quickstart.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Outline {
    subjects: Vec<String>,
    generated: Generated,
}

/// The subject whose section holds a generated inventory, and that
/// inventory's kind.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Generated {
    subject: String,
    inventory: String,
}

impl Generated {
    /// The inventory kind of the tool `tool`'s block, `<inventory>:<tool>`.
    fn kind(&self, tool: &str) -> String {
        format!("{}:{tool}", self.inventory)
    }
}

/// `tool-outline.toml`, read.
fn read_outline() -> Outline {
    toml::from_str::<Outline>(include_str!("../tool-outline.toml")).expect("tool-outline.toml")
}

/// The inventory kind of the tool `tool`'s limits block,
/// `tool-limits:<tool>`, which `lnk-docs-inventories` writes between
/// `<!-- inventory:<kind>:start -->` and its `:end -->`.
pub fn limits_inventory(tool: &str) -> String {
    read_outline().generated.kind(tool)
}

/// One tool module's section page.
pub struct ToolPage {
    /// The tool's name, as `lnk agent tool add` takes it: the module's id
    /// less [`link_spec::TOOL_MODULE`].
    pub tool: String,
    /// The module's folder.
    pub directory: std::path::PathBuf,
    /// The section page, by its path from the workspace.
    pub section: std::path::PathBuf,
}

/// Each tool module's section page in the workspace at `root`: a module
/// whose `module.toml` says `kind = "tool"` and has a `[documentation]`.
/// A module that can't be read is an error naming it.
pub fn tool_pages(root: &Path) -> Vec<Result<ToolPage, String>> {
    if !root.join("Cargo.toml").is_file() {
        return Vec::new();
    }
    let catalog = match catalog(root) {
        Ok(catalog) => catalog,
        Err(error) => return vec![Err(format!("the modules can't be read: {error:#}"))],
    };
    catalog
        .modules()
        .filter(|m| m.directory.starts_with(root))
        .filter_map(|module| {
            let id = &module.identity.id;
            match reference::functions::tool_section(module, root) {
                Ok(Some(section)) => Some(Ok(ToolPage {
                    tool: id
                        .strip_suffix(link_spec::TOOL_MODULE)
                        .unwrap_or(id)
                        .to_owned(),
                    directory: module.directory.clone(),
                    section,
                })),
                Ok(None) => None,
                Err(error) => Some(Err(format!("{id}: {error:#}"))),
            }
        })
        .collect()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Held {
    modules: Vec<String>,
}

/// The workspace's modules still held, by their paths from it.
pub fn held() -> anyhow::Result<Vec<String>> {
    let held: Held = toml::from_str(include_str!("../held.toml"))?;
    Ok(held.modules)
}

/// The workspace's modules but those held, loaded.
pub fn catalog(root: &Path) -> anyhow::Result<Catalog> {
    let folders = modules::discover(root, &held()?)?;
    let folders: Vec<&Path> = folders.iter().map(|f| f.as_path()).collect();
    Catalog::load(&folders)
}

/// Every reference page and completion script the workspace at `root`
/// has, generated: none
/// where `root` is no Cargo workspace, such as a checkout of workspaces.
pub fn files(root: &Path) -> anyhow::Result<Files> {
    if !root.join("Cargo.toml").is_file() {
        return Ok(Files::new());
    }
    let catalog = catalog(root)?;
    let mut files = reference::generate(&catalog, root, crate::Limits::read().of("group-pages"))?;
    files.extend(Path::new(""), completion::generate(&catalog, root)?)?;
    Ok(files)
}

fn check(tree: &Tree) -> Vec<Finding> {
    match files(&tree.root).and_then(|files| files.problems(&tree.root)) {
        Ok(problems) => problems.iter().map(|p| fail(p.to_string())).collect(),
        Err(error) => vec![fail(format!(
            "the references can't be generated: {error:#}"
        ))],
    }
}

/// Each tool module's section page links its functions page in its
/// opening: above its first `##` heading, so no tool is described before
/// the functions its model receives.
fn functions(tree: &Tree) -> Vec<Finding> {
    if !tree.root.join("Cargo.toml").is_file() {
        return Vec::new();
    }
    let catalog = match catalog(&tree.root) {
        Ok(catalog) => catalog,
        Err(error) => return vec![fail(format!("the modules can't be read: {error:#}"))],
    };
    let mut found = Vec::new();
    for module in catalog
        .modules()
        .filter(|m| m.directory.starts_with(&tree.root))
    {
        let place = match reference::functions::place(module, &tree.root) {
            Ok(Some(place)) => place,
            Ok(None) => continue,
            Err(error) => {
                found.push(fail(format!("{}: {error:#}", module.identity.id)));
                continue;
            }
        };
        let section = tree.root.join(&place.section);
        let linked = tree
            .text(&section)
            .is_some_and(|text| opening_links(text, &section, &tree.root.join(&place.page)));
        if !linked {
            found.push(fail(format!(
                "{}: its opening doesn't link {}, the functions its model receives",
                place.section.display(),
                place.page.display()
            )));
        }
    }
    found
}

/// Each tool module's section page, `kind = "tool"` in its
/// `module.toml`, opens its quickstart with `lnk agent start` and then
/// `lnk agent tool add <tool>`, the tool named as `lnk agent tool add`
/// takes it: the module's id less [`link_spec::TOOL_MODULE`]. The page
/// never shows `lnk agent tool list`.
fn tool_quickstart(tree: &Tree) -> Vec<Finding> {
    let mut found = Vec::new();
    for page in tool_pages(&tree.root) {
        let page = match page {
            Ok(page) => page,
            Err(error) => {
                found.push(fail(error));
                continue;
            }
        };
        let text = tree
            .text(&tree.root.join(&page.section))
            .unwrap_or_default();
        found.extend(
            quickstart_problems(text, &page.tool)
                .into_iter()
                .map(|problem| fail(format!("{}: {problem}", page.section.display()))),
        );
    }
    found
}

/// What's wrong with the section page `text` of the tool `tool`: its
/// quickstart's first two commands aren't `lnk agent start` and `lnk
/// agent tool add <tool>`, or it shows `lnk agent tool list`.
fn quickstart_problems(text: &str, tool: &str) -> Vec<String> {
    let mut problems = Vec::new();
    let add = format!("lnk agent tool add {tool}");
    let opening: Vec<&str> = crate::pages::quickstart_block(text)
        .unwrap_or_default()
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .take(2)
        .collect();
    if opening != ["lnk agent start", add.as_str()] {
        problems.push(format!(
            "its quickstart doesn't open with `lnk agent start`, then `{add}`"
        ));
    }
    if crate::md::body(text).contains(TOOL_LIST) {
        problems.push(format!(
            "it shows `{TOOL_LIST}`, which only Manage Tools shows"
        ));
    }
    let outline = read_outline();
    problems.extend(outline_problems(text, &outline.subjects));
    problems.extend(generated_problems(text, tool, &outline.generated));
    problems
}

/// What's wrong with the page `text`'s generated section: it holds no
/// inventory block of the tool `tool`, both its markers in order. A page
/// with no such section has its outline's problem alone.
fn generated_problems(text: &str, tool: &str, generated: &Generated) -> Vec<String> {
    let marker = format!("<!-- tool:{} -->", generated.subject);
    let lines: Vec<&str> = crate::md::body(text).lines().collect();
    let Some(start) = lines.iter().position(|l| l.trim() == marker) else {
        return Vec::new();
    };
    let section: Vec<&str> = lines[start + 1..]
        .iter()
        .take_while(|l| !l.trim().starts_with("<!-- tool:"))
        .map(|l| l.trim())
        .collect();
    let kind = generated.kind(tool);
    let open = format!("<!-- inventory:{kind}:start -->");
    let close = format!("<!-- inventory:{kind}:end -->");
    let opened = section.iter().position(|l| *l == open);
    let closed = section.iter().position(|l| *l == close);
    match (opened, closed) {
        (Some(o), Some(c)) if o < c => Vec::new(),
        _ => vec![format!(
            "its `{}` section holds no generated `inventory:{kind}` block: add its \
             start and end markers, then run lnk-docs-inventories --write",
            generated.subject
        )],
    }
}

/// What's wrong with the page `text`'s outline: each of `subjects`, in
/// order, a `##` heading right under its `<!-- tool:<subject> -->`
/// marker, below the quickstart, and no other marker.
fn outline_problems(text: &str, subjects: &[String]) -> Vec<String> {
    let lines: Vec<&str> = crate::md::body(text).lines().collect();
    let mut found = Vec::new();
    let mut problems = Vec::new();
    for (n, line) in lines.iter().enumerate() {
        let Some(subject) = line
            .trim()
            .strip_prefix("<!-- tool:")
            .and_then(|rest| rest.strip_suffix(" -->"))
        else {
            continue;
        };
        let heading = lines[n + 1..].iter().find(|l| !l.trim().is_empty());
        if !heading.is_some_and(|h| h.starts_with("## ")) {
            problems.push(format!(
                "its `{subject}` marker isn't right above a ## heading"
            ));
        }
        found.push(subject.to_owned());
    }
    if found != subjects {
        problems.push(format!(
            "its outline is {}, not tool-outline.toml's {}",
            listed(&found),
            listed(subjects)
        ));
    }
    let quickstart = lines.iter().position(|l| l.trim() == "<!-- quickstart -->");
    let first = lines
        .iter()
        .position(|l| l.trim().starts_with("<!-- tool:"));
    if let (Some(first), Some(quickstart)) = (first, quickstart)
        && first < quickstart
    {
        problems.push("its outline starts above its quickstart".into());
    }
    problems
}

/// `subjects` as one line, or "none".
fn listed(subjects: &[String]) -> String {
    match subjects.is_empty() {
        true => "none".into(),
        false => subjects.join(", "),
    }
}

/// Whether the opening of the page at `page`, from its title to its first
/// `##` heading, links `target`.
fn opening_links(text: &str, page: &Path, target: &Path) -> bool {
    let opening: Vec<&str> = crate::md::body(text)
        .lines()
        .skip_while(|line| !line.starts_with("# "))
        .skip(1)
        .take_while(|line| !line.starts_with("## "))
        .collect();
    let folder = page.parent().unwrap_or(Path::new(""));
    crate::md::links(&opening).into_iter().any(|link| {
        let path = crate::md::target_path(link);
        let path = path.split('#').next().unwrap_or(path);
        !path.is_empty() && crate::site::normal(&folder.join(crate::md::link_path(path))) == *target
    })
}

/// Each tool module whose calls, as a model is offered them, hold more
/// bytes of JSON than `tool-context` allows: their names, descriptions
/// and input schemas, which ride in every conversation that has the tool.
fn tool_context(tree: &Tree) -> Vec<Finding> {
    if !tree.root.join("Cargo.toml").is_file() {
        return Vec::new();
    }
    let catalog = match catalog(&tree.root) {
        Ok(catalog) => catalog,
        Err(error) => return vec![fail(format!("the modules can't be read: {error:#}"))],
    };
    let most = tree.limits.of("tool-context");
    let mut found = Vec::new();
    for module in catalog
        .modules()
        .filter(|m| m.directory.starts_with(&tree.root))
    {
        let id = &module.identity.id;
        match offered_bytes(&catalog, module) {
            Ok(bytes) if bytes > most => found.push(fail(format!(
                "{id}: its calls offer a model {bytes} bytes, over {most}"
            ))),
            Ok(_) => {}
            Err(error) => found.push(fail(format!("{id}: {error:#}"))),
        }
    }
    found
}

/// The bytes of JSON `module`'s calls offer a model: each call's name,
/// description and input schema, as compact JSON. A module with no call
/// of its own offers none.
pub fn offered_bytes(catalog: &Catalog, module: &link_actions::Module) -> anyhow::Result<usize> {
    if !module.actions.values().any(|action| action.tool.is_some()) {
        return Ok(0);
    }
    let template = link_actions_surfaces::tools::template(catalog, &module.identity.id)?;
    template.tools.iter().try_fold(0, |sum, tool| {
        let offered = serde_json::json!({
            "name": tool.name,
            "description": tool.description,
            "inputSchema": tool.input_schema,
        });
        Ok(sum + serde_json::to_string(&offered)?.len())
    })
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    #[test]
    fn a_functions_link_counts_only_in_the_opening() {
        let page = Path::new("/w/t/docs/agents/tools/t/README.md");
        let target = Path::new("/w/t/docs/agents/tools/t/functions.md");
        let linked =
            "# T\n\n> Hook\n\nT does a thing. [T Functions](functions.md) shows them.\n\n## Use\n";
        assert!(super::opening_links(linked, page, target));
        let late = "# T\n\nT does a thing.\n\n## Use\n\n[T Functions](functions.md#read).\n";
        assert!(!super::opening_links(late, page, target));
        let elsewhere = "# T\n\nSee [other](../u/functions.md).\n";
        assert!(!super::opening_links(elsewhere, page, target));
    }

    /// A page of the tool `web` with the quickstart and every subject of
    /// the outline, its generated section holding its block.
    fn outlined(quickstart: &str) -> String {
        let generated = super::read_outline().generated;
        let kind = super::limits_inventory("web");
        let sections: String = super::read_outline()
            .subjects
            .iter()
            .map(|subject| {
                let block = match *subject == generated.subject {
                    true => format!(
                        "<!-- inventory:{kind}:start -->\n\n- `a = 1`: A.\n\n\
                         <!-- inventory:{kind}:end -->\n\n"
                    ),
                    false => String::new(),
                };
                format!("<!-- tool:{subject} -->\n## About {subject}\n\nText.\n\n{block}")
            })
            .collect();
        format!("{quickstart}\n{sections}")
    }

    #[test]
    fn a_tool_quickstart_starts_the_agent_then_adds_its_tool() {
        let good = outlined(
            "# Web\n\nWeb reads pages.\n\n<!-- quickstart -->\n\n## Add Web\n\n\
             Start and add.\n\n```sh\nlnk agent start\nlnk agent tool add web\n```\n",
        );
        let good = good.as_str();
        assert!(super::quickstart_problems(good, "web").is_empty());
        let other = good.replace("add web", "add file");
        assert_eq!(super::quickstart_problems(&other, "web").len(), 1);
        let reversed = good.replace(
            "lnk agent start\nlnk agent tool add web",
            "lnk agent tool add web\nlnk agent start",
        );
        assert_eq!(super::quickstart_problems(&reversed, "web").len(), 1);
        let listed = format!("{good}\n## List\n\nList.\n\n```sh\nlnk agent tool list\n```\n");
        let problems = super::quickstart_problems(&listed, "web");
        assert_eq!(problems.len(), 1);
        assert!(problems[0].contains("lnk agent tool list"), "{problems:?}");
        let bare = outlined("# Web\n\nNo quickstart.\n");
        assert_eq!(super::quickstart_problems(&bare, "web").len(), 1);
    }

    #[test]
    fn a_tool_page_holds_its_limits_block_in_its_limits_section() {
        let good = outlined(
            "# Web\n\nWeb reads pages.\n\n<!-- quickstart -->\n\n## Add Web\n\n\
             Start and add.\n\n```sh\nlnk agent start\nlnk agent tool add web\n```\n",
        );
        assert!(super::quickstart_problems(&good, "web").is_empty());
        let kind = super::limits_inventory("web");
        let start = format!("<!-- inventory:{kind}:start -->");
        let end = format!("<!-- inventory:{kind}:end -->");
        let generated = super::read_outline().generated;
        let problems = |text: &str| super::generated_problems(text, "web", &generated);
        // Another tool's block, none at all, one marker, and the markers out
        // of order each fail.
        assert_eq!(problems(&good.replace(":web:", ":file:")).len(), 1);
        let bare = good.replace(&format!("{start}\n\n- `a = 1`: A.\n\n{end}\n"), "");
        let problems_bare = problems(&bare);
        assert_eq!(problems_bare.len(), 1);
        assert!(
            problems_bare[0].contains("inventory:tool-limits:web"),
            "{problems_bare:?}"
        );
        assert_eq!(problems(&good.replace(&end, "")).len(), 1);
        let swapped = good
            .replace(&start, "START")
            .replace(&end, &start)
            .replace("START", &end);
        assert_eq!(problems(&swapped).len(), 1);
        // The block in the next section is outside the limits section.
        let marker = format!("<!-- tool:{} -->", generated.subject);
        let moved = good.replace(&marker, "<!-- moved -->");
        let after = moved.replace(
            "<!-- tool:where -->",
            &format!("{marker}\n## Limits\n\n<!-- tool:where -->"),
        );
        assert_eq!(problems(&after).len(), 1);
        // A page with no limits section has its outline's problem alone.
        assert!(problems(&moved).is_empty());
    }

    #[test]
    fn a_tool_page_follows_the_outline_in_order() {
        let subjects: Vec<String> = ["a", "b"].map(String::from).to_vec();
        let page = |body: &str| format!("# T\n\n<!-- quickstart -->\n\n## Add T\n\nAdd.\n\n{body}");
        let good = page("<!-- tool:a -->\n## A\n\nA.\n\n<!-- tool:b -->\n\n## B\n\nB.\n");
        assert!(super::outline_problems(&good, &subjects).is_empty());
        let swapped = page("<!-- tool:b -->\n## B\n\nB.\n\n<!-- tool:a -->\n## A\n\nA.\n");
        assert_eq!(super::outline_problems(&swapped, &subjects).len(), 1);
        let missing = page("<!-- tool:a -->\n## A\n\nA.\n");
        assert_eq!(super::outline_problems(&missing, &subjects).len(), 1);
        let loose = page("<!-- tool:a -->\nA.\n\n<!-- tool:b -->\n## B\n\nB.\n");
        assert_eq!(super::outline_problems(&loose, &subjects).len(), 1);
        let early = "# T\n\n<!-- tool:a -->\n## A\n\nA.\n\n<!-- quickstart -->\n\n## Add\n\n\
                     <!-- tool:b -->\n## B\n\nB.\n";
        assert_eq!(super::outline_problems(early, &subjects).len(), 1);
        assert!(!super::read_outline().subjects.is_empty());
    }

    /// Every tool offers a model some definitions, and Link MCP's one
    /// call stays a small part of the limit.
    #[test]
    fn each_tool_offers_its_calls_and_link_mcp_offers_few_bytes() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let catalog = super::catalog(&root).unwrap();
        let bytes = |id: &str| super::offered_bytes(&catalog, catalog.module(id).unwrap()).unwrap();
        assert!(bytes("run-tool") > 0);
        let mcp = bytes("mcp");
        assert!(mcp > 0 && mcp < 1024, "{mcp}");
    }
}
