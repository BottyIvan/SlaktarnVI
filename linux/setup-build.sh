#!/usr/bin/env bash
# Builds the program in target/: the Rust toolchain rust-toolchain.toml names (through rustup, with
# the Windows target), cargo-xwin, and the Windows program itself, made here on Linux.
#
#   ./setup-build.sh            the release build (what the launcher starts)
#   ./setup-build.sh --diag     the build with diagnostics, for reports and development
#
# Needs rustup (https://rustup.rs, or your distribution's rustup package) and a C compiler. A
# distribution's own Rust package ("rust", "cargo") is not enough: it does not read
# rust-toolchain.toml and has no Windows target, so builds made with it fail. rustup is used for
# everything here, whichever cargo comes first in your PATH.
#
# cargo-xwin downloads Microsoft's C runtime and Windows SDK headers and libraries on first use.
# They come under Microsoft's license: read it and set XWIN_ACCEPT_LICENSE=1, or answer the question
# this script asks. No rights are asked for and nothing outside your home folder is changed.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
source "$ROOT/linux/isolated-env.sh"
cd "$ROOT"
PROFILE=release
for a in "$@"; do
    case "$a" in
        --diag) PROFILE=diag ;;
        *) printf 'VALHALLA: %s\n' "unknown option $a (--diag)" >&2; exit 2 ;;
    esac
done
say() { printf '%s\n' "== $*"; }
fail() { printf 'VALHALLA: %s\n' "$*" >&2; exit 1; }
(( EUID != 0 )) || fail "start this as yourself, not as root: nothing here needs it"

# rustup's own folder first: its cargo, not a distribution's.
CARGO_BIN="${CARGO_HOME:-$HOME/.cargo}/bin"
export PATH="$CARGO_BIN:$PATH"
RUSTUP="$(command -v rustup || true)"
[[ -n "$RUSTUP" ]] || fail "rustup is not installed. Install it (https://rustup.rs, or the distribution's \"rustup\" package; not \"rust\" or \"cargo\"), then start this again"
command -v cc >/dev/null || command -v gcc >/dev/null || command -v clang >/dev/null ||
    fail "a C compiler is needed (gcc or clang; for example the base-devel or build-essential package)"

TOOLCHAIN="$(sed -n 's/^channel *= *"\(.*\)"/\1/p' rust-toolchain.toml)"
[[ -n "$TOOLCHAIN" ]] || fail "no channel in rust-toolchain.toml"
say "Rust $TOOLCHAIN with the Windows target (rust-toolchain.toml)"
rustup_args=()
[[ -z "${SLAKTARNVI_ENV:-}" ]] || rustup_args+=(--no-self-update)
"$RUSTUP" toolchain install "$TOOLCHAIN" --profile minimal --component rustfmt,clippy \
    --target x86_64-pc-windows-msvc "${rustup_args[@]}" || fail "rustup could not install Rust $TOOLCHAIN"
cargo() { "$RUSTUP" run "$TOOLCHAIN" cargo "$@"; }

if ! cargo xwin --version >/dev/null 2>&1; then
    say "cargo-xwin (from crates.io, as its lock file pins it)"
    cargo install --locked cargo-xwin || fail "cargo-xwin could not be built (see above)"
fi
say "$(cargo xwin --version 2>/dev/null | head -1)"

# (Once accepted, remembered: an update from the launcher has no terminal to ask in.)
ACCEPTED="${XDG_CACHE_HOME:-$HOME/.cache}/valhalla/xwin-license-accepted"
[[ -f "$ACCEPTED" ]] && XWIN_ACCEPT_LICENSE=1
if [[ "${XWIN_ACCEPT_LICENSE:-}" != 1 ]]; then
    if [[ -t 0 ]]; then
        echo "cargo-xwin downloads Microsoft's C runtime and Windows SDK, which come under Microsoft's license:"
        echo "  https://go.microsoft.com/fwlink/?LinkId=2086102"
        read -r -p "Do you accept it? [y/N] " answer
        [[ "$answer" == [yY]* ]] || fail "not accepted: nothing was built"
    else
        fail "set XWIN_ACCEPT_LICENSE=1 once you have read Microsoft's license (https://go.microsoft.com/fwlink/?LinkId=2086102)"
    fi
fi
export XWIN_ACCEPT_LICENSE=1
mkdir -p "$(dirname "$ACCEPTED")" && date -u +%F > "$ACCEPTED"

say "the program ($PROFILE)"
if [[ "$PROFILE" == diag ]]; then
    cargo xwin build --locked --profile diag -p victory --features diagnostics --bins --target x86_64-pc-windows-msvc
else
    cargo xwin build --locked --release -p victory --bins --target x86_64-pc-windows-msvc
fi
exe="${CARGO_TARGET_DIR:-$ROOT/target}/x86_64-pc-windows-msvc/$PROFILE/victory.exe"
[[ -f "$exe" ]] || fail "the build ended without $exe"
say "done: $exe"
