#!/usr/bin/env bash

if [[ -n "${SLAKTARNVI_ENV:-}" ]]; then
    if [[ "$SLAKTARNVI_ENV" != /* || "$SLAKTARNVI_ENV" == / ]]; then
        printf 'VALHALLA: SLAKTARNVI_ENV must be an absolute directory other than /\n' >&2
        return 1
    fi
    export VALHALLA_HOME="${VALHALLA_HOME:-$SLAKTARNVI_ENV/valhalla-xmem}"
    export XDG_CACHE_HOME="${XDG_CACHE_HOME:-$SLAKTARNVI_ENV/xwin-cache}"
    export CARGO_HOME="${CARGO_HOME:-$SLAKTARNVI_ENV/cargo-home}"
    export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$SLAKTARNVI_ENV/target-current}"
    export DRIVER_DIR="${DRIVER_DIR:-$SLAKTARNVI_ENV/driver}"
    export VALHALLA_PROTON_DIR="${VALHALLA_PROTON_DIR:-$SLAKTARNVI_ENV/spin/proton-patched}"
    export MSD3D="${MSD3D:-$SLAKTARNVI_ENV/keep/ms-d3d}"
    export FIDELITYFX_DIR="${FIDELITYFX_DIR:-$SLAKTARNVI_ENV/spin/keep/fidelityfx}"
    export PIP_CACHE_DIR="${PIP_CACHE_DIR:-$SLAKTARNVI_ENV/pip-cache}"
    case ":$PATH:" in *":$SLAKTARNVI_ENV/rust/bin:"*) ;; *) PATH="$SLAKTARNVI_ENV/rust/bin:$PATH" ;; esac
    case ":$PATH:" in *":$SLAKTARNVI_ENV/python/bin:"*) ;; *) PATH="$SLAKTARNVI_ENV/python/bin:$PATH" ;; esac
    export PATH
fi
