#!/bin/sh
# Install model G where the Rust shellguard looks for it.
#
#   scripts/install_model.sh [DEST]      DEST default: ~/.local/share/shellguard/model-g
#
#   $SHELLGUARD_MODEL_SRC set ──▶ copy from that directory (e.g. models/g after training)
#   else                      ──▶ download from Hugging Face $SHELLGUARD_HF_REPO @ $SHELLGUARD_HF_REV
#
# Every file must match scripts/model_g.sha256. Files land in a temp dir next to DEST and
# are moved in only when all of them check out, so a failed or partial download never
# replaces a working model. Already up to date: nothing is touched (a running daemon
# watches g_asym.onnx and would restart on any change).
set -eu
HERE=$(cd "$(dirname "$0")" && pwd)
PINS="$HERE/model_g.sha256"
DEST=${1:-${XDG_DATA_HOME:-$HOME/.local/share}/shellguard/model-g}
REPO=${SHELLGUARD_HF_REPO:-rjshrjndrn/shellguard-model-g}
REV=${SHELLGUARD_HF_REV:-main}

ok() { [ -f "$1/$2" ] && [ "$(shasum -a 256 "$1/$2" | cut -d' ' -f1)" = "$3" ]; }

current=1
while read -r sum name; do ok "$DEST" "$name" "$sum" || current=0; done < "$PINS"
if [ "$current" = 1 ]; then echo "model G up to date in $DEST"; exit 0; fi

mkdir -p "$(dirname "$DEST")"
TMP=$(mktemp -d "$(dirname "$DEST")/.model-g.XXXXXX")
trap 'rm -rf "$TMP"' EXIT
while read -r sum name; do
  if [ -n "${SHELLGUARD_MODEL_SRC:-}" ]; then
    cp -L "$SHELLGUARD_MODEL_SRC/$name" "$TMP/$name"
  else
    echo "downloading $name from huggingface.co/$REPO ($REV)"
    curl -fL --retry 3 -o "$TMP/$name" "https://huggingface.co/$REPO/resolve/$REV/$name"
  fi
  ok "$TMP" "$name" "$sum" || { echo "install_model: $name: sha256 mismatch (want $sum)" >&2; exit 1; }
done < "$PINS"
mkdir -p "$DEST"
while read -r sum name; do mv -f "$TMP/$name" "$DEST/$name"; done < "$PINS"
echo "model G installed in $DEST"
