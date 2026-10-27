<!-- dolly steps · task y8w8cqkh · append-only, newest at the bottom -->
# Full step context — shellguard in Rust with model G

Short summaries live in `../task.md`. Each entry below is the full context of one step:
decisions and why, options rejected, gotchas, snippets, what to do next.

<!-- dolly:step 0001 -->
## 0001 · 2026-10-26T21:57:56Z · @rjshrjndrn

- task status: working
- files: `models/g/SHA256SUMS`

Copied from /tmp/ft (wiped on reboot) to models/g/ (gitignored):
- g_asym.onnx (318 MB) — shipping model: merged LoRA + last-token pool + head -> P(dangerous); asym 4-bit
- tokenizer.json (11 MB) — HF tokenizer, left padding
- lora/ (34 MB adapter) + head.pt — source of truth; regen fp32 via scratch/export.py, then asym quant recipe in scratch/variants.py
- scratch/ — throwaway scripts + logs (finetune.py, export.py, variants.py, longfix.py = 512-token fix, bench.py) — inputs for subtask 2
- SHA256SUMS
Not kept: g_fp32.onnx (2 GB, regen from lora in minutes), rejected quant variants.
Input prefix: "Candidate code snippet:\n<cmd>"; base jinaai/jina-code-embeddings-0.5b.
<!-- /dolly:step 0001 -->

<!-- dolly:step 0002 -->
## 0002 · 2026-10-26T22:03:12Z · @rjshrjndrn

- task status: working
- files: `data/hard.csv`, `tests/test_hard_data.py`, `tests/test_evaluate.py`

Per-row (A raw/G raw): exfil python A 0.16->G 0.99 raw; long bash safe script A check flags the for-loop part 0.52, G 0.03. Remaining G false alarms: S1 cat > .env.example (G 0.99, probably learned .env writes = secrets), S6 cat > cleanup.sh (G 0.61, body has rm -rf). Option: rule that a non-startup-file cat/tee sink is text, not code. User approved labels as drafted.
<!-- /dolly:step 0002 -->

<!-- dolly:step 0004 -->
## 0004 · 2026-10-26T22:11:53Z · @rjshrjndrn

- task status: working
- files: `tests/cases/chain.json`, `tests/test_chain.py`, `rust/src/chain.rs`, `rust/tests/chain_cases.rs`, `Makefile`

Harness collects all failures per section (catch_unwind, panic hook muted). tree-sitter 0.26 (py binding 0.26.0) + tree-sitter-bash =0.25.1. check()-level tests (test_check.py) still Python-only with fake scorers: port to JSON in step 6 together with check(). ort 2.0.0-rc.15 is current; default features download onnxruntime binaries + copy-dylibs.
<!-- /dolly:step 0004 -->

<!-- dolly:step 0005 -->
## 0005 · 2026-10-26T22:23:38Z · @rjshrjndrn

- task status: working
- files: `rust/src/chain.rs`, `rust/src/shlex.rs`, `rust/tests/chain_cases.rs`, `rust/examples/rules_dump.rs`, `scripts/parity_rules.py`, `Makefile`

Rust rules port (rust/src/chain.rs) = line-for-line port of src/shellguard/chain.py.
- shlex.rs: "".join(shlex.split(s)) equivalent (posix, no comments); None where Python raises.
- Parser in thread_local (tree-sitter Parser is !Sync).
- Proof: 330 shared cases + make parity-rules: 77,550 inputs, 0 mismatches on all 4 fns.
- Mutation check: "reset" => false breaks exactly the 3 git reset --hard cases.
- Harness gotcha: muted panic hook hid the final assert message; now restored before assert.
- Accident: `git checkout src/chain.rs` reverted the uncommitted port; rewrote from context. Don't use checkout to undo a mutation test; copy to /tmp first.
- ShellRisk parquet copied /tmp/srb -> data/raw/shellrisk/ (gitignored) so parity + eval survive reboot.
- Only 62 heredoc bodies in real data: heredoc parity rests mostly on shared cases.
Next: step 5, G inference in Rust (ort 2.0.0-rc.15 + tokenizers), parity vs Python ONNX within 1e-3.
<!-- /dolly:step 0005 -->

