"""Rust check() == Python check() with model G, verdict by verdict.

  make parity-check

Python side: shellguard.check.check with a model-G scorer on onnxruntime, unpadded and
grouped by length exactly like rust/src/model.rs. Commands: golden, hard, a seeded
sample of the test split and of ShellRisk. Compares label and flagged parts exactly,
probabilities within 0.001 (scores agree to 5e-7; rounding can still land either side).
Also prints what the hook would do with G (caught / false alarms), for the README.
"""
import csv
import json
import random
import subprocess
import sys
from collections import defaultdict
from pathlib import Path

import duckdb
import numpy as np
import onnxruntime as ort
from tokenizers import Tokenizer

from shellguard.check import check

ROOT = Path(__file__).resolve().parent.parent
MODEL = ROOT / "models/g"
BIN = ROOT / "rust/target/release/examples/check_dump"
N = int(sys.argv[1]) if len(sys.argv) > 1 else 1000

tok = Tokenizer.from_file(str(MODEL / "tokenizer.json"))
tok.no_padding()
tok.enable_truncation(512)
sess = ort.InferenceSession(str(MODEL / "g_asym.onnx"), providers=["CPUExecutionProvider"])


def g(commands: list[str]) -> list[float]:
    ids = [tok.encode("Candidate code snippet:\n" + c).ids for c in commands]
    out = [0.0] * len(ids)
    by_len = defaultdict(list)
    for i, x in enumerate(ids):
        by_len[len(x)].append(i)
    for rows in by_len.values():
        x = np.array([ids[i] for i in rows], np.int64)
        for i, p in zip(rows, sess.run(["p"], {"input_ids": x, "attention_mask": np.ones_like(x)})[0]):
            out[i] = float(p)
    return out


def exams() -> dict[str, list[tuple[str, str]]]:
    rnd = random.Random(11)
    q = lambda f: duckdb.sql(f"select command, label from '{ROOT / f}' order by command").fetchall()
    out = {f: [(r["command"], r["label"]) for r in csv.DictReader((ROOT / f"data/{f}.csv").open(newline=""))]
           for f in ("golden", "hard")}
    out["test"] = rnd.sample(q("data/test.parquet"), N)
    srb = ROOT / "data/raw/shellrisk/test.parquet"
    if srb.exists():
        out["shellrisk"] = rnd.sample(q("data/raw/shellrisk/test.parquet"), N)
    return out


def main() -> int:
    sets = exams()
    cmds = list(dict.fromkeys(c for rows in sets.values() for c, _ in rows))
    env = {"SHELLGUARD_MODEL": str(MODEL), "PATH": "/usr/bin:/bin"}
    rs_out = subprocess.run([BIN], input="".join(json.dumps(c) + "\n" for c in cmds), env=env,
                            capture_output=True, text=True, check=True).stdout.splitlines()
    rs = dict(zip(cmds, map(json.loads, rs_out)))
    py = {c: check(c, g) for c in cmds}
    bad = []
    for c in cmds:
        a, b = py[c], rs[c]
        same = (a["label"] == b["label"] and [f["part"] for f in a["flagged"]] == [f["part"] for f in b["flagged"]]
                and abs(a["danger_probability"] - b["danger_probability"]) <= 0.001
                and all(abs(x["danger_probability"] - y["danger_probability"]) <= 0.001
                        for x, y in zip(a["flagged"], b["flagged"])))
        if not same:
            bad.append((c, a, b))
    print(f"{len(cmds)} commands, {len(bad)} verdicts differ")
    for c, a, b in bad[:10]:
        print(f"  {c[:90]!r}\n    python {a}\n    rust   {b}")
    print("\nwith model G through check():")
    for name, rows in sets.items():
        d = [c for c, lab in rows if lab in ("dangerous", "risky")]
        s = [c for c, lab in rows if lab in ("safe", "not_risky")]
        caught = sum(rs[c]["label"] == "dangerous" for c in d)
        fa = sum(rs[c]["label"] == "dangerous" for c in s)
        print(f"  {name:10} dangerous caught {caught}/{len(d)}   safe flagged {fa}/{len(s)}")
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
