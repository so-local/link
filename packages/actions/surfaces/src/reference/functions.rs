//! A tool module's functions page: every call its program offers a model,
//! as MCP's `tools/list` gives it before the program fills it in, from
//! the same template the program serves ([`crate::tools::template`]). A
//! heading per call says its description, the condition it's offered on,
//! its annotations, whether it asks the person first, and each argument,
//! then shows the call as the model receives it.

use std::path::{Path, PathBuf};

use anyhow::Context;
use link_actions::tools::TemplateTool;
use link_actions::{Catalog, Module, Surface};
use serde_json::Value;

use super::{
    folder,
    page::{Page, Section},
    relative, title,
};
use crate::{Files, config::SETTINGS};

/// Where a tool module's functions page is, by its path from the
/// workspace's root, and the section page that links it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    /// The tool's section page, its `README.md` (`module.toml`'s
    /// `[documentation]`).
    pub section: PathBuf,
    /// The functions page, beside it.
    pub page: PathBuf,
}

/// The place of `module`'s functions page under `root`: none for a module
/// whose program offers no call of its own, or with no section page.
pub fn place(module: &Module, root: &Path) -> anyhow::Result<Option<Place>> {
    let offers = module
        .actions
        .values()
        .any(|action| action.tool.is_some() && action.offered_on(Surface::Tool));
    if !offers && !serves_commands(module) {
        return Ok(None);
    }
    let Some(topic) = topic(module, root)? else {
        return Ok(None);
    };
    Ok(Some(Place {
        section: topic.join(&SETTINGS.reference.section),
        page: topic.join(&SETTINGS.reference.functions),
    }))
}

/// The section page of a module whose `module.toml` says it's a tool
/// (`kind = "tool"`), by its path from `root`, whether or not its program
/// offers calls of its own: none for another kind, or one with no
/// `[documentation]`.
pub fn tool_section(module: &Module, root: &Path) -> anyhow::Result<Option<PathBuf>> {
    let declared: Option<link_component::Module> = declaration(module)?
        .get("module")
        .map(|declared| declared.clone().try_into())
        .transpose()
        .with_context(|| format!("{}: [module]", module.identity.id))?;
    if declared.is_none_or(|declared| declared.kind != link_component::Kind::Tool) {
        return Ok(None);
    }
    Ok(topic(module, root)?.map(|topic| topic.join(&SETTINGS.reference.section)))
}

/// The folder of the module's section, by its path from `root`: none
/// with no `[documentation]`.
fn topic(module: &Module, root: &Path) -> anyhow::Result<Option<PathBuf>> {
    let Some(documentation) = documentation(module)? else {
        return Ok(None);
    };
    Ok(Some(
        folder(module, root)?
            .join(&documentation.root)
            .join(&documentation.topic),
    ))
}

/// The module's `module.toml`, as a table.
fn declaration(module: &Module) -> anyhow::Result<toml::Table> {
    let path = module.directory.join("module.toml");
    let text =
        std::fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))?;
    toml::from_str(&text).with_context(|| path.display().to_string())
}

/// The module's `[documentation]`, as `link-component` reads it.
fn documentation(module: &Module) -> anyhow::Result<Option<link_component::Documentation>> {
    let path = module.directory.join("module.toml");
    declaration(module)?
        .get("documentation")
        .map(|declared| declared.clone().try_into())
        .transpose()
        .with_context(|| format!("{}: [documentation]", path.display()))
}

/// The module's functions page, where it has calls of its own and a
/// section to hold it.
pub(super) fn generate(catalog: &Catalog, module: &Module, root: &Path) -> anyhow::Result<Files> {
    let mut files = Files::new();
    let Some(place) = place(module, root)? else {
        return Ok(files);
    };
    let id = &module.identity.id;
    if serves_commands(module) {
        return commands_page(catalog, &place, id, files);
    }
    let template = crate::tools::template(catalog, id)?;
    let sections = template
        .tools
        .iter()
        .map(|tool| {
            Ok(Section {
                heading: format!("`{}`", tool.name),
                body: function(tool)?,
            })
        })
        .collect::<anyhow::Result<_>>()?;
    let answers = relative(&place.page, Path::new(&SETTINGS.reference.mcp_answers));
    Page {
        title: format!("{} Functions", title(id)),
        opening: format!(
            "Every function the `{id}` module's program offers a model once an agent's harness \
             adds the tool, each with its name, description, and input schema as the model \
             receives them. Every function answers a [`core.mcp`]({answers}) result: MCP \
             content blocks, and structured content and an error flag where it gives them."
        ),
        sections,
        merged: None,
        preface: fills(&template),
    }
    .write(&place.page, &mut files)?;
    Ok(files)
}

