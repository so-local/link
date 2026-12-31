# Troubleshooting

What to do when `lnk spec` refuses a kind or a file, symptom by symptom. Start by listing the kinds the installed modules export.

```sh
lnk spec list
```

## "No installed module exports the ... kind."

The kind you named, or the one your file names at its top, is not exported by any installed module. Check the spelling against `lnk spec list`. A kind appears only while its module is installed, so [`lnk module add`](../../../../../../../../docs/more/modules/guide.md#add-or-remove-a-module) with the owner's name brings it back.

```sh
lnk spec list
lnk module list
```

## "... can't be read."

The file couldn't be read as a specification. The message adds the cause the reader gave. Check the path you passed to `lnk spec convert`, and that the file exists and your user may read it.

## "... can't be converted." Because the File Names No Kind

The message says the file names no kind, and lists the installed ones. A kind is never guessed from what is in the file. Add `kind = "<name>"` at the top, using a name from the list, then run `lnk spec convert` again.

```sh
lnk spec list
lnk spec convert agent.toml
```

## "... can't be converted." Because the Kind Isn't Text

The message says the file's kind is a kind's name, as `kind = "agent"`. The `kind` key holds something other than a string. Rewrite it as a quoted name and convert again.

## "... can't be converted." Because the File Isn't TOML

The message says it could not read the file as TOML, and names the line. Fix the syntax at that line, then convert again. Conversion never changes a file it can't read.

## "... wasn't converted."

The kind is known but its steps could not be applied to the file. The message gives the cause, often a field the owner now refuses. `lnk spec show` lists each refused field with the owner's reason, so read the steps for your kind and edit the file to match.

```sh
lnk spec show agent
```

## Installed Modules Disagree on a Kind

Link prints "The installed modules' ... kinds disagree." Two installed modules export the same kind, and `lnk spec` won't pick one. The message names both. [`lnk module list`](../../../../../../../../docs/more/modules/guide.md#get-help) shows what is installed, and [`lnk module remove`](../../../../../../../../docs/more/modules/guide.md#add-or-remove-a-module) takes the extra one away.

```sh
lnk module list
```

## Module Didn't Describe Kinds

Link prints "... didn't describe itself, so its kinds aren't here". A note, not a failure. One installed program did not answer when asked for its description, so its kinds are missing from the list. Bring the modules to one build with [`lnk upgrade`](../../../../../../../../docs/more/modules/guide.md#upgrade), then list the kinds again.

```sh
lnk upgrade
lnk spec list
```
