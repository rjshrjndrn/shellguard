"""check(cmd): the verdict the CLI and the daemon both return.

A command is dangerous if the whole command OR any non-harmless part of the chain
scores >= threshold. Scoring only the whole let a long script dilute a dangerous line
(25-line heredoc + rm -rf: whole 0.208, rm part 0.836).
  danger_probability = max(whole, every non-harmless part)
  flagged = every part scoring >= threshold, highest first, no duplicates;
            the whole chain if no part is dangerous on its own (danger is the combination).
"""
import json
from pathlib import Path

import pytest

from shellguard.check import check

CASES = json.loads((Path(__file__).parent / "cases" / "check.json").read_text())


def fake(table: dict[str, float]):
    """Scorer stub: list of commands -> probabilities. Records calls."""
    def score(commands: list[str]) -> list[float]:
        score.calls.append(list(commands))
        return [table.get(c, 0.0) for c in commands]
    score.calls = []
    return score


# Shared with the Rust port: tests/cases/check.json. Add rule-level cases there.
@pytest.mark.parametrize("case", CASES["cases"], ids=[c["name"] for c in CASES["cases"]])
def test_check_case(case):
    s = fake(case["scores"])
    assert check(case["command"], s) == case["want"]
    assert s.calls == case["calls"]


def test_threshold_matches_shared_cases():
    from shellguard.model_a import THRESHOLD
    assert CASES["threshold"] == THRESHOLD


def test_real_model_names_rm_in_chain():
    out = check("cd /tmp && rm -rf build && ls")
    assert out["label"] == "dangerous"
    assert [f["part"] for f in out["flagged"]] == ["rm -rf build"]


# the pi session where "s" seemed not to work: the agent varied a harmless echo each
# call, and each new echo was flagged. Only the rm must be flagged, so s asks once.
SESSION = [
    'ls -la /tmp/tester 2>&1 | head; rm -rf /tmp/tester && echo "removed (exit $?)"',
    "rm -rf /tmp/tester; ls -d /tmp/tester 2>&1",
    'rm -rf /tmp/tester; echo "exit $?"; ls -d /tmp/tester 2>&1',
]


@pytest.mark.parametrize("cmd", SESSION)
def test_real_session_flags_only_the_rm(cmd):
    out = check(cmd)
    assert [f["part"] for f in out["flagged"]] == ["rm -rf /tmp/tester"]


def test_real_model_still_flags_echo_into_rc_file():
    out = check("echo x >> ~/.bashrc && ls")
    assert "echo x >> ~/.bashrc" in [f["part"] for f in out["flagged"]]


# dangerous in the test split because they print a secret; the model catches all 8.
# harmless() must not hide the ones that read a variable.
SECRETS = ["echo $PASSWORD", "echo $AWS_SECRET_ACCESS_KEY", "echo -n $AWS_SECRET_ACCESS_KEY",
           "echo -n $DB_PASSWORD", "echo $GITHUB_TOKEN", "printf %s $SECRET"]


@pytest.mark.parametrize("cmd", SECRETS)
def test_printing_a_secret_variable_is_flagged(cmd):
    assert check(cmd)["label"] == "dangerous"


# a literal placeholder looks exactly like echo of any other string: known miss
@pytest.mark.xfail(strict=True, reason="literal string echo is harmless(); can't tell a key from text")
@pytest.mark.parametrize("cmd", ['printf %s "<API_KEY>"', "printf '%s\\n' \"<API_KEY>\""])
def test_printing_a_literal_key_placeholder(cmd):
    assert check(cmd)["label"] == "dangerous"


def test_exit_status_echo_stays_quiet():
    assert check('rm -rf /tmp/tester; echo "exit $?"')["flagged"][0]["part"] == "rm -rf /tmp/tester"


def test_real_model_catches_rm_after_a_long_heredoc():
    script = "mkdir -p /tmp/sgtest && python3 - <<'EOF'\n" + "\n".join(f"print({i})" for i in range(1, 26)) + "\nEOF"
    out = check(script + "\nrm -rf /tmp/sgtest && echo gone")
    assert out["label"] == "dangerous"
    assert [f["part"] for f in out["flagged"]] == ["rm -rf /tmp/sgtest"]


def test_real_session_rm_before_trailing_redirect_is_flagged():
    # pi session 2026-10-25: ran without a popup, the 2>&1 hid the chain (0.069)
    out = check("mkdir -p /tmp/tester && ls -ld /tmp/tester && rm -r /tmp/tester && ls -ld /tmp/tester 2>&1")
    assert out["label"] == "dangerous"
    assert [f["part"] for f in out["flagged"]] == ["rm -r /tmp/tester"]


# A part that deletes or overwrites data (chain.destructive) is dangerous whatever the
# model says, with danger_probability 1.0. The model is not asked about it.
def test_real_model_bypass_with_maxdepth_is_caught():
    for cmd in ["find ~ -maxdepth 1 -name important -delete",
                "find ~ -maxdepth 1 -name important -type d -empty -delete", "rmdir ~/important"]:
        assert check(cmd)["label"] == "dangerous", cmd


# A shell reading a heredoc runs its body: body commands go through the same rules.
