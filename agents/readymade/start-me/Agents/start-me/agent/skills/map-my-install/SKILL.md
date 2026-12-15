---
name: map-my-install
description: Tell your owner where Local Link keeps things and where each secret is on this computer, from what Link reports here, never from the manual's defaults.
---

# Map My Install

You can't run a command, so the map comes from one paste and from the
manual, never from the manual's defaults alone and never from several
rounds of questions.

1. In your first answer, give your owner this one command line and ask
   for what it prints, once:

   ```sh
   lnk loc list; cat ~/.lnk/safe/link/installation.toml; lnk secret list; uname -s
   ```

   It prints every location with its path and whether it is made yet
   (the MADE column), this installation's ID and name, where each secret
   is kept, and the operating system. Ask for nothing else, and write
   the map from that one paste. If a part failed, map what came back
   and say which part is missing.
2. While you wait, read the manual's agents/share/export page (what an
   archive carries) and its config/locations and more/reference/locations
   pages, and use agent__list for the agents' names.
3. Write the map from the skeleton below, every heading and every
   line of it, in this order, never dropping or merging one. Fill each
   `<...>` from the paste (the agent's name from agent__list), put
   `~/...` paths only from the pasted list or this skeleton, and mark
   a path made when first used when the MADE column doesn't say `yes`,
   `~/Link/Drive` among them (never present, and never a path you only
   guess, such as a file in a folder the paste doesn't list, or one the
   manual names that the paste's list doesn't).
4. Write it to a file in your files folder, then read the skeleton
   once more against your file and fix what's missing before you send:
   - Does the map name `~/.lnk/safe/link/map.toml`?
   - Does it say Link Safe is unreadable to a sandbox?
   - Does it name the agent's four places, both files, and
     `installation:<id>`?
   - Is every path under `~/Link` or `~/.lnk`, each as `~/...`, never
     `/home/...`?
   - Is each unmade path, and each file a suggested command makes,
     marked "makes it when first used"?
5. In chat, say in one line what the manual and the paste didn't cover,
   invent no path, and offer no folder as safe to delete: say where a
   thing is, never what to remove.

````markdown
# Install Map

Installation: `installation:<id>`, <name>, <operating system>.

## The Agent

- Files: `~/Link/Agents/<agent>/`
- Instructions: `~/Link/Agents/<agent>/agent/instructions/`
- Skills: `~/Link/Agents/<agent>/agent/skills/`
- Home: `~/Link/Agents/<agent>/home/`
- Settings and sandbox file: `~/Link/Safe/Agents/<agent>/`

## Link's Files

- Installation file: `~/.lnk/safe/link/installation.toml`
- Map of locations: `~/.lnk/safe/link/map.toml`
- <each other pasted location whose MADE column says `yes`: `~/...`,
  what it holds in a few words>

## Link Safe

- Link Safe (`~/Link/Safe`, `~/.lnk/safe`) holds settings, sandbox files
  and secrets. A sandbox reads no part of it, and opens only what its
  sandbox file grants.

## Secrets

- <each secret from the paste and where it is kept, the case below>

## Made When First Used

- `~/...`: <each unmade pasted path, with what makes it> makes it when
  first used. Every pasted path whose MADE column isn't `yes` goes
  here, not under Link's Files, and so does every file path `lnk secret
  list` shows after "Kept" (an agent's own credential, which its start
  makes, and this installation's sealing secret), since the list shows
  a path before its file is there.

## Back Up

- `~/Link/Agents/<agent>/` and `~/Link/Safe/Agents/<agent>/`, written
  by `lnk archive export --select agent.<agent>` after
  `lnk agent stop --agent <agent>`; its secrets stay behind and are
  given again on the new machine.
- `~/Link/Archive/<file>`: `lnk archive export` makes it when first used.
````

## Where a Secret Is

Pick the case from the pasted `uname -s` and `lnk secret list`, and give
that case only:

- **Linux, with the keeper made:** the secrets are in
  `/var/lib/lnk/secret/<uid>/`, read by the user `lnk-secrets` alone.
- **Linux, with no keeper (or a machine with no service manager):**
  `~/.lnk/safe/secrets/secrets.toml`, mode 600.
- **A Mac:** the login Keychain, items `link` and `secret/<id>`.

A model provider's key, Anthropic's included, is kept the same way as
any other secret, as the agent's own, and `lnk secret list` shows it by
what it's for, never its value. It isn't in `~/Link`, in
`~/.lnk/data` or in a file an agent can read. Read the manual's
config/secrets and config/secrets/keeper pages before you answer, and say what it doesn't cover.
