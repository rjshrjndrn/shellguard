"""scripts/install_model.sh: put model G where the Rust shellguard looks for it.

  scripts/install_model.sh [DEST]     DEST default ~/.local/share/shellguard/model-g

Source: $SHELLGUARD_MODEL_SRC (a directory, e.g. models/g) if set, else the Hugging Face
repo $SHELLGUARD_HF_REPO at a pinned revision. Every file is checked against the pinned
sha256; a mismatch leaves the old install untouched (download to a temp dir, then move).
"""
import hashlib
import os
import shutil
import subprocess
from pathlib import Path

import pytest

ROOT = Path(__file__).resolve().parents[1]
SCRIPT = ROOT / "scripts" / "install_model.sh"
FILES = ("g_asym.onnx", "tokenizer.json")


def run(dest, src, **env):
    e = {**os.environ, "SHELLGUARD_MODEL_SRC": str(src), **env}
    return subprocess.run([str(SCRIPT), str(dest)], env=e, capture_output=True, text=True, timeout=600)


@pytest.fixture
def fake_src(tmp_path):
    """A model dir whose files match the pinned hashes: the real one, linked."""
    src = tmp_path / "src"
    src.mkdir()
    real = ROOT / "models" / "g"
    if not all((real / f).exists() for f in FILES):
        pytest.skip("models/g not present")
    for f in FILES:
        os.symlink(real / f, src / f)
    return src


def test_installs_files_and_they_match_pins(tmp_path, fake_src):
    dest = tmp_path / "share" / "model-g"
    r = run(dest, fake_src)
    assert r.returncode == 0, r.stderr
    for f in FILES:
        assert (dest / f).is_file() and not (dest / f).is_symlink()
        assert (dest / f).read_bytes()[:64] == (fake_src / f).read_bytes()[:64]


def test_reinstall_is_a_noop_when_up_to_date(tmp_path, fake_src):
    dest = tmp_path / "m"
    assert run(dest, fake_src).returncode == 0
    ino = (dest / "g_asym.onnx").stat().st_ino
    r = run(dest, fake_src)
    assert r.returncode == 0 and "up to date" in r.stdout
    # same file: a running daemon must not see a "model changed"
    assert (dest / "g_asym.onnx").stat().st_ino == ino


def test_wrong_hash_fails_and_keeps_old_install(tmp_path, fake_src):
    dest = tmp_path / "m"
    assert run(dest, fake_src).returncode == 0
    bad = tmp_path / "bad"
    bad.mkdir()
    shutil.copy(fake_src / "tokenizer.json", bad / "tokenizer.json")
    (bad / "g_asym.onnx").write_bytes(b"not the model")
    (dest / "g_asym.onnx").unlink()  # force a reinstall attempt
    (dest / "g_asym.onnx").write_bytes(b"old")
    r = run(dest, bad)
    assert r.returncode != 0
    assert "sha256" in r.stderr
    assert (dest / "g_asym.onnx").read_bytes() == b"old"


def test_pins_are_the_files_in_models_g():
    pins = dict(line.split()[::-1] for line in (ROOT / "scripts" / "model_g.sha256").read_text().splitlines())
    assert set(pins) == set(FILES)
    for f in FILES:
        p = ROOT / "models" / "g" / f
        if p.exists():
            assert hashlib.sha256(p.read_bytes()).hexdigest() == pins[f]


def test_make_install_builds_rust_and_installs_model():
    r = subprocess.run(["make", "-n", "install"], cwd=ROOT, capture_output=True, text=True)
    assert "cargo install" in r.stdout and "--path rust" in r.stdout
    assert "install_model.sh" in r.stdout
    assert "uv tool install" not in r.stdout  # the Python CLI is retired
