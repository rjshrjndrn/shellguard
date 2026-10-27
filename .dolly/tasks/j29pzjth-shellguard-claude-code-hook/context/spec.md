<!-- dolly spec · task j29pzjth -->
# Spec — shellguard Claude Code hook

**current: v1** · updated 2026-10-25T11:27:05Z by @rjshrjndrn

<!-- dolly:spec-current -->
<!-- v1 · 2026-10-25T11:27:05Z · @rjshrjndrn -->

PreToolUse Bash hook for Claude Code reusing hooks/pi client+decide (Node, no Python client). dangerous -> ask with flagged parts; safe -> silent; daemon error -> ask + systemMessage; never allow. make hook-claude/unhook-claude installs to ~/.claude/hooks/shellguard and edits ~/.claude/settings.json with jq, idempotent, leaves other hooks alone.
<!-- /dolly:spec-current -->

---

## Superseded versions

<!-- dolly:spec-history -->
_none — v1 is the first spec_
<!-- /dolly:spec-history -->
