<p align="center">
  <img src="docs/assets/banner.svg" alt="SlaktarnVI: Valhalla, by Slaktarn. An Xbox Series compatibility layer for Linux and AMD Radeon." width="100%">
</p>

<p align="center">
  <a href="LICENSE"><img alt="License: GPL-3.0-or-later" src="https://img.shields.io/badge/license-GPL--3.0--or--later-2f3542?style=flat-square"></a>
  <img alt="Platform: Linux" src="https://img.shields.io/badge/platform-Linux-2f3542?style=flat-square">
  <img alt="GPU: AMD Radeon" src="https://img.shields.io/badge/GPU-AMD%20Radeon-e5484d?style=flat-square">
  <a href="https://github.com/larpcity/larp"><img alt="Base: larp" src="https://img.shields.io/badge/base-larp-2f3542?style=flat-square"></a>
</p>

<p align="center">
  <a href="#install">Install</a> &nbsp;&middot;&nbsp;
  <a href="#how-it-works">How it works</a> &nbsp;&middot;&nbsp;
  <a href="#performance">Performance</a> &nbsp;&middot;&nbsp;
  <a href="#presets">Presets</a> &nbsp;&middot;&nbsp;
  <a href="#keys">Keys</a> &nbsp;&middot;&nbsp;
  <a href="#help">Help</a> &nbsp;&middot;&nbsp;
  <a href="#credits-and-license">Credits</a>
</p>

<p align="center">
  <img src="docs/assets/glance.svg" alt="At a glance: runs on Linux with an AMD Radeon card; about 46 real frames a second, 93 shown, on an RX 9070 XT at 1440p; one command installs and updates it; no game files included, version 1.0.2.1 needed." width="100%">
</p>

