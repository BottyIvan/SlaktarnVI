#!/usr/bin/env bash
# Makes linux/proton-patched: a COPY of Steam's Proton Experimental with two
# files of it built again from Valve's own source with this project's patches
# (docs/proton-patches.md): the wineserver (memory views found by address:
# about twice the frame rate in the world) and ntdll.so (no memory that reads
# as zeros while it is mapped). Steam's Proton is never changed; delete
# proton-patched to undo it all.
#
#   ./setup-proton.sh            make it, or bring it up to Proton's version
#   ./setup-proton.sh --check    say what there is, change nothing
#
# Needs git, a C compiler, make, autoconf, flex, bison, about 4 GB of disk and
# 5 to 20 minutes. Downloads Wine's source from github.com/ValveSoftware/wine.
# WINE_SOURCE=<a clone or URL> takes it from there.
set -euo pipefail
HERE="$(cd "$(dirname "$0")" && pwd)"
source "$HERE/isolated-env.sh"
SOURCE="${WINE_SOURCE:-https://github.com/ValveSoftware/wine.git}"
WORK="${SETUP_WORK:-${XDG_CACHE_HOME:-$HOME/.cache}/valhalla/proton-build}"
TARGET="${VALHALLA_PROTON_DIR:-$HERE/proton-patched}"
say() { printf '%s\n' "== $*"; }
fail() { printf 'VALHALLA: %s\n' "$*" >&2; exit 1; }

# Steam's Proton Experimental (PROTON names another folder).
find_proton() {
    local steam lib
    for steam in "$HOME/.steam/steam" "$HOME/.steam/root" "$HOME/.local/share/Steam" \
                 "$HOME/.var/app/com.valvesoftware.Steam/.local/share/Steam" \
                 "$HOME/.var/app/com.valvesoftware.Steam/data/Steam" "$HOME/snap/steam/common/.local/share/Steam"; do
        [[ -d "$steam/steamapps" ]] || continue
        while IFS= read -r lib; do
            if [[ -x "$lib/steamapps/common/Proton - Experimental/files/bin/wineserver" ]]; then
                printf '%s\n' "$lib/steamapps/common/Proton - Experimental"; return 0
            fi
        done < <(printf '%s\n' "$steam"; sed -n 's/^[[:space:]]*"path"[[:space:]]*"\(.*\)"$/\1/p' "$steam/steamapps/libraryfolders.vdf" 2>/dev/null)
    done
    return 1
}
FROM="${PROTON:-$(find_proton || true)}"
[[ -n "$FROM" ]] || fail "Proton Experimental was not found: install it in Steam (Library, Tools, Proton Experimental) and start this again"
VERSION="$(cat "$FROM/version" 2>/dev/null || true)"
[[ "$VERSION" =~ experimental-([0-9.]+)-([0-9]{8}[a-z]?) ]] || fail "not a Proton Experimental this can take (version: ${VERSION:-none}): $FROM"
TAG="experimental-wine-${BASH_REMATCH[1]}-${BASH_REMATCH[2]}"
patches=("$HERE/wineserver-view-tree.patch" "$HERE/wine-placeholder-map-and-view-write-watch.patch")
for p in "${patches[@]}"; do
    [[ -f "$p" ]] || p="$HERE/keep/$(basename "$p")"
    [[ -f "$p" ]] || fail "missing: $(basename "$p")"
done
[[ -f "${patches[0]}" ]] || patches=("$HERE/keep/wineserver-view-tree.patch" "$HERE/keep/wine-placeholder-map-and-view-write-watch.patch")
STAMP="$VERSION $(cat "${patches[@]}" | sha256sum | cut -c1-16)"

say "Steam's Proton: $FROM ($VERSION)"
if [[ -f "$TARGET/valhalla-patched" ]]; then
    if [[ "$(cat "$TARGET/valhalla-patched")" == "$STAMP" ]]; then
        say "proton-patched is there and of this version: nothing to do"; exit 0
    fi
    say "proton-patched is of another version: $(cut -d' ' -f1-2 "$TARGET/valhalla-patched")"
elif [[ -d "$TARGET" ]]; then
    say "a proton-patched made by hand is there ($(cat "$TARGET/version" 2>/dev/null))"
fi
if [[ "${1:-}" == --check ]]; then say "to do: build Wine's $TAG with the patches"; exit 0; fi

