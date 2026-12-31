# Fitness Coach

Fitness Coach is a readymade personal coach for running, cycling, swimming,
lifting, team sports, and everyday eating, which keeps a plan with you
and checks in on it. The full guide is [Fitness Coach](../../docs/agents/readymade/fitness-coach.md) in
Local Link's docs.

## Who Fitness Coach Is For

Fitness Coach is for anyone training toward a goal, from a first run to
an Olympic final, who wants a plan that fits their week and a fitness
coach who remembers. Fitness Coach keeps your history in
fixed files in its files folder, CSV logs that open in any spreadsheet,
and writes only what you said or what a skill computed from it. Fitness Coach coaches
you as an athlete: it says plainly where you stand, builds the best plan
for what you choose, and teaches you why each session is there.

## What Fitness Coach Comes With

Fitness Coach runs on Link Harness and stays awake, so its schedules fire
without you. It recommends a low intelligence model. You choose the model service at its first start. Its persona is calm, upbeat, and
straight, and expects effort.

- **Tools:** file for its logs, plans, and profile, and scheduler for its evening check-ins and Sunday review.
- **Skills:** `onboard`, `log-endurance`, `log-lift`, `log-team-session`, `log-food`, `log-body`, `plan-week`, `plan-endurance-block`, `plan-strength`, `team-sport`, `nutrition-targets`, `weekly-review`, and `check-in`.
- **Reference foods:** a table of common foods per 100 g beside `log-food`, rounded from USDA FoodData Central.

## Bring Fitness Coach In

`lnk agent create fitness-coach --from fitness-coach`
reads `link-fitness-coach.tar.gz` from Local Link's
[latest release](https://github.com/so-local/link-agents/releases/latest),
checks it against the release's signature, imports it, and starts it.
To bring it in from its archive file instead, download it and import it.
Import checks the whole
archive, asks whether to keep the name `fitness-coach`, and places the agent in
`~/Link/Agents/fitness-coach/`, with its settings in `~/Link/Safe/Agents/fitness-coach/`.
Nothing is installed, connected, or started until you say so.

```sh
lnk archive import link-fitness-coach.tar.gz
```

From a checkout of Local Link's repository, pack this folder as the
release does, then import `~/Link/Archive/fitness-coach.tar.gz`.

```sh
lnk archive export --from agents/readymade/fitness-coach
```

## Start Fitness Coach and Chat

Start Fitness Coach and say hello. The first conversation is onboarding: your
goals, the days you train, your limits, how you eat, and your time zone,
after which Fitness Coach creates its check-in schedules. Then log what you do
in your own words, such as `Ran 10 km easy in 58 minutes`. Connect
Telegram or another app to text Fitness Coach from your phone.

```sh
lnk agent create fitness-coach --from fitness-coach
lnk agent chat --agent fitness-coach
lnk agent connect --agent fitness-coach telegram
lnk agent connect --agent fitness-coach slack
lnk agent connect --agent fitness-coach discord
lnk agent connect --agent fitness-coach signal
```

## What Fitness Coach Can Reach

Fitness Coach's sandbox writes only its files folder and its own instructions
and skills, and reaches its hosted model through its proxy. Fitness Coach runs
no program and needs only its model, so its hosts can shrink to its
provider's API.

```toml
# ~/Link/Safe/Agents/fitness-coach/sandbox.toml
schema = 1

[files]
write = [".", "instructions", "skills"]

[internet]
hosts = ["*"]
```

```sh
lnk agent permission remove --agent fitness-coach --internet.hosts '*'
lnk agent permission add --agent fitness-coach --internet.hosts api.anthropic.com
```


## Make Fitness Coach Your Own

**Fitness Coach becomes your coach.** An imported agent is yours. Edit its standing instructions in
`~/Link/Agents/fitness-coach/agent/instructions/instruction.md`, or ask the agent
to, since its sandbox writes them. Add or remove skills and tools, and
change one key of its specification with a field flag on
`lnk agent start`, which the agent keeps.

```sh
lnk agent skill list --agent fitness-coach
lnk agent tool add memory --agent fitness-coach
lnk agent spec show fitness-coach
```

Fitness Coach's tone is its `persona.md`, and a new sport is a new skill, with its log added to the Home's `README.md` first.
[Make an Agent Your Own](../../docs/agents/readymade/README.md#make-an-agent-your-own)
covers each change, and
[Export Your Agent](../../../modules/agents/agent/docs/agents/share/export.md)
shows how to export your version for others.

## This Folder

This folder is an archive kept as a folder. `archive.toml` names the
agent and lays out its folders: `Agents/fitness-coach/` holds its instructions,
skills, and Home, and `Safe/Agents/fitness-coach/` holds its `agent.toml` and
`sandbox.toml`. This README and the license files, `LICENSE-MIT` and
`LICENSE-APACHE`, sit beside `archive.toml`, travel in the released
archive, and are left out on import, so the agent's files stay
exactly what the archive names. The Home starts blank, with headings and
empty fields only, and fills as you talk to the agent.
