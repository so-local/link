//! What modules declare that access is given over: their actions and what
//! each is on, their kinds of resource, and the roles they come with. A
//! module's part is in the description its program answers with, so another
//! program reads it with none of the module's files.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use anyhow::{Context, bail, ensure};
use serde::{Deserialize, Serialize};

use crate::{ActionId, Catalog, Module, On, read::actions::Kind, resources::roles};

/// One module's part.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModuleAccess {
    pub module: String,
    /// Every kind of resource it keeps, with what its `[kinds]` say of it.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub kinds: BTreeMap<String, Kind>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub actions: BTreeMap<ActionId, ActionAccess>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub roles: BTreeMap<String, BTreeSet<ActionId>>,
}

/// What's said of one action.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ActionAccess {
    /// Its help's first line.
    pub summary: String,
    /// None when its argument says no kind, so nobody can be asked about it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on: Option<ActsOn>,
}

/// [`On`], as it's sent.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ActsOn {
    Resource(String),
    AnyKind,
    Project,
}

impl From<On<'_>> for ActsOn {
    fn from(on: On<'_>) -> Self {
        match on {
            On::Resource(kind) => Self::Resource(kind.into()),
            On::AnyKind => Self::AnyKind,
            On::Project => Self::Project,
        }
    }
}

impl ModuleAccess {
    /// The module in `directory`, with the actions of each contract it
    /// implements, whose folders are `contracts`. Its other shapes may name
    /// modules that aren't here.
    pub fn load(directory: &Path, contracts: &[PathBuf]) -> anyhow::Result<Self> {
        let catalog = Catalog::unchecked(directory, contracts)?;
        let id = crate::catalog::load(directory)?.identity.id;
        let module = catalog.module(&id).context("the module loaded")?;
        let access = Self::of(&catalog, module)?;
        access.check()?;
        Ok(access)
    }

    /// `module`'s part, with nothing checked.
    pub(crate) fn of(catalog: &Catalog, module: &Module) -> anyhow::Result<Self> {
        // What `[kinds]` names and nothing declares is kept, to be refused.
        let bare = module
            .resource_kinds()
            .map(|kind| (kind.to_string(), Kind::default()));
        let mut kinds: BTreeMap<_, _> = bare.collect();
        for (name, kind) in &module.kinds {
            ensure!(
                kinds.insert(name.clone(), kind.clone()).is_some(),
                "kind {name}: {name} isn't a kind of resource declared here"
            );
            ensure!(
                *kind != Kind::default(),
                "kind {name} names no holder: leave its table out"
            );
        }
        let actions = module.actions.iter().map(|(id, action)| {
            let access = ActionAccess {
                summary: action.summary().to_string(),
                on: catalog.on(id).map(ActsOn::from),
            };
            (id.clone(), access)
        });
        Ok(Self {
            module: module.identity.id.clone(),
            kinds,
            actions: actions.collect(),
            roles: roles(module)?.into_iter().collect(),
        })
    }

    /// Whether it holds together, alone: it speaks for its own module and no
    /// other, whoever wrote it.
    pub fn check(&self) -> anyhow::Result<()> {
        let id = &self.module;
        if let Some(other) = self.actions.keys().find(|one| one.namespace() != id) {
            bail!("module {id} declares {other}, which isn't its own");
        }
        for (name, kind) in &self.kinds {
            ensure!(
                !kind.mirrored || !kind.holders.is_empty(),
                "kind {name} names no holder: leave its table out"
            );
            for holder in &kind.holders {
                ensure!(
                    self.kinds.contains_key(holder),
                    "kind {name}: {holder} isn't a kind of resource declared here"
                );
            }
        }
        // A role may hold a control action, as a role to give out others does.
        // Whoever gives a role to a run refuses those by
        // [`Catalog::is_control`].
        for (name, actions) in &self.roles {
            ensure!(!actions.is_empty(), "role {name} holds nothing");
            for action in actions {
                ensure!(
                    self.actions.contains_key(action),
                    "role {name} names {action}, which module {id} doesn't declare"
                );
            }
        }
        Ok(())
    }
}

