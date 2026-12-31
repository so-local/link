# Output

**Output controls how Local Link's commands look in a terminal.** `lnk output` shows and changes color, emphasis, links, symbols, and the line width. Each
setting is kept in your settings file, and each is also a variable that
wins over the file while it's set.

## List the Settings

`lnk output list` lists every setting, its value as it applies now, and
where the value comes from: Local Link's default, your settings file, or
the variable that sets it. `lnk output` alone does the same, and
`--json` gives an array of entries with `setting`, `value`, `from`, and,
where a variable sets it, `variable`.

```sh
lnk output list
```

## Set a Setting

`lnk output set` writes one setting to your settings file and says
where it wrote it. A value the setting doesn't take is refused with
what it takes. While a variable sets the same setting, the command
writes the file and says the variable wins.

```sh
lnk output set width 100
lnk output set width off
lnk output set color never
```

Five settings exist:

- `color` takes `auto`, `always`, or `never`: whether outcomes are
  colored.
- `emphasis` takes `auto`, `always`, or `never`: whether commands and
  headlines are bold.
- `links` takes `auto`, `always`, or `never`: whether paths are links a
  terminal can open.
- `symbols` takes `emoji`, `plain`, or `none`: how a success, a warning
  and an error are marked.
- `width` takes a number of columns, at least 20, or `off`: where
  output stops, as
  [Line Width](../../../../packages/format/docs/more/libraries/runtime/format/width.md)
  explains.

## Get One Setting

`lnk output get` prints one setting's value as it applies now, on a
line of its own, for a script. With `--json`, it prints the setting's
entry, as `lnk output list --json` does.

```sh
lnk output get width
```

## Each Setting's Variable

Each setting is also a variable named from its key: `width` is
`LNK_OUTPUT_WIDTH`, and `color` is `LNK_OUTPUT_COLOR`. A variable wins
over the file. `NO_COLOR` turns color off and `CLICOLOR_FORCE` turns it
on, over both. [Format](../../../../packages/format/docs/more/libraries/runtime/format.md#settings)
has the details.
