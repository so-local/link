# Safe

`link-safe` declares Link Safe, where the control files that steer Local
Link live, and the actions that list, read, and write an owner's safe,
each named by the safe's ID, `safe:<id>`. Every action is control, so no
run is ever given one.

<!-- docs-tree:start -->

## Docs

- [Link Safe](docs/config/safe/README.md): Link Safe holds the control files that steer Local Link, such as a sandbox's grants, a module's settings, and Link Models' settings, and the `safe` module is how they're listed, read, and written

<!-- docs-tree:end -->

## Code

- [`declared.rs`](src/declared.rs): the shapes, generated from `types.toml`
- [`lib.rs`](src/lib.rs): the package
