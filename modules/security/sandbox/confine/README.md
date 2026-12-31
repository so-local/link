# Confinement

The package `link-sandbox-confine` confines a program as tightly as the
operating system allows while the program can still run. On Linux it uses
bubblewrap, Landlock, and a seccomp filter. On macOS it uses a Seatbelt
profile. Both sit behind one `Backend`, and only `lnk-sandbox` links the
package.

<!-- docs-tree:start -->

## Docs

### Pages

- [Sandbox Isolation](docs/tooling/sandbox/wall/README.md): The sandbox confines each program as tightly as the operating system allows while the program can still run
  - [/etc in the Sandbox](docs/tooling/sandbox/wall/etc.md): A Linux sandbox shows only part of the machine's `/etc`, its folder of system settings
  - [Sandboxes Run by Root](docs/tooling/sandbox/wall/root.md): A sandboxed program that root starts is root too
  - [Dot Files That Run Outside](docs/tooling/sandbox/wall/dot-files.md): A project holds files that your own tools run outside the sandbox, such as git's hooks
  - [Replaced Paths](docs/tooling/sandbox/wall/replaced.md): A Linux sandbox hides a path, or keeps it read only, with a mount over it

### More

- [Decisions](docs/tooling/sandbox/wall/decisions.md): Why the sandbox's wall, `link-sandbox-confine`, works the way it does

<!-- docs-tree:end -->

## Code

- [`lib.rs`](src/lib.rs): the backend
- [`links.rs`](src/links.rs): which links a grant follows
- [`linux/mod.rs`](src/linux/mod.rs): the Linux wall
- [`macos/mod.rs`](src/macos/mod.rs): the macOS wall
- [`rules.rs`](src/rules.rs): a confinement resolved on this machine
