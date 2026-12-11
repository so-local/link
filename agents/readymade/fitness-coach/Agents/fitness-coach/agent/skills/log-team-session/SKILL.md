---
name: log-team-session
description: Log a team practice or game and keep the team schedule current.
---

# Log a Team Practice or Game

Reads: `team/schedule.csv`, `team/notes.md`. Writes: `team/log.csv`,
`team/schedule.csv`, `team/notes.md`, `plan/week.md`.

1. Take the date, kind and opponent or focus from the matching row of
   `team/schedule.csv` first: a result told after the fact means it was
   played, so never refuse for a date or because the day is still ahead
   in the plan. Match by kind and opponent; if more than one row fits,
   ask which in one line. Ask only for what the schedule lacks. Get the date, kind (`practice` or `game`), the opponent or practice
   focus, RPE, and for a game the minutes played and the result.
2. Append one row to `team/log.csv`:
   `date,kind,opponent_or_focus,minutes_played,result,rpe,highlights,notes`
   Shape: `<YYYY-MM-DD>,<practice|game>,<their words>,<minutes>,<result>,<rpe>,"<their words>","<their words>"`
   Leave `minutes_played` and `result` blank for practice.
3. Remove the matching row from `team/schedule.csv` (same date and kind)
   by replacing the file without that row, then read the file back: a
   played game or practice that is still in it means this step is not
   done. A game belongs in the log or the schedule, never both.
4. Add a dated one-line note to `team/notes.md` under Notes if there is
   something about the position or a goal: `YYYY-MM-DD: text`.
5. Mark the matching day in `plan/week.md` as `done`.
6. A game or hard practice makes the next day rest or easy in
   `plan/week.md`, with the game as the reason in its `details`.

Reply: one line of what you logged and what it means for the week.
