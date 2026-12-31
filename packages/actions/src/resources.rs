//! Resource kinds, action targets, and built-in roles in the catalog. Role declarations name actions, and a resource field names the
//! argument holding the action's target.

use std::collections::BTreeSet;

use anyhow::{Context, bail, ensure};

use crate::{ActionId, Catalog, Module, schema::Node};

/// What an action acts on: one resource of a kind, named by the argument
/// its `resource` says, one of any kind, or the project it runs in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum On<'a> {
    Resource(&'a str),
    /// A resource of any kind, a project included, or the project it runs in
    /// when it's given none.
    AnyKind,
    Project,
}

impl Catalog {
    /// What a declared action acts on: the kind of the ID its `resource`
    /// argument holds, or of each in its list, or its project. None for an
    /// undeclared action.
    pub fn on(&self, id: &ActionId) -> Option<On<'_>> {
        let action = self.action(id)?;
        let Some(field) = &action.resource else {
            return Some(On::Project);
        };
        let mut schema = self.resolve(&action.args.get(field)?.schema).ok()?;
        if let Node::List(list) = &schema.node {
            schema = self.resolve(&list.items).ok()?;
        }
        match &schema.node {
            Node::String(text) if text.any_kind => Some(On::AnyKind),
            Node::String(text) => text.kind.as_deref().map(On::Resource),
            _ => None,
        }
    }

    /// A built-in role's actions: a template, given on a project by a grant.
    pub fn role(&self, module: &str, name: &str) -> Option<BTreeSet<ActionId>> {
        roles(self.module(module)?)
            .ok()?
            .into_iter()
            .find(|(n, _)| n == name)
            .map(|(_, a)| a)
    }
}

impl Module {
    /// Its resource kinds: each shape with `x-link-resource`.
    pub fn resource_kinds(&self) -> impl Iterator<Item = &str> {
        self.types
            .iter()
            .filter(|(_, d)| d.resource.is_some())
            .map(|(n, _)| n.as_str())
    }

    /// The names of the roles it comes with.
    pub fn role_names(&self) -> impl Iterator<Item = &str> {
        self.roles.keys().map(String::as_str)
    }
}

/// `[roles.<name>.<namespace>.<resource>]`, each verb naming `["*"]`.
pub(crate) fn roles(module: &Module) -> anyhow::Result<Vec<(String, BTreeSet<ActionId>)>> {
    let mut out = Vec::new();
    for (name, role) in &module.roles {
        ensure!(
            crate::names::is_name(name),
            "role {name:?} is a lowercase name"
        );
        let mut actions = BTreeSet::new();
        let role = role
            .as_table()
            .with_context(|| format!("role {name} is a table"))?;
        for (namespace, resources) in role {
            for (resource, verbs) in resources
                .as_table()
                .with_context(|| format!("role {name}: {namespace} is a table"))?
            {
                for (verb, on) in verbs
                    .as_table()
                    .with_context(|| format!("role {name}: {namespace}.{resource} is a table"))?
                {
                    let id = ActionId::new(namespace, resource, verb)?;
                    if on
                        .as_array()
                        .map(|a| a.len() == 1 && a[0].as_str() == Some("*"))
                        != Some(true)
                    {
                        bail!("role {name}: a built-in role covers {id} on [\"*\"] alone");
                    }
                    actions.insert(id);
                }
            }
        }
        out.push((name.clone(), actions));
    }
    Ok(out)
}

/// An action's resource is one of its own arguments.
pub(crate) fn check(module: &Module) -> anyhow::Result<()> {
    for action in module.actions.values() {
        if let Some(field) = &action.resource {
            ensure!(
                action.args.contains_key(field),
                "action {}'s resource names its argument {field}",
                action.id
            );
        }
    }
    Ok(())
}
