import argparse
import os
import subprocess
import sys
import tempfile

from . import compile_source
from .diagnostics import FerriteError

def main():
    ap = argparse.ArgumentParser(prog="ferrite", description="Ferrite → safe Rust transpiler")
    ap.add_argument("command", choices=["check", "build", "run"])
    ap.add_argument("file")
    ap.add_argument("-o", "--output")
    ap.add_argument("--json", action="store_true", help="machine-readable diagnostics")
    ap.add_argument("prog_args", nargs="*", help="arguments after -- for `run`")
    args = ap.parse_args()

    try:
        with open(args.file, encoding="utf-8") as f:
            src = f.read()
    except OSError as ex:
        print(f"error: cannot read {args.file}: {ex}", file=sys.stderr)
        sys.exit(3)

    try:
        rust = compile_source(src, args.file)
    except FerriteError as err:
        print(err.to_json(args.file) if args.json else err.render(args.file, src), file=sys.stderr)
        sys.exit(1)

    if args.command == "check":
        print(f"ok: {args.file} checks clean")
        return

    out_rs = args.output or os.path.splitext(args.file)[0] + ".rs"
    if args.command == "build":
        with open(out_rs, "w", encoding="utf-8") as f:
            f.write(rust)
        print(f"wrote {out_rs}")
        return

    with tempfile.TemporaryDirectory(prefix="ferrite-") as td:
        rs = os.path.join(td, "prog.rs")
        exe = os.path.join(td, "prog")
        with open(rs, "w", encoding="utf-8") as f:
            f.write(rust)
        cc = subprocess.run(["rustc", "--edition", "2021", "-O", "-A", "warnings",
                             "-o", exe, rs], capture_output=True, text=True)
        if cc.returncode != 0:
            print("error: rustc rejected generated code (transpiler bug):\n" + cc.stderr,
                  file=sys.stderr)
            sys.exit(2)
        r = subprocess.run([exe] + args.prog_args)
        sys.exit(r.returncode)

if __name__ == "__main__":
    main()
