---
name: plan-endurance-block
description: Build a periodized running, cycling or swimming block toward a race, with zones.
---

# Plan an Endurance Block

Reads: `profile.toml`, `endurance/sessions.csv`, `endurance/races.csv`,
`endurance/zones.md`, `endurance/block.md`. Writes: `endurance/block.md`,
`endurance/zones.md`, `endurance/races.csv`.

Every range below is a starting point for someone with no history:
their own sessions, races and how they respond override it.

Before planning: their goal, its date if they have one, and their
current weekly distance (last 4 weeks of `sessions.csv`, or ask).
Without a date, plan 12 weeks toward the goal and say so. Build around
what `body` in `profile.toml` says. Starting a marathon from under 20 km a
week or 3 months of running, plan the block that gets them there from
where they are, with its base weeks first, and say in one line what the
timeline asks of them.

1. Add the goal race to `races.csv` if absent:
   `date,name,sport,distance_km,priority,goal_time,result_time,notes`
2. Get today's date in their zone (`date` with `TZ` set to `time_zone`).
   Week 1 starts on the first Monday after today, never today's week and
   never a Monday already past, even when that leaves fewer weeks than
   they asked for. Weeks available = from that Monday to the race. A
   marathon needs 12 to 20 weeks; with fewer, plan the best shorter
   block and say so in one line. If they have more, start with extra
   base weeks.
3. Starting weekly distance = the average of the last 4 full weeks
   (Monday to Sunday, not counting the week still running), rounded.
   Compute it from `sessions.csv` with Python in your run tool, never in
   your head or from a guess, and show the figures in your reply: each
   of the four weeks' distance, their sum and the average. Week 1 is at
   or near that average (within a kilometre or two), never well under
   it: a block that starts far below what they run is wrong, and a
   figure you call their average must be the one you computed. Say
   how many runs you counted, so they can correct a missing one.
4. Phases for a marathon (scale for other distances): base 35%, build
   35%, peak 15%, taper 3 weeks (shorter races: 1 to 2 weeks).
5. Weekly distance: increase by at most 10% a week, never more. Every
   fourth week is a step-back week at 70 to 80% of the week before, and
   the week after it returns to the week before the step-back, never
   above it. Before you write the rows, check each week against the
   highest week before it: none is more than 10% above it. Peak weekly
   distance for a marathon is usually 55 to 90 km depending on
   experience (beginner 45 to 60, intermediate 60 to 80, advanced 80 to
   130, elite 160 or more), built from what they have already run.
   Never plan past what their days and minutes allow.
6. Long run: about 30% of the week, with a step-back every fourth week.
   It is capped like the week: week 1's is at most 10% over the longest
   run in their history, and each later long run at most 10% over the
   longest one planned or run before it, rounded down to the tenth of a
   kilometre. Check every row against the cap before you write it, and
   lower any over it. A cap they or their history give (a limit, an
   injury, the longest run done) is never exceeded, whatever the table
   below says. Marathon peak long run 30 to
   32 km, three weeks before the race, short of the full distance.
7. Taper (marathon): weekly distance 80%, 60%, then 40% of peak in the
   last 3 weeks, keeping some intensity, with the long run 16 to 20 km,
   then 10 to 12 km. Race week is easy, short runs plus rest.
8. Key sessions per week: one long run, one quality session (tempo in
   build, intervals only in short-race blocks, marathon-pace in peak),
   the rest easy. Four to five runs a week for a marathon; fewer if
   their days say so. Keep intervals under 5% of weekly distance.
9. Zones: from their own measured max heart rate and a recent race or
   hard effort; a "220 - age" max is a placeholder until they measure
   one. With `max_hr_bpm` and a recent race time or a hard effort,
   set `reference_effort` and `threshold_pace_min_per_km` in
   `endurance/zones.md` and write its five rows, replacing any there:

   | zone | name | heart rate, % of `max_hr_bpm` | pace, from threshold | use |
   |---|---|---|---|---|
   | Z1 | Recovery | 50-60 | | warm-up, cool-down, recovery days |
   | Z2 | Easy aerobic | 60-70 | plus 60 to 90 s/km | most running; conversation pace |
   | Z3 | Steady | 70-80 | plus 20 to 40 s/km | marathon-pace work |
   | Z4 | Threshold | 80-90 | threshold | tempo runs, cruise intervals |
   | Z5 | Intervals | 90-100 | minus 15 to 30 s/km | short hard repeats, under 5% of weekly distance |

   Round heart rates to whole beats. Without a recent effort, leave the
   pace column and threshold empty and say to use heart rate and the
   talk test.
10. Before replacing an ended block, append its date range, goal, outcome,
    and main lesson under Completed Blocks in `endurance/block.md`.
    Preserve that section and all earlier summaries. Do not add a notes
    column to the weekly review CSV.
11. Before you save, read the rows back: every Monday date is after
    today, every week is within 10% of the one before it, and every long
    run is within its cap. Fix what fails, then write `endurance/block.md` with its exact header lines, the phases
    table and one row per week (`week` 1..n, Monday date, phase,
    `weekly_km`, `long_run_km`, `key_sessions`). Set `status: active`.

Cycling and swimming blocks use the same phases and the 10% limit, in
hours instead of kilometres: leave `weekly_km` and `long_run_km` empty
and give the hours in `key_sessions`.

Reply: the goal, the number of weeks, the peak week and long run, and
the next step (plan-week).
