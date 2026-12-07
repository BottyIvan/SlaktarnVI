import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest


ROOT = Path(__file__).resolve().parents[1]
LINUX = ROOT / "linux"
OVERRIDES = (
    "SLAKTARNVI_ENV", "LARP_HOME", "XDG_CACHE_HOME", "CARGO_HOME",
    "CARGO_TARGET_DIR", "MSD3D", "FIDELITYFX_DIR", "DXC_DIR", "PIP_CACHE_DIR",
    "PROTON", "EXE", "LARP_EXE", "GAME_DIR", "PATCHED",
)


class IsolatedEnvironmentTests(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.base = Path(self.tmp.name) / "environment with spaces"
        self.base.mkdir()
        self.env = {k: v for k, v in os.environ.items() if k not in OVERRIDES}
        self.env["SLAKTARNVI_ENV"] = str(self.base)

    def run_bash(self, *args):
        return subprocess.run(
            ["bash", *args], cwd=ROOT, env=self.env, text=True, capture_output=True
        )

    def test_paths_and_overrides(self):
        self.env["MSD3D"] = str(self.base / "custom-dlls")
        result = self.run_bash(
            "-c",
            'source linux/isolated-env.sh && source linux/isolated-env.sh && '
            'printf "%s\\n" "$LARP_HOME" "$CARGO_TARGET_DIR" "$MSD3D" "$PATH"',
        )
        self.assertEqual(result.returncode, 0, result.stderr)
        data, target, dlls, path = result.stdout.splitlines()
        self.assertEqual(data, str(self.base / "larp-data"))
        self.assertEqual(target, str(self.base / "target-current"))
        self.assertEqual(dlls, str(self.base / "custom-dlls"))
        self.assertEqual(path.split(":").count(str(self.base / "python/bin")), 1)

    def test_relative_environment_is_rejected(self):
        self.env["SLAKTARNVI_ENV"] = "relative"
        result = self.run_bash("linux/valhalla.sh", "--dry-run")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("must be an absolute directory", result.stderr)

    def test_launcher_and_dll_setup_use_same_paths(self):
        python = self.base / "python/bin/python"
        python.parent.mkdir(parents=True)
        python.symlink_to(sys.executable)
        ms = self.base / "keep/ms-d3d"
        fx = self.base / "spin/keep/fidelityfx"
        for folder in (ms, fx):
            folder.mkdir(parents=True)
        dll = bytearray(b"MZ" + bytes(0x3A) + (0x40).to_bytes(4, "little") + b"PE\0\0" + bytes(20 + 240 + 40))
        dll[0x44:0x46], dll[0x46:0x48], dll[0x54:0x56] = (
            (0x8664).to_bytes(2, "little"), (1).to_bytes(2, "little"), (240).to_bytes(2, "little")
        )
        for folder, names in (
            (ms, ("d3dcompiler_47.dll", "dxil.dll")),
            (fx, ("amd_fidelityfx_upscaler_dx12.dll", "amd_fidelityfx_framegeneration_dx12.dll",
                  "amd_fidelityfx_loader_dx12.dll")),
        ):
            for name in names:
                (folder / name).write_bytes(dll)
        result = self.run_bash("linux/setup-dlls.sh", "--check")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("all there", result.stdout)
        code = (
            "import json,sys; sys.path.insert(0,'linux/launcher'); import valhalla as v; "
            "print(json.dumps([str(v.EXE), v.shader_compiler()[1], v.fsr_there()]))"
        )
        result = self.run_bash(
            "-c", 'source linux/isolated-env.sh && exec "$1" -B -I -c "$2"',
            "bash", str(python), code,
        )
        self.assertEqual(result.returncode, 0, result.stderr)
        exe, compiler, fsr = json.loads(result.stdout)
        self.assertEqual(exe, str(self.base / "target-current/x86_64-pc-windows-msvc/release/larp.exe"))
        self.assertTrue(compiler)
        self.assertTrue(fsr)
        result = self.run_bash("linux/valhalla.sh", "--dry-run")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn(f"LARP_EXE={exe}\n", result.stdout)
        self.assertIn(f"LARP_HOME={self.base / 'larp-data'}\n", result.stdout)

    def test_build_check_and_runner_use_isolated_target(self):
        target = self.base / "target-current"
        exe = target / "x86_64-pc-windows-msvc/release/larp.exe"
        exe.parent.mkdir(parents=True)
        exe.touch()
        (target / "shader-replace").mkdir()
        result = self.run_bash("linux/setup-build.sh", "--check")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("ok      larp.exe", result.stdout)
        result = self.run_bash("linux/run.sh")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("game's folder is not there", result.stderr)

    def test_game_environment_is_used_until_a_folder_is_saved(self):
        self.env["GAME_DIR"] = str(self.base / "game")
        code = (
            "import json,sys; sys.path.insert(0,'linux/launcher'); import valhalla as v; "
            "print(json.dumps([str(v.Settings().game_path()), str(v.Settings(game_dir='/chosen').game_path())]))"
        )
        result = self.run_bash("-c", 'python3 -B -I -c "$1"', "bash", code)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(json.loads(result.stdout), [str(self.base / "game"), "/chosen"])

    def test_build_toolbox_forwards_only_relevant_environment(self):
        code = (
            "import json,sys; sys.path.insert(0,'linux/launcher'); import valhalla as v; "
            "env={'SLAKTARNVI_BUILD_TOOLBOX':'builder','SLAKTARNVI_ENV':'/a b',"
            "'MSD3D':'/dlls','UNRELATED_SECRET':'not forwarded'}; "
            "print(json.dumps([v.build_step(['bash','setup.sh'],env),"
            "v.build_step(['bash','setup.sh'],{})]))"
        )
        result = self.run_bash("-c", 'python3 -B -I -c "$1"', "bash", code)
        self.assertEqual(result.returncode, 0, result.stderr)
        isolated, ordinary = json.loads(result.stdout)
        self.assertEqual(isolated, [
            "toolbox", "run", "--container", "builder", "env", "SLAKTARNVI_ENV=/a b",
            "MSD3D=/dlls", "bash", "setup.sh",
        ])
        self.assertEqual(ordinary, ["bash", "setup.sh"])

if __name__ == "__main__":
    unittest.main()
