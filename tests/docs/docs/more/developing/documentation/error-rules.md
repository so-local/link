# Error Rules

How the docs checks find an error thrown away or a cause dropped in
Rust and shell, what they let through on purpose, and the lists that
hold the files still owing a fix, beside the [Docs Rules](docs-rules.md).

## Thrown Away

The `thrown-away` rule holds Link's rule that no error is thrown away.
Outside tests and comments, Rust never writes `let _ =`, never ends a
statement with `.ok();` and never hands a child's stderr to
`Stdio::null()`. A test is a test folder, a `tests.rs` or `*_tests.rs`
module, a `#[cfg(test)]` item, or a crate only tests link. No shell
script, workflow step or script in a Rust string sends stderr to
`/dev/null`. The one form allowed is the presence probe
`command -v <program> >/dev/null 2>&1`, which fails only when the
program is missing.

### Deliberate Non-Results

A scan of text sees no types, so a deliberate non-result is written in
a form the scan passes:

- `drop(x)` ends a value, such as a guard, that isn't a result.
- `_name` names a binding or parameter the code doesn't use.
- `out.push_str(&format!(..))` builds a `String` with no `fmt::Result`.
- `get_or_init` fills a `OnceLock` with no `set` result to drop.
- A probe's `.ok()` is kept as a value, as `let found = probe().ok();`,
  when its `None` is the answer.

The scan reads each call where it's written, so `Stdio::null()` stored
in a variable and then handed to `stderr(..)` passes it unseen.

### Files Still Listed

Each workspace's `thrown-away.toml`, beside its `large-files.toml`,
lists the files that threw errors away when the rule came in, with
their sites then. A file's count matches its entry. A file whose count
grows fails, and so does a file the list doesn't name. A file whose
count drops fails until its entry is lowered, or removed at none, so
the list only shrinks and always says what's left.

## Chain Dropped

The `chain-dropped` rule holds the same rule for causes. An
`anyhow::Error` or a `Within` says only its top line through `Display`
(`err.to_string()`, `{err}`) and loses every cause below it, so Rust
outside tests says one with `{err:#}` or carries it as a source. A
refusal's `error.name.word()` never stands without its `.message`
within three lines.

### What the Scan Sees

A scan of text sees no types, so a name is chained only where its file
says so: typed `anyhow::Error` or `Within`, the `Err(name)` of a
`match` or `if let` whose scrutinee names `anyhow`, `.context(` or a
function the file declares returning an `anyhow::Result`, or the
closure of a `.map_err` on such a chain, which a `?` ends. An error
whose type another file gives goes unseen. A leaf error, or a typed
refusal shown whole, is listed in `chain-dropped.toml`, beside
`thrown-away.toml`, with its reason, and the list only shrinks.
