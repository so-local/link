# Team Move Files

Find what this computer keeps of a team it moved whole to one of your boxes, and what a team's move holds on its way. [Move Files](moves.md) lists what one agent's move leaves.

```sh
lnk agent team list
```

## `~/.lnk/safe/agents/places/box-teams.toml` (600)

Where each team this computer moved whole to one of your boxes is, by
the team's ID: its name, the box's name and machine ID, each member's ID
and name, and the team's file as it left. `lnk agent team list`, `lnk
agent chat send --team` and the team commands read it to reach the team
on its box, and `lnk agent move` reads it to refuse a member alone. The
team's move back removes its entry. Its shape is declared in
`box_teams.schema.toml`, and an entry that can't be read is refused,
never taken for none.

## `~/.lnk/safe/agents/transfers/moving/teams/<team id>.toml`

A whole team's move to or from one of your boxes, on the computer
running it: the team, where it goes from and to, its file as it left,
each member's own move, and how far the whole team got. The next `lnk
agent team move` of the team, or `lnk agent move` or `lnk agent start`
of any member, finishes it when every member answers where it went, and
otherwise takes the whole team back. One member is never finished alone.

## `~/.lnk/safe/agents/transfers/receiving/team-<move>/` (700)

A team's file, shared folder and memory, as its move's copy put them on
the machine it goes to, before its switch puts them in place. One never
switched is removed after seven days, as an agent's staging is.

## `~/.lnk/data/agents/move/team-<team>-<date>` (700)

A team's own folder, its shared folder and its memory in it, put aside
on the machine the whole team left, kept as long as a moved agent's
folder, so nobody edits a copy the team no longer reads.
