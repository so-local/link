//! A program's check of its tool calls: each call's arguments read as
//! its action's arguments struct and run through its `Validate`, before
//! its handler, as a flag is. Each bounded whole number is held to its
//! bound first, so one past its Rust integer's width is refused by the
//! bound too.

use std::fmt::Write;

use anyhow::Context;
use link_actions::{
    Catalog,
    schema::{Node, Schema},
};

use crate::names::{method, pascal};

/// `check_call` for a module offering tool calls, by each call's name;
/// nothing for one that offers none.
pub(crate) fn check_call(
    catalog: &Catalog,
    module: &link_actions::Module,
) -> anyhow::Result<String> {
    let mut arms = String::new();
    for action in module.actions.values() {
        if let Some(tool) = &action.tool {
            let stem = pascal(&method(&action.id));
            let mut found = Vec::new();
            for (name, arg) in &action.args {
                bounds(catalog, &arg.schema, &mut vec![name.clone()], &mut found)
                    .with_context(|| format!("{}'s argument {name}", action.id))?;
            }
            let listed: String = found
                .iter()
                .map(|(path, least, most)| {
                    format!(
                        "::link_actions::tools::Bound {{ path: &{path:?}, least: {least:?}, most: {most:?} }}, "
                    )
                })
                .collect();
            let _ = writeln!(
                arms,
                "        {:?} => ::link_actions::tools::check_arguments::<{stem}Args>(arguments, &[{listed}]),",
                tool.name
            );
        }
    }
    if arms.is_empty() {
        return Ok(String::new());
    }
    Ok(format!(
        "/// A model's call refused by its declaration before its handler,\n\
         /// as a flag is: its arguments read as its action's, each pattern,\n\
         /// bound and choice held. A name no action calls is refused.\n\
         pub fn check_call(name: &str, arguments: &::serde_json::Value) -> Result<(), ::link_actions::value::Refusal> {{\n    \
         match name {{\n{arms}        _ => Err(::link_actions::tools::no_call(name)),\n    }}\n}}\n\n"
    ))
}

/// A bounded whole number's path, from the argument holding it, and its
/// least and most.
type Found = (Vec<String>, Option<i64>, Option<i64>);

/// Each bounded whole number `schema`, an argument, holds at `path`:
/// itself, or a list's items (`[]`). An argument is a scalar, a choice or
/// a list of them, and a choice is left to its type.
fn bounds(
    catalog: &Catalog,
    schema: &Schema,
    path: &mut Vec<String>,
    found: &mut Vec<Found>,
) -> anyhow::Result<()> {
    match &catalog.resolve(schema)?.node {
        Node::Integer(b) if b.minimum.is_some() || b.maximum.is_some() => {
            found.push((path.clone(), b.minimum, b.maximum));
        }
        Node::List(list) => {
            path.push("[]".into());
            bounds(catalog, &list.items, path, found)?;
            path.pop();
        }
        _ => {}
    }
    Ok(())
}
