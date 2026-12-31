# Readymade Models

**Readymade agents recommend a model level while owners choose the service.** A recommendation stays useful with an
OpenAI, Anthropic, OpenRouter, added-service, or computer model.

## Definition

Each included readymade's `Safe/Agents/<name>/agent.toml` sets
`behavior.model.level` to `low` or `medium`. The model table contains no
exact reasoning-model default and selects no service or maker. Other
agent behavior, thinking effort, tools, memory, connections, and sandbox
grants keep their existing values.

```toml
# Safe/Agents/vibe-coder/agent.toml
schema = 1

[behavior.model]
level = "medium"
thinking = "medium"
```

## Level Assignments

The assignments preserve the current small-model and larger-model split.
The levels `min`, `high`, and `max` are available to owners and custom agents, while the included
readymade recommendations currently need low and medium. The CTO sets `thinking` once for every service, never per provider.

| Archive | Agent | Recommended Level |
|---|---|---|
| Link Up | `link-up` | low |
| Vibe Coder | `vibe-coder` | medium |
| Personal Assistant | `personal-assistant` | low |
| Personal Finance | `personal-finance` | low |
| Fitness Coach | `fitness-coach` | low |
| Researcher | `researcher` | low |
| Investor | `investor` | medium |
| Hacker | `hacker` | medium |
| Executive Suite | `ceo`, `coo`, `cfo`, `cto`, `cmo`, `cdo` | medium |
| Newsroom | `editor`, `reporter`, `analyst` | low |
| Newsroom | `fact-checker` | medium |

## Archive Requirements

Each `archive.toml` lists `Model` in `needs` for the owner's model selection.
Concrete requirements such as Python, search credentials, toolchains,
and a browser retain their existing meaning. The release index
continues to derive requirements from archive metadata. Existing
readymade catalogue consumers must accept the neutral label and must
not create a second provider-specific requirement elsewhere.

## Definition Comments

Comments explain why a job benefits from its level. References to a
fixed Claude model and claims that every executive uses Sonnet are
replaced with the recommendation. Provider-specific thinking settings
may remain where they tune that provider, such as the CTO's Anthropic
thinking table. Shared thinking settings keep their existing semantics.

## Agent Examples

Vibe Coder recommends medium. Selecting OpenAI offers Terra and another
model choice before asking for a missing OpenAI credential. Personal
Assistant recommends low. Selecting OpenRouter offers Luna and Haiku
through that router, without choosing a maker automatically. Selecting
a computer model opens runtime discovery for either agent.

## Independent Model Uses

Reasoning-model selection does not change the provider of a separate
tool. Personal Assistant's existing voice transcription still has its
own OpenAI credential requirement when voice is used, and memory or
search can have independent requirements. The model picker explains
the selected reasoning model's credential only. Tool-specific setup
keeps those other requirements explicit in its own step.

## Existing Agents And Custom Archives

Already selected models keep their concrete IDs and credentials. The
change applies to newly distributed readymade definitions. An imported
custom archive or explicit user specification may still intentionally
name an exact model or service. Startup honors that choice and requests
only its missing inputs. Upgrading Local Link never replaces a saved
Anthropic model with an unrelated service.

## Validation And Documentation

The existing readymade specification test requires a valid level and
rejects included exact reasoning-model defaults or selected services.
Archive round trips and missing-input tests cover provider-neutral
requirements. The readymade guide, individual pages, archive READMEs,
and generated specifications explain the level and shared selection
flow. Existing model-switch and startup docs link to the shared
selection page instead of repeating the questions.
