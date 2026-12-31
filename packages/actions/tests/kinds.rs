//! What a module may say of its kinds of resource and in its roles, and what's
//! refused.

link_test_kit::program!(unit);

use link_actions::{AccessCatalog, ActionId, Catalog, Embedded, Kind, ModuleAccess, On, Substrate};

fn module(id: &str) -> String {
    format!("schema = 1\n[module]\nid = \"{id}\"\nkind = \"module\"\nowner = \"modules/{id}\"\n")
}

/// Two kinds of resource and a shape that's none, `folder` first.
fn types() -> String {
    let id = "{ type = \"string\", format = \"link-id\", description = \"Its ID.\" }";
    let one = |kind: &str, more: &str| {
        format!(
            "[{kind}]\ntype = \"object\"\ndescription = \"One.\"\n{more}required = [\"id\"]\nadditionalProperties = false\nproperties.id = {id}\n"
        )
    };
    let resource = "x-link-resource = { id = \"id\" }\n";
    let shapes = [("folder", resource), ("file", resource), ("note", "")];
    let shapes = shapes.map(|(kind, more)| one(kind, more)).concat();
    format!("schema = 1\n{shapes}")
}

/// A control action on a file, one on whatever `of` says, and a role.
fn actions(id: &str, of: &str, more: &str) -> String {
    let one = |verb: &str, more: &str| {
        format!(
            "[actions.\"{id}.file.{verb}\"]\ndescription = \"One\"\nrole = \"primary\"\noutput = \"core.report\"\nsurfaces = [\"service\"]\n{more}\n"
        )
    };
    let file = "{ type = \"string\", format = \"link-id\", x-link-kind = \"file\", description = \"It\", required = true }";
    let delete = one(
        "delete",
        &format!("control = true\nresource = \"file\"\nargs.file = {file}"),
    );
    let show = one("show", of);
    format!("schema = 1\n{delete}{show}[roles.reader.{id}.file]\nshow = [\"*\"]\n{more}")
}

/// The catalog of one module, `store`, whose `show` is on `of` and which says
/// `more`.
fn read(of: &str, more: &str) -> anyhow::Result<Catalog> {
    let (module, actions, types) = (module("store"), actions("store", of, more), types());
    Catalog::embedded(&[Embedded {
        directory: "store",
        files: &[
            ("module.toml", &module),
            ("actions.toml", &actions),
            ("types.toml", &types),
        ],
    }])
}

fn refused(of: &str, more: &str) -> String {
    match read(of, more) {
        Ok(_) => panic!("read: {of} {more}"),
        Err(e) => format!("{e:#}"),
    }
}

fn id(text: &str) -> ActionId {
    text.parse().unwrap()
}

#[test]
fn a_kind_with_no_table_has_no_holder_and_never_acts() {
    let catalog = read("", "").unwrap().access().unwrap();
    let kinds = catalog.modules().flat_map(|module| module.kinds.values());
    assert!(kinds.eq([&Kind::default(), &Kind::default()]));
    assert!(!catalog.could_hold("folder", "file") && !catalog.mirrored("file"));
    assert_eq!(catalog.module_of("file"), Some("store"));
    assert_eq!(catalog.module_of("note"), None);
}

/// A role may hold a control action, and whoever gives it to a run can tell.
#[test]
fn a_role_holds_only_its_own_modules_actions() {
    let catalog = read("", "[roles.cleaner.store.file]\ndelete = [\"*\"]").unwrap();
    let delete = id("store.file.delete");
    assert!(catalog.is_control(&delete));
    assert_eq!(catalog.role("store", "cleaner"), Some([delete].into()));
    for (role, why) in [
        (
            "[roles.cleaner.store.file]\nmove = [\"*\"]",
            "doesn't declare",
        ),
        (
            "[roles.cleaner.core.file]\ndelete = [\"*\"]",
            "doesn't declare",
        ),
        ("[roles.cleaner]", "holds nothing"),
        (
            "[roles.cleaner.store.file]\ndelete = [\"file:k3m4n5p6q7r8\"]",
            "alone",
        ),
        ("[roles.cleaner.store.file]\ndelete = []", "alone"),
        (
            "[roles.\"Bad Name\".store.file]\ndelete = [\"*\"]",
            "lowercase name",
        ),
    ] {
        let said = refused("", role);
        assert!(said.contains(why), "{role}: {said}");
    }
}

#[test]
fn a_kind_is_held_only_by_what_its_table_names() {
    let kinds = "[kinds.file]\nholders = [\"folder\"]\nmirrored = true\n[kinds.folder]\nholders = [\"folder\"]";
    let catalog = read("", kinds).unwrap().access().unwrap();
    assert!(catalog.holds("folder", "file") && catalog.holds("folder", "folder"));
    assert!(catalog.could_hold("folder", "file") && !catalog.could_hold("file", "file"));
    assert!(!catalog.could_hold("file", "folder"));
    assert!(catalog.mirrored("file") && !catalog.mirrored("folder"));
    for (kinds, why) in [
        ("[kinds.note]\nholders = [\"folder\"]", "note isn't a kind"),
        ("[kinds.file]\nholders = [\"note\"]", "note isn't a kind"),
        (
            "[kinds.file]\nholders = [\"channel\"]",
            "channel isn't a kind",
        ),
        ("[kinds.file]\nholders = []", "names no holder"),
        ("[kinds.file]\nmirrored = true", "names no holder"),
        (
            "[kinds.file]\nmirrored = true\nsubstrate = \"digital\"",
            "names no holder",
        ),
        ("[kinds.file]\nsubstrate = \"metal\"", "human or digital"),
        (
            "[kinds.file]\nholders = [\"folder\"]\nholder = 1",
            "unknown field",
        ),
        ("[kind.file]\nholders = [\"folder\"]", "kind"),
    ] {
        let said = refused("", kinds);
        assert!(said.contains(why), "{kinds}: {said}");
    }
}

