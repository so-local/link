<!--
Pull requests go into `staging`. Reviewed candidates are promoted into
`main`. Describe what changes and why, and keep
docs changing with the code, in the same pull request.
-->

## <!-- A title of your own that says what changes -->

<!--
A sentence or two: what this does and why.
-->

## Release notes

<!--
One line per user-visible change, under the headings that apply; delete
the rest. "Nothing user-visible" is fine for docs, tests and internals.
-->

- **Breaking:** <!-- a command, flag, setting or wire behavior removed or changed incompatibly -->
- **Added:** <!-- a new command, flag, module, feature -->
- **Fixed:** <!-- a bug fix -->

## Checked

<!--
Tick a box only when it ran and passed, or write "n/a: why" and tick it.
-->

- [ ] `cargo full-check`
- [ ] The part's `security.md` updated (if limits, auth, storage, logging or settings changed)
