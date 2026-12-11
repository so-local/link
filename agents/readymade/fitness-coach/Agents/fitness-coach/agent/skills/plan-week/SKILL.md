---
name: plan-week
description: Write next week's plan into plan/week.md from the block, program, team schedule and last week.
---

# Plan the Week

Reads: `profile.toml`, `endurance/block.md`, `strength/program.md`,
`team/schedule.csv`, `plan/reviews.csv`, `plan/week.md`,
`body/measurements.csv`. Writes: `plan/week.md`.

0. Get the current date and time in their zone (`date` with `TZ` set to
   `time_zone` in `profile.toml`), never the UTC date, before you name
   any day or date. If `time_zone` is empty and you learn the zone, save
   it to `profile.toml` at once.
1. The week starts on the coming Monday: the first Monday after today
   in their zone, or today when it is a Monday. A week never starts on a
   past date. Before overwriting `plan/week.md`, make
   sure last week has a row in `plan/reviews.csv` (run weekly-review if
   not).
2. Team first: whatever they said about their team (practices, the
   coming game, a game played and not yet logged) goes into
   `team/schedule.csv` as dated rows, per team-sport step 4, before you
   plan. Then the fixed items: the practices and games in that file for
   the week's dates, and any race in `endurance/races.csv`.
3. Then the `availability` days and `minutes_per_day` in the profile.
   Never plan outside them.
4. Add the block's week row (`weekly_km`, `long_run_km`, `key_sessions`)
   and the program's lifting days. Put the long session on
   `long_session_day`.
5. Spacing: hard days apart (hard is intervals, tempo, a long run, a
   heavy lower-body day, a game), and heavy legs not the day before a
   key run or a game. A rest day each week unless their level and
   availability say they train every day or twice a day. Use the last
   review's answer on how hard they want this week. The day after a
   game is rest or easy, never a long run or a key session, and its
   `details` say it is because of the game.
6. Write `plan/week.md` with its exact header: `week_start`, `focus`
   and a table row per day:
   `| <YYYY-MM-DD> | <Mon> | <session> | <detail> | planned |`
   Include rest days as `Rest` rows so nothing is ambiguous.
7. Save before you say: the sessions exist only once they are in
   `plan/week.md`, the one file the check-in reads, so write it in the
   same turn you list them, also when the plan came from a chat message
   and not from this skill's inputs.
8. Say the plan in a short list by day (day, session, one detail).

Reply with that list and one sentence on the week's focus.