missing=()
for tool in git make flex bison autoconf; do command -v "$tool" >/dev/null || missing+=("$tool"); done
command -v gcc >/dev/null || command -v clang >/dev/null || missing+=(gcc)
if (( ${#missing[@]} )); then
    fail "missing: ${missing[*]}. Arch/CachyOS: sudo pacman -S --needed base-devel git flex bison autoconf; Fedora: sudo dnf install git gcc make flex bison autoconf; Debian/Ubuntu: sudo apt install git build-essential flex bison autoconf; Bazzite: inside a distrobox (Fedora) with Fedora's line. Then start this again."
fi
mkdir -p "$(dirname "$TARGET")"
free_kb="$(df -Pk "$(dirname "$TARGET")" | awk 'NR==2{print $4}')"
(( free_kb > 5000000 )) || fail "about 5 GB of disk are needed here: $TARGET"

mkdir -p "$WORK"
SRC="$WORK/$TAG"
if [[ ! -f "$SRC/.valhalla-whole" ]]; then
    say "Wine's source, $TAG (about 400 MB)"
    rm -rf -- "${SRC:?}"
    git clone --quiet --depth 1 -b "$TAG" "$SOURCE" "$SRC" 2>"$WORK/clone.log" ||
        fail "Wine's source for this Proton ($TAG) could not be had (network, or Valve has no such tag): $WORK/clone.log"
    touch "$SRC/.valhalla-whole"
fi
git -C "$SRC" checkout --quiet -f . && git -C "$SRC" clean -qfdx -e .valhalla-whole
git -C "$SRC" apply --check "${patches[0]}" 2>"$WORK/apply.log" ||
    fail "the wineserver patch does not fit this Proton ($TAG): it is newer than the patch. Please report it with this line."
git -C "$SRC" apply "${patches[0]}"
ntdll=1
if git -C "$SRC" apply --check "${patches[1]}" 2>>"$WORK/apply.log"; then
    git -C "$SRC" apply "${patches[1]}"
else
    ntdll=0; say "the ntdll patch does not fit this Proton: left out (please report it)"
fi

say "building (5 to 20 minutes; the log: $WORK/build.log)"
BUILD="$WORK/build-$TAG"
rm -rf -- "${BUILD:?}"; mkdir -p "$BUILD"
(
    cd "$SRC" && { [[ -x ./autogen.sh ]] && ./autogen.sh || autoreconf -f; }
    cd "$BUILD" && "$SRC/configure" --enable-win64 --without-mingw --without-x --without-freetype --without-gstreamer \
        --without-wayland --without-vulkan --without-opengl --without-alsa --without-pulse --without-cups --without-sane \
        --without-gphoto --without-v4l2 --without-pcap --without-usb --without-unwind --without-krb5 --without-gssapi \
        --without-netapi --without-sdl --without-capi --without-dbus --without-ffmpeg
    nice -n 10 make -j"$(nproc)" server/wineserver
    [[ $ntdll == 0 ]] || nice -n 10 make -j"$(nproc)" dlls/ntdll/ntdll.so
) >"$WORK/build.log" 2>&1 || fail "the build stopped: $(tail -3 "$WORK/build.log" | tr '\n' ' ') (all of it: $WORK/build.log)"

NEW="$TARGET.new"
say "the copy of Proton (about 2 GB)"
rm -rf -- "${NEW:?}"
cp -a --reflink=auto "$FROM" "$NEW"
put() {   # <built> <in the copy>
    [[ -f "$2" ]] || fail "not where it was in this Proton: $2"
    mv -f -- "$2" "$2.orig"; cp -- "$1" "$2"; chmod 755 "$2"
}
put "$BUILD/server/wineserver" "$NEW/files/bin/wineserver"
[[ $ntdll == 0 ]] || put "$BUILD/dlls/ntdll/ntdll.so" "$NEW/files/lib/wine/x86_64-unix/ntdll.so"

say "a try: does it start?"
TRY="$(mktemp -d "$WORK/try.XXXX")"
if ! STEAM_COMPAT_DATA_PATH="$TRY" STEAM_COMPAT_CLIENT_INSTALL_PATH="${STEAM_COMPAT_CLIENT_INSTALL_PATH:-$HOME/.local/share/Steam}" \
     SteamAppId=0 SteamGameId=0 timeout 300 python3 "$NEW/proton" run cmd /c "echo valhalla-ok" >"$WORK/try.log" 2>&1 ||
   ! WINEPREFIX="$TRY/pfx" WINEDEBUG=-all timeout 120 "$NEW/files/bin/wine" cmd /c "echo valhalla-ok" 2>>"$WORK/try.log" | grep -q valhalla-ok; then
    rm -rf -- "${NEW:?}" "${TRY:?}"
    fail "the built Proton does not start; Steam's is used as before: $WORK/try.log"
fi
WINEPREFIX="$TRY/pfx" timeout 30 "$NEW/files/bin/wineserver" -k >/dev/null 2>&1 || true
rm -rf -- "${TRY:?}"
printf '%s\n' "$STAMP" > "$NEW/valhalla-patched"
if [[ -d "$TARGET" ]]; then
    OLD="$TARGET.before-$(date +%Y%m%d-%H%M%S)"
    mv -- "$TARGET" "$OLD"; say "the one before is kept: $OLD"
fi
mv -- "$NEW" "$TARGET"
rm -rf -- "${BUILD:?}"
say "done: $TARGET (the launcher and the scripts take it by themselves)"
