#!/usr/bin/env python3
"""End-to-end integration test suite for Ferrite v0.3.

Tests:
- All example programs (including Arena graphs, Set/slices, multi-file modules, file I/O)
- Built-in `ferrite test` runner on programs and library modules
- All diagnostic error demos (text + --json + fix)
- Regression test cases
- Deterministic auto-fixer (`ferrite fix`)
- Canonical formatter (`ferrite fmt`, idempotency, all examples)
- Native Rust LSP (`initialize`, diagnostics, formatting, hover, codeAction, completion, shutdown)
- Interactive REPL (`ferrite repl`)
- GBNF grammar generation (`ferrite gbnf`)
- Mocked local-model repair loop (`tools/agent_loop.py` with `--autofix`)
- WebAssembly compiler core (`tests/test_wasm.mjs`, when Node is available)
"""
import json
import os
import shutil
import subprocess
import sys
import tempfile

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
FERRITE_PY = os.path.join(ROOT, "ferrite.py")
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
    "wordfreq": ("and: 2\nbat: 1\ncat: 1\nhat: 1\nthe: 3\n"
                 "distinct = 5\n"),
    "grades": ("ann: avg=90\nbob: avg=72.5\ncy: avg=-1\n"
               "sorted: apple, banana, fig, pear\nlast = pear\n"
               "has zed: false\ndee first score = 100\n"),
    "graph_bfs": "nodes = 4\nbfs = A -> B -> C -> D\n",
    "sets_and_slices": ("unique tags: ferrite, llm, rust\n"
                        "count = 3\n"
                        "removed llm: true\n"
                        "prefix = Ferr\n"
                        "mid len = 3\n"
                        "safe get(99) = -1\n"
                        "points equal: true\n"),
    "json_config": ("app = ferrite\n"
                    "tls = true\n"
                    "port0 = 8080\n"
                    "kind = obj:3\n"
                    'json = {"count":2,"name":"ferrite","ok":true}\n'),
    "parallel_workers": "count = 4\nsum = 30\n",
    "tcp_echo": "ECHO: hello ferrite\n",
    "http_json_loopback": "get = 200 ok 123\npost = 200 echo=true\n",
}

ERRORS = {
    "e_move": "E003", "e_mut": "E004", "e_throws": "E007", "e_method": "E012",
    "e_match": "E014", "e_type": "E010", "e_name": "E011", "e_shadow": "E006",
    "e_try": "E008", "e_return": "E015", "e_cond": "E016", "e_struct": "E020",
    "e_loopmove": "E005", "e_indexmove": "E027", "e_maybe_infer": "E031",
    "e_mapkey": "E032", "e_whilecondmove": "E005", "e_maybe_match": "E014",
    "e_setkey": "E032", "e_import_missing": "E033",
    "e_import_cycle_a": "E034", "e_semicolon": "E001",
    "e_spawn_move": "E003", "e_spawn_return": "E036",
}

CASES = {
    "a_match_arms": "2\n", "b_mutparam": "5\n", "c_throwsmain": "720\n",
    "e_structmove": "ann\nann\n", "f_catchborrow": "8\nfallback\n",
    "g_map_maybe": "found 15\ntrue\n0\n",
    "h_map_ops": "2\ntrue\n25\nfalse\n31\ntrue\ntrue\nann\n1\ntrue\n",
    "i_list_maybe": "3,1\ntrue\na-b-c\napple fig pear\napple\n2.5\n",
    "j_maybe_contexts": "true\n2\n5\n7\n-1\n8\n",
}
CASE_ERRORS = {"d_matchmove": "E003"}


def ferrite_cmd():
    exe = "ferrite.exe" if os.name == "nt" else "ferrite"
    for profile in ("release", "debug"):
        cand = os.path.join(ROOT, "compiler", "target", profile, exe)
        if os.path.isfile(cand):
            return [cand]
    return [sys.executable, FERRITE_PY]


def run(args, **kw):
    return subprocess.run(ferrite_cmd() + args,
                          capture_output=True, text=True, env=ENV, cwd=ROOT, **kw)


def check_version():
    r = run(["--version"])
    if r.returncode == 0 and r.stdout.startswith("ferrite "):
        print(f"PASS  --version ({r.stdout.strip()})")
        return 1, 0
    print("FAIL  --version:", repr(r.stdout), repr(r.stderr))
    return 0, 1


