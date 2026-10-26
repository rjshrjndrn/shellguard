---
id: y8w8cqkh
slug: shellguard-in-rust-with-model-g
title: shellguard in Rust with model G
status: working
owner: rjshrjndrn
collaborators: [rjshrjndrn]
tags: []
steps: 1
spec_version: 2
created: 2026-10-26T21:57:49Z
updated: 2026-10-26T21:57:56Z
---

# y8w8cqkh · shellguard in Rust with model G

<!-- dolly:header -->
`working` · spec v2 · @rjshrjndrn · 1 step · updated 2026-10-26 21:57Z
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

