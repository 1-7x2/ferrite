#!/usr/bin/env python3
"""Ferrite CLI shim.

Prefers the native Rust `ferrite` binary in `compiler/target/release/` (or `debug/`)
for v0.3 features and sub-millisecond performance. Pass `--python` (or set
`FERRITE_USE_PYTHON=1`) to invoke the legacy v0.2 Python reference implementation.
"""
import os
import subprocess
import sys

ROOT = os.path.dirname(os.path.abspath(__file__))


def _find_native_binary():
    exe = "ferrite.exe" if os.name == "nt" else "ferrite"
    for profile in ("release", "debug"):
        cand = os.path.join(ROOT, "compiler", "target", profile, exe)
        if os.path.isfile(cand):
            return cand
    return None


def main():
    argv = sys.argv[1:]
    force_py = os.environ.get("FERRITE_USE_PYTHON") == "1"
    if "--python" in argv:
        force_py = True
        argv = [a for a in argv if a != "--python"]

    if not force_py:
        native = _find_native_binary()
        if native is not None:
            r = subprocess.run([native] + argv)
            sys.exit(r.returncode)

    sys.argv = [sys.argv[0]] + argv
    from ferrite_lang.cli import main as py_main
    py_main()


if __name__ == "__main__":
    main()
