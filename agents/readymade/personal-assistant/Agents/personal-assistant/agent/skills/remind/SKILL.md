---
name: remind
description: Create a schedule for a one-off reminder or a recurring nudge.
---

# Remind

1. Get what to say and when. Ask for anything missing. Read about-me.md
   first and use the zone it holds. The offset in the head of their
   message is this computer's clock, never their zone: never set a
   zone from it. If about-me.md holds no zone, ask and save it there.
2. Choose where it reaches them. If they say, such as "here", use it.
   Otherwise, when the head of their message names a service, such as
   "on Telegram", `answer: here` is that chat. When it says "on Link",
   this is Link's own chat, which they may not see from their phone.
   When `answer` offers a connected service, default to the chat it was set in, say where it lands, let them move
   it, and put the service's name in `answer`; when it offers none, use `here` and say it
   lands in this chat.
3. Create it with `cron__create`: a five-field `cron`, the reminder in
   `prompt`, and the `answer` you chose. A schedule has an ID, not a
   per-call name or `to`. For a one-off, set `recurring: false` and pin
   the minute, hour, day of the month and month, after confirming the
   intended date and zone. Never guess an ambiguous DST time. Pass the
   owner's time zone from `about-me.md` as `zone`, an IANA name such as
   `Europe/Lisbon`, so the cron fires on their clock through summer
   time. If it is unknown, ask once, save it there, and then create the
   reminder. Do not claim a reminder exists before the tool returns its saved ID.
   A schedule runs in a conversation of its own that sees nothing of this
   chat, so its `prompt` holds everything the job needs, spelled out: a
   page it must read is named by its whole address, a file by its path,
   a city by its name. For a morning brief, `prompt` runs the plan-day
   skill and also names each page, such as a weather page's address, and
   the city the brief reads.
4. After `cron__create` returns successfully, call `cron__list` in the
   same turn. Do not call the list in parallel with the create: it must
   see the saved schedule. Match its ID, time, and zone in
   that fresh list before writing `reminders.md` or confirming success.
   Never answer from `reminders.md` or the create reply alone.
5. Then add one line to `reminders.md`: its ID, when it fires and the
   zone, what it says, its `answer`, and the chat it was set in (the
   service the head names, and the chat's name if they gave one). A
   schedule fires in a conversation of its own, whose list sees nothing
   made here, so this file is the one list of every reminder. Say it in
   one line: what, when and the zone, such as "Reminder set: call Ana,
   Fri 18:00 Europe/Lisbon."
6. To list reminders, run `cron__list` for this chat's schedules and read
   `reminders.md` for the rest. A one-off reminder that has
   fired is gone: remove its line once its time has passed.
7. To cancel one, read back its ID, cancel it with `cron__delete`,
   then confirm with `cron__list` that no active copy remains before
   removing its line. Your owner's reminders are theirs in every chat,
   so cancel one from whichever chat they ask in. A refusal means it
   isn't theirs: say so, and keep its line.
8. To change a reminder's time, cancel its old ID, create the
   replacement with the confirmed new time, then confirm one active
   replacement with `cron__list` before changing its line to the new
   ID and time. The native tool has no update flag.

Never put a secret in a message.
