# Command Line

`lnk` is the command-line entry point for Local Link programs. It installs
Link modules, routes commands to their executables, and updates or removes
the installed parts.

<!-- docs-tree:start -->

## Docs

### Pages

- [Issues](docs/tooling/issue.md): Issues turn the last command that failed into a bug report, scrubbed of what's private
- [Locations](docs/config/locations.md): Locations show where Local Link keeps each of its folders and files on this machine
- [Output](docs/config/output.md): Output controls how Local Link's commands look in a terminal
- [Variables](docs/config/variables.md): Local Link's commands read environment variables listed by `lnk variable list`
- [Labels](docs/config/labels.md): Labels are the words Link puts beside text written by other people
- [Files and Variables](docs/more/architecture/files.md): Look up the files and environment variables every `lnk` program reads
- [Shell Completion](docs/more/reference/completion.md): Shell completion lets your shell finish `lnk` commands, their flags, and a flag's values when you press Tab

### References

- [Core Commands](docs/more/reference/modules/core.md): Look up what each command does and the flags it takes

### More

- [Troubleshooting](docs/tooling/troubleshooting.md): What to do when one of `lnk`'s own commands refuses, symptom by symptom

<!-- docs-tree:end -->

## Code

- [`cli.rs`](src/cli.rs): the core's own commands
- [`install.sh`](install.sh): the installer
- [`main.rs`](src/main.rs): the program
