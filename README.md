<p align="center">
  <img src="docs/assets/banner.svg" alt="SlaktarnVI: Valhalla, by Slaktarn. An Xbox Series compatibility layer for Linux and AMD Radeon." width="100%">
</p>

<p align="center">
  <a href="LICENSE"><img alt="License: GPL-3.0-or-later" src="https://img.shields.io/badge/license-GPL--3.0--or--later-2f3542?style=flat-square"></a>
  <img alt="Platform: Linux" src="https://img.shields.io/badge/platform-Linux-2f3542?style=flat-square">
  <img alt="GPU: AMD Radeon" src="https://img.shields.io/badge/GPU-AMD%20Radeon-e23b3b?style=flat-square">
  <a href="https://github.com/larpcity/larp"><img alt="Base: larp" src="https://img.shields.io/badge/base-larp-2f3542?style=flat-square"></a>
  <img alt="Rust 1.98" src="https://img.shields.io/badge/rust-1.98-2f3542?style=flat-square">
</p>

<p align="center">
  <a href="#start-here">Start here</a> &nbsp;|&nbsp;
  <a href="#status">Status</a> &nbsp;|&nbsp;
  <a href="#presets">Presets</a> &nbsp;|&nbsp;
  <a href="#keys">Keys</a> &nbsp;|&nbsp;
  <a href="#the-launcher">Launcher</a> &nbsp;|&nbsp;
  <a href="#troubleshooting">Troubleshooting</a> &nbsp;|&nbsp;
  <a href="#credits-and-license">Credits</a>
</p>

---