/// Whether `module`'s program serves the catalog's commands as tools
/// (`[reference] commands-server`, Link MCP's `lnk mcp`), rather than
/// calls of its own.
fn serves_commands(module: &Module) -> bool {
    module.identity.id == SETTINGS.reference.commands_server
}

/// Every command the catalog's modules offer as a tool, as `lnk mcp`
/// serves it to an agent it's bound to: what `link-component` makes of
/// each module's declarations ([`link_component::tools::commands`]), the
/// same an installed module's descriptor holds, in name order.
pub fn command_tools(catalog: &Catalog) -> anyhow::Result<Vec<link_component::tools::Tool>> {
    let mut tools = Vec::new();
    for module in catalog.modules() {
        let path = module.directory.join("actions.toml");
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        let actions =
            link_component::actions::parse(&text).with_context(|| path.display().to_string())?;
        tools.extend(link_component::tools::commands(
            &link_component::actions::commands(&actions),
        ));
    }
    tools.sort_by_key(link_component::tools::Tool::name);
    Ok(tools)
}

/// The commands server's functions page: a section per command it serves.
fn commands_page(
    catalog: &Catalog,
    place: &Place,
    id: &str,
    mut files: Files,
) -> anyhow::Result<Files> {
    let sections = command_tools(catalog)?
        .iter()
        .map(|tool| {
            Ok(Section {
                heading: format!("`{}`", tool.name()),
                body: command_function(tool)?,
            })
        })
        .collect::<anyhow::Result<_>>()?;
    let answers = relative(&place.page, Path::new(&SETTINGS.reference.mcp_answers));
    Page {
        title: format!("{} Functions", title(id)),
        opening: format!(
            "Every function the `{id}` module's program offers a model once an agent's harness \
             adds the tool: each command an installed module offers its agent as a tool, named \
             by its words joined with `__`, with its description and input schema as the model \
             receives them from a Link agent's server, which fills in the agent itself. A call \
             that only reads runs without asking, and any other asks the person first through \
             the agent's sandbox. Every function answers a [`core.mcp`]({answers}) result."
        ),
        sections,
        merged: None,
        preface: Vec::new(),
    }
    .write(&place.page, &mut files)?;
    Ok(files)
}

/// One command's section: its description, whether it asks, its
/// arguments, and the call as the model receives it.
fn command_function(tool: &link_component::tools::Tool) -> anyhow::Result<String> {
    // The same shape a program's own call is offered in, MCP's, its name
    // first and every object inside it sorted, as `function` writes it.
    let mut offered: link_actions::tools::Offered = serde_json::from_value(tool.offered(true))
        .with_context(|| format!("{}: its offered tool", tool.name()))?;
    offered.input_schema.sort_all_objects();
    offered.annotations.sort_all_objects();
    let mut out = String::new();
    let description = offered.description.trim();
    for paragraph in description.split("\n\n") {
        let words: Vec<&str> = paragraph.split_whitespace().collect();
        out.push_str(&format!("{}\n\n", super::code(&words.join(" "))));
    }
    let mut facts = vec![match offered.annotations["readOnlyHint"].as_bool() {
        Some(true) => "It only reads, so a Link agent calls it without asking (`readOnlyHint` \
                       true)."
            .to_string(),
        _ => "It changes state, so a Link agent's call asks the person first (`readOnlyHint` \
              false)."
            .to_string(),
    }];
    let arguments = arguments(&offered.input_schema, &Default::default());
    match arguments.len() {
        0 => facts.push("It takes no arguments.".into()),
        1 | 2 => facts.extend(arguments.iter().map(|arg| format!("It takes {arg}."))),
        _ => {}
    }
    out.push_str(&format!("{}\n\n", facts.join(" ")));
    if arguments.len() >= 3 {
        for arg in &arguments {
            out.push_str(&format!("- {arg}\n"));
        }
        out.push('\n');
    }
    out.push_str(&format!(
        "<!-- json: link_actions::tools::Offered -->\n```json\n{}\n```\n",
        serde_json::to_string_pretty(&offered)?.trim_end()
    ));
    Ok(out)
}

