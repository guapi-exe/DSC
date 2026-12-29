#!/usr/bin/env bash
# Run at the DSC checkout root, on the native target. No signing credentials.
set -euo pipefail
work=$(mktemp -d "${RUNNER_TEMP:-${TMPDIR:-/tmp}}/dsc-sender-XXXXXXXX")
trap 'rm -rf -- "$work"' EXIT
args=()
if [[ $(uname -s) == Darwin ]]; then
  # Use a relocatable libpython dylib, not a Python.framework that relies on
  # directory symlinks. Tauri resources and updater archives copy regular files.
  python -m venv "$work/bootstrap"
  "$work/bootstrap/bin/python" -m pip install --disable-pip-version-check --only-binary=:all: uv==0.10.12
  UV_PYTHON_INSTALL_DIR="$work/pythons" "$work/bootstrap/bin/uv" venv --managed-python --python 3.11 --seed "$work/env"
  args+=(--platform "macosx_13_0_$(uname -m)")
else
  python -m venv "$work/env"
fi
py="$work/env/bin/python"
"$py" -m pip download --only-binary=:all: "${args[@]}" --dest "$work/wheels" -r tools/streaming/requirements.txt
"$py" -m pip install --no-index --find-links "$work/wheels" -r tools/streaming/requirements.txt
"$py" -m pip check
"$py" -B -m unittest discover -s tools/streaming -v
"$py" -B tools/streaming/build_component.py --out "$work/streaming"
python -B scripts/stage-streaming.py --local "$work/streaming"
python -B scripts/verify-unix-streaming.py staged --platform "$1"
