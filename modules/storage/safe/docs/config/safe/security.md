# Security

What Link Safe's guards promise, how each one works, and where the protection ends. Each mechanism names the tests behind the promise.

## What Is Guarded

Link Safe holds the control files that steer Local Link, such as settings, grants, credentials, and approvals. A changed control file can widen what an agent may do. A read of a credential can hand a secret to a program that should never hold one.

### Safe Folders

Link Safe is more than one folder. `~/Link/Safe` holds what you choose, `~/.lnk/safe` holds what Local Link records, and the system's Safe folders belong to root. [File Locations](../../../../../../docs/more/reference/locations.md#link-safe) lists each one. The module declaring Link Safe guards nothing by itself. The sandbox and the file library do the guarding.

## Every Sandbox Hides Link Safe

A sandbox is the set of walls Local Link puts around a running program. Every sandbox on Linux and macOS closes each Safe folder to reading and writing. No key or flag of a sandbox specification opens one. [Sandbox Isolation](../../../../../security/sandbox/confine/docs/tooling/sandbox/wall/README.md#link-safe) explains the walls as a whole.

### Before a Run Starts

Local Link makes `~/.lnk/safe` before a run starts, and `~/Link/Safe` where `~/Link` exists. A program inside a run therefore finds each folder already there and can't create a false one first. A `~/Link` folder that is missing is left missing, so a moved folder gets no second control tree.

### Read of a Parent Folder

You may let a sandbox read a folder that holds Link Safe, such as your home folder with `--files.read ~`. The rest of the folder opens and Link Safe stays closed. The walls place the hiding after your grants, so the wider grant never wins.

### Hiding on Linux

Linux first mounts the folders a sandbox was granted. An empty folder is then mounted over each Safe folder, so a program sees nothing of yours there. A write into the empty folder never reaches your disk. A grant of a path inside a Safe folder is never mounted back over the empty one.

### Hiding on macOS

macOS runs the program under Seatbelt, the system's sandbox. The rules deny reading and writing each Safe folder. The deny rules come after the rules that open your folders, so no grant reopens a Safe folder.

### Proof of Hiding

Most tests below read the mount arguments or the Seatbelt rules that Local Link builds. Two run a real Linux sandbox and try to read a file in `~/.lnk/safe`.

- `links_settings_open_only_to_the_sandboxs_own_folders` in [the wall's tests](../../../../../security/sandbox/confine/src/tests.rs): a wider write never opens Link's settings
- `what_is_hidden_stays_hidden_but_for_what_the_policy_names_in_it` in the same file: hiding comes after a parent grant
- `devices_terminals_and_homebrew_data_stay_closed` in the same file: a read of the home folder keeps the deny on macOS
- `run_writes_only_what_it_was_given` in [the run tests](../../../../../security/sandbox/tests/run/commands.rs): a running sandbox reads no token
- `hidden_folders_stay_closed_but_for_what_is_named_in_them` in [the hidden folder tests](../../../../../security/sandbox/tests/run/hidden.rs): a read of `~` shows no token

## Grants Into Link Safe Are Refused

A grant is a folder or file a sandbox specification opens to a program. Hiding alone would leave a grant into Link Safe silently empty. Local Link refuses such a grant before the program starts and names the path.

### Grant Inside Link Safe

A read or a write of any path inside a Safe folder is refused, as in `--files.read ~/Link/Safe/Agents/main`. Each path is judged as written and again with its links resolved. A second spelling that leads into Link Safe is refused too.

### Write Over a Parent

A write of a folder that holds Link Safe is refused, such as `~`, `~/Link`, or `/`. A program that writes a parent could move the protected folder aside and put its own in place. Local Link would then read the program's files as control. A read of the same parent is safe to give, so reading is allowed.

### Installed Programs

The same write refusal covers the programs Local Link installs under `~/.lnk/exec`. A sandbox may read a program there by name, but never write one. A planted program would run later with the full access of whoever starts the program, Link Safe included.

### Folders Named in Settings

Some settings name a folder that a sandbox will later write, such as an agent's files folder. Local Link refuses one that holds or sits inside `~/.lnk` or `~/Link/Safe`. The folder's links are resolved first. The refusal says what the folder holds.

### Proof of Refusals

The tests below cover grants, writes over a parent, and folders named in settings.

- `links_settings_are_never_granted_nor_a_folder_holding_them_written` in [the wrap tests](../../../../../security/sandbox/src/wrap/tests.rs): grants inside and writes over each Safe folder
- `writes_that_lead_out_and_links_folders_are_refused` in [the specification tests](../../../../../security/sandbox/src/spec.rs): a specification's grants of Link Safe
- `files_folders_that_are_a_way_out_are_refused` in [the agent settings tests](../../../../../agents/agent/src/settings/tests/places.rs): `~/.lnk` as a files folder

## Links and Link Safe

A symbolic link is a file that points at another path. A link could make a harmless looking name lead into Link Safe, or make a control file lead out to a folder an agent writes. Local Link guards both directions.

### Grant Through a Link

A sandbox grant reached through a link that a user other than root owns is refused, your own links included. The refusal names the real path, which you can grant instead unless the path is closed. Links that root owns are followed, and so are Homebrew's links within Homebrew's own folders.

### Link Inside Link Safe

Local Link's control reader never follows a link to a control file, nor a linked folder on the way. A link in Link Safe that points into data is refused, so a program can't steer Local Link by editing the target. Keep real files in Link Safe.

### Safe Folder Replaced by a Link

Local Link stops before a run when `~/Link/Safe` or `~/.lnk/safe` is a symbolic link. A link in place of a Safe folder would put control wherever the link points. Move the real folder back.

### Proof of Link Checks

The tests below cover a link in a grant, inside a Safe folder, and in place of one.

- `a_grant_through_a_non_root_link_is_refused` in [the wall's tests](../../../../../security/sandbox/confine/src/tests.rs): a planted link in a shared folder
- `control_settings_cannot_follow_data_files_or_directories` in [the settings tests](../../../../../../packages/files/src/settings/tests.rs): linked files and folders in a Safe
- `protected_roots_exist_before_a_child_can_make_them` in [the layout tests](../../../../../../packages/files/src/layout/tests.rs): a linked `~/Link/Safe`

## How Control Files Are Read

A sandbox keeps a run out of Link Safe, and the control reader checks who else could have written a file. The reader serves documents such as settings, an agent's `agent.toml`, and an agent's `sandbox.toml`. [File Security](../../../../../../packages/files/docs/more/libraries/files/files/security.md#control-documents) covers the library.

### Folders on the Way

The reader starts at `/` and opens one folder at a time, each through the folder above. Every folder must be owned by you or root. No other user may write a folder, unless the folder has its sticky bit, as `/tmp` has. A later rename can't redirect the walk, since each step holds the folder already opened.

### File Checks

A control file must be a regular file that you or root owns, with no write permission for a group or other users. A file with a second hard link is refused, since the other name may sit where a program can write. A file over the reader's size limit is refused too.

### Missing File

A missing settings file means the defaults apply. The defaults apply only when the folders that do exist pass the same checks. A file another user removed from an open folder therefore isn't taken as your choice to leave the file out.

### Links Above Link's Folders

Some machines reach a home folder through a link, as `/home` is on Fedora Atomic. The reader resolves the path of your home folder once, as `HOME` names it, and checks every folder on the real path. A link below the home folder is still refused, but for the few [system aliases](../../../../../../packages/files/docs/more/libraries/files/files/security.md#system-aliases) the system owns.

### What a Refusal Says

A refusal names the folder that fails a check, the owner of the folder, and the broken rule. For a folder that others can write, `lnk` suggests `chmod go-w`. A wrongly written control file is reported by path and line, never by the contents, which may hold a secret.

### Proof of Reading Checks

The tests below cover links, hard links, permissions, missing files, and refusal messages.

- `typed_settings_distinguish_missing_invalid_and_untrusted_documents` in [the settings tests](../../../../../../packages/files/src/settings/tests.rs): a file or folder others write
- `control_settings_cannot_follow_data_files_or_directories` in the same file: links and hard links
- `settings_are_read_in_a_home_reached_through_a_link` in the same file: a linked home folder
- `an_untrusted_folder_is_named_with_why` in [the reader's tests](../../../../../../packages/files/src/fs.rs): a missing file under an open folder
- `toml_wrong_says_where_never_what` in the same file: errors show no contents

## Private Folders and Files

Other users of the machine get nothing from your Safe folders. Local Link keeps the top folders closed to other users and makes new files that only you can read.

### Your Safe Folders

Local Link makes `~/.lnk/safe` and `~/Link/Safe` with mode `0o700`, which lets in you alone. Before a run starts, permissions for anyone else are taken away again. A folder that another user owns is refused and left untouched.

### New Files

The private writer makes each file with mode `0o600` and each missing folder with mode `0o700`. The new text is written beside the old file and then renamed over it, so a reader sees one whole file or the other. A file you make by hand keeps the mode your own tools choose.

### Locks

A lock makes writers of one file take turns. A control file's lock sits in the [runtime folder](../../../../../../docs/more/reference/locations.md#runtime-folder), which no specification may grant. No lock sits in a Safe folder, since a lock steers nothing.

### Proof of Privacy

The tests below cover folder modes, folder owners, file modes, and where a control file's lock goes.

- `protected_roots_exist_before_a_child_can_make_them` in [the layout tests](../../../../../../packages/files/src/layout/tests.rs): both Safe folders are `0o700`
- `private_dirs_are_0700` in [the file tests](../../../../../../packages/files/src/lib.rs): new folders and files are private
- `a_private_dir_another_user_owns_is_refused` in the same file: another user's folder
- `a_control_files_lock_is_in_the_runtime_folder_and_a_data_files_beside_it` in the same file: where locks go

## Attacks Stopped

Each row names an attack and the guard above that stops the attack. The guard's own section says what the guard covers.

| Attack | Stopped by |
|---|---|
| Sandboxed agent reads a stored credential | Every sandbox hides Link Safe |
| Sandboxed agent edits its own grants | Hiding and refused grants |
| Sandboxed agent swaps the folder above Link Safe | Refused write over a parent |
| Planted link points a grant at Link Safe | Refused grant through a link |
| Control file linked to a file an agent writes | Refused links and hard links |
| Another user plants a control file | Owner and permission checks |
| Another user removes a setting | Folder checks on a missing file |

## Limits

Link Safe is ordinary folders and files on your disk. The guards keep sandboxed programs and other users out. The guards don't protect against you, root, or anything running with your full access.

### Programs Outside a Sandbox

A program you run yourself, outside a sandbox, can read and change Link Safe as you can. Your editor does, and so would malware under your user. The control reader checks who owns a file and who may write the file, never what the file says.

### Unsandboxed Agents

An agent started with [no sandbox](../../../../../agents/agent/docs/agents/more/security.md#no-sandbox) reaches what you can, Link Safe included. The choice is yours to make from outside any sandbox, and `unsandboxed = false` in your machine's [agent policy](../../../../../agents/agent/docs/agents/more/security.md#who-turns-it-off) forbids running unsandboxed.

### Root and Administrators

Root can read and change every Safe folder, and the control reader trusts a file root owns. An administrator of the machine therefore has the same power over Local Link that you do.

### Copies, Hard Links, and Inputs

The walls hide folders, not a file's contents. A copy of a secret that you put in a granted folder is open to that sandbox. A hard link you make there is open too, and so is a Safe file you hand a run as its input. The control reader refuses a file with a second hard link.

### Services a Run Talks To

The walls cover only the files a sandboxed program opens directly. A service or a tool outside the sandbox acts with its own access, and a program that may talk to one gets what the service gives. [What Can Cross the Sandbox](../../../../../security/sandbox/docs/tooling/sandbox/security.md#what-can-cross-the-sandbox) judges each way out.

### Other Readers

The reading checks hold for code that uses the control reader. Some of Local Link's code opens its files without the reader. Hiding and refused grants keep sandboxed programs out either way.
