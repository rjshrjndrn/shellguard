<!-- dolly spec · task y8w8cqkh -->
# Spec — shellguard in Rust with model G

**current: v2** · updated 2026-10-26T21:57:56Z by @rjshrjndrn · superseded versions are kept at the bottom of this file

<!-- dolly:spec-current -->
<!-- v2 · 2026-10-26T21:57:56Z · @rjshrjndrn -->

# shellguard in Rust with model G

## Target
pi hook (TS, unchanged) --socket--> shellguard (one Rust binary)
  - rules: split, safe list, destructive, git, heredoc (tree-sitter-bash)
  - G: g_asym.onnx via ort, 512-token window
  - tokenizer: HF tokenizers crate
  - CLI + daemon, same socket protocol
Python stays for training/eval only (make train / make eval).

## Decisions (user, 2026-10-26)
1. Model A dropped. Ship G + rules only.
2. Model artifact published to Hugging Face, downloaded on install.
3. Python CLI removed once Rust reaches parity; Python kept for training/eval.
4. Subtasks 0-7 approved.

## Subtasks (one commit each, tests first)
0. Save artifacts from /tmp/ft to models/g/ (gitignored).
1. ~10 heredoc exam cases in golden/hard; user approves labels.
2. src/shellguard/model_g.py: finetune, export, asym 4-bit quant, 512-token scoring. make train MODEL=model_g + make eval reproduce measured numbers.
3. rust/ crate + shared JSON test cases run by both Python and Rust.
4. Rules in Rust passing shared cases.
5. G inference in Rust: scores within 1e-3 of Python ONNX on ~1000 commands.
6. check(), CLI, daemon in Rust: same JSON/exit codes; verdict parity on golden, hard, test split, ShellRisk.
7. Switch over: make hook-pi installs Rust binary; measure size, cold start, per-command latency, RSS; update README. Publish model to HF.
<!-- /dolly:spec-current -->

---

## Superseded versions

<!-- dolly:spec-history -->
## v1 — 2026-10-26T21:57:49Z · @rjshrjndrn

> superseded by v2: attach full plan + user decisions

Port shellguard to one Rust binary: rules (tree-sitter-bash) + fine-tuned jina-code G (asym 4-bit ONNX, 512 tok) via ort. Same socket protocol so pi hook unchanged. Drop model A; model on Hugging Face; Python CLI removed at parity, Python kept for train/eval.
<!-- /dolly:spec-history -->