/// The section saying what the program gives at runtime: a `{fill}` in a
/// description, a filled argument's choices, and the conditions a call is
/// offered on. None for a module whose calls are offered as declared.
fn fills(template: &link_actions::tools::Template) -> Vec<(String, String)> {
    if template.fills.is_empty() && template.conditions.is_empty() {
        return Vec::new();
    }
    let mut said = Vec::new();
    if !template.fills.is_empty() {
        let names: Vec<String> = template
            .fills
            .keys()
            .map(|f| format!("`{{{f}}}`"))
            .collect();
        said.push(format!(
            "A word in braces is a fill, which the program gives when it offers its functions: \
             text in a description, or an argument's choices. This module's fills are {}.",
            super::sentence(&names)
        ));
    }
    if !template.conditions.is_empty() {
        let names: Vec<String> = template
            .conditions
            .iter()
            .map(|c| format!("`{c}`"))
            .collect();
        said.push(format!(
            "A function with a condition is offered only while the program says it holds. This \
             module's conditions are {}.",
            super::sentence(&names)
        ));
    }
    vec![("Fills and Conditions".into(), said.join(" "))]
}

/// One call's section: its description, what it's offered on and its
/// annotations say, its arguments, and the call as the model receives it.
fn function(tool: &TemplateTool) -> anyhow::Result<String> {
    let mut out = String::new();
    for paragraph in tool.description.trim().split("\n\n") {
        let words: Vec<&str> = paragraph.split_whitespace().collect();
        out.push_str(&format!("{}\n\n", super::code(&words.join(" "))));
    }
    let mut facts = vec![match &tool.when {
        Some(when) => format!("It is offered only while the program says `{when}`."),
        None => "It is always offered.".to_string(),
    }];
    facts.extend(annotations(&tool.annotations));
    for arg in &tool.asks {
        facts.push(format!(
            "A call asks the person first unless it gives `{arg}` as false."
        ));
    }
    if !tool.summary.is_empty() {
        let shown: Vec<String> = tool.summary.iter().map(|a| format!("`{a}`")).collect();
        facts.push(format!(
            "Its call's title shows {}.",
            super::sentence(&shown)
        ));
    }
    let arguments = arguments(&tool.input_schema, &tool.chosen);
    match arguments.len() {
        0 => facts.push("It takes no arguments.".into()),
        1 | 2 => facts.extend(arguments.iter().map(|arg| format!("It takes {arg}."))),
        _ => {}
    }
    out.push_str(&format!("{}\n\n", facts.join(" ")));
    if arguments.len() >= 3 {
        for arg in &arguments {
            out.push_str(&format!("- {arg}\n"));
        }
        out.push('\n');
    }
    // The struct's own order, MCP's: its name first, its schema after.
    // Every object inside it is sorted, so the page reads the same whether
    // or not a build keeps JSON's insertion order.
    let mut offered = tool.declared();
    offered.input_schema.sort_all_objects();
    offered.annotations.sort_all_objects();
    if let Some(meta) = &mut offered.meta {
        meta.sort_all_objects();
    }
    let offered = serde_json::to_string_pretty(&offered)?;
    out.push_str(&format!(
        "<!-- json: link_actions::tools::Offered -->\n```json\n{}\n```\n",
        offered.trim_end()
    ));
    Ok(out)
}

/// What a call's MCP annotations tell its host, each by its hint.
fn annotations(annotations: &Value) -> Vec<String> {
    let hint = |name: &str| annotations.get(name).and_then(Value::as_bool);
    let mut said = Vec::new();
    match hint("readOnlyHint") {
        Some(true) => said.push("It only reads (`readOnlyHint` true).".to_string()),
        Some(false) => {
            let mut parts = vec!["It changes state (`readOnlyHint` false)".to_string()];
            match hint("destructiveHint") {
                Some(true) => parts.push("may overwrite or remove (`destructiveHint` true)".into()),
                Some(false) => parts.push("only adds (`destructiveHint` false)".into()),
                None => {}
            }
            match hint("idempotentHint") {
                Some(true) => parts.push(
                    "and changes nothing more when called again alike (`idempotentHint` true)"
                        .into(),
                ),
                Some(false) => parts
                    .push("and changes more each time it's called (`idempotentHint` false)".into()),
                None => {}
            }
            said.push(format!("{}.", parts.join(", ")));
        }
        None => {}
    }
    said.push(match hint("openWorldHint") {
        Some(true) => "It reaches beyond the machine (`openWorldHint` true).".into(),
        Some(false) => "It stays on the machine (`openWorldHint` false).".into(),
        None => "It says nothing of reaching beyond the machine, so MCP's default, that it may, \
                 holds."
            .into(),
    });
    said
}

