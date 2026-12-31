# Safe

`link-safe` declares Link Safe, where the control files that steer Local
Link live, and the actions that list, read, and write an owner's safe,
each named by the safe's ID, `safe:<id>`. Every action is control, so no
run is ever given one.

<!-- docs-tree:start -->

## Docs

### Pages

- [Link Safe](docs/config/safe/README.md): Link Safe holds the control files that steer Local Link

### More

- [Decisions](docs/config/safe/decisions.md): Why Link Safe keeps control files where the folders are and guards the folders as described
- [Security](docs/config/safe/security.md): What Link Safe's guards promise, how each one works, and where the protection ends

<!-- docs-tree:end -->

## Code

- [`declared.rs`](src/declared.rs): the shapes, generated from `types.toml`
- [`lib.rs`](src/lib.rs): the package