def check_modules_and_tests():
    passed = failed = 0
    r = run(["run", "examples/modules_demo/main.fer"])
    want = "sum = (4, 6)\ndot = 11\n"
    if r.returncode == 0 and r.stdout == want:
        print("PASS  examples/modules_demo/main.fer (multi-file import)")
        passed += 1
    else:
        failed += 1
        print("FAIL  examples/modules_demo/main.fer", r.returncode, repr(r.stdout), r.stderr[:400])

    r = run(["test", "examples/unit_tests.fer"])
    if r.returncode == 0 and "3 passed, 0 failed" in r.stdout:
        print("PASS  ferrite test examples/unit_tests.fer (3 built-in tests)")
        passed += 1
    else:
        failed += 1
        print("FAIL  ferrite test examples/unit_tests.fer", r.returncode, repr(r.stdout), r.stderr[:400])

    r = run(["test", "examples/modules_demo/math.fer"])
    if r.returncode == 0 and "1 passed, 0 failed" in r.stdout:
        print("PASS  ferrite test examples/modules_demo/math.fer (library without main)")
        passed += 1
    else:
        failed += 1
        print("FAIL  ferrite test math.fer", r.returncode, repr(r.stdout), r.stderr[:400])

    with tempfile.TemporaryDirectory(prefix="ferrite-io-") as td:
        tmp = os.path.join(td, "sample.txt")
        r = run(["run", "examples/file_io.fer", "--", tmp])
        if r.returncode == 0 and r.stdout == "exists = true\nlines = 3\n":
            print("PASS  examples/file_io.fer (args + write_file + read_file)")
            passed += 1
        else:
            failed += 1
            print("FAIL  examples/file_io.fer", r.returncode, repr(r.stdout), r.stderr[:400])

    # Test `ferrite init`, `ferrite run` via ferrite.toml, and directory `ferrite test`
    with tempfile.TemporaryDirectory(prefix="ferrite-proj-") as td:
        proj = os.path.join(td, "demo_app")
        ri = run(["init", proj])
        rr = subprocess.run(ferrite_cmd() + ["run"], capture_output=True, text=True, env=ENV, cwd=proj)
        rt = subprocess.run(ferrite_cmd() + ["test"], capture_output=True, text=True, env=ENV, cwd=proj)
        if (ri.returncode == 0 and rr.returncode == 0 and "Hello, demo_app!" in rr.stdout
                and rt.returncode == 0 and "1 file(s) passed, 0 failed" in rt.stdout):
            print("PASS  ferrite init + ferrite.toml run + workspace test discovery")
            passed += 1
        else:
            failed += 1
            print("FAIL  ferrite project workflow:", ri.returncode, rr.returncode, repr(rr.stdout),
                  rt.returncode, repr(rt.stdout), rt.stderr[:400])

    return passed, failed


def check_autofix():
    broken = (
        "// rust-style comment\n"
        "fn main() {\n"
        "    let x = 1;\n"
        "    x = x + 1;\n"
        "    let s = \"hello\";\n"
        "    let t = s;\n"
        "    if x > 0 && true {\n"
        "        print(s.lenght());\n"
        "        print(t);\n"
        "    }\n"
        "}\n"
    )
    with tempfile.TemporaryDirectory(prefix="ferrite-fix-") as td:
        p = os.path.join(td, "broken.fer")
        with open(p, "w", encoding="utf-8", newline="\n") as f:
            f.write(broken)
        fx = run(["fix", p])
        rr = run(["run", p])
        if fx.returncode == 0 and rr.returncode == 0 and rr.stdout == "5\nhello\n":
            print("PASS  ferrite fix repairs //, ;, mut, move, &&, and method typo")
            return 1, 0
        print("FAIL  ferrite fix:", fx.returncode, fx.stdout, fx.stderr, rr.returncode, repr(rr.stdout))
        return 0, 1


def check_gbnf():
    r = run(["gbnf"])
    if r.returncode == 0 and "root" in r.stdout and "Arena<" in r.stdout and "HttpRes" in r.stdout:
        print("PASS  ferrite gbnf emits valid v0.5 grammar")
        return 1, 0
    print("FAIL  ferrite gbnf:", r.returncode, r.stderr[:300])
    return 0, 1


