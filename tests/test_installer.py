#!/usr/bin/env python3
"""End-to-end installer verification (install.sh on Unix, install.ps1 on Windows).

Spins up an ephemeral localhost HTTP server serving the freshly built Ferrite
binary and a real SHA256SUMS file, verifies:
  1. Valid checksum installs the binary and `ferrite --version` runs cleanly.
  2. Tampered checksum is rejected and does NOT install the binary.
"""
import functools
import hashlib
import http.server
import os
import platform
import re
import shutil
import subprocess
import sys
import tempfile
import threading

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))


def read_cargo_version() -> str:
    cargo = open(os.path.join(ROOT, "compiler", "Cargo.toml"), encoding="utf-8").read()
    m = re.search(r'^version\s*=\s*"([^"]+)"', cargo, re.MULTILINE)
    if not m:
        raise RuntimeError("Could not read version from compiler/Cargo.toml")
    return m.group(1)


def find_built_binary() -> str:
    exe = "ferrite.exe" if os.name == "nt" else "ferrite"
    for profile in ("release", "debug"):
        cand = os.path.join(ROOT, "compiler", "target", profile, exe)
        if os.path.isfile(cand):
            return cand
    raise RuntimeError(f"Built Ferrite binary not found under compiler/target/*/{exe}")


def release_asset_name(ver: str) -> str:
    sys_name = platform.system()
    machine = platform.machine().lower()
    if sys_name == "Windows":
        return f"ferrite-{ver}-windows-x64.exe"
    if sys_name == "Darwin":
        cpu = "arm64" if machine in ("arm64", "aarch64") else "x64"
        return f"ferrite-{ver}-macos-{cpu}"
    if sys_name == "Linux":
        return f"ferrite-{ver}-linux-x64"
    raise RuntimeError(f"Unsupported platform for installer test: {sys_name} {machine}")


def sha256_file(path: str) -> str:
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for chunk in iter(lambda: f.read(65536), b""):
            h.update(chunk)
    return h.hexdigest()


class QuietHandler(http.server.SimpleHTTPRequestHandler):
    def log_message(self, format, *args):
        pass


def run_installer(from_url: str, install_dir: str) -> subprocess.CompletedProcess:
    env = dict(os.environ)
    env["FERRITE_INSTALL_FROM"] = from_url
    env["FERRITE_INSTALL_DIR"] = install_dir
    env["FERRITE_NO_PATH_MODIFY"] = "1"
    if os.name == "nt":
        shell = shutil.which("pwsh") or shutil.which("powershell")
        if not shell:
            raise RuntimeError("Neither pwsh nor powershell found on PATH")
        cmd = [shell, "-NoProfile", "-ExecutionPolicy", "Bypass", "-File", os.path.join(ROOT, "install.ps1")]
    else:
        cmd = ["sh", os.path.join(ROOT, "install.sh")]
    return subprocess.run(cmd, capture_output=True, text=True, env=env, cwd=ROOT, timeout=60)


def main() -> None:
    ver = read_cargo_version()
    src_bin = find_built_binary()
    asset = release_asset_name(ver)
    exe_name = "ferrite.exe" if os.name == "nt" else "ferrite"

    with tempfile.TemporaryDirectory(prefix="ferrite-inst-test-") as td:
        serve_dir = os.path.join(td, "serve")
        os.makedirs(serve_dir)
        staged = os.path.join(serve_dir, asset)
        shutil.copy2(src_bin, staged)
        real_hash = sha256_file(staged)

        sums_path = os.path.join(serve_dir, "SHA256SUMS")
        with open(sums_path, "w", encoding="utf-8", newline="\n") as f:
            f.write(f"{real_hash}  {asset}\n")

        handler = functools.partial(QuietHandler, directory=serve_dir)
        server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), handler)
        port = server.server_address[1]
        thread = threading.Thread(target=server.serve_forever, daemon=True)
        thread.start()
        base_url = f"http://127.0.0.1:{port}"

        try:
            # 1. Valid checksum install
            good_dir = os.path.join(td, "good-bin")
            r = run_installer(base_url, good_dir)
            installed = os.path.join(good_dir, exe_name)
            if r.returncode != 0 or not os.path.isfile(installed):
                print("FAIL  valid installer run:", r.returncode, r.stdout, r.stderr)
                sys.exit(1)
            vr = subprocess.run([installed, "--version"], capture_output=True, text=True, timeout=15)
            if vr.returncode != 0 or f"ferrite {ver}" not in vr.stdout:
                print("FAIL  installed binary --version:", vr.returncode, repr(vr.stdout), repr(vr.stderr))
                sys.exit(1)
            print(f"PASS  installer happy path ({asset} -> {vr.stdout.strip()})")

            # 2. Tampered checksum rejection
            with open(sums_path, "w", encoding="utf-8", newline="\n") as f:
                f.write(f"{'0' * 64}  {asset}\n")
            bad_dir = os.path.join(td, "bad-bin")
            r_bad = run_installer(base_url, bad_dir)
            bad_installed = os.path.join(bad_dir, exe_name)
            combined = (r_bad.stdout + "\n" + r_bad.stderr).lower()
            if os.path.exists(bad_installed):
                print("FAIL  installer installed a file despite tampered SHA-256!")
                sys.exit(1)
            if "checksum mismatch" not in combined:
                print("FAIL  installer did not report checksum mismatch:", r_bad.returncode, combined)
                sys.exit(1)
            if os.name != "nt" and r_bad.returncode == 0:
                print("FAIL  install.sh returned exit 0 on checksum mismatch!")
                sys.exit(1)
            print(f"PASS  installer rejected tampered SHA-256 ({asset})")
        finally:
            server.shutdown()
            server.server_close()


if __name__ == "__main__":
    main()
