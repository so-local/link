# Fitness Coach

**Fitness Coach is a readymade personal coach for running, cycling, swimming, lifting, team sports, and everyday eating.** Fitness Coach keeps your training and food in plain files and checks in on its own, so every answer builds on what really happened.

## Who Fitness Coach Is For

Fitness Coach is for anyone training toward a goal, from a first 5 km to an
Olympic final, who wants a plan that fits their week and a
fitness coach who remembers. It usually hears from you on your phone, so its
replies are a few short lines with one next step.

## Start Fitness Coach

Bring Fitness Coach in as [Readymade Agents](README.md#bring-one-in) describes,
which starts it, and say hello. The first conversation is onboarding: your
goals with a target and a date, your experience and bests, the days you
can train, your equipment, how you eat, and your time zone.

```sh
lnk agent create fitness-coach --from fitness-coach
lnk agent chat --agent fitness-coach
```

### Log a Session

Tell Fitness Coach what you did in your own words, such as
`Ran 10 km easy in 58 minutes, felt good`. Fitness Coach adds a row to the
matching log, does the arithmetic itself, and confirms in one line what
it wrote and where you stand against the week's plan.

### Evening Check-Ins

Onboarding creates two schedules once the scheduler's zone is confirmed
to match your time zone: a short check-in each evening from Monday to
Saturday, and a review and next week's plan on Sunday evening. A
check-in with nothing to ask stays quiet, and Fitness Coach never repeats an
ignored question. Say stop, and Fitness Coach cancels the schedules.

## What Fitness Coach Keeps

Fitness Coach keeps everything in a fixed set of files in its files folder,
described by `README.md` there, so its records stay consistent from the
first day. Each log is a CSV file that opens in any spreadsheet, metric
with its unit in each column, and a wrong row is replaced, never
deleted.

- `profile.toml` holds your goals, your experience and bests, the days you can train, and your equipment.
- `endurance/` holds runs, rides, and swims, pace and heart-rate zones, races, and a training block.
- `strength/` holds every set, an exercise catalogue, estimated one-rep maxes, and a program.
- `team/` holds a team's schedule, its practices and games, and notes on your position.
- `nutrition/` holds the foods you log with values per 100 g, a food log, and daily targets.
- `body/` and `plan/` hold your measurements, the week's plan, and weekly reviews.

## What Fitness Coach Comes With

Fitness Coach runs on Link Harness and recommends a low intelligence model.
You choose its model service at the first start. Its tools are file,
for its logs and plans, and scheduler, for its check-ins, and it runs no
program. A reference table of common foods per 100 g, rounded from USDA
FoodData Central, sits beside its `log-food` skill, and a food becomes
yours only once you log it.

### Skills

Thirteen skills each say which files to read and write and the exact row
format.

- `onboard` fills in the profile in conversation and creates the check-in schedules.
- `log-endurance`, `log-lift`, `log-team-session`, `log-food`, and `log-body` each write one kind of log.
- `plan-week` writes next week's plan from the block, the program, the team's schedule, and last week.
- `plan-endurance-block` builds a periodized running, cycling, or swimming block toward a race.
- `plan-strength` writes a progressive-overload program with deloads and estimated one-rep maxes.
- `team-sport` sets up your team, position, and schedule, and trains for the position.
- `nutrition-targets` starts daily calories and protein from the Mifflin-St Jeor formula, then measures your own maintenance from your logged food and weight.
- `weekly-review` judges the week against your goal, and `check-in` asks about each evening's session.

### Coaching an Athlete

Fitness Coach coaches you as an athlete, from a first run to an Olympic
final, toward your goals and toward healthy, strong, and fast. It adds
load as fast as you adapt, and teaches as it coaches: why each session is
in the plan, how to read effort, and how to eat and recover. Every formula
and range is a first estimate, replaced by your own numbers as soon as
your logs have them, and it never sorts you into a population band. It
says plainly where you stand against your goal, and builds the best plan
for what you choose.

## What Fitness Coach Can Reach

Fitness Coach's sandbox writes only its files folder and its own instructions
and skills, and reaches its hosted model through its proxy, which the
sandbox file opens to any public host. The file grants no program.

## Text Your Fitness Coach From a Cloud Box

Kept on a small box in your Google Cloud account and connected to a
Telegram bot of your own, Fitness Coach answers and checks in while your
computer is off. The box costs what Google charges for an `e2-small`
machine and its disk, and your model provider bills its calls.

### Make a Small Box and Move Fitness Coach There

Fitness Coach runs no program, so the smallest shared-core machine is enough.
Make the box first to choose its size, then [move](../../../../modules/agents/agent/docs/agents/move/README.md#which-box) the fitness coach to your one
box in that account, with its files, conversations, and model
API key.

```sh
lnk cloud connect gcp
lnk box create gcp --name gcp-1 --machine.gcp.size e2-small
lnk agent move --cloud gcp --agent fitness-coach
```

### Connect Telegram on the Box

Make a bot with BotFather, open a shell on the box, and connect the
fitness coach where it now runs, as [Telegram](../../../../interop/agents/connections/telegram/docs/agents/connections/telegram/README.md#connect-an-agent-on-a-box)
describes. Pairing happens on the box, so your computer never needs to
reach Telegram. Text the bot, and the fitness coach starts onboarding: your
goals, the days you train, and your time zone for its check-ins.

```sh
lnk box ssh gcp-1
```

## Make Fitness Coach Your Own

**Fitness Coach becomes your coach.** Your sport, your food, and the way you
like to be coached belong in Fitness Coach's skills and persona, so every change
makes Fitness Coach more yours.
Fitness Coach's tone is its `persona.md`, and its coaching principles and
athlete coaching rules are its `instruction.md`. A sport Fitness Coach doesn't cover is a
new skill, with its log added to the Home's `README.md` first, as
[Prepare an Agent](../../../../modules/agents/agent/docs/agents/share/worth-sharing.md) describes.
Teach Fitness Coach your sport, then share the fitness coach you made.

## Contribute Here

**A skill for a sport you know makes Fitness Coach better for everyone.**
Each sport Fitness Coach coaches is a skill in `agent/skills/`, with its
log described in the Home's `README.md`, and
[How Each Agent Is Kept](README.md#how-each-agent-is-kept) shows where
Fitness Coach's files live and how a release packs them. Send us the
skill for your sport.