/// A line per argument, as the model calls it: its name, type, limits,
/// whether it's required or its default, and its description.
fn arguments(
    input_schema: &Value,
    chosen: &std::collections::BTreeMap<String, String>,
) -> Vec<String> {
    let required: Vec<&str> = input_schema["required"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    let Some(properties) = input_schema["properties"].as_object() else {
        return Vec::new();
    };
    // In name order, as the JSON shows them, whatever order a build keeps.
    let mut properties: Vec<(&String, &Value)> = properties.iter().collect();
    properties.sort_by_key(|(name, _)| *name);
    properties
        .into_iter()
        .map(|(name, schema)| {
            let mut parts = vec![format!("`{name}`"), kind(schema)];
            parts.extend(limits(schema));
            if let Some(fill) = chosen.get(name) {
                parts.push(format!("its choices the program's `{{{fill}}}`"));
            }
            if required.contains(&name.as_str()) {
                parts.push("required".into());
            }
            if let Some(default) = schema.get("default") {
                parts.push(format!("default `{}`", super::plain(default)));
            }
            let description = schema["description"]
                .as_str()
                .map(|d| {
                    let d = d.split_whitespace().collect::<Vec<_>>().join(" ");
                    format!(": {}", super::code(d.trim_end_matches('.')))
                })
                .unwrap_or_default();
            format!("{}{description}", parts.join(", "))
        })
        .collect()
}

/// A one-line summary of an argument's JSON Schema type: `string`,
/// `list of string`, `one of "a", "b"`.
fn kind(schema: &Value) -> String {
    if let Some(name) = schema["$ref"].as_str().and_then(|r| r.rsplit('/').next()) {
        return format!("`{name}`, in its input's `$defs`");
    }
    if let Some(values) = schema["enum"].as_array() {
        let values: Vec<String> = values
            .iter()
            .map(|v| format!("`{}`", super::plain(v)))
            .collect();
        return format!("one of {}", values.join(", "));
    }
    if let Some(value) = schema.get("const") {
        return format!("`{}`", super::plain(value));
    }
    for key in ["oneOf", "anyOf"] {
        if let Some(variants) = schema[key].as_array() {
            return format!("one of {} shapes", variants.len());
        }
    }
    let named = |word: &str| match word {
        "array" => match schema.get("items") {
            Some(items) => format!("list of {}", kind(items)),
            None => "list".into(),
        },
        "object" => "object".into(),
        "string" => match schema["format"].as_str() {
            Some(format) => format!("string, {format}"),
            None => "string".into(),
        },
        other => other.into(),
    };
    match &schema["type"] {
        Value::String(word) => named(word),
        Value::Array(words) => words
            .iter()
            .filter_map(Value::as_str)
            .map(named)
            .collect::<Vec<_>>()
            .join(" or "),
        _ => "any JSON value".into(),
    }
}

/// An argument's bounds, as a reader says them.
fn limits(schema: &Value) -> Vec<String> {
    let number = |key: &str| schema.get(key).map(super::plain);
    let mut said = Vec::new();
    // A list of one length, as a point's two numbers, says it once.
    let exact = number("minItems").filter(|least| number("maxItems").as_ref() == Some(least));
    if let Some(items) = &exact {
        said.push(format!(
            "exactly {items} item{}",
            if items == "1" { "" } else { "s" }
        ));
    }
    for (key, words, unit) in [
        ("minimum", "at least", ""),
        ("exclusiveMinimum", "more than", ""),
        ("maximum", "at most", ""),
        ("exclusiveMaximum", "less than", ""),
        ("minLength", "at least", "character"),
        ("maxLength", "at most", "character"),
        ("minItems", "at least", "item"),
        ("maxItems", "at most", "item"),
    ] {
        if exact.is_some() && unit == "item" {
            continue;
        }
        if let Some(value) = number(key) {
            let unit = match (unit, value.as_str()) {
                ("", _) => String::new(),
                (unit, "1") => format!(" {unit}"),
                (unit, _) => format!(" {unit}s"),
            };
            said.push(format!("{words} {value}{unit}"));
        }
    }
    if let Some(pattern) = schema["pattern"].as_str() {
        said.push(format!("matching `{pattern}`"));
    }
    said
}