> [!CAUTION]
> ## Linux and AMD Radeon only
>
> | Your PC | Does SlaktarnVI run? |
> |---|---|
> | **Linux** with an **AMD Radeon** card (RDNA 3 or RDNA 4 recommended, resizable BAR on) | **Yes** |
> | Windows, with any card | **No**: use [larp](https://github.com/larpcity/larp) itself, made for Windows |
> | Linux with an NVIDIA or Intel card | **No**: see larp's own Linux notes |
> | Steam Deck or other AMD handhelds | Not tested |
>
> SlaktarnVI is larp set up for Linux and AMD: its installer, launcher, presets and run scripts are made for
> Proton and AMD's Linux driver (RADV). When you report a problem, please name your system.

> [!IMPORTANT]
> **No game files, code or assets are in this repository, and no binaries built from them.**
> You need your own legally obtained copy of the title. This project is not affiliated with or
> endorsed by the title's developer or publisher, nor by Microsoft or AMD.

**SlaktarnVI** (Valhalla, by Slaktarn) runs [larp](https://github.com/larpcity/larp), on its AMD branch, on
Linux under Steam's Proton, with a launcher that sets it up and starts it. larp does the real work: it runs
the title, translates its shaders and lights it with the title's own ray tracing; all credit for that goes to
larp's authors and contributors. On top of it SlaktarnVI adds the Linux setup, the Valhalla launcher, its stats
box, its keys and a few fixes ([below](#what-slaktarnvi-adds)).

## Start here

**1. Before you begin**

- **Linux**: Arch or CachyOS, Fedora, Debian or Ubuntu. Not Windows.
- An **AMD Radeon** card (RDNA 3 or 4 recommended, 16 GB for 1440p) with **resizable BAR** on: in the BIOS,
  "Above 4G Decoding" and "Re-Size BAR" (or "Smart Access Memory").
- **32 GB of RAM** recommended: the game needs about 12 GB of it free when it starts.
- **Steam** with **Proton Experimental** installed: in Steam, Library, search "Proton Experimental", Install.
- Your own copy of the game, **version 1.0.2.1**: the folder with its executable and its `.rpf` files.

**2. Open a terminal and paste this**

```bash
curl -fsSL https://raw.githubusercontent.com/Slaktarn700/SlaktarnVI/main/install.sh | bash
```

Answer its questions. It checks your PC first and asks before it installs anything (sudo then asks for your
password), and where your game is. Then it:

1. installs the build tools your system lacks (git, curl, clang, lld, llvm, Python)
2. clones this repository into `~/SlaktarnVI`
3. installs Rust (through rustup, in your home folder) and builds larp from its source
4. fetches Microsoft's shader compiler and AMD FSR from their makers' releases, each kept only if its SHA-256
   matches
5. asks where your game is, and adds SlaktarnVI to your applications menu

The first install takes 10 to 20 minutes. You do **not** download anything else by hand; only Steam's Proton
Experimental and your game files are yours to provide. Nothing is installed system-wide except the packages you
agree to. Options: `--game <folder>`, `--dir <folder>`, `--yes`, `--check` (changes nothing), `--no-fsr`,
`--no-menu`, `--no-launch`.

**3. Play**

Start **SlaktarnVI** from your applications menu, keep the **Smooth** preset, and press **PLAY**.

The first start builds the game's pipelines before the menu: a box in the middle of the screen shows how far
it is, with "Be patient please." under it. That takes a while once; later starts are quick.

To update later, paste the same command again, or use the launcher's **TOOLS, Update SlaktarnVI**.

## Features

| Area | What you get |
|---|---|
| **Graphics** | larp: the console's Direct3D 12 and its shaders translated to PC ones, at Series X settings |
| **Lighting** | The title's own ray tracing, always on |
| **Upscaling** | AMD FSR 3.1 or the title's own upscaler (FSR 4 is not offered under Proton Experimental yet) |
| **Frame generation** | AMD FSR, one generated frame for each real one: about twice the frames on screen |
| **Keyboard and mouse** | Built in, with SlaktarnVI's keys ([Keys](#keys)) and your own key file |
| **Controller** | Xbox and PlayStation pads; the game's hints show Xbox buttons by default |
| **Screens** | Windowed or borderless full screen, any resolution the launcher offers |
| **Launcher** | Presets, resolution, upscaler, frame generation, controls, setup tools, logs and a bug report, launcher music |
| **Numbers on screen** | F3: real and shown frame rate, frame time, 30 s high, low and average, CPU, GPU, RAM, VRAM |

## Status

<p align="center">
  <img src="docs/assets/performance-larp.svg" alt="Frames per second on the tested PC: with the Smooth preset a median of 46.2 real and 93.4 shown, about 67 real without frame generation and cap; the previous base 43.1 real with ray tracing off." width="88%">
</p>

Tested on **one PC only** ([below](#tested-system)), 2560x1440, open world, ray tracing on:

| | Real frames a second | Shown |
|---|---|---|
| **Smooth** (FSR Quality, FSR frame generation 2x, cap 60), 2026-12-07 | **median 46.2**, slowest tenth 39.7 | median 93.4 |
| The title's own upscaler, cap 60, 2026-12-06 | about 59 (held by the cap) | the same |
| **Uncapped** (the title's own upscaler, no cap), 2026-12-06 | about 67 (53 to 73) | the same |
| Previous base (VIctory-xmem), 3 hours, ray tracing **off**, 2026-12-02 | median 43.1 | the same |

### What is new (2026-12-07)

- **The base is larp** (its AMD branch, the v1.2.1 batch) instead of VIctory-xmem: its renderer, its fixes and
  its settings menu, with ray tracing on.
- **A simpler setup:** no driver or Proton to build; Proton Experimental from Steam is used as it is.
- **Settings start fresh:** larp keeps its files in `~/.local/share/larp-linux`, so the installer or the
  launcher asks for your game's folder once more.
- **Keys as before:** F1 the settings menu at its Controls tab, F2 the mouse, F3 the stats box, Page Up and
  Page Down the mouse sensitivity.
- **The pipeline box** in the middle of the screen while pipelines are built.
- **A freeze when flipping a car** is fixed (larp pull request 553 by dot-mike).

### Known problems

- **A ghost behind fast-moving things with frame generation** (the car while driving): FSR 3.1's generator
  fills the road behind it from the car's own movement. A fix is being looked at; frame generation can be
  turned off on the GRAPHICS page.
- The old base's switches (`VICTORY_*`) no longer apply; larp's are `LARP_*`
  ([docs/environment-variables.md](docs/environment-variables.md)).

## Presets

| Preset | Resolution | Upscaler | Frame generation | Cap | For |
|---|---|---|---|---|---|
| **Smooth** (default) | 2560x1440 | AMD FSR Quality | FSR 2x | 60 fps | the tested settings |
| **Uncapped** | 2560x1440 | the title's own | off | none | the most real frames |
| **Low** | 1920x1080 | AMD FSR Performance | off | 30 fps | weaker cards |
| **Medium** | 1920x1080 | AMD FSR Quality | FSR 2x | 60 fps | mid-range cards |
| **High** | 2560x1440 | AMD FSR Quality | off | 60 fps | strong cards |
| **Ultra** | 3840x2160 | AMD FSR Quality | FSR 2x | 60 fps | cards of 16 GB |

Any change on the GRAPHICS page makes the set-up **Custom**; **Back to** returns to the preset.

## Keys

| Key | Does |
|---|---|
| **F1** | The settings menu at its Controls tab (F1 again closes it) |
| **F2** | Holds or frees the mouse |
| **F3** | Shows and hides the stats box in the top left |
| **Page Up, Page Down** | Mouse sensitivity, more and less |
| **Alt+Enter** | Full screen |

larp's own keys work too: **F10** its settings menu, **F6** the mouse, **F9** the stats box's sizes, **[** and
**]** the mouse sensitivity. The game's own controls are in larp's
[docs/controls-and-input.md](docs/controls-and-input.md); the launcher's CONTROLS page chooses the buttons the
game shows (Xbox, PlayStation or keys) and opens your own key file.

## The launcher

| Page | What is there |
|---|---|
| **PLAY** | The presets, the suggested one for your card, what is missing, and Play |
| **GRAPHICS** | Resolution, full screen, frame cap, upscaler, FSR quality, FSR 4, frame generation and its type |
| **PERFORMANCE** | The stats box and the hardware log |
| **SYSTEM** | The game's folder (with **Find it**), launcher music, and what was found on this PC |
| **TOOLS** | Get the DLLs, Update SlaktarnVI, Clear caches, the logs, and **Copy a report** for an issue |
| **CONTROLS** | Keyboard and mouse, button icons, mouse sensitivity, your own keys |

## How it works

larp maps and runs the title's own executable on the PC, translates the console's shaders into DirectX 12
ones, and draws through Proton's DirectX 12 (vkd3d-proton) on AMD's Linux driver. SlaktarnVI builds larp's
Windows program on Linux (Rust with `cargo-xwin`), starts it under Proton Experimental with the settings the
launcher chose (`LARP_*` variables, written by `linux/run.sh`), and keeps every cache and log in
`~/.local/share/larp-linux`. Your game folder is only read.

## Troubleshooting

| What you see | What to do |
|---|---|
| The installer stops at the tools | Install what it names with your distribution's package manager, then run it again |
| A build error such as `clang-cl` or `lld-link` not found | Install clang, lld and llvm (step 1 offers them), then run the installer again |
| "not enough free memory" | Close other programs; the game needs about 12 GB of RAM free |
| The first start waits at the menu | The pipelines are being built; the box in the middle shows how far |
| Something looks wrong after an update | TOOLS, **Clear caches** |
| A ghost behind the car | Frame generation; turn it off on the GRAPHICS page ([Known problems](#known-problems)) |
| It ends without a word | Started from VS Code or another Electron program, it can inherit a realtime limit of 0 and the kernel ends it: start it from a terminal of its own or the desktop's menu |
| Mouse stuck | F2, F1 or Alt+Tab |

Reports are welcome: say what you did and add **Copy a report** from the launcher's TOOLS (read it first; your
folder names are left out). The whole logs are in `~/.local/share/larp-linux/logs/` (`larp.log` the game's,
`launcher.log` the launcher's). **No game files or links to them, please.**

## What SlaktarnVI adds

- A Linux setup: the one-command installer, the build, the DLLs and the start under Proton Experimental
  (`install.sh`, `linux/`)
- The Valhalla launcher with presets, a system check, tools and a bug report
- SlaktarnVI's stats box and the pipeline box, in one see-through style
- SlaktarnVI's keys (F1, F2, F3, Page Up and Down), beside larp's
- Xbox button icons in the game's hints while playing with keyboard and mouse
- A fix for a freeze when a car flips over: larp pull request 553 by dot-mike (the lookup of an object's tint
  stops at an empty slot)
- If the game still freezes, every thread's stack goes into the log before the title's watchdog ends it
- A frame generation line in the log every 5 seconds: real and shown frames

## Tested system

| Part | Version |
|---|---|
| OS | CachyOS, kernel 7.3.5-2-cachyos |
| GPU | AMD Radeon RX 9070 XT (RDNA 4), 16 GB, resizable BAR on |
| GPU driver | Mesa 26.3.1 (RADV), the system's |
| CPU | AMD Ryzen 7 9800X3D (8 cores) |
| RAM | 32 GB |
| Proton | Proton Experimental `experimental-11.0-20261112` |
| Rust | 1.98.1 (`rust-toolchain.toml`), target `x86_64-pc-windows-msvc`, built with `cargo-xwin` |
| Python | 3.14 with PySide6 6.12 (the launcher) |

## For developers

```bash
./linux/setup-build.sh                        # larp.exe, release
LARP_HOME=~/larp-test GAME_DIR=<game> ./linux/run.sh   # start it without the launcher
```

Tests are Windows programs too (`cargo xwin test --no-run`), run under Proton's Wine. Pull requests go through
the checks in `.github/workflows`; one that changes files able to run code at build time waits for the
owner's review. larp's own README is in [docs/README-larp.md](docs/README-larp.md).

## Credits and license

GPL-3.0-or-later, as larp (see [LICENSE](LICENSE)).

- **Base:** [larp](https://github.com/larpcity/larp) by gamingwithhomie and its contributors, on its AMD
  branch; its pull request 553 by dot-mike is taken in.
- **Earlier bases of SlaktarnVI:** [VIctory-xmem](https://github.com/lobomfz/VIctory-xmem) by lobomfz and its
  contributors, on [VIctory](https://github.com/Marvisak/VIctory) by Marvisak and contributors, and the forks
  and authors credited in this repository's history.

Thank you to everyone who reports, measures and sends patches, and to the testers whose logs led to the fixes.