/// Every module's part here, checked.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AccessCatalog(BTreeMap<String, ModuleAccess>);

impl AccessCatalog {
    pub fn new(modules: impl IntoIterator<Item = ModuleAccess>) -> anyhow::Result<Self> {
        let mut all = Self::default();
        for module in modules {
            let id = module.module.clone();
            module.check().with_context(|| format!("module {id}"))?;
            ensure!(
                all.0.insert(id.clone(), module).is_none(),
                "module {id} is here twice"
            );
        }
        all.kinds_check()?;
        Ok(all)
    }

    /// A kind and its holders are one module's own, since an ID says its kind
    /// and never its module: what one module said of a kind two declare would
    /// be believed of the other's.
    fn kinds_check(&self) -> anyhow::Result<()> {
        for module in self.modules() {
            for (name, kind) in &module.kinds {
                if *kind == Kind::default() {
                    continue;
                }
                for named in std::iter::once(name).chain(&kind.holders) {
                    let declares = |other: &&ModuleAccess| {
                        other.module != module.module && other.kinds.contains_key(named)
                    };
                    if let Some(other) = self.modules().find(declares) {
                        bail!(
                            "module {} declares the kind {named} too, so kind {name} can have no table",
                            other.module
                        );
                    }
                }
            }
        }
        Ok(())
    }

    pub fn modules(&self) -> impl Iterator<Item = &ModuleAccess> {
        self.0.values()
    }

    pub fn module(&self, id: &str) -> Option<&ModuleAccess> {
        self.0.get(id)
    }

    /// Every action of every module, in ID order within each module.
    pub fn actions(&self) -> impl Iterator<Item = (&ActionId, &ActionAccess)> {
        self.modules().flat_map(|module| &module.actions)
    }

    pub fn action(&self, id: &ActionId) -> Option<&ActionAccess> {
        self.module(id.namespace())?.actions.get(id)
    }

    /// What an action acts on. None for one that's undeclared, or whose
    /// argument says no kind.
    pub fn on(&self, id: &ActionId) -> Option<On<'_>> {
        Some(match self.action(id)?.on.as_ref()? {
            ActsOn::Resource(kind) => On::Resource(kind),
            ActsOn::AnyKind => On::AnyKind,
            ActsOn::Project => On::Project,
        })
    }

    /// The actions of a role `module` comes with.
    pub fn role(&self, module: &str, name: &str) -> Option<&BTreeSet<ActionId>> {
        self.module(module)?.roles.get(name)
    }

    /// The module that keeps resources of `kind`: the one that declares it, or
    /// none when several do.
    pub fn module_of(&self, kind: &str) -> Option<&str> {
        let mut keep = self
            .modules()
            .filter(|module| module.kinds.contains_key(kind))
            .map(|module| module.module.as_str());
        keep.next().filter(|_| keep.next().is_none())
    }

    /// Whether a resource of the kind `holder` may directly hold one of the
    /// kind `held`.
    pub fn holds(&self, holder: &str, held: &str) -> bool {
        self.holders(held).any(|one| one == holder)
    }

    /// The same at any depth, through other kinds.
    pub fn could_hold(&self, holder: &str, held: &str) -> bool {
        let mut seen = BTreeSet::new();
        let mut next = vec![held];
        while let Some(held) = next.pop() {
            for one in self.holders(held) {
                if one == holder {
                    return true;
                }
                if seen.insert(one) {
                    next.push(one);
                }
            }
        }
        false
    }

    /// Whether what holds a resource of this kind follows facts kept
    /// elsewhere.
    pub fn mirrored(&self, kind: &str) -> bool {
        self.kinds(kind).any(|kind| kind.mirrored)
    }

    fn holders(&self, kind: &str) -> impl Iterator<Item = &String> {
        self.kinds(kind).flat_map(|kind| &kind.holders)
    }

    /// What's said of a kind, which one module at most says anything of.
    fn kinds(&self, kind: &str) -> impl Iterator<Item = &Kind> {
        self.modules()
            .filter_map(move |module| module.kinds.get(kind))
    }
}
