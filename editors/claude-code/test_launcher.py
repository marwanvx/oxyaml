"""Exercise the plugin's actual stdio command against a loopback release."""

import hashlib
import json
import os
from pathlib import Path
import platform
import re
import shutil
import subprocess
import sys
import tarfile
import tempfile
import zipfile


PLUGIN = Path(__file__).resolve().parent
WINDOWS = os.name == "nt"
STDIO = b"Content-Length: 8\r\n\r\n{\"x\":42}"


def fake_binary(path):
    if WINDOWS:
        source = path.with_suffix(".cs")
        source.write_text(
            """using System;
using System.IO;
public static class FakeOxyaml {
  public static int Main(string[] args) {
    if (args.Length != 1 || args[0] != "--stdio" ||
        Path.GetFileName(Environment.CurrentDirectory) != "nested") return 2;
    Console.OpenStandardInput().CopyTo(Console.OpenStandardOutput());
    return 0;
  }
}
""",
            encoding="utf-8",
        )
        subprocess.run(
            [
                "powershell.exe", "-NoProfile", "-NonInteractive", "-Command",
                "Add-Type -Path $env:FIXTURE_SOURCE -OutputAssembly $env:FIXTURE_BIN "
                "-OutputType ConsoleApplication -ErrorAction Stop",
            ],
            env={**os.environ, "FIXTURE_SOURCE": str(source), "FIXTURE_BIN": str(path)},
            check=True,
        )
    else:
        path.write_text(
            '#!/bin/sh\n[ "$#" = 1 ] && [ "$1" = --stdio ] && '
            '[ "${PWD##*/}" = nested ] || exit 2\nexec cat\n',
            encoding="utf-8",
        )
        path.chmod(0o755)


def smoke_test(scratch):
    plugin = scratch / "plugin with spaces"
    shutil.copytree(PLUGIN, plugin)
    manifest = json.loads((plugin / ".claude-plugin/plugin.json").read_text(encoding="utf-8"))
    config = manifest["lspServers"]["oxyaml"]
    command = [config["command"], *config["args"]]
    cache = scratch / "plugin data"
    env = {
        **os.environ,
        "CLAUDE_PLUGIN_ROOT": str(plugin),
        "CLAUDE_PLUGIN_DATA": str(cache),
        "PATH": os.environ["PATH"] if WINDOWS else os.defpath,
        "NO_PROXY": "127.0.0.1",
    }

    workspace = scratch / "workspace"
    workspace.mkdir()
    subprocess.run(["git", "init", "--quiet"], cwd=workspace, check=True)
    nested = workspace / "nested"
    nested.mkdir()

    def launch(**overrides):
        return subprocess.run(
            command, cwd=nested, env={**env, **overrides},
            input=STDIO, capture_output=True, timeout=30,
        )

    def require_stdio(result):
        assert result.returncode == 0, (result.returncode, result.stderr)
        assert result.stdout == STDIO, result.stdout

    arch = {"amd64": "x86_64", "x86_64": "x86_64", "arm64": "aarch64", "aarch64": "aarch64"}
    native_arch = os.environ.get("PROCESSOR_ARCHITEW6432") or platform.machine()
    suffix = {"Linux": "unknown-linux-musl", "Darwin": "apple-darwin", "Windows": "pc-windows-msvc"}
    target = f"{arch[native_arch.lower()]}-{suffix[platform.system()]}"
    version = f"v{manifest['version']}"
    release_dir = scratch / "releases" / version
    release_dir.mkdir(parents=True)
    bin_dir = scratch / "path with spaces"
    bin_dir.mkdir()
    binary = bin_dir / ("oxyaml.exe" if WINDOWS else "oxyaml")
    fake_binary(binary)

    stem = f"oxyaml-{target}"
    if WINDOWS:
        archive = release_dir / f"{stem}.zip"
        with zipfile.ZipFile(archive, "w", compression=zipfile.ZIP_DEFLATED) as package:
            package.write(binary, f"{stem}/{binary.name}")
    else:
        archive = release_dir / f"{stem}.tar.xz"
        with tarfile.open(archive, "w:xz") as package:
            package.add(binary, arcname=f"{stem}/{binary.name}")

    checksum = archive.with_name(f"{archive.name}.sha256")
    checksum.write_text("0" * 64 + "\n", encoding="ascii")
    with subprocess.Popen(
        [
            sys.executable, "-u", "-m", "http.server", "0",
            "--bind", "127.0.0.1", "--directory", str(release_dir.parent),
        ],
        stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True,
    ) as server:
        try:
            port = re.search(r"port (\d+)", server.stdout.readline()).group(1)
            env["OXYAML_RELEASE_BASE_URL"] = f"http://127.0.0.1:{port}"
            require_stdio(launch(PATH=f"{bin_dir}{os.pathsep}{env['PATH']}"))
            assert not cache.exists(), "PATH binary should bypass the cache"
            print("PASS: PATH takes precedence")

            rejected = launch()
            assert rejected.returncode != 0 and not rejected.stdout, rejected
            assert b"SHA-256 checksum mismatch" in rejected.stderr, rejected.stderr
            assert not any(path.is_file() for path in cache.rglob(binary.name)), (
                "checksum failure installed a binary"
            )
            assert not list(cache.rglob(".download.*")), "checksum failure left staging files"
            print("PASS: checksum mismatch fails and leaves the cache clean")

            digest = hashlib.sha256(archive.read_bytes()).hexdigest()
            checksum.write_text(f"{digest}  {archive.name}\n", encoding="ascii")
            require_stdio(launch())
            assert (cache / "oxyaml" / version / target / binary.name).is_file()
            print("PASS: verified download forwards stdio unchanged")
        finally:
            server.terminate()
            server.wait(timeout=10)

    require_stdio(launch())
    assert not list(cache.rglob(".download.*")), "installation left staging files"
    print("PASS: offline restart reuses the verified binary")


if __name__ == "__main__":
    scratch_root = PLUGIN.parents[1] / "target"
    scratch_root.mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="claude-launcher-", dir=scratch_root) as test_dir:
        smoke_test(Path(test_dir))
