---
id: y8w8cqkh
slug: shellguard-in-rust-with-model-g
title: shellguard in Rust with model G
status: validating
owner: rjshrjndrn
collaborators: [rjshrjndrn]
tags: []
steps: 9
spec_version: 2
created: 2026-10-26T21:57:49Z
updated: 2026-10-27T01:13:10Z
---

# y8w8cqkh · shellguard in Rust with model G

<!-- dolly:header -->
`validating` · spec v2 · @rjshrjndrn · 9 steps · updated 2026-10-27 01:13Z
<!-- /dolly:header -->

## Spec

Port shellguard to one Rust binary: rules (tree-sitter-bash) + fine-tuned jina-code G (asym 4-bit ONNX, 512 tok) via ort. Same socket protocol so pi hook unchanged. Drop model A; model on Hugging Face; Python CLI removed at parity, Python kept for train/eval.

## Success Criteria

- [ ] _TBD_

## Full Context

- full spec + every superseded version: `context/spec.md`
- full context of every step: `context/steps.md`
- planning interview, when the task was planned: `context/plan.md`

## Log

- `2026-10-26 21:57Z` @rjshrjndrn: spec → v2. attach full plan + user decisions
  previous version kept in `spec.md`
- `2026-10-26 21:57Z` @rjshrjndrn: status todo → working.
- `2026-10-26 21:57Z` @rjshrjndrn: Model G artifacts saved to models/g/ (onnx, tokenizer, lora, head, scratch recipes, checksums); /tmp/ft no longer a single point of failure.
  files: `models/g/SHA256SUMS` · full: `steps.md#0001`
- `2026-10-26 22:03Z` @rjshrjndrn: Hard exam gains 14 heredoc rows (8/6, two ~150-token scripts). check(A) 10/14, check(G-512) 12/14; both still flag cat > .env.example and cat > cleanup.sh.
  files: `data/hard.csv`, `tests/test_hard_data.py`, `tests/test_evaluate.py` · full: `steps.md#0002`
- `2026-10-26 22:08Z` @rjshrjndrn: Subtask 2 (repo training pipeline) deferred: G is already trained, recipe only matters at next retrain; scratch scripts kept in models/g/scratch.
- `2026-10-26 22:11Z` @rjshrjndrn: Rule cases (330) now in tests/cases/chain.json, read by pytest and by rust/tests/chain_cases.rs; Rust crate stubbed, all 330 red, make test-rust.
  files: `tests/cases/chain.json`, `tests/test_chain.py`, `rust/src/chain.rs`, `rust/tests/chain_cases.rs`, `Makefile` · full: `steps.md#0004`
- `2026-10-26 22:23Z` @rjshrjndrn: Rules ported to Rust; 330 shared cases + 77,550 real inputs (incl. ShellRisk, parts, heredoc bodies) give 0 mismatches vs Python. make test runs cargo too.
  files: `rust/src/chain.rs`, `rust/src/shlex.rs`, `rust/tests/chain_cases.rs`, `rust/examples/rules_dump.rs`, `scripts/parity_rules.py`, `Makefile` · full: `steps.md#0005`
- `2026-10-26 22:29Z` @rjshrjndrn: Heredoc-into-plain-file rule (both langs): cat/tee to a project or /tmp file is text; startup/agent/CI/secret targets still flagged. check(G) 14/14 on heredoc exam. Fixed harness race that hid Rust failures.
  files: `src/shellguard/chain.py`, `rust/src/chain.rs`, `tests/cases/chain.json`, `rust/tests/chain_cases.rs` · full: `steps.md#0006`
- `2026-10-27 00:20Z` @rjshrjndrn: Model G runs in Rust (ort + tokenizers); 975 fixture scores match Python within 5e-7. Root cause of 0.15 drift: ort's default EP policy sent nodes to CoreML; pinned to CPU. No padding: batches group equal lengths.
  files: `rust/src/model.rs`, `rust/tests/model_g.rs`, `scripts/model_g_fixture.py`, `tests/cases/model_g.json`, `Makefile` · full: `steps.md#0007`
- `2026-10-27 00:39Z` @rjshrjndrn: check(), CLI and daemon in Rust: 28 shared check cases, 15 daemon + 10 CLI tests mirroring Python, 0 verdict diffs on 2,133 commands with G. Warm round trip 0.08 ms (rules) / 18 ms (model).
  files: `rust/src/check.rs`, `rust/src/daemon.rs`, `rust/src/main.rs`, `tests/cases/check.json`, `scripts/parity_check.py` · full: `steps.md#0008`
- `2026-10-27 01:13Z` @rjshrjndrn: Rust CLI+model installed by make install; Python CLI/daemon retired; hooks reinstalled and run the Rust daemon. Real-hook run found and fixed: socket-before-load timeout, 1 s timeout too short for long scripts (now 8 s). HF publish blocked: no login, and base model is CC BY-NC 4.0.
  files: `Makefile`, `scripts/install_model.sh`, `scripts/model_g.sha256`, `rust/src/daemon.rs`, `hooks/pi/client.ts`, `README.md` · full: `steps.md#0009`
- `2026-10-27 01:13Z` @rjshrjndrn: status working → validating. Decide HF publishing given CC BY-NC 4.0 base model (+ repo name, login). Try the pi/Claude hooks in a real session: first command ~1.8 s, then ~40 ms.