**SlaktarnVI** runs [larp](https://github.com/larpcity/larp) on Linux. larp plays your own copy of an Xbox
Series title on a PC: it runs the title, translates its shaders and lights it with the title's own ray
tracing. SlaktarnVI sets it up under Steam's Proton for AMD Radeon cards and adds the Valhalla launcher, a
stats box and its own keys.

> [!IMPORTANT]
> No game files, code or assets are in this repository, and no binaries built from them. You need your own
> legally obtained copy of the title. This project is not affiliated with or endorsed by the title's developer
> or publisher, nor by Microsoft or AMD.

## Requirements

| Part | What you need |
|---|---|
| **System** | Linux: Arch or CachyOS, Fedora, Debian or Ubuntu |
| **Graphics** | AMD Radeon, RDNA 3 or RDNA 4 recommended, 16 GB for 1440p, resizable BAR on |
| **Memory** | 32 GB of RAM recommended; about 12 GB must be free when the game starts |
| **Proton** | Proton Experimental, installed from Steam (Library, search "Proton Experimental") |
| **Game** | Your own copy, version 1.0.2.1: the folder with its executable and its `.rpf` files |

Windows, or an NVIDIA or Intel card: use [larp](https://github.com/larpcity/larp) itself. SlaktarnVI's setup is
made for Linux and AMD only.

Resizable BAR is in the BIOS as "Above 4G Decoding" and "Re-Size BAR" (or "Smart Access Memory").

## Install

Open a terminal and paste:

```bash
curl -fsSL https://raw.githubusercontent.com/Slaktarn700/SlaktarnVI/main/install.sh | bash
```

It checks your PC and asks before it installs anything. Then it:

1. installs the build tools your system lacks: git, curl, clang, lld, llvm and Python
2. clones this repository into `~/SlaktarnVI`
3. installs Rust in your home folder and builds larp from its source
4. fetches Microsoft's shader compiler and AMD FSR from their makers' releases, each checked by its SHA-256
5. asks where your game is and adds SlaktarnVI to your applications menu

The first install takes 10 to 20 minutes. Nothing else is downloaded by hand, and nothing is installed
system-wide except the packages you agree to. The same command updates it later, as does the launcher's
**TOOLS, Update SlaktarnVI**.

<details>
<summary>Installer options</summary>

| Option | Does |
|---|---|
| `--game <folder>` | Your game's folder, without the question |
| `--dir <folder>` | Clone somewhere else than `~/SlaktarnVI` |
| `--yes` | Yes to every question |
| `--check` | Checks your PC and changes nothing |
| `--no-fsr` | Leaves AMD FSR out |
| `--no-menu`, `--no-launch` | No menu entry; do not start the launcher at the end |

</details>

## Play

Start **SlaktarnVI** from your applications menu, keep the **Smooth** preset and press **PLAY**.

The first start builds the game's pipelines before the menu. A box in the middle of the screen shows how far
it is. This happens once, and again after an update; later starts are quick.

## How it works

<p align="center">
  <img src="docs/assets/how-it-works.svg" alt="The Valhalla launcher sets up and starts larp. larp runs the title and translates its shaders. Proton Experimental runs it on Linux with vkd3d-proton for Direct3D 12. RADV, AMD's Linux driver, draws it." width="100%">
</p>

SlaktarnVI builds larp's Windows program on Linux (Rust with `cargo-xwin`) and starts it under Proton
Experimental with the launcher's settings, given as `LARP_*` variables by `linux/run.sh`.

## Performance

<p align="center">
  <img src="docs/assets/fps-2026-12-07.svg" alt="Frames per second on the tested PC: Smooth preset 46.2 real and 93.4 shown; uncapped about 67 real; previous base 43.1 real with ray tracing off." width="100%">
</p>

| Settings, 2560x1440, open world | Real frames a second | Shown |
|---|---|---|
| **Smooth**: FSR Quality, FSR frame generation 2x, cap 60 (2026-12-07) | median 46.2, slowest tenth 39.7 | median 93.4 |
| The title's own upscaler, cap 60 (2026-12-06) | about 59, held by the cap | the same |
| **Uncapped**: the title's own upscaler, no cap (2026-12-06) | about 67 (53 to 73) | the same |
| Previous base, VIctory-xmem, ray tracing off (2026-12-02) | median 43.1 | the same |

Measured on one PC (see Tested system under [Help](#help)), with ray tracing on unless said.

## Presets

| Preset | Resolution | Upscaler | Frame generation | Cap | For |
|---|---|---|---|---|---|
| **Smooth** | 2560x1440 | AMD FSR Quality | FSR 2x | 60 fps | the tested settings, the default |
| **Uncapped** | 2560x1440 | the title's own | off | none | the most real frames |
| **Low** | 1920x1080 | AMD FSR Performance | off | 30 fps | weaker cards |
| **Medium** | 1920x1080 | AMD FSR Quality | FSR 2x | 60 fps | mid-range cards |
| **High** | 2560x1440 | AMD FSR Quality | off | 60 fps | strong cards |
| **Ultra** | 3840x2160 | AMD FSR Quality | FSR 2x | 60 fps | cards with 16 GB |

A change on the GRAPHICS page makes it **Custom**; **Back to** returns to the preset. FSR here is FSR 3.1:
Proton Experimental does not offer FSR 4 yet.

## Keys

| Key | Does |
|---|---|
| **F1** | The settings menu at its Controls tab; F1 again closes it |
| **F2** | Holds or frees the mouse |
| **F3** | Shows or hides the stats box: real and shown frame rate, frame time, 30 s high, low and average, CPU, GPU, RAM and VRAM |
| **Page Up**, **Page Down** | Mouse sensitivity, more or less |
| **Alt+Enter** | Full screen |

larp's own keys work as well: **F10** its menu, **F6** the mouse, **F9** the stats box's sizes, **[** and **]**
the mouse sensitivity. The game's controls are in [docs/controls-and-input.md](docs/controls-and-input.md). The
launcher's CONTROLS page picks the buttons the game shows (Xbox, PlayStation or keys) and opens your own key
file.

## The launcher

| Page | What is there |
|---|---|
| **PLAY** | The presets, the one suggested for your card, anything missing, and Play |
| **GRAPHICS** | Resolution, full screen, frame cap, upscaler and its quality, frame generation and its type |
| **PERFORMANCE** | The stats box and the hardware log |
| **SYSTEM** | The game's folder (with **Find it**), launcher music, and what was found on this PC |
| **TOOLS** | Get the DLLs, Update SlaktarnVI, Clear caches, the logs, and **Copy a report** |
| **CONTROLS** | Keyboard and mouse, button icons, mouse sensitivity, your own keys |

## What is new

**2026-12-07**

- The base is **larp** (its AMD branch, the v1.2.1 batch) instead of VIctory-xmem, with ray tracing on.
- A simpler setup: no driver or Proton to build.
- Settings start fresh in `~/.local/share/larp-linux`, so the game's folder is asked for once more.
- SlaktarnVI's keys as before: F1, F2, F3, Page Up and Page Down.
- The pipeline box in the middle of the screen, with "Be patient please." under it.
- A freeze when flipping a car is fixed (larp pull request 553 by dot-mike).

**Known problems**

- Frame generation leaves a ghost behind fast-moving things, such as the car while driving. A fix is being
  looked at; frame generation can be turned off on the GRAPHICS page.
- The previous base's `VICTORY_*` switches no longer apply. larp's are `LARP_*`
  ([docs/environment-variables.md](docs/environment-variables.md)).

## Help

| What you see | What to do |
|---|---|
| The installer stops at the tools | Install what it names, then run it again |
| `clang-cl` or `lld-link` not found while building | Install clang, lld and llvm, then run the installer again |
| "not enough free memory" | Close other programs: about 12 GB of RAM must be free |
| The first start waits at the menu | The pipelines are being built; the box in the middle shows how far |
| Something looks wrong after an update | TOOLS, **Clear caches** |
| A ghost behind the car | Frame generation; turn it off on the GRAPHICS page |
| It ends without a word | Started from VS Code or another Electron program it can inherit a realtime limit of 0: start it from its own terminal or the menu |
| The mouse is stuck | F2, F1 or Alt+Tab |

To report a problem, open an [issue](https://github.com/Slaktarn700/SlaktarnVI/issues) with what you did and
**Copy a report** from the launcher's TOOLS. Read it first; your folder names are left out. The logs are in
`~/.local/share/larp-linux/logs/`: `larp.log` for the game, `launcher.log` for the launcher. Please post no game
files, screenshots of the game, or links to them.

<details>
<summary><b>Tested system</b></summary>

| Part | Version |
|---|---|
| OS | CachyOS, kernel 7.3.5-2-cachyos |
| GPU | AMD Radeon RX 9070 XT (RDNA 4), 16 GB, resizable BAR on |
| GPU driver | Mesa 26.3.1 (RADV), the system's |
| CPU | AMD Ryzen 7 9800X3D, 8 cores |
| RAM | 32 GB |
| Proton | Proton Experimental `experimental-11.0-20261112` |
| Rust | 1.98.1, target `x86_64-pc-windows-msvc`, built with `cargo-xwin` |
| Python | 3.14 with PySide6 6.12, for the launcher |

</details>

<details>
<summary><b>For developers</b></summary>

```bash
./linux/setup-build.sh                                   # larp.exe, release build
LARP_HOME=~/larp-test GAME_DIR=<game folder> ./linux/run.sh   # start it without the launcher
```

Tests are Windows programs too (`cargo xwin test --no-run`) and run under Proton's Wine. Pull requests go
through the checks in `.github/workflows`; one that changes files able to run code at build time waits for the
owner's review. larp's own README is in [docs/README-larp.md](docs/README-larp.md).

</details>

## Credits and license

GPL-3.0-or-later, as larp ([LICENSE](LICENSE)).

- **Base:** [larp](https://github.com/larpcity/larp) by gamingwithhomie and its contributors, on its AMD branch.
  Its pull request 553 by dot-mike is taken in.
- **Earlier bases:** [VIctory-xmem](https://github.com/lobomfz/VIctory-xmem) by lobomfz and its contributors, on
  [VIctory](https://github.com/Marvisak/VIctory) by Marvisak and contributors, with the forks and authors
  credited in this repository's history.

Thank you to everyone who reports, measures and sends patches.