<!-- dolly:step 0006 -->
## 0006 · 2026-10-26T22:29:27Z · @rjshrjndrn

- task status: working
- files: `src/shellguard/chain.py`, `rust/src/chain.rs`, `tests/cases/chain.json`, `rust/tests/chain_cases.rs`

Rule `_text_into_file` / `text_into_file`, inside harmless(): cat > f / cat >> f / cat <<EOF > f / tee [-a] f with a heredoc.
Blocks: target non-literal ($VAR, {}), absolute (except /tmp/), ~, .. segments, RUNS_LATER (shell rc, .envrc, .git/, .mcp.json, .claude/ .cursor/ .vscode/ .pi/ .husky/ .github/workflows/, AGENTS.md, CLAUDE.md), SECRET_PATH unless template suffix (.example/.sample/.template/.dist), $( ) in unquoted body, other redirects (2>, &>, <<<), piping (| sh), cat with args, tee with >1 file.
Known gap: `cd ~ && cat > .bashrc <<EOF` -> relative path in a startup dir passes (chain parts judged alone). Model still scores the whole chain.
Data: 11 real parts newly harmless; dataset labels 'cat > notes.md <<EOF #!/bin/sh' both safe and dangerous (noise). .mcp.json case came from data.
Harness bug found by mutation testing: global panic hook raced across parallel tests, hiding failure listings. Fixed by not touching the hook. Mutation re-verified: reset->false shows 3 cases, mcp removed shows 1.
Hard heredoc rows: check(G) 14/14 (was 12), check(A) 12/14 (S4 psql select, S5 long script).
<!-- /dolly:step 0006 -->

<!-- dolly:step 0007 -->
## 0007 · 2026-10-27T00:20:37Z · @rjshrjndrn

- task status: working
- files: `rust/src/model.rs`, `rust/tests/model_g.rs`, `scripts/model_g_fixture.py`, `tests/cases/model_g.json`, `Makefile`

rust/src/model.rs: ModelG::load(dir) / token_count / score(&[&str]) -> Vec<f32>.
- tokenizers 0.22 (no default features, fancy-regex) — token ids identical to Python on all 975.
- ort =2.0.0-rc.15, default features (download-binaries: static libonnxruntime 1.31.0, same version as Python wheel).
- ROOT CAUSE of 0.15 drift: ort SessionBuilder::new sets SessionOptionsSetEpSelectionPolicy(MaxEfficiency) (api-22+), which on macOS partitions nodes to CoreML ("Unable to serialize model as it contains compiled nodes"). Fix: .with_auto_device(AutoDevicePolicy::PreferCPU). Proven: same drift with Python's own dylib via load-dynamic, so not the binary. Also 2x faster (49 s vs 110 s for 975 singles).
- Optimization level must be All (= Python default); Disable/Level1 drift up to 0.09 on this 4-bit graph. Set explicitly.
- One ort Environment per process -> static LazyLock ENV.
- Padding: left-pad batches drift up to 0.11 even in Python (143/975 > 1e-3, 1 flip @0.5). Rust groups by token length, no padding at all. Python check() still left-pads (model_a path irrelevant now; G Python scoring in scratch only).
- Fixture tests/cases/model_g.json (scripts/model_g_fixture.py, seeded): 975 cases, model sha256 pinned; 5 synthetic > 512 tokens (no real command passes 507).
- Test perf: 5 parallel tests x own model starved CPU for 15+ min -> shared Mutex model, every 5th case (20 s), SG_ALL=1 for all (96 s). Debug build too slow for inference -> make test uses --release.
Next: step 6 — check() + CLI + daemon in Rust, check() tests to JSON.
<!-- /dolly:step 0007 -->

