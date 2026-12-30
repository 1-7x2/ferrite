#!/usr/bin/env python3
"""Drive a local OpenAI-compatible model through the Ferrite repair loop.

Works with Ollama, llama.cpp server, LM Studio, vLLM, or any endpoint that
implements POST /v1/chat/completions. Standard library only.

Upgraded in v0.3:
- Prefers the native Rust `ferrite` binary when built (sub-millisecond checks).
- Supports `--autofix` (runs deterministic `ferrite fix` before spending another LLM turn).
- Supports `--test` (executes built-in `test` blocks via `ferrite test`).
- Supports `--gbnf` (attaches Ferrite's GBNF grammar for llama.cpp constrained decoding).

Example:
    python tools/agent_loop.py --model qwen2.5-coder:7b --autofix \
        --prompt "Read numbers from a string and print their mean" --out mean.fer
"""
import argparse
import json
import os
import re
import subprocess
import sys
import urllib.request

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
FERRITE_PY = os.path.join(ROOT, "ferrite.py")
CARD = os.path.join(ROOT, "MODEL_CARD.md")
GBNF_PATH = os.path.join(ROOT, "grammar", "ferrite.gbnf")


def ferrite_cmd():
    exe = "ferrite.exe" if os.name == "nt" else "ferrite"
    for profile in ("release", "debug"):
        cand = os.path.join(ROOT, "compiler", "target", profile, exe)
        if os.path.isfile(cand):
            return [cand]
    return [sys.executable, FERRITE_PY]


def extract_code(text):
    cleaned = re.sub(r"<think>.*?</think>", "", text, flags=re.S | re.I).strip()
    blocks = re.findall(r"```(?:ferrite|fer|rust|rs)?[ \t]*\n(.*?)```", cleaned, flags=re.S)
    if blocks:
        for block in sorted(blocks, key=len, reverse=True):
            if "fn " in block or "test " in block:
                return block.strip() + "\n"
        return blocks[0].strip() + "\n"
    starts = [i for i in (cleaned.find("import "), cleaned.find("fn "),
                          cleaned.find("struct "), cleaned.find("enum "),
                          cleaned.find("test ")) if i >= 0]
    if starts:
        return cleaned[min(starts):].strip() + "\n"
    return cleaned.strip() + "\n"


def call_model(endpoint, model, messages, temperature, api_key=None, grammar=None):
    body = {
        "model": model,
        "messages": messages,
        "temperature": temperature,
        "stream": False,
    }
    if grammar:
        body["grammar"] = grammar
    payload = json.dumps(body).encode("utf-8")
    headers = {"Content-Type": "application/json"}
    if api_key:
        headers["Authorization"] = "Bearer " + api_key
    req = urllib.request.Request(endpoint, data=payload, headers=headers)
    with urllib.request.urlopen(req, timeout=300) as resp:
        data = json.loads(resp.read().decode("utf-8"))
    return data["choices"][0]["message"]["content"]


def run_ferrite(args):
    return subprocess.run(ferrite_cmd() + args,
                          capture_output=True, text=True, cwd=ROOT)


def main():
    ap = argparse.ArgumentParser(description="Ferrite compile->fix loop for local models")
    ap.add_argument("--prompt", required=True, help="what the program should do")
    ap.add_argument("--out", default="program.fer", help="output .fer path")
    ap.add_argument("--model", default=os.environ.get("FERRITE_MODEL", ""),
                    help="model name (or set FERRITE_MODEL)")
    ap.add_argument("--endpoint", default=os.environ.get(
        "FERRITE_ENDPOINT", "http://localhost:11434/v1/chat/completions"),
        help="OpenAI-compatible chat completions URL")
    ap.add_argument("--max-iters", type=int, default=8)
    ap.add_argument("--temperature", type=float, default=0.2)
    ap.add_argument("--autofix", action="store_true",
                    help="run deterministic `ferrite fix` before feeding errors back")
    ap.add_argument("--test", action="store_true",
                    help="run built-in `test` blocks (`ferrite test`) instead of `run`")
    ap.add_argument("--gbnf", action="store_true",
                    help="attach grammar/ferrite.gbnf (for llama.cpp server constrained decoding)")
    ap.add_argument("--no-run", action="store_true", help="check only, do not execute")
    args = ap.parse_args()
    if not args.model:
        ap.error("set --model or FERRITE_MODEL (e.g. qwen2.5-coder:7b)")
    out_path = os.path.abspath(args.out)

    grammar = None
    if args.gbnf and os.path.isfile(GBNF_PATH):
        with open(GBNF_PATH, encoding="utf-8") as gf:
            grammar = gf.read()

    with open(CARD, encoding="utf-8") as f:
        system = (f.read().strip() +
                  "\n\nOutput ONLY one fenced Ferrite code block. No explanations.")
    messages = [
        {"role": "system", "content": system},
        {"role": "user", "content": args.prompt},
    ]
    diag = ""
    for attempt in range(1, args.max_iters + 1):
        try:
            reply = call_model(args.endpoint, args.model, messages,
                               args.temperature, os.environ.get("OPENAI_API_KEY"),
                               grammar=grammar)
        except Exception as ex:
            print(f"error: model call failed: {ex}", file=sys.stderr)
            return 2
        code = extract_code(reply)
        with open(out_path, "w", encoding="utf-8", newline="\n") as f:
            f.write(code)
        if args.autofix:
            fx = run_ferrite(["fix", out_path])
            if fx.stdout:
                for line in fx.stdout.splitlines():
                    if line.startswith("fixed:"):
                        print(f"attempt {attempt}: auto-{line}", file=sys.stderr)
        r = run_ferrite(["check", "--json", out_path])
        if r.returncode == 0:
            print(f"ok after {attempt} attempt(s): {out_path}")
            if args.no_run:
                return 0
            rr = run_ferrite(["test" if args.test else "run", out_path])
            sys.stdout.write(rr.stdout)
            sys.stderr.write(rr.stderr)
            return rr.returncode
        diag = r.stderr.strip()
        print(f"attempt {attempt}: rejected -> feeding diagnostic back", file=sys.stderr)
        messages.append({"role": "assistant", "content": reply})
        messages.append({
            "role": "user",
            "content": ("The compiler rejected the program with this JSON diagnostic. "
                        "Apply the `fix` exactly and return the complete corrected "
                        "Ferrite program in one code block.\n" + diag),
        })
    print(f"error: still failing after {args.max_iters} attempts; last diagnostic:\n{diag}",
          file=sys.stderr)
    return 1


if __name__ == "__main__":
    sys.exit(main())