def check_lint():
    bad = (
        "fn main() throws {\n"
        "    let ch = Channel<Int>()\n"
        "    let x = try ch.recv()\n"
        "    print(x)\n"
        "}\n"
    )
    with tempfile.TemporaryDirectory(prefix="ferrite-lint-") as td:
        p = os.path.join(td, "deadlock.fer")
        with open(p, "w", encoding="utf-8", newline="\n") as f:
            f.write(bad)
        r = run(["lint", "--json", p])
        clean = run(["lint", "examples/parallel_workers.fer"])
        ok = False
        if r.returncode == 1:
            try:
                ws = json.loads(r.stdout)
                ok = any(w.get("code") == "W001" for w in ws)
            except ValueError:
                pass
        if ok and clean.returncode == 0:
            print("PASS  ferrite lint catches W001 deadlock and passes clean examples")
            return 1, 0
        print("FAIL  ferrite lint:", r.returncode, repr(r.stdout), clean.returncode, repr(clean.stderr))
        return 0, 1


def check_repl():
    script = "let x = 20\nlet y = 22\nx + y\n:quit\n"
    r = subprocess.run(ferrite_cmd() + ["repl"], input=script,
                       capture_output=True, text=True, env=ENV, cwd=ROOT, timeout=60)
    if r.returncode == 0 and "42" in r.stdout:
        print("PASS  ferrite repl evaluates stateful session")
        return 1, 0
    print("FAIL  ferrite repl:", r.returncode, repr(r.stdout), repr(r.stderr[:400]))
    return 0, 1


def check_formatter():
    messy = 'fn main() {\nlet x=1\nif x>0{\nprint("hi")   # comment\n}\n}\n'
    want = ('fn main() {\n    let x = 1\n    if x > 0 {\n'
            '        print("hi")  # comment\n    }\n}\n')
    passed = failed = 0
    with tempfile.TemporaryDirectory(prefix="ferrite-fmt-") as td:
        path = os.path.join(td, "messy.fer")
        with open(path, "w", encoding="utf-8", newline="\n") as f:
            f.write(messy)
        r = run(["fmt", "--stdout", path])
        if r.returncode == 0 and r.stdout == want:
            print("PASS  fmt --stdout canonicalizes spacing and indentation")
            passed += 1
        else:
            failed += 1
            print("FAIL  fmt --stdout")
            print("  got: ", repr(r.stdout))
            print("  want:", repr(want))
            if r.stderr:
                print("  stderr:", r.stderr[:800])
        before = run(["fmt", "--check", path])
        after = run(["fmt", path])
        check = run(["fmt", "--check", path])
        with open(path, encoding="utf-8") as f:
            first = f.read()
        again = run(["fmt", path])
        with open(path, encoding="utf-8") as f:
            second = f.read()
        if (before.returncode == 1 and after.returncode == 0 and
                check.returncode == 0 and first == want and again.returncode == 0 and
                second == first):
            print("PASS  fmt in-place + --check + idempotent")
            passed += 1
        else:
            failed += 1
            print("FAIL  fmt in-place/check/idempotent",
                  before.returncode, after.returncode, check.returncode, again.returncode)
    targets = [f"examples/{n}.fer" for n in EXPECTED]
    targets += [f"tests/cases/{n}.fer" for n in CASES]
    targets += ["examples/file_io.fer", "examples/unit_tests.fer",
                "examples/modules_demo/math.fer", "examples/modules_demo/main.fer"]
    bad = []
    with tempfile.TemporaryDirectory(prefix="ferrite-fmt-") as td:
        for i, rel in enumerate(targets):
            src = open(os.path.join(ROOT, rel), encoding="utf-8-sig").read().replace("\r\n", "\n")
            r = run(["fmt", "--stdout", os.path.join(ROOT, rel)])
            if r.returncode != 0:
                bad.append(rel)
                continue
            formatted = r.stdout
            if formatted != src:
                bad.append(rel + " (not canonical)")
            if rel in ("examples/unit_tests.fer", "examples/modules_demo/math.fer", "examples/modules_demo/main.fer"):
                continue
            tmp = os.path.join(td, f"f{i}.fer")
            with open(tmp, "w", encoding="utf-8", newline="\n") as f:
                f.write(formatted)
            c = run(["check", tmp])
            if c.returncode != 0:
                bad.append(rel + " (check failed: " + c.stderr[:200] + ")")
    if not bad:
        print(f"PASS  fmt keeps {len(targets)} programs canonical and valid")
        passed += 1
    else:
        failed += 1
        print("FAIL  fmt validity:", bad)
    return passed, failed