#[test]
fn a_kind_is_held_through_other_kinds() {
    let kinds = "[kinds.file]\nholders = [\"folder\"]\n[kinds.folder]\nholders = [\"file\"]";
    let catalog = read("", kinds).unwrap().access().unwrap();
    assert!(catalog.could_hold("file", "file") && !catalog.holds("file", "file"));
}

#[test]
fn a_kind_that_acts_says_what_its_made_of() {
    let catalog = read("", "[kinds.file]\nsubstrate = \"digital\"").unwrap();
    let kinds = &catalog.module("store").unwrap().kinds;
    assert_eq!(kinds["file"].substrate, Some(Substrate::Digital));
    assert!(kinds["file"].holders.is_empty());
}

/// An ID says its kind and never its module, so what one module says of a
/// kind, or of what holds one, would be believed of another's.
#[test]
fn a_kind_two_modules_declare_has_no_table() {
    let (one, two) = (module("store"), module("vault"));
    let types = types();
    let actions = actions("store", "", "[kinds.file]\nholders = [\"folder\"]");
    let (folder, _) = types.split_once("[file]").unwrap();
    for (others, twice) in [(types.as_str(), "file"), (folder, "folder")] {
        let both = Catalog::embedded(&[
            Embedded {
                directory: "store",
                files: &[
                    ("module.toml", &one),
                    ("actions.toml", &actions),
                    ("types.toml", &types),
                ],
            },
            Embedded {
                directory: "vault",
                files: &[("module.toml", &two), ("types.toml", others)],
            },
        ]);
        let said = format!("{:#}", both.unwrap_err());
        let why = format!("vault declares the kind {twice} too");
        assert!(said.contains(&why), "{said}");
    }
}

/// An action is on the one kind its argument names, on each of a list, or on
/// any kind, and an argument of no kind says nothing.
#[test]
fn an_action_is_on_what_its_argument_takes() {
    let show = id("store.file.show");
    let one = |kind: &str| {
        format!("{{ type = \"string\", format = \"link-id\"{kind}, description = \"It\" }}")
    };
    let many = |kind: &str| {
        let items = one(kind);
        format!("{{ type = \"array\", items = {items}, description = \"Them\" }}")
    };
    let (file, any) = (", x-link-kind = \"file\"", ", x-link-kind = \"*\"");
    for (arg, on) in [
        (one(file), Some(On::Resource("file"))),
        (many(file), Some(On::Resource("file"))),
        (one(any), Some(On::AnyKind)),
        (many(any), Some(On::AnyKind)),
        (one(""), None),
    ] {
        let catalog = read(&format!("resource = \"on\"\nargs.on = {arg}"), "").unwrap();
        assert_eq!(catalog.on(&show), on, "{arg}");
        assert_eq!(catalog.access().unwrap().on(&show), on, "{arg}");
    }
    assert_eq!(read("", "").unwrap().on(&show), Some(On::Project));
    let bare = "resource = \"on\"\nargs.on = { type = \"string\", x-link-kind = \"*\", description = \"It\" }";
    assert!(refused(bare, "").contains("link-id"));
}

/// What a program says of its module is read back whole, and says nothing of
/// another's, whoever wrote it.
#[test]
fn a_module_sends_what_it_declares() {
    let kinds = "[kinds.file]\nholders = [\"folder\"]\nmirrored = true\n[kinds.folder]\nsubstrate = \"digital\"";
    let catalog = read("", kinds).unwrap().access().unwrap();
    let store = catalog.module("store").unwrap();
    let sent = serde_json::to_string(store).unwrap();
    let back: ModuleAccess = serde_json::from_str(&sent).unwrap();
    assert_eq!(back, *store);
    assert_eq!(back.actions[&id("store.file.delete")].summary, "One");

    let refused = |change: &dyn Fn(&mut ModuleAccess), why: &str| {
        let mut other = store.clone();
        change(&mut other);
        let said = format!("{:#}", AccessCatalog::new([other]).unwrap_err());
        assert!(said.contains(why), "{said}");
    };
    refused(&|m| m.module = "vault".into(), "isn't its own");
    let secret = id("secret.secret.show");
    refused(
        &|m| drop(m.roles.insert("spy".into(), [secret.clone()].into())),
        "doesn't declare",
    );
    let twice = AccessCatalog::new([store.clone(), store.clone()]);
    assert!(format!("{:#}", twice.unwrap_err()).contains("twice"));
}
