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
