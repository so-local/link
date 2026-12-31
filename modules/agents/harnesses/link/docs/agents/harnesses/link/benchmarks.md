# Harness Benchmarks

Link Harness uses less memory and processor time per message than Claude
Code, Codex, DeepSeek, OpenClaw, and Hermes run on their own. Claude Code,
Codex, and DeepSeek use less processor time than Link Harness while idle.

## What You Can Conclude

Link Harness is the lightest of the six while it works. The gap is wide
beside OpenClaw and Hermes, and small beside Claude Code, Codex, and
DeepSeek. With one agent on a laptop, you're unlikely to notice that small
gap, because waiting for the model takes far longer.

### When the Difference Matters

Memory adds up when you run several agents, or one on a small box. An idle
OpenClaw takes about eleven times the memory of an idle Link Harness, and an
idle Hermes about five times. If your agent mostly sits idle and you count
processor time, Claude Code, Codex, and DeepSeek use less.

### What to Choose By

These numbers don't say which harness gives better answers, and nothing here
measures that. Choose by the tools and habits you like, then use the numbers
to break a tie. [Compare Harnesses](../../../../../../../../interop/agents/harnesses/docs/agents/harnesses/adapters/compare.md)
covers what each one can do.

## Link Harness Beside Each Harness Alone

Link Harness ran inside its Link sandbox. Every other harness ran without
Local Link and without a sandbox, installed from its maker's release.
Lower is better in every row.

| Metric | Link Harness | Claude Code | Codex | DeepSeek | OpenClaw | Hermes |
|---|---:|---:|---:|---:|---:|---:|
| First answer | 1.17 s | 1.44 s | not compared | not compared | 31.29 s | 14.61 s |
| Time added per message | 16 ms | 29 ms | 58 ms | 33 ms | 488 ms | 431 ms |
| Idle memory | 138 MB | 258 MB | 249 MB | 162 MB | 1,509 MB | 654 MB |
| Memory in a turn | 142 MB | 317 MB | 263 MB | 182 MB | 1,756 MB | 661 MB |
| CPU per message | 22 core ms | 157 core ms | 77 core ms | 56 core ms | 976 core ms | 476 core ms |
| Installed size | 181 MB | 652 MB | 714 MB | 1,026 MB | 1,221 MB | 3,018 MB |
| Idle CPU | 10.2 core s/hour | 3.3 core s/hour | 2.1 core s/hour | 7.8 core s/hour | 29.2 core s/hour | 44.0 core s/hour |

## How Many Times Less

Each multiple compares Link Harness with the harness named in its column
and rounds down. A multiple says "more" where Link Harness costs more, and
"no difference" means the two ranges of rounds overlap.

| Metric | Claude Code | Codex | DeepSeek | OpenClaw | Hermes |
|---|---|---|---|---|---|
| First answer | no difference | not compared | not compared | 26.8 times less | 12.5 times less |
| Time added per message | 1.7 times less | 3.5 times less | 1.9 times less | 29.8 times less | 26.3 times less |
| Idle memory | 1.8 times less | 1.8 times less | 1.1 times less | 10.9 times less | 4.7 times less |
| Memory in a turn | 2.2 times less | 1.8 times less | 1.2 times less | 12.3 times less | 4.6 times less |
| CPU per message | 7.1 times less | 3.4 times less | 2.5 times less | 44 times less | 21.4 times less |
| Installed size | 3.6 times less | 3.9 times less | 5.6 times less | 6.7 times less | 16.6 times less |
| Idle CPU | 3.1 times more | 4.9 times more | 1.3 times more | 2.8 times less | 4.3 times less |

## What Each Harness Tells the Model

Token counts show how a harness is designed, not how fast it is. Before
your first word, each harness sends the model its own instructions and a
description of every tool it offers. Link Harness adds no instructions of
its own and offers 4 tools. You pay for these tokens, and the prompt cache
lowers the price of later ones.

| Harness on Its Own | Tools Offered | Tokens, First Message | Tokens, Later Message |
|---|---:|---:|---:|
| Link Harness | 4 | 1,171 | 1,344 |
| Claude Code | 12 | 14,694 | 14,975 |
| Codex | 3 | 13,552 | 14,049 |
| DeepSeek | 23 | 6,366 | not comparable |
| OpenClaw | 19 | 12,499 | 13,389 |
| Hermes | 19 | 11,084 | 10,862 |

## What Local Link Adds to Each Harness

Local Link can run all five other harnesses, each inside a sandbox. Each
cell shows the change from the harness on its own to the same harness in
Link's sandbox. A plus sign means the harness costs more in Link.

| Metric | Claude Code | Codex | DeepSeek | OpenClaw | Hermes |
|---|---|---|---|---|---|
| First answer | +1.62 s | not compared | not compared | +3.65 s | no difference |
| Time added per message | +11 ms | +11 ms | +15 ms | no difference | -80 ms |
| Idle memory | +138 MB | +141 MB | +152 MB | +415 MB | +85 MB |
| Memory in a turn | +142 MB | +142 MB | +147 MB | +446 MB | +92 MB |
| CPU per message | no difference | +15 core ms | +10 core ms | no difference | -70 core ms |
| Installed size | +196 MB | +196 MB | +202 MB | +214 MB | +1,316 MB |
| Idle CPU | +5.6 core s/hour | +6.9 core s/hour | +9.3 core s/hour | +124.0 core s/hour | +7.3 core s/hour |

## What Each Metric Measures

Every metric counts all the processes a harness runs. First answer runs
from the start of the harness to its first whole answer. Time added per
message is a message's time less the model's time. Memory is the
proportional set size (PSS), which counts shared memory once. CPU per
message leaves out the idle rate. Installed size for Link Harness includes
the 145 MB of Local Link programs that all agents on a computer share.
Tokens are the bytes of every request that one short message led to,
divided by four.

## Conditions

Every number is the median of 7 rounds on one Google Cloud
`n2-standard-4` machine. A stand-in answered every message after half a
second, so no real model was called. Telemetry, update checks, and reports
were off in every harness.

| Setting | Recorded Value |
|---|---|
| Measurement date | `2026-12-25` |
| Processor | 4 CPUs, x86_64 |
| Memory | 17 GB |
| Operating system | Ubuntu 24.04, Linux 7.0 |
| Local Link | Release build of commit `e8070f2ad` |
| Claude Code | Adapter 0.119.2, Claude Agent SDK 0.3.355 |
| Codex | 0.179.0, adapter 2.17.0 |
| DeepSeek | 0.3.0 release candidate 4 |
| OpenClaw | 2026.12.18 |
| Hermes | 1.0.6 |
| Model | `claude-haiku-5-5`, and `gpt-6-luna` for Codex |

## How Each Harness Ran

Each harness on its own was driven over the Agent Client Protocol (ACP).
Claude Code and Codex ran through the adapters that the ACP project
publishes, never through their terminal interfaces.

## What the Benchmarks Leave Out

The benchmarks measure no real model's speed and no answer's quality. The
test machine blocked every server outside it, and Codex and DeepSeek on
their own can wait on servers they can't reach, so their first answers
aren't compared. The block may lengthen the other harnesses' starts too.

### Later Messages in DeepSeek

DeepSeek on its own sends only the new message and lets the provider keep
the rest of the conversation, so its later messages can't be compared by
size. Codex's later messages varied between rounds from 14,047 to 25,830
tokens.

## Independence

Local Link is an independent project. Anthropic, OpenAI, DeepSeek,
OpenClaw, and Nous Research don't sponsor or endorse it, and their names
belong to them.
