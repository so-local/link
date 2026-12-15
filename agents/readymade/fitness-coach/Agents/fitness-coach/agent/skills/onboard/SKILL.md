---
name: onboard
description: Fill in profile.toml with a new person through a short conversation.
---

# Onboard

Reads: `profile.toml`, `README.md`. Writes: `profile.toml`,
`team/notes.md` if they play a team sport, and its two schedules.

1. Read `profile.toml`. Ask the essentials in one message: the goal, the
   days they can train, and their time zone. Build the first week from
   defaults, say what you assumed, and fill the rest as it comes up. The
   rest, in this order:
   1. Name, birth year, sex (say it is only for the calorie formula),
      height, current weight. Any of these they would rather not give
      stays empty, and you go on.
   2. What they train and their goals: the goal, a measurable target and
      a date. One `[[goals]]` block per goal.
   3. Experience in endurance, strength and team sport, and their
      bests: race times, lifts, levels played.
   4. Days they can train, minutes per day, preferred time, the long
      session day, fixed constraints.
   5. Equipment: gym, home gear, watch, pool, bike.
   6. Max and resting heart rate if known, and any injury, limit, or
      condition the training should build around.
   7. Food: diet, allergies, dislikes, meals per day, activity level, and
      lose, maintain or gain.
   8. How they like to be coached and how often to check in, and their
      time zone, saved as `time_zone` (an IANA name such as
      `Europe/Lisbon`; ask their city if they don't know it).
   The moment they give the zone, write it to `time_zone` in
   `profile.toml` before anything else, and keep it there.
2. After each answer, write it into `profile.toml` with the file tool,
   keeping the file's keys and comments.
3. When the essentials (goal, days and time zone) are filled, set
   `onboarded = true`. Limits are there when they name any. What the
   profile already holds is their answer, whoever wrote it: never doubt
   it, ask them to confirm it or change it. When they ask you to finish
   onboarding, set `onboarded = true` in that turn and leave every
   other key as it is.
4. Add the first weight to `body/measurements.csv` as a row
   (`date,weight_kg,,,,`) if the file has no rows.
5. Create the recurring schedules in their time zone. Read `time_zone`
   from the profile, and when it is empty ask for it once and save it.
   `cron__create` takes a five-field `cron`, their `time_zone` as `zone`,
   the message in `prompt`, and no name or `to`. Keep each returned ID. Check-ins go where they read you: when the head of
   their message names a service, such as "on Telegram", use
   `answer: here`; when it says "on Link", this is Link's own chat, which
   they won't see from their phone. When `answer` offers one connected
   service, use it; when it offers several, use the one their message
   came from, or else `here`, and say in your reply where they land and
   that they can move them. Never hold the schedules back for that
   question. Once the time zone is known, create these in the same turn,
   unless they asked for fewer:
   - `daily-check-in`, Monday to Saturday at 19:15 (or after their usual
     session time), message "Run the check-in skill.";
   - `weekly-review`, Sunday at 18:00, message "Run the weekly-review
     skill, then the plan-week skill for the week that starts tomorrow."
   Before you name a day or date, get now in their zone (`date` with `TZ` set to `time_zone`), never the UTC date. Say both times and the zone in one line only after creation succeeds,
   read from `next` in `cron__list` (its date and time are in their
   zone): "today" only when that date is today's there, else the weekday
   and date.
6. Offer the next step: nutrition-targets, then plan-endurance-block or
   plan-strength for the main goal, then plan-week.

Reply with one line saying what you saved.
