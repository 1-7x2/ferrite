#!/usr/bin/env python3
"""End-to-end tests: examples must compile with rustc and print exact output;
error demos must be rejected by Ferrite (before rustc) with the right code,
in both human and --json formats."""
import json
import os
import subprocess
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
FERRITE = os.path.join(ROOT, "ferrite.py")
ENV = dict(os.environ)
ENV["PATH"] = os.path.expanduser("~/.cargo/bin") + os.pathsep + ENV.get("PATH", "")

EXPECTED = {
    "hello": "Hello, Ferrite!\nanswer = 42\n",
    "fizzbuzz": "\n".join(
        ["1", "2", "Fizz", "4", "Buzz", "Fizz", "7", "8", "Fizz", "Buzz",
         "11", "Fizz", "13", "14", "FizzBuzz"]) + "\n",
    "shapes": ("circle r=1 area=3.14159\n"
               "rect 2x3 area=6\n"
               "dot area=0\n"
               "total area = 9.14159\n"
               "dist = 5\n"),
    "wordcount": ("the: 3\nquick: 1\nbrown: 1\nfox: 1\njumps: 1\nover: 1\n"
                  "lazy: 1\ndog: 1\nend: 1\nunique words = 9\n"),
    "stats": ("sum = 60\nmean = 20\nbad input gives empty list: true\n"
              "fallback mean = 0\n"),
}

ERRORS = {
    "e_move": "E003", "e_mut": "E004", "e_throws": "E007", "e_method": "E012",
    "e_match": "E014", "e_type": "E010", "e_name": "E011", "e_shadow": "E006",
    "e_try": "E008", "e_return": "E015", "e_cond": "E016", "e_struct": "E020",
    "e_loopmove": "E005", "e_indexmove": "E027",
}

CASES = {
    "a_match_arms": "2\n", "b_mutparam": "5\n", "c_throwsmain": "720\n",
    "e_structmove": "ann\nann\n", "f_catchborrow": "8\nfallback\n",
}
CASE_ERRORS = {"d_matchmove": "E003"}

def run(args):
    return subprocess.run([sys.executable, FERRITE] + args,
                          capture_output=True, text=True, env=ENV, cwd=ROOT)

def main():
    passed, failed = 0, 0
    for name, want in EXPECTED.items():
        r = run(["run", f"examples/{name}.fer"])
        if r.returncode == 0 and r.stdout == want:
            print(f"PASS  examples/{name}.fer (rustc + exact output)")
            passed += 1
        else:
            failed += 1
            print(f"FAIL  examples/{name}.fer  exit={r.returncode}")
            print("  stdout:", repr(r.stdout))
            print("  want:  ", repr(want))
            if r.stderr:
                print("  stderr:", r.stderr[:2000])
    for name, code in ERRORS.items():
        r = run(["check", f"errors/{name}.fer"])
        rj = run(["check", "--json", f"errors/{name}.fer"])
        ok_text = r.returncode == 1 and f"error[{code}]" in r.stderr and "= fix:" in r.stderr
        ok_json = False
        if rj.returncode == 1:
            try:
                d = json.loads(rj.stderr)
                ok_json = d["code"] == code and d["fix"] and d["line"] > 0
            except (ValueError, KeyError):
                pass
        if ok_text and ok_json:
            print(f"PASS  errors/{name}.fer -> {code} (text + json, with fix)")
            passed += 1
        else:
            failed += 1
            print(f"FAIL  errors/{name}.fer  want {code}")
            print("  text:", r.stderr[:800])
            print("  json:", rj.stderr[:400])
    for name, want in CASES.items():
        r = run(["run", f"tests/cases/{name}.fer"])
        if r.returncode == 0 and r.stdout == want:
            print(f"PASS  tests/cases/{name}.fer (rustc + exact output)")
            passed += 1
        else:
            failed += 1
            print(f"FAIL  tests/cases/{name}.fer  exit={r.returncode}")
            print("  stdout:", repr(r.stdout), " want:", repr(want))
            if r.stderr:
                print("  stderr:", r.stderr[:1500])
    for name, code in CASE_ERRORS.items():
        r = run(["check", f"tests/cases/{name}.fer"])
        if r.returncode == 1 and f"error[{code}]" in r.stderr:
            print(f"PASS  tests/cases/{name}.fer -> {code}")
            passed += 1
        else:
            failed += 1
            print(f"FAIL  tests/cases/{name}.fer  want {code}: {r.stderr[:400]}")
    print(f"\n{passed} passed, {failed} failed")
    sys.exit(1 if failed else 0)

if __name__ == "__main__":
    main()
