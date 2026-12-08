# What else is in SlaktarnVI.AppImage

SlaktarnVI itself (the launcher, `larp.exe` and its shaders) is GPL-3.0-or-later; its source is the
repository this AppImage was built from (`LICENSE` beside this file). No game files are in it, and
no Proton: Proton comes from Steam.

The AppImage also carries, unchanged, these other people's files, under their own licenses (each
license is in `licenses/`):

| What | From | License |
|---|---|---|
| Python 3.12 | [python-build-standalone](https://github.com/astral-sh/python-build-standalone) (Astral), CPython | PSF License and the licenses of its bundled libraries (`usr/python/`) |
| PySide6 and Qt 6 | [PyPI](https://pypi.org/project/PySide6/) (The Qt Company): `PySide6-Essentials`, `PySide6-Addons`, `shiboken6` | LGPL-3.0 (`licenses/Qt-LGPL-3.0.txt`); the source is at https://code.qt.io and https://download.qt.io. The libraries are the unchanged wheels' and can be replaced. |
| FFmpeg (inside Qt Multimedia, for the launcher's music) | the PySide6-Addons wheel | LGPL-2.1-or-later (`licenses/FFmpeg-LGPL-2.1.txt`); the source is at https://ffmpeg.org |
| AMD FidelityFX: `amd_fidelityfx_loader_dx12.dll`, `amd_fidelityfx_upscaler_dx12.dll`, `amd_fidelityfx_framegeneration_dx12.dll` | [FidelityFX SDK v2.4.0](https://github.com/GPUOpen-LibrariesAndSDKs/FidelityFX-SDK/tree/v2.4.0/Kits/FidelityFX/signedbin) (AMD) | AMD's license (`licenses/FidelityFX-license.md`): redistribution permitted with its notices |
| `dxil.dll` | [DirectXShaderCompiler v1.9.2609](https://github.com/microsoft/DirectXShaderCompiler/releases/tag/v1.9.2609) (Microsoft) | `licenses/DXC-LICENSE-MS.txt` (distributable code) and `licenses/DXC-LICENSE-LLVM.txt`. Your use of `dxil.dll` is under Microsoft's terms in `DXC-LICENSE-MS.txt`. |
| `d3dcompiler_47.dll` | Microsoft's Windows SDK, as kept in [mozilla/fxc2](https://github.com/mozilla/fxc2/tree/9aba9b11079303d5577e0e3eb455f4d00f3b5946/dll) | Microsoft's Windows SDK redistributable terms |

AMD, FidelityFX and Radeon are trademarks of Advanced Micro Devices, Inc.; Microsoft and DirectX
are trademarks of Microsoft Corporation; Qt is a trademark of The Qt Company. Their use here only
names what the files are.

## Building it yourself

`linux/appimage/build.sh` in the repository makes the same AppImage from a build of the source
(`linux/setup-build.sh`, then `linux/setup-dlls.sh` for the DLLs). It lists every file it takes
from outside and the SHA-256 each must have.
