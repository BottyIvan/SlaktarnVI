#!/usr/bin/env bash
# SlaktarnVI from nothing to the launcher, in one command, and the same command to update:
#
#   curl -fsSL https://raw.githubusercontent.com/Slaktarn700/SlaktarnVI/main/install.sh | bash
#
# or, in a clone, ./install.sh. Each step is skipped or quick when it is done already:
#   1. the source: cloned into ~/SlaktarnVI (--dir another), or brought up to date (git pull)
#   2. the program: linux/setup-build.sh (Rust through rustup, cargo-xwin, the build)
#   3. Microsoft's shader compiler and AMD FSR: linux/setup-dlls.sh
#   4. this project's copy of the AMD driver: linux/setup-driver.sh
#   5. Proton with this project's patches: linux/setup-proton.sh
#   6. the launcher: linux/valhalla.sh
#
# Options: --dir <folder>, --no-fsr (Microsoft's DLLs only), --no-proton (Steam's Proton as it is),
# --no-launch, --check (says what is there and what is missing, changes nothing).
#
# Nothing is installed outside the folder and your home's caches, and no rights are asked for: what
# the system lacks is named, with the command for your distribution, for you to run yourself.
set -euo pipefail
# (All of it in one function, called on the last line: piped from curl, bash has read the whole
# script before any of it runs, and nothing it starts can read the rest of it.)
main() {
    REPO="${VALHALLA_REPO:-https://github.com/Slaktarn700/SlaktarnVI}"
    say() { printf '\n%s\n' "== $*"; }
    fail() { printf '\nVALHALLA: %s\n' "$*" >&2; exit 1; }
    (( EUID != 0 )) || fail "start this as yourself, not as root (no sudo): nothing here needs it"
    [[ "$(uname -sm)" == "Linux x86_64" ]] || fail "this is for Linux on a 64-bit PC only"

    DIR="" FSR=1 PROTON=1 LAUNCH=1 CHECK=0
    while (( $# )); do
        case "$1" in
            --dir) DIR="${2:?--dir needs a folder}"; shift ;;
            --no-fsr) FSR=0 ;;
            --no-proton) PROTON=0 ;;
            --no-launch) LAUNCH=0 ;;
            --check) CHECK=1 ;;
            -h|--help) sed -n '2,19p' "${BASH_SOURCE[0]:-/dev/null}" 2>/dev/null || echo "see $REPO"; exit 0 ;;
            *) fail "unknown option $1 (--dir, --no-fsr, --no-proton, --no-launch, --check)" ;;
        esac
        shift
    done
    # Started in a clone (./install.sh): that clone. Piped from curl: ~/SlaktarnVI unless --dir.
    here="$(cd "$(dirname "${BASH_SOURCE[0]:-.}")" 2>/dev/null && pwd || true)"
    if [[ -z "$DIR" ]]; then
        if [[ -n "$here" && -f "$here/.victory-root" && -f "$here/linux/run-xmem.sh" ]]; then DIR="$here"; else DIR="$HOME/SlaktarnVI"; fi
    fi
    # Questions (Microsoft's license for the build) go to the terminal, not to the pipe from curl.
    tty=/dev/null
    if [[ -t 0 ]]; then tty=/dev/stdin; elif [[ -r /dev/tty ]] && { : </dev/tty; } 2>/dev/null; then tty=/dev/tty; fi

    # What the system must have, all of it named at once.
    distro="$(. /etc/os-release 2>/dev/null; printf '%s %s' "${ID:-}" "${ID_LIKE:-}")"
    missing=() libs=()
    for tool in git curl unzip make flex bison autoconf ninja glslangValidator pkg-config python3 sha256sum; do
        command -v "$tool" >/dev/null || missing+=("$tool")
    done
    command -v gcc >/dev/null || command -v clang >/dev/null || missing+=(gcc)
    command -v g++ >/dev/null || command -v clang++ >/dev/null || missing+=(g++)
    rustup_bin="$(command -v rustup || true)"
    [[ -n "$rustup_bin" || -x "${CARGO_HOME:-$HOME/.cargo}/bin/rustup" ]] || missing+=(rustup)
    python3 -c 'import PySide6' 2>/dev/null || missing+=(PySide6)
    if command -v pkg-config >/dev/null; then
        for lib in libdrm_amdgpu zlib libzstd libelf expat libudev wayland-client wayland-scanner x11 xcb xcb-randr xcb-keysyms \
                   x11-xcb xcb-dri3 xcb-present xcb-shm xcb-sync xcb-xfixes xshmfence xrandr SPIRV-Tools; do
            pkg-config --exists "$lib" || libs+=("$lib")
        done
    fi
    if (( ${#missing[@]} + ${#libs[@]} )); then
        printf '\nMissing on this system: %s\n\nInstall them yourself, then start this again:\n' "${missing[*]} ${libs[*]}"
        case " $distro " in
            *" arch "*|*" cachyos "*|*" manjaro "*|*" endeavouros "*)
                echo "  sudo pacman -S --needed base-devel git curl unzip rustup python python-pyside6 ninja glslang flex bison autoconf libdrm zlib zstd libelf expat systemd-libs wayland libx11 libxcb xcb-util-keysyms libxshmfence libxrandr spirv-tools" ;;
            *" fedora "*|*" rhel "*|*" bazzite "*)
                echo "  sudo dnf install git curl unzip rustup python3 python3-pyside6 gcc gcc-c++ make ninja-build glslang flex bison autoconf pkgconf libdrm-devel zlib-devel libzstd-devel elfutils-libelf-devel expat-devel systemd-devel wayland-devel libX11-devel libxcb-devel xcb-util-keysyms-devel libxshmfence-devel libXrandr-devel spirv-tools-devel"
                echo "  (Bazzite: inside a distrobox of Fedora.) Then: rustup-init" ;;
            *" debian "*|*" ubuntu "*)
                echo "  sudo apt install git curl unzip build-essential ninja-build glslang-tools flex bison autoconf pkg-config python3-venv python3-pip libdrm-dev zlib1g-dev libzstd-dev libelf-dev libexpat1-dev libudev-dev libwayland-dev libx11-dev libx11-xcb-dev libxcb1-dev libxcb-randr0-dev libxcb-keysyms1-dev libxcb-dri3-dev libxcb-present-dev libxcb-shm0-dev libxcb-sync-dev libxcb-xfixes0-dev libxshmfence-dev libxrandr-dev spirv-tools"
                echo "  rustup: https://rustup.rs ; PySide6: pip install --user PySide6 (or your release's python3-pyside6 packages)" ;;
            *)
                echo "  the packages above, from your distribution; rustup from https://rustup.rs (not the distribution's rust or cargo)" ;;
        esac
        (( CHECK )) && exit 0
        exit 1
    fi
    say "the system has what is needed"
    (( CHECK )) && [[ ! -d "$DIR/.git" ]] && { say "not cloned yet: $DIR"; exit 0; }

    # 1. The source.
    if [[ -d "$DIR/.git" ]]; then
        if (( CHECK )); then
            say "the source: $DIR ($(git -C "$DIR" log -1 --format='%h %cs'))"
        elif [[ -n "$(git -C "$DIR" status --porcelain --untracked-files=no)" ]]; then
            say "the source: $DIR has changes of your own; not updated (commit or stash them to update)"
        else
            say "the source: updating $DIR"
            before="$(git -C "$DIR" rev-parse HEAD)"
            git -C "$DIR" pull --ff-only || fail "git pull failed in $DIR"
            # This script changed in the update: the new one goes on from here.
            if [[ "$before" != "$(git -C "$DIR" rev-parse HEAD)" && "${VALHALLA_INSTALL_AGAIN:-0}" != 1 ]] &&
               ! git -C "$DIR" diff --quiet "$before" HEAD -- install.sh; then
                VALHALLA_INSTALL_AGAIN=1 exec bash "$DIR/install.sh" --dir "$DIR" "${@}" \
                    $( (( FSR )) || echo --no-fsr ) $( (( PROTON )) || echo --no-proton ) $( (( LAUNCH )) || echo --no-launch ) <"$tty"
            fi
        fi
    elif [[ -e "$DIR" && -n "$(ls -A "$DIR" 2>/dev/null)" ]]; then
        fail "$DIR is there and is not a clone of SlaktarnVI: name another with --dir"
    else
        say "the source: cloning into $DIR"
        git clone "$REPO" "$DIR" || fail "git clone failed"
    fi
    cd "$DIR"
    L=linux
    # (Tests of the source step alone.)
    [[ "${VALHALLA_ONLY_SOURCE:-0}" == 1 ]] && { say "the source is ready: $(git log -1 --format='%h %s')"; return 0; }

    if (( CHECK )); then
        bash $L/setup-dlls.sh --check $( (( FSR )) || echo --no-fsr ) || true
        bash $L/setup-driver.sh --check || true
        (( PROTON )) && { bash $L/setup-proton.sh --check || true; }
        exe=target/x86_64-pc-windows-msvc/release/victory.exe
        [[ -f "$exe" ]] && say "the program: built ($exe)" || say "the program: not built yet"
        exit 0
    fi

    say "2/6 the program"
    bash $L/setup-build.sh <"$tty"
    say "3/6 Microsoft's shader compiler$( (( FSR )) && echo ' and AMD FSR')"
    bash $L/setup-dlls.sh $( (( FSR )) || echo --no-fsr )
    say "4/6 this project's driver"
    bash $L/setup-driver.sh
    if (( PROTON )); then
        say "5/6 Proton with this project's patches"
        bash $L/setup-proton.sh
    else
        say "5/6 Proton: Steam's as it is (--no-proton)"
    fi
    say "6/6 ready: $DIR"
    echo "Start it again any time with: $DIR/linux/valhalla.sh"
    echo "Update later with the same command you used now (or: $DIR/install.sh)."
    if (( LAUNCH )) && [[ -n "${DISPLAY:-}${WAYLAND_DISPLAY:-}" ]]; then
        exec bash $L/valhalla.sh <"$tty"
    fi

}
main "$@" </dev/null
