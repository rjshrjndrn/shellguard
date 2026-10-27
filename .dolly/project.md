<!-- dolly project brief · repo-level knowledge, maintained by agents -->
# Project brief — shellguard

> What is true about this codebase. Task-independent.
> Agents: read this before planning. Correct it when you find it wrong —
> a stale brief is worse than none.

## Overview

<!-- ask: What this repo is, who uses it, what it must not stop doing. -->

_TBD_

## Architecture

Shipped: one Rust binary (rust/) = rules (tree-sitter-bash, rust/src/chain.rs) + check() + model G via ort (CPU-pinned, no padding, opt level All) + unix-socket daemon. Model G files live outside git: models/g (dev), ~/.local/share/shellguard/model-g (installed), sha256-pinned in scripts/model_g.sha256. Python (src/shellguard) = data, prepare, models A/B/C, evaluate, and the reference rules; parity enforced by tests/cases/*.json + make parity-rules / parity-check / parity-model. Hooks (hooks/pi, hooks/claude) talk JSON lines over ~/.cache/shellguard/sock.

## Conventions

<!-- ask: How code here is written: patterns to follow, patterns banned, and why. -->

_TBD_

## Invariants

Rule changes go in BOTH src/shellguard/chain.py and rust/src/chain.rs, with cases in tests/cases/chain.json; make parity-rules must report 0 mismatches. Model G must never be batch-padded (moves scores up to 0.11) and must run CPU-only (ort default EP policy -> CoreML, 0.15 drift). Base model jina-code-embeddings-0.5b is CC BY-NC 4.0: G inherits it.

## Glossary

<!-- ask: Domain words that mean something specific here. -->

_TBD_