<!-- dolly:step 0008 -->
## 0008 · 2026-10-27T00:39:51Z · @rjshrjndrn

- task status: working
- files: `rust/src/check.rs`, `rust/src/daemon.rs`, `rust/src/main.rs`, `tests/cases/check.json`, `scripts/parity_check.py`

Rust: check.rs (Scorer trait, Verdict, THRESHOLD 0.35), daemon.rs (serve(sock, Options, load) -> reason), main.rs (CLI).
- Daemon binds socket BEFORE loading the model; requests block on the scorer mutex until loaded (Python did the same via lock). Load failure -> reason "model failed to load: ..." and socket removed.
- Model dir: $SHELLGUARD_MODEL else $XDG_DATA_HOME|~/.local/share /shellguard/model-g. Watches g_asym.onnx for "model changed".
- CLI exit 3 = cannot check (new; Python never had a missing model case). Hooks: daemon error -> "failed" path already handled in TS.
- serde_json preserve_order: key order matches Python json.dumps (command,label,danger_probability,flagged); TS doesn't care but tested.
- round3 via format!("{:.3}") of f64(x) — Python round() on a float64 of the f32 score; parity_check allows 1e-3 on probs, labels/parts exact.
- Parity: 2,133 cmds (golden, hard, 1000 test, 1000 ShellRisk) 0 diffs. G through check(): golden 25/25 caught, 5/23 FA; hard 56/56, 7/29 FA; test 542/552, 46/448; ShellRisk 27/40 risky, 196/960 benign flagged (~20%).
- Warm round trip: 0.08 ms rule-only, 18 ms model (npm install left-pad).
Next: step 7 — install path (make hook-pi -> Rust binary + model download), HF publish, measure, README, retire Python CLI.
<!-- /dolly:step 0008 -->

<!-- dolly:step 0009 -->
## 0009 · 2026-10-27T01:13:10Z · @rjshrjndrn

- task status: working
- files: `Makefile`, `scripts/install_model.sh`, `scripts/model_g.sha256`, `rust/src/daemon.rs`, `hooks/pi/client.ts`, `README.md`

Shipped path: make install = cargo install --path rust --root ~/.local + scripts/install_model.sh (models/g if present, else HF $SHELLGUARD_HF_REPO default rjshrjndrn/shellguard-model-g @ main; sha256 pins in scripts/model_g.sha256; temp dir + move; up-to-date = untouched so daemon doesn't restart).
Python CLI/daemon removed (refactor!). Hook tests (pi client, claude hook) now spawn rust/target/release/shellguard with SHELLGUARD_MODEL=models/g.
Bugs found by running the real hook: (1) daemon bound socket before model load -> client 1 s request timeout on first check; fixed: load then bind (test socket_appears_only_after_the_model_is_loaded). (2) long chains: 30 lines 1.25 s, 120 lines 4 s (each distinct part length = one model run) -> client default timeout 1 s -> 8 s (< Claude 10 s hook timeout).
Measured (M1): binary 32 MB static ort; model dir 314 MB; cold CLI rules 0.02 s/9 MB, model 1.3 s/844 MB; daemon spawn+load via hook 1.8 s; warm rules 0.1-0.3 ms; warm model p50 42 / p90 99 / p99 189 ms (300 ShellRisk); daemon RSS ~730 MB.
Live hooks reinstalled (make hook-pi, make hook-claude) -> Rust daemon.
NOT DONE: HF publish. Not logged in (no token). BLOCKER/decision: base jinaai/jina-code-embeddings-0.5b is CC BY-NC 4.0 -> G is a derivative: must be published under CC BY-NC 4.0 with attribution, no commercial use. HF repo name in install_model.sh is a guess.
Open: perf of long scripts (could batch padded with right attention? no — padding moves scores; could cap parts scored / reuse), memory 730 MB, step-2 training recipe as make target.
<!-- /dolly:step 0009 -->