def frame(obj):
    body = json.dumps(obj).encode("utf-8")
    return f"Content-Length: {len(body)}\r\n\r\n".encode("ascii") + body


def parse_frames(data):
    objs = []
    while data:
        hdr, sep, rest = data.partition(b"\r\n\r\n")
        if not sep:
            break
        length = 0
        for line in hdr.decode("ascii", errors="replace").split("\r\n"):
            if line.lower().startswith("content-length:"):
                length = int(line.split(":", 1)[1].strip())
        body, data = rest[:length], rest[length:]
        objs.append(json.loads(body.decode("utf-8")))
    return objs


def check_lsp():
    bad_src = 'fn main() {\n    let a = "x"\n    let b = a\n    print(a)\n}\n'
    good_src = 'fn main() {\n    let greeting = "hello"\n    print(greeting)\n}\n'
    messy = "fn main() {\nlet x=1\nprint(x)\n}\n"
    msgs = [
        {"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {}},
        {"jsonrpc": "2.0", "method": "initialized", "params": {}},
        {"jsonrpc": "2.0", "method": "textDocument/didOpen",
         "params": {"textDocument": {"uri": "file:///bad.fer", "languageId": "ferrite",
                                     "version": 1, "text": bad_src}}},
        {"jsonrpc": "2.0", "id": 2, "method": "textDocument/codeAction",
         "params": {"textDocument": {"uri": "file:///bad.fer"},
                    "range": {"start": {"line": 3, "character": 0}, "end": {"line": 3, "character": 12}},
                    "context": {"diagnostics": []}}},
        {"jsonrpc": "2.0", "method": "textDocument/didOpen",
         "params": {"textDocument": {"uri": "file:///good.fer", "languageId": "ferrite",
                                     "version": 1, "text": good_src}}},
        {"jsonrpc": "2.0", "id": 3, "method": "textDocument/hover",
         "params": {"textDocument": {"uri": "file:///good.fer"},
                    "position": {"line": 2, "character": 12}}},
        {"jsonrpc": "2.0", "method": "textDocument/didChange",
         "params": {"textDocument": {"uri": "file:///good.fer", "version": 2},
                    "contentChanges": [{"text": 'fn main() {\n    let greeting = "hello"\n    print(greeting.)\n}\n'}]}},
        {"jsonrpc": "2.0", "id": 4, "method": "textDocument/completion",
         "params": {"textDocument": {"uri": "file:///good.fer"},
                    "position": {"line": 2, "character": 19}}},
        {"jsonrpc": "2.0", "method": "textDocument/didOpen",
         "params": {"textDocument": {"uri": "file:///messy.fer", "languageId": "ferrite",
                                     "version": 1, "text": messy}}},
        {"jsonrpc": "2.0", "id": 5, "method": "textDocument/formatting",
         "params": {"textDocument": {"uri": "file:///messy.fer"}}},
        {"jsonrpc": "2.0", "id": 6, "method": "shutdown", "params": {}},
        {"jsonrpc": "2.0", "method": "exit", "params": {}},
    ]
    data = b"".join(frame(m) for m in msgs)
    r = subprocess.run(ferrite_cmd() + ["lsp"], input=data,
                       capture_output=True, env=ENV, cwd=ROOT, timeout=60)
    objs = parse_frames(r.stdout)
    by_id = {o.get("id"): o for o in objs if "id" in o}
    diags = {}
    for o in objs:
        if o.get("method") == "textDocument/publishDiagnostics":
            p = o["params"]
            diags.setdefault(p["uri"], []).append(p["diagnostics"])
    caps = by_id.get(1, {}).get("result", {}).get("capabilities", {})
    actions = by_id.get(2, {}).get("result") or []
    hover = by_id.get(3, {}).get("result") or {}
    comp = by_id.get(4, {}).get("result") or []
    comp_labels = {c.get("label") for c in comp}
    ok = (
        r.returncode == 0
        and caps.get("documentFormattingProvider") is True
        and caps.get("codeActionProvider") is True
        and caps.get("hoverProvider") is True
        and diags.get("file:///bad.fer") and diags["file:///bad.fer"][0]
        and diags["file:///bad.fer"][0][0]["code"] == "E003"
        and diags["file:///bad.fer"][0][0]["range"]["start"]["line"] == 3
        and "fix:" in diags["file:///bad.fer"][0][0]["message"]
        and len(actions) >= 1 and ".clone()" in actions[0].get("title", "")
        and "greeting: Str" in hover.get("contents", {}).get("value", "")
        and "len" in comp_labels and "split" in comp_labels
        and by_id.get(5, {}).get("result")
        and "    let x = 1" in by_id[5]["result"][0]["newText"]
        and by_id.get(6, {}).get("result", "missing") is None
    )
    if ok:
        print("PASS  lsp: initialize, diagnostics, quickfix, hover, dot-completion, format, shutdown")
        return 1, 0
    print("FAIL  lsp: exit=", r.returncode)
    print("  stderr:", r.stderr[:500])
    print("  by_id:", json.dumps(by_id, indent=2)[:1500])
    return 0, 1


def check_agent_loop():
    import http.server
    import threading
    requests_seen = []
    replies = [
        '```ferrite\nfn main() {\n    let a = "x"\n    let b = a\n    print(a)\n}\n```',
        '```ferrite\nfn main() {\n    print("loop ok")\n}\n```',
    ]

    class Handler(http.server.BaseHTTPRequestHandler):
        def do_POST(self):
            n = int(self.headers.get("Content-Length", "0"))
            body = json.loads(self.rfile.read(n).decode("utf-8"))
            requests_seen.append(body)
            content = replies[min(len(requests_seen) - 1, len(replies) - 1)]
            out = json.dumps({"choices": [{"message": {"role": "assistant", "content": content}}]}).encode("utf-8")
            self.send_response(200)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(out)))
            self.end_headers()
            self.wfile.write(out)

        def log_message(self, *a):
            pass

    server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Handler)
    port = server.server_address[1]
    t = threading.Thread(target=server.serve_forever, daemon=True)
    t.start()
    r = None
    try:
        with tempfile.TemporaryDirectory(prefix="ferrite-agent-") as td:
            out = os.path.join(td, "prog.fer")
            r = subprocess.run(
                [sys.executable, os.path.join(ROOT, "tools", "agent_loop.py"),
                 "--model", "mock", "--prompt", "print loop ok", "--out", out,
                 "--endpoint", f"http://127.0.0.1:{port}/v1/chat/completions"],
                capture_output=True, text=True, env=ENV, cwd=ROOT, timeout=120)
    finally:
        server.shutdown()
        server.server_close()
    ok = (
        r is not None and r.returncode == 0 and "loop ok" in r.stdout
        and len(requests_seen) == 2
        and requests_seen[0]["messages"][0]["role"] == "system"
        and "Ferrite" in requests_seen[0]["messages"][0]["content"]
        and any("E003" in m["content"] and "fix" in m["content"]
                for m in requests_seen[1]["messages"][-1:])
    )
    if ok:
        print("PASS  tools/agent_loop.py compile->fix loop (mock model)")
        return 1, 0
    print("FAIL  tools/agent_loop.py", r.returncode if r else None,
          repr(r.stdout if r else ""), repr(r.stderr[:500] if r else ""), len(requests_seen))
    return 0, 1


def check_wasm():
    wasm_file = os.path.join(ROOT, "playground", "ferrite_wasm.wasm")
    if not os.path.isfile(wasm_file) or not shutil.which("node"):
        return 0, 0
    r = subprocess.run(["node", os.path.join(ROOT, "tests", "test_wasm.mjs")],
                       capture_output=True, text=True, env=ENV, cwd=ROOT, timeout=30)
    if r.returncode == 0 and "PASS" in r.stdout:
        print(r.stdout.strip())
        return 1, 0
    print("FAIL  tests/test_wasm.mjs:", r.returncode, r.stdout, r.stderr[:500])
    return 0, 1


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
    for fn in (check_version, check_modules_and_tests, check_autofix, check_gbnf,
               check_lint, check_repl, check_formatter, check_lsp, check_agent_loop, check_wasm):
        p, f = fn()
        passed += p
        failed += f
    print(f"\n{passed} passed, {failed} failed")
    sys.exit(1 if failed else 0)


if __name__ == "__main__":
    main()
