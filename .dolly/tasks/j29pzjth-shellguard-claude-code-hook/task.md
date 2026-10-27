---
id: j29pzjth
slug: shellguard-claude-code-hook
title: shellguard Claude Code hook
status: working
owner: rjshrjndrn
collaborators: [rjshrjndrn]
tags: []
steps: 0
spec_version: 1
created: 2026-10-25T11:27:05Z
updated: 2026-10-25T11:27:24Z
---

# j29pzjth · shellguard Claude Code hook

<!-- dolly:header -->
`working` · spec v1 · @rjshrjndrn · 0 steps · updated 2026-10-25 11:27Z
<!-- /dolly:header -->

## Spec

PreToolUse Bash hook for Claude Code reusing hooks/pi client+decide (Node, no Python client). dangerous -> ask with flagged parts; safe -> silent; daemon error -> ask + systemMessage; never allow. make hook-claude/unhook-claude installs to ~/.claude/hooks/shellguard and edits ~/.claude/settings.json with jq, idempotent, leaves other hooks alone.

## Success Criteria

- [ ] _TBD_

## Full Context

- full spec + every superseded version: `context/spec.md`
- full context of every step: `context/steps.md`
- planning interview, when the task was planned: `context/plan.md`

## Log

- `2026-10-25 11:27Z` @rjshrjndrn: status todo → working.

