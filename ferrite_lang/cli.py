import argparse
import os
import subprocess
import sys
import tempfile

from . import compile_source
from .diagnostics import FerriteError, VERSION
from .formatter import format_source
from .lsp import run_lsp


def main():
    ap = argparse.ArgumentParser(prog="ferrite", description="Ferrite -> safe Rust transpiler")
    ap.add_argument("command", choices=["check", "build", "run", "fmt", "lsp"])
    ap.add_argument("file", nargs="?")
    ap.add_argument("-o", "--output")
    ap.add_argument("--json", action="store_true", help="machine-readable diagnostics")
    ap.add_argument("--check", action="store_true", help="fmt: exit 1 if the file needs formatting")
    ap.add_argument("--stdout", action="store_true", help="fmt: print formatted source to stdout")
    ap.add_argument("--version", action="version", version=f"ferrite {VERSION}")
    ap.add_argument("prog_args", nargs="*", help="arguments after -- for `run`")
    args = ap.parse_args()

    if args.command == "lsp":
        run_lsp()
        return

    if not args.file:
        ap.error(f"{args.command} needs a .fer file")

    try:
        with open(args.file, encoding="utf-8-sig") as f:
            src = f.read()
    except OSError as ex:
        print(f"error: cannot read {args.file}: {ex}", file=sys.stderr)
        sys.exit(3)

    if args.command == "fmt":
        formatted = format_source(src)
        if args.stdout:
            sys.stdout.write(formatted)
            return
        if args.check:
            if formatted != src:
                print(f"needs formatting: {args.file}", file=sys.stderr)
                sys.exit(1)
            print(f"ok: {args.file} is formatted")
            return
        with open(args.file, "w", encoding="utf-8", newline="\n") as f:
            f.write(formatted)
        print(f"formatted {args.file}")
        return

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
        with open(out_rs, "w", encoding="utf-8", newline="\n") as f:
            f.write(rust)
        print(f"wrote {out_rs}")
        return

    with tempfile.TemporaryDirectory(prefix="ferrite-") as td:
        rs = os.path.join(td, "prog.rs")
        exe = os.path.join(td, "prog.exe" if os.name == "nt" else "prog")
        with open(rs, "w", encoding="utf-8", newline="\n") as f:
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
