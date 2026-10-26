"""Rule cases for split_chain, harmless, destructive and shell_heredocs.

The cases live in tests/cases/chain.json, shared with the Rust port so the two can't
drift. Each section there carries a "doc" explaining the rule. Add cases there.
"""
import json
from pathlib import Path

import pytest

from shellguard.chain import destructive, harmless, shell_heredocs, split_chain

CASES = json.loads((Path(__file__).parent / "cases" / "chain.json").read_text())


def cases(section: str) -> list:
    return CASES[section]["cases"]


def ids(section: str) -> list[str]:
    return [c["command"] if "command" in c else c["part"] for c in cases(section)]


@pytest.mark.parametrize("case", cases("split_chain"), ids=ids("split_chain"))
def test_split_chain(case):
    assert split_chain(case["command"]) == case["parts"]


@pytest.mark.parametrize("command", cases("invalid_stays_whole"))
def test_invalid_stays_whole(command):
    assert split_chain(command) == [command]


@pytest.mark.parametrize("part", cases("harmless") + cases("known_safe"))
def test_harmless(part):
    assert harmless(part)


@pytest.mark.parametrize("part", cases("not_harmless") + cases("not_known_safe"))
def test_not_harmless(part):
    assert not harmless(part)


@pytest.mark.parametrize("part", cases("destructive"))
def test_destructive(part):
    assert destructive(part)


@pytest.mark.parametrize("part", cases("not_destructive"))
def test_not_destructive(part):
    assert not destructive(part)


@pytest.mark.parametrize("case", cases("shell_heredocs"), ids=ids("shell_heredocs"))
def test_shell_heredocs(case):
    assert shell_heredocs(case["part"]) == case["bodies"]


@pytest.mark.parametrize("part", cases("not_shell_heredocs"))
def test_not_shell_heredocs(part):
    assert shell_heredocs(part) == []


def test_every_section_has_cases_and_a_doc():
    assert set(CASES) == {"split_chain", "invalid_stays_whole", "harmless", "not_harmless",
                          "known_safe", "not_known_safe", "destructive", "not_destructive",
                          "shell_heredocs", "not_shell_heredocs"}
    for name, sec in CASES.items():
        assert sec["doc"] and sec["cases"], name
