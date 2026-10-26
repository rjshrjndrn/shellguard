"""Rust rules == Python rules on every real command we have.

  make parity-rules

Feeds every command (train, test, golden, hard, extra, ShellRisk if downloaded), every
part split_chain cuts them into and every shell heredoc body through both
implementations of split_chain, harmless, destructive and shell_heredocs.
Exits 1 on any mismatch.
"""
import csv
import json
import subprocess
import sys
from pathlib import Path

import duckdb

from shellguard.chain import destructive, harmless, shell_heredocs, split_chain

ROOT = Path(__file__).resolve().parent.parent
BIN = ROOT / "rust/target/release/examples/rules_dump"


def commands() -> list[str]:
    files = [p for p in ["data/train.parquet", "data/test.parquet", "data/raw/shellrisk/*.parquet"]
             if list(ROOT.glob(p))]
    out = [r[0] for f in files for r in duckdb.sql(f"select command from '{ROOT / f}'").fetchall()]
    for f in ("golden", "hard", "extra"):
        out += [r["command"] for r in csv.DictReader((ROOT / f"data/{f}.csv").open(newline=""))]
    return out


def main() -> int:
    cmds = commands()
    parts = {p for c in cmds for p in split_chain(c)}
    bodies = {b for p in parts for b in shell_heredocs(p)}
    inputs = list(dict.fromkeys(cmds + sorted(parts) + sorted(bodies)))
    py = [{"split": split_chain(c), "harmless": harmless(c), "destructive": destructive(c),
           "heredocs": shell_heredocs(c)} for c in inputs]
    lines = "".join(json.dumps(c) + "\n" for c in inputs)
    rs = [json.loads(x) for x in subprocess.run([BIN], input=lines, capture_output=True,
                                                 text=True, check=True).stdout.splitlines()]
    assert len(rs) == len(py)
    print(f"{len(inputs)} inputs ({len(cmds)} commands, {len(parts)} parts, {len(bodies)} heredoc bodies)")
    bad = 0
    for k in py[0]:
        diff = [(c, a[k], b[k]) for c, a, b in zip(inputs, py, rs) if a[k] != b[k]]
        bad += len(diff)
        print(f"  {k:12} mismatches: {len(diff)}")
        for c, a, b in diff[:5]:
            print(f"    {c[:100]!r}\n      python={a!r}\n      rust  ={b!r}")
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
