# SlaktarnVI

Play your own copy of an Xbox Series title on Linux with an AMD Radeon card, through
[larp](https://github.com/gamingwithhomie/larp) under Steam's Proton, with a launcher that sets it
up and starts it.

SlaktarnVI is larp (its AMD branch) with a Linux setup, the Valhalla launcher and a few changes of
our own. larp does the real work: it runs the title, translates its shaders and lights it with the
title's own ray tracing. All credit for that goes to larp's authors and contributors.

No game files come with this repository. You need your own copy of the game.

## What you need

- Linux on a 64-bit PC
- An AMD Radeon card, RDNA 3 or RDNA 4 recommended, with 16 GB of memory for 1440p
- Resizable BAR on (in the BIOS: "Above 4G Decoding" and "Re-Size BAR", or "Smart Access Memory")
- About 30 GB of RAM
- Steam with Proton Experimental installed (Steam, Library, search "Proton Experimental", Install)
- Your own copy of the game (the folder with its executable and its `.rpf` files)

## Install

One command installs everything, and the same command updates it later:

```bash
curl -fsSL https://raw.githubusercontent.com/Slaktarn700/SlaktarnVI/main/install.sh | bash
```

It checks your PC first and asks before it installs anything. Then it:

1. installs the build tools your system lacks (git, curl, clang, lld, llvm, Python), with your OK
2. clones this repository into `~/SlaktarnVI`
3. installs Rust (through rustup, in your home folder) and builds larp from its source
4. downloads Microsoft's shader compiler and AMD FSR from their makers' releases, each checked
   against its SHA-256
5. asks where your game is, and adds SlaktarnVI to your applications menu

The first install takes 10 to 20 minutes. Nothing is installed system-wide except the packages you
agree to.

Options: `--game <folder>`, `--dir <folder>`, `--yes`, `--check` (changes nothing), `--no-fsr`,
`--no-menu`, `--no-launch`.

## Play

Start SlaktarnVI from your applications menu (or `~/SlaktarnVI/linux/valhalla.sh`), choose a preset
and press PLAY.

The first start waits at the game's menu for a few minutes while larp makes its pipelines; a box at
the top shows the progress. Later starts are quick.

### Presets

| Preset | Resolution | Upscaler | Frame generation | Cap |
|---|---|---|---|---|
| Smooth (default) | 1440p | AMD FSR Quality | FSR 2x | 60 |
| Uncapped | 1440p | the game's own | off | none |
| Low | 1080p | AMD FSR Performance | off | 30 |
| Medium | 1080p | AMD FSR Quality | FSR 2x | 60 |
| High | 1440p | AMD FSR Quality | off | 60 |
| Ultra | 4K | AMD FSR Quality | FSR 2x | 60 |

Ray tracing is always on: larp lights the game with it.

Measured on an RX 9070 XT with a Ryzen 7 9800X3D, at 1440p in the open world:

| Settings | Real frames a second | Shown |
|---|---|---|
| Smooth (FSR Quality, FSR frame generation 2x, cap 60) | about 51 | about 103 |
| The game's own upscaler, cap 60 | about 59 (held by the cap) | the same |
| Uncapped (the game's own upscaler, no cap) | about 67 (53 to 73) | the same |

### In the game

| Key | Does |
|---|---|
| **F1** | The settings menu at its Controls tab (F1 again closes it) |
| **F2** | Holds or frees the mouse |
| **F3** | Shows and hides the stats box in the top left: the real and the shown frame rate, the frame's CPU and GPU time, memory and the card's memory |
| **Page Up, Page Down** | Mouse sensitivity, more and less |
| **Alt+Enter** | Full screen |

larp's own keys work too: F10 its settings menu, F6 the mouse, F9 the stats box's sizes, `[` and `]`
the mouse sensitivity.

While the game builds its pipelines (the first start, and after an update), a box in the middle of
the screen shows how far it is.

The game shows Xbox buttons by default; the launcher's CONTROLS page changes that (keyboard keys or
PlayStation) and has your own key file (`Edit my keys`).

## What SlaktarnVI adds to larp

- A Linux setup: build, DLLs and start under Steam's Proton Experimental (`linux/`), and the
  Valhalla launcher with presets, a system check and tools
- A stats box and a shader progress box in one style, see-through
- A frame generation line in the log: real and shown frames, every 5 seconds
- Xbox button icons while playing with keyboard and mouse (a launcher setting)
- A fix for a freeze when a car flips over: larp's pull request 553 by dot-mike (the game's lookup
  of an object's tint now stops at an empty slot instead of searching for ever)
- If the game still freezes, every thread's stack is written to the log before the game's watchdog
  ends it, so the cause can be found

## Problems

- In the launcher, TOOLS, `Copy a report` puts your PC, settings and the ends of both logs on the
  clipboard (your folder names are left out). Paste it into an
  [issue](https://github.com/Slaktarn700/SlaktarnVI/issues).
- Logs: `~/.local/share/larp-linux/logs/` (`larp.log` the game's, `launcher.log` the launcher's).
- Something looks wrong after an update: TOOLS, `Clear caches`.

## License and credits

[larp](https://github.com/gamingwithhomie/larp) is by gamingwithhomie and its contributors, under the
GNU General Public License, version 3 or later (`LICENSE`). SlaktarnVI is the same license; its
changes are in this repository's history. larp's own README is in `docs/README-larp.md`.
