# Developing

Build and inspect the openclaw adapter from its workspace package. These commands validate local code; native runtime and provider behavior need their own qualified environment.

## Work on its code

How to build and test `lnk-openclaw`, and how it's released and
licensed.

### Build and test

`lnk-openclaw` depends on `link-core` from the core, beside it in the public
workspace. From its own folder, run:

```sh
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked
```

### Move the Pin

A new OpenClaw release is pinned in `externals.json`, as the comment on
`VERSION` in `src/main.rs` says. The boot identity's preload answers
only the call `src/workarounds/boot_identity.toml` names, so one test
reads the new release's npm package, named by `LNK_OPENCLAW_PACKAGE`:
every file naming `kern.bootsessionuuid` must run the pinned program
with exactly the pinned arguments. A file that asks in another way fails
it, and the TOML and the preload then follow the new call; no file
asking at all fails it too, and the workaround goes.

```sh
npm pack openclaw@<version>
export LNK_OPENCLAW_PACKAGE="$PWD/openclaw-<version>.tgz"
cargo test --locked --test openclaw a_release_asks_only_the_pinned_call
```

### Recheck Its Broker's Socket

`src/workarounds/spawn_broker.toml` holds how OpenClaw names its spawn
broker's folder and socket, and the longest path it takes before turning
to `/tmp`. On a new pin, search the release's `dist` for `oc-br-` and
compare. The workaround goes once OpenClaw names that folder as its other
temporary ones.

### Release

Link's release builds `lnk-openclaw` from this folder and releases it as one
of Link's modules, at the core's version, signed with Link's key.

### License

MIT or Apache-2.0, at your option.
