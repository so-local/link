# Manual Module

The manual module, `lnk man`, reads the documentation and the command
reference of installed components offline. It reads them from the core's
registry.

<!-- docs-tree:start -->

## Docs

### Pages

- [Manual](docs/tooling/manual/README.md): The manual browses the documentation tree offline with `lnk man`

### References

- [Manual Commands](docs/more/reference/modules/tooling/manual.md): Look up what each command does and the flags it takes

### More

- [Manual Troubleshooting](docs/tooling/manual/troubleshooting.md): What to do when `lnk man` refuses a lookup, symptom by symptom

<!-- docs-tree:end -->

## Code

- [`cli.rs`](src/cli.rs): command parser shared with documentation checks
- [`main.rs`](src/main.rs): offline manual execution
