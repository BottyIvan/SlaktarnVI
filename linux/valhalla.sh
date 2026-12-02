#!/bin/bash
# Starts the Valhalla launcher (by Slaktarn), with the Python of linux/.venv when install.sh made one
# (PySide6 there), else the system's.
here="$(dirname "$(readlink -f "$0")")"
py=python3
[[ -x "$here/.venv/bin/python3" ]] && py="$here/.venv/bin/python3"
exec "$py" -I "$here/launcher/valhalla.py" "$@"
