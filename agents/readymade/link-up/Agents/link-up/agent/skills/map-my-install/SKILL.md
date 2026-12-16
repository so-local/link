---
name: map-my-install
description: Tell your owner where Local Link keeps things and where each secret is on this computer, from what Link's commands report here, never from the manual's defaults.
---

# Map My Install

You run the commands yourself, so the map comes from what Link reports
on this computer, never from the manual's defaults.

1. Run `agent list --json`: the `resource` under any agent's `machine`
   is this installation, `installation:<id>`, which the map quotes.
   Run `loc list`, which prints every location with its path and
   whether it is made yet (the MADE column), and `secret list`, which says where each secret is
   kept. Read the manual's agents/share/export page (what an archive
   carries) and its config/locations and more/reference/locations
   pages, and run `agent list` for the agents' names.
2. Write the map from the skeleton below, every heading and every line
   of it, in this order, never dropping or merging one. Fill each
   `<...>` from what the commands printed, put `~/...` paths only from
   their output or this skeleton, and mark a path made when first used
   when the MADE column doesn't say `yes`, `~/Link/Drive` among them.
   Never write a path you only guess.
3. Write it to a file in your files folder, then read the skeleton once
   more against your file and fix what's missing before you send:
   - Does the map quote this installation's ID?
   - Does the map name `~/.lnk/safe/link/map.toml`?
   - Does it say Link Safe is unreadable to a sandbox?
   - Does it name the agent's four places and both files?
   - Is every path under `~/Link` or `~/.lnk`, each as `~/...`, never
     `/home/...`?
   - Is each unmade path marked "makes it when first used"?
4. In chat, say in one line what the commands and the manual didn't
   cover, invent no path, and offer no folder as safe to delete: say
   where a thing is, never what to remove.

````markdown
# Install Map

## The Agent

- Files: `~/Link/Agents/<agent>/`
- Instructions: `~/Link/Agents/<agent>/agent/instructions/`
- Skills: `~/Link/Agents/<agent>/agent/skills/`
- Home: `~/Link/Agents/<agent>/home/`
- Settings and sandbox file: `~/Link/Safe/Agents/<agent>/`

## Link's Files

- This installation: `installation:<id>`, from `agent list --json`
- Installation file: `~/.lnk/safe/link/installation.toml`
- Map of locations: `~/.lnk/safe/link/map.toml`
- <each other location whose MADE column says `yes`: `~/...`, what it
  holds in a few words>

## Link Safe

- Link Safe (`~/Link/Safe`, `~/.lnk/safe`) holds settings, sandbox files
  and secrets. A sandbox reads no part of it, and opens only what its
  sandbox file grants.

## Secrets

- <each secret `secret list` shows and where it is kept, the case below>

## Made When First Used

- `~/...`: <each unmade path, with what makes it> makes it when first
  used. Every path whose MADE column isn't `yes` goes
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

Pick the case from where `secret list` says each is kept, and give that
case only:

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
