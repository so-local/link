//! Lists a tool's page shows of what its declarations name: the toolchains
//! a sandbox grants, which Run runs the programs of, from the sandbox's
//! `toolchain` type, the languages Code asks a server about, from Link's
//! agent specification's `[tool.code.servers]`, and every tool's fixed
//! values, from its crates' `limits.toml` files.

use std::path::PathBuf;

use link_docs_check::Tree;

use super::{Items, entry};

mod limits;

/// The page the toolchains are listed on: Run's.
pub const TOOLCHAINS_PAGE: &str = "modules/agents/tools/run-tool/docs/agents/tools/run/README.md";

/// Where the toolchains are declared: the sandbox's `toolchain` type.
pub const TOOLCHAINS: &str = "modules/security/sandbox/types.toml";

/// The page the languages are listed on: Code's.
pub const SERVERS_PAGE: &str = "modules/agents/tools/code-tool/docs/agents/tools/code/README.md";

/// Where the language servers are declared: Link's agent specification.
pub const SERVERS: &str = "modules/agents/agent/contract/spec/src/agent_spec/link.toml";

/// Each toolchain, `` `name`: what it lets run ``, as the `toolchain`
/// type's `x-link-values` says it.
pub fn toolchains(tree: &Tree) -> Result<Items, String> {
    let path = tree.root.join(TOOLCHAINS);
    let mut items = Items::new();
    // A declaration the tree doesn't hold, as a crate's `src/` file, is
    // read from the disk; a workspace without it has no such list.
    let Some(text) = declared(tree, &path) else {
        return Ok(items);
    };
    let types: toml::Table = toml::from_str(&text).map_err(|e| format!("{TOOLCHAINS}: {e}"))?;
    let values = types
        .get("toolchain")
        .and_then(|t| t.get("x-link-values"))
        .and_then(toml::Value::as_table)
        .ok_or_else(|| format!("{TOOLCHAINS}: no [toolchain] x-link-values"))?;
    for (name, what) in values {
        let what = what
            .as_str()
            .ok_or_else(|| format!("{TOOLCHAINS}: toolchain {name} says no text"))?;
        entry(&mut items, format!("`{name}`: {what}"), &path);
    }
    Ok(items)
}

/// Each language Code knows, `` `name`: `server`, for `.ext` files, in a
/// project with `root` ``, as `[tool.code.servers]` declares it.
pub fn servers(tree: &Tree) -> Result<Items, String> {
    let path = tree.root.join(SERVERS);
    let mut items = Items::new();
    // A declaration the tree doesn't hold, as a crate's `src/` file, is
    // read from the disk; a workspace without it has no such list.
    let Some(text) = declared(tree, &path) else {
        return Ok(items);
    };
    let spec: toml::Table = toml::from_str(&text).map_err(|e| format!("{SERVERS}: {e}"))?;
    let servers = spec
        .get("tool")
        .and_then(|t| t.get("code"))
        .and_then(|t| t.get("servers"))
        .and_then(toml::Value::as_table)
        .ok_or_else(|| format!("{SERVERS}: no [tool.code.servers]"))?;
    for (language, server) in servers {
        let words = |key: &str| -> Result<Vec<String>, String> {
            server
                .get(key)
                .and_then(toml::Value::as_array)
                .ok_or_else(|| format!("{SERVERS}: {language} has no {key}"))?
                .iter()
                .map(|w| {
                    w.as_str()
                        .map(str::to_owned)
                        .ok_or_else(|| format!("{SERVERS}: {language}'s {key} holds no text"))
                })
                .collect()
        };
        let command = words("command")?;
        let program = command
            .first()
            .ok_or_else(|| format!("{SERVERS}: {language} names no program"))?;
        let files: Vec<String> = words("files")?.iter().map(|f| format!("`.{f}`")).collect();
        let roots: Vec<String> = words("roots")?.iter().map(|r| format!("`{r}`")).collect();
        entry(
            &mut items,
            format!(
                "`{language}`: `{program}`, for {} files, in a project with {}",
                listed(&files, "and"),
                listed(&roots, "or")
            ),
            &path,
        );
    }
    Ok(items)
}

/// One generated block of a page: its inventory kind, its page and what it
/// holds between its markers.
pub struct Block {
    pub kind: String,
    pub page: PathBuf,
    pub body: String,
}

/// Each tool section page's limits block, `tool-limits:<tool>`: the values
/// of its crates' `limits.toml` files, or one sentence where it has none.
pub fn limits(tree: &Tree) -> Result<Vec<Block>, String> {
    let mut blocks = Vec::new();
    for page in link_docs_check::references::tool_pages(&tree.root) {
        let page = page?;
        let path = tree.root.join(&page.section);
        let title = tree
            .text(&path)
            .and_then(super::title_of)
            .ok_or_else(|| format!("{}: no title", page.section.display()))?;
        blocks.push(Block {
            kind: link_docs_check::references::limits_inventory(&page.tool),
            body: limits::block(tree, &page.directory, &path, &title)?,
            page: path,
        });
    }
    Ok(blocks)
}

/// The text of the declaration at `path`, from the tree or the disk.
fn declared(tree: &Tree, path: &std::path::Path) -> Option<String> {
    tree.text(path)
        .map(str::to_owned)
        .or_else(|| std::fs::read_to_string(path).ok())
}

/// `words` as prose, with an Oxford comma before `last`.
fn listed(words: &[String], last: &str) -> String {
    match words {
        [] => String::new(),
        [one] => one.clone(),
        [one, two] => format!("{one} {last} {two}"),
        [rest @ .., final_word] => format!("{}, {last} {final_word}", rest.join(", ")),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_list_joins_with_an_oxford_comma() {
        let words = |w: &[&str]| w.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(super::listed(&words(&["a"]), "or"), "a");
        assert_eq!(super::listed(&words(&["a", "b"]), "or"), "a or b");
        assert_eq!(
            super::listed(&words(&["a", "b", "c"]), "and"),
            "a, b, and c"
        );
    }
}
