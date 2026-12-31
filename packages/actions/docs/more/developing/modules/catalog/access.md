# Access Declarations

A module's `actions.toml` declares what may be allowed beside its commands, so one file says both. The catalog checks each against the module's own actions and shapes, and a mistyped name is an error.

## Action Resources

An action's `resource` names the argument holding what it acts on, one
[Link ID](types.md#links-keywords) or a list of them, and the ID's kind is
the kind it's on. An action with none is on the project it runs in.
`x-link-kind = "*"` says the ID may be of any kind, as for an action that
gives access to whatever it's given. `Catalog::on` answers from these.

## Roles

`[roles]` holds the collections of actions a module comes with, by name.
Each names its own module's actions in full, on everything it's granted
over. `Catalog::role` answers what one holds.

```toml
# actions.toml
schema = 1

[roles.reader.storage.file]
read = ["*"]
list = ["*"]
```

## Kinds

`[kinds]` says what's true of every resource of a kind, by the name of its
shape in `types.toml`. A kind with nothing to say has no table.

```toml
# actions.toml
schema = 1

[kinds.file]
holders = ["folder"]

[kinds.agent]
substrate = "digital"
```

- **`holders`:** the kinds that may hold one, so access to a folder covers
  the files in it, through any number of kinds between. `AccessCatalog::holds`
  and `AccessCatalog::could_hold` answer from it.
- **`mirrored`:** `true` where what holds one follows facts kept elsewhere,
  such as who is in another company's channel. Its module may then write
  those facts with nobody's check.
- **`substrate`:** for a kind that can act, what one is made of: `human` for
  what one human acts through, `digital` for anything else.

## What Another Program Reads

A module's build works out its `ModuleAccess`: its kinds, its roles, and
each action with what it's on, a contract's actions it implements among
them. Its program answers with it in
[its description](../../../../../../../core/framework/docs/more/modules/protocol.md#what-access-is-given-over),
and `AccessCatalog` holds several modules' together, checked by the same
rules. `Catalog::access` makes one from the files.

## One Module for Each Kind

An ID says its kind and never its module. A kind's table is refused when two
loaded modules declare that kind or a holder it names, since what one said
would be believed of the other's.
