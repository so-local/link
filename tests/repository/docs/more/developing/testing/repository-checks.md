# Repository Checks

The checks that read the whole repository rather than one package's
code: its layers, its dependencies, its boundaries, its declarations and
the rules its tests keep. Each is a Rust test that runs with
`cargo test --workspace` and in every session check, and each can run
alone with `cargo test -p link-repository-check <module>::`.

## Why They Exist

A rule a reviewer must remember is broken the first time nobody
remembers it. Each rule here was a review comment once, and is now a
test that fails naming the file, the line and what to do instead. Where
the repository broke a rule when it came in, a list beside the check
names the files that still do. Each such list only shrinks: a file that
keeps the rule must leave it, and no file joins.

## Layers

Each crate depends only on its own group or the groups its `layer.toml`
lists, as the [layout](../../../../../../docs/more/architecture/guide.md#layout) says,
read from every `Cargo.toml` and `layer.toml` by the docs checks
(`cargo test -p link-docs-check`).

## Dependencies

Every locked crate and npm package is permissively licensed, at one
version, published by someone trusted, and free of advisories
(`dependencies::`). The check reads `Cargo.lock`, every tracked
`package-lock.json`, `Cargo.toml` and `trust.toml`, and runs offline.

### Licenses and Versions

Licenses come from `cargo metadata` for every platform, and every
`LICENSE-MIT` and `LICENSE-APACHE` names the holder and years the root
`Cargo.toml` declares (`licenses::`). A crate locked at two versions is
listed under `[workspace.metadata.second-versions]` with why.

### Trusted Publishers

Every crate has an owner under `[workspace.metadata.trusted-owners]` or
a million downloads, and every npm package an owner under
`trusted-npm-owners` or 100,000 downloads a week. A lock file under
`trusted-npm-trees` is trusted whole, with why, for a tool nothing Link
releases reads, which never trusts its authors elsewhere. Every
advisory against a locked version is listed under
`[workspace.metadata.advisories]` with why, and every listed one still
applies.

### Lock Files Match Their Manifests

A lock file goes stale when a manifest changes and nobody commits the
lock a build then writes, so every build rewrites it (`locks::`). How
the check asks Cargo lives in `locks.toml`.

#### Cargo's Lock

`Cargo.lock` is asked of Cargo, `cargo metadata --locked --offline`,
which fails when the lock would change. The check skips when a locked
crate isn't downloaded here, since Cargo can't tell then.

#### npm's Locks

The website's `package-lock.json` is read whole, offline: every package
in it is required by the root, a workspace or another package, each
required package is in it, each workspace's record says what its
`package.json` declares, and no package is recorded twice. Running
`npm install` in the folder fixes a stale npm lock, since it prunes what
nothing requires, and `npm ci` never does.

### When a Lock File Changes

The evidence (owners from crates.io and npm, npm's weekly downloads and
OSV's advisories) is saved in `trust.toml`, so a new or updated package
fails until it is read again. Run `cargo test -p link-repository-check
-- --ignored refresh` with `LNK_TODAY` set to the day and
`LNK_TEST_TIME_SCALE=10`, which its 25 minutes need, then review
`trust.toml`. A package neither first-party nor widely used is
replaced, or its owner trusted with why. An advisory is fixed by
upgrading. One no release fixes is listed, and an unmaintained crate
only when it reads no outside input.

### Before an Upgrade

The upgrades report sorts what every lock could upgrade to by
`upgrades.toml`. Security fixes come first, at the smallest fixing
release. Updates within a major version take the newest release older
than `settle-days`, and major versions are held. Sets such as Expo's
packages move together. Run `cargo test -p link-repository-check --test
repository -- --ignored --exact dependencies::upgrades --nocapture` with
`LNK_TODAY` set to the day. The report changes nothing and ends with
the commands that apply its settled updates.

## Boundaries and Releases

The sandbox contract reaches no implementation, the default build no
connection, neither it nor Link Memory a document parser, and the
harness and HMAC code stay in their owners (`architecture::`). One line
for Link's signer is everywhere it's trusted, and no committed file
holds a staging or dev build's key (`release::`). Every member ships,
and every declared component appears in the registry (`released::`).

### Nothing Tracked Is Ignored

No tracked file is one a `.gitignore` names (`ignored::`), so no pattern
catches a folder of work and leaves a new file beside it out of git.
What builds, tools and tests write into the checkout is listed in the
nearest `.gitignore`, and `cargo session-check` and `cargo full-check`
fail when a run leaves a file `git status` shows.

### Private State

Link-owned hidden state belongs under `~/.lnk`. `~/Link` holds no
hidden file Link made, and atomic writes use visible temporary
siblings from the shared path API (`state_roots::`). The sandbox
check's [temporary native probes](../../../../../../modules/security/sandbox/docs/tooling/sandbox/security.md#temporary-native-names)
are the one exception.

### Saved Files

[Every file Link saves](../../../../../../packages/files/docs/more/libraries/files/files.md#saved-files)
names its schema version, written through `link_files::saved`. Outside
test code, a function that writes a file and serializes a bare
`toml::to_string` or `serde_json::to_vec` fails, as does a bare line
appended to a ledger (`saved::`). `saved.toml` allows another program's
format, a runtime file, a build's output or a fixture.

#### Where Saved Files Are

Every saved
format's `schema.toml` lists its files, so [an upgrade finds
them](../../../../../../packages/files/docs/more/libraries/files/files/upgrades.md),
or declares that it holds history or [state inside something
else](../../../../../../packages/files/docs/more/libraries/files/files/upgrades.md#inside-something-else),
and `placed.toml` lists the formats still unplaced (`placed::`). A
format of state at a map location is made a `Saved` in its own crate
(`Saved::of::<T>` or `Saved::shipped::<T>`), for its program to own.

### Readymade Agents

Each readymade agent's Home [holds only headings, table headers and
empty fields](../../../../../../agents/docs/agents/readymade/README.md#blank-until-you-speak),
so the agent never takes an example for its owner's data. Its tools
are pinned in `readymades.toml`, so [what it comes with changes only
on purpose](../../../../../../agents/docs/agents/readymade/README.md#choose-an-agent),
and its folder [carries the repository's license
files](../../../../../../agents/docs/agents/readymade/README.md#licenses-beside-the-archive),
byte for byte. Its `archive.toml` [names a listed job, its needs and a
picture](../../../../../../agents/docs/agents/readymade/README.md#job-needs-and-picture)
drawn as `readymades.toml`'s `[picture]` says (`readymades::`).

## Declarations

A command's arguments and a specification's shape are declared in TOML
and [generated into Rust](../../../../../../packages/actions/build/docs/more/developing/modules/catalog/generation.md),
so no Rust type is the source of a shape (`shapes::`). The check refuses
a hand-written clap argument or choice type, a hand-written
`Specification` impl and a JSON Schema derived for a Rust type, in every
Rust file but tests and examples. `shapes.toml` lists the generator's
own shapes, the files still held until their module is declared, and
each declaration naming a Rust type through `x-link-rust`.

### Commands and Flags

Every command's last word is a lifecycle pair, `list`, `show`, `check`,
`run` or a word `verbs.toml` allows with its reason, and a banned word
such as `new` or `cancel` fails (`commands::`). A banned verb that also
names a thing goes in `[[nouns]]`, and passes anywhere but last. A flag means the same in
every module: one type across every `actions.toml`, and one set of
values for a choice. A shared type fixes some meanings, such as
`--cloud` and `--owner` (`flags::`). Each tool name a model can call,
`<namespace>__<action>`, is one an agent can call (`tool_names::`).

### Manifests

Every program the workspace builds is `lnk` or `lnk-<name>`
(`program_names::`). Every member takes the workspace's lint levels
with `[lints] workspace = true` (`lints::`). A root `Cargo.toml` keeps
its tables in the order `manifest-order.toml` gives, and every
`package.json` opens with its name and the workspace's version
(`manifest_order::`).

### Next Steps Are Declared

A debug build panics where a command ends with a next step its
`actions.toml` doesn't declare. `nexts` finds one that no command of the
module declares by reading the source. It doesn't read which command
gives a step, so it misses one that only another command declares.

### Expected Errors Are Refusals

An error a command doesn't write a report for reaches the command line
as Link's own fault, which offers [`lnk issue create`](../../../../../../core/cli/docs/tooling/issue.md#report-a-bug). An error whose
message names the `lnk` command to run next is one a person can act on,
so the check refuses it unless it is marked with `link_format::refused`
(`refusals::`). It reads each `bail!`, `ensure!`, `anyhow!`,
`.within(`, `.context(` and `.with_context(` outside tests. A command's
first word counts when an `actions.toml` declares it, so a message
about the program itself, such as `finding the lnk binary`, names no
command.

#### A Child's Refusal

A command that runs another `lnk` program and fails with it marks its
error with `link_format::child_failed`, which makes it a refusal only
when the child's own exit code says it refused. The check counts that
as marked.

#### A Fault That Names a Command

A real fault can still name a command, such as an invariant broken
just after a check that ran it. It says so on the line above it, with
`// Not a refusal:` and why. `refusals.toml` lists the files still
unmarked and how many sites each has: a count only goes down, and a
file with none leaves the list.

### Code for Older Versions

Function code reads and writes only the current shape, and support for
an older one is declared data in one migration channel. A tracked
source file whose lines say what such support says of itself, such as
"backward compatibility", an alias, an old-path fallback or a sniffed
format, is listed in `legacy.toml`, which only shrinks (`legacy::`).
Outside a `migrations/` folder, no line names a migration.

### Versions Past the Workspace's

The workspace's `Cargo.toml` holds Link's version, and every other
place follows it. Outside test code, no tracked file names a release of
Link past the line that version is on, its major and minor numbers
(`versions::`). Such a version would be a floor, a minimum, a step's
`since` or an example no release has reached, so a reset or a new line
can't leave one behind.

#### What Counts as Link's Version

A version is Link's where its words say so: `lnk` or a module saying
its version, Link and a release, the install's version flag or
variable, a release's minimum, a build's stamp, a step's `since`, a
harness's or the relay's image, a `Version::new` and a named release. A
step's `until` names a later release by design, so it's never counted.

#### Tests and the List

Test code is left out: a test's versions are its own inputs, and a test
that leans on the workspace's version fails by itself. A file that
names one anyway, such as another program's version written the same
way, is listed in `versions.toml` with how many lines, and the list
only shrinks.

#### Historical Folders

The workspace's `versions.toml` may name historical folders in `exclude`.
Each entry is a path prefix from that workspace's root. The shared
checker reads those declarations alongside the per-file counts.

### No Credential Shapes

No tracked file holds another company's credential, not even a made-up
one for a test (`credentials::`). GitHub's push protection, its scanner
that refuses a push holding a secret, matches the shape of a token
rather than whether it works, and it has no list of exceptions. So a
fake Discord, Slack or Telegram token in a test would stop the
repository from being published.

#### Shapes in `credentials.toml`

`credentials.toml` names each provider's shape, and those of a private
key and of a database address with a password in it, which other
scanners look for. A line that matches one fails, naming the file,
the line and the provider. A page writes `<password>` in a password's
place; `password`, `****` and `[YOUR-PASSWORD]` pass too. A test that needs a credential-shaped value
builds it from parts, so its source never matches:

```rust
const TOKEN: &str = concat!("xoxb", "-1234567890-1234567890123-AbCdEfGhIjKlMnOpQrStUvWx");
```

An OpenSSH private key is found in parts too, with its lines broken or in
a string. A test makes its own with `ssh-keygen`; only the keys that sign
a test's release, named under `[key]`, are kept.

### Current Models Only

No tracked file names a retired model, or a misspelled one sent to its
maker, no model flag (`--model.default`) or field (`[model] default`)
is set to an ID its reader refuses, such as a bare `claude-haiku-5-5`,
and Link's own specifications, its agent specification and the
readymade agents, set each model by a role (`model_ids::`). The rule
runs the models module's lint, as [Model IDs](../../../../../../modules/agents/model/docs/agents/models/ids.md)
explains.

#### A Router's Own Spelling

A router's own spelling is known by the ID's first part, the router's
table it stands in or the router's key it's the value of. The catalogue's
`routed` field and exact OpenRouter listing citations in its `listed`
and `score` source fields also declare native spelling; retirement is
still checked. A file whose
subject is a retired, misspelled or misplaced model, such as a test of
retirement, is listed in `model-ids.toml` with how many lines, and the
list only shrinks.

#### Headers of a Model's Request

Every header a harness sends with a model's request is in
`model-headers.toml`, read at the version Link pins (`model_headers::`).
Each is passed on or left out on purpose, and pinning another version
fails until its headers are read again.

## Tests

The rules every test keeps are read here where Clippy can't see them
(`test_kit::`), and each workspace runs them on its own root.

### Every Test Program Declares Its Kind

Each program Cargo builds for `cargo test` holds
`link_test_kit::program!(unit);` or `program!(system);` at its root,
read from `cargo metadata`. Without one, its tests find Link's folders
in the account's real `~/.lnk` and `~/Link`. A unit program whose tests
start a program or open a socket fails, naming the line: it's declared
`system`, so each test runs in a process of its own.

### Tests Keep to the Testing Kit

Each rule is a pattern and what to use instead. Every file is read for a
skip printed and returned, an `LNK_REQUIRE_*` variable read outside the
kit's gates, and a port found free and let go. A test's code is read for
an `#[ignore]` with no reason, an assertion on `elapsed()`, a loop that
sleeps, a change to the process's environment, a folder made in `/tmp`
by hand, a program made runnable by hand, and a child's environment
cleared with no runtime folder given. A folder the test made may have any
mode.

### Paid Calls Only by Name

**A plain `cargo test` never pays a model provider, whatever the
environment holds.** A test's file that reads a provider's key, such as
`ANTHROPIC_API_KEY`, holds a test ignored as paid: `#[ignore = "a paid
<provider> call: run by name with --ignored"]` (`paid_tests::`). A file
that only removes a key from a child's environment, or sets a made-up
one, reads none. The rule's variables, the calls that read one and the
marker are in `paid-tests.toml`. A paid test runs only when asked for by
name with `--ignored`.

### The Lists That Only Shrink

`test-kit.toml` lists, under each rule's name, the files that still
break it. Its `[promises] left` counts the raw calls whose reason says
they move onto the testing kit, and only goes down.

### Flakes Written Down

A flaky test met in code a change didn't write is in `flakes.toml`
beside this check, with its package, its whole path, the day and commit,
how it ran and what it said (`flakes::`). Whoever takes the list
fixes each at its cause and proves it with `cargo test-copies`, as the
[flake lifecycle](../../../../../../docs/more/developing/testing/README.md#flakes)
says.

## Outside Rust

Every tracked `.sh` file passes `shellcheck`, and the website's checks
are TypeScript in `web/`: `npm run lint` and `npm run build`. `cargo
full-check` runs both where `shellcheck` and `npm` are installed.
`dependencies.yml`, started by hand, reads the trust evidence again and
fails on a new advisory or a package that no longer passes.
