#!/bin/bash
# Starts the Valhalla launcher (by Slaktarn), with the Python of linux/.venv when install.sh made one
# (PySide6 there), else the system's.
here="$(dirname "$(readlink -f "$0")")"
source "$here/isolated-env.sh" || exit 1
py=python3
if [[ -n "${SLAKTARNVI_ENV:-}" ]]; then
    py="$SLAKTARNVI_ENV/python/bin/python"
    [[ -x "$py" ]] || { printf 'VALHALLA: Python not found: %s\n' "$py" >&2; exit 1; }
elif [[ -x "$here/.venv/bin/python3" ]]; then
    py="$here/.venv/bin/python3"
fi
exec "$py" -I "$here/launcher/valhalla.py" "$@"
