# Link Safe

> Your Rules Stay Where No Sandbox Can Reach

**Link Safe holds the control files that steer Local Link.** Control files include a sandbox's grants, a module's settings, and Link Models' settings. No sandboxed run
reaches Link Safe, so no sandboxed run can change what
steers Local Link.

## What Link Safe Is

A **control file** steers Local Link: a setting, a specification, a preset, a
grant, a secret, an approval, or a saved yes. Every control file
lives in Link Safe, which is more than one folder. `~/Link/Safe` holds
what you choose, `~/.lnk/safe` holds what Local Link records, and
[File Locations](../../../../../../docs/more/reference/locations.md#link-safe)
lists every folder. Each owner has its own folder in each, named by its
plural word, as `~/Link/Safe/Models` for Link Models. An owner's folder is
the owner's safe, written in lowercase, and Local Link's own settings sit at
each folder's root.

### Edit the Files

Control files are ordinary files that you can read and edit in place. Local
Link's commands write them too.
[Files You Can Edit](../../../../../../docs/config/README.md#files-you-can-edit)
names the ones a person most often changes.

## How Link Safe Is Guarded

Every sandbox hides Link Safe, and Local Link's control reader checks who
could have written a settings file. [Security](security.md) explains each
guard, its tests, and its limits, such as a program you run outside a
sandbox. [Decisions](decisions.md) says why the guards work that way.

## Declared Actions

The `link-safe` package declares actions on a safe's files and the shapes
of the data exchanged. Local Link doesn't serve the actions on a machine yet, and no
`safe` program exists, so no command or request lists, reads, or writes a
safe through the actions.

### Safe IDs

The declaration names each owner's safe as a resource, `safe:<id>`, by an ID.
Local Link doesn't make safe IDs on a machine yet.

### List, Read, and Write

The declaration gives each action a safe's ID, and gives `read` and `write`
a path within the safe. Each action is declared for REST.

- **`safe.file.list`:** lists a safe's files, each with its revision.
- **`safe.file.read`:** reads one file's text and its revision.
- **`safe.file.write`:** writes one file, refused with `conflict` when
  the revision it was read at has moved on.

### Checked by the Owning Module

Each file in a safe belongs to the module that owns the safe. The declaration of
`safe.file.write` says the owning module checks a file before the write is
kept. No code runs that check through `safe` yet.

### Control Actions

The declaration marks all three actions as control, with the action-level
`control` key the [actions](../../../../../../packages/actions/docs/more/developing/modules/catalog/actions.md) catalog checks.

<!-- docs-tree:start -->

## Docs

- [Decisions](decisions.md): Why Link Safe keeps control files where the folders are and guards the folders as described
- [Security](security.md): What Link Safe's guards promise, how each one works, and where the protection ends

<!-- docs-tree:end -->
