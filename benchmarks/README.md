# Ferrite Local-Model Benchmarks

`tools/benchmark.mjs` compares **Ferrite** (with `MODEL_CARD.md` + deterministic
`ferrite fix` + single-error `--json` repair loop) against **raw Rust**
(`rustc --edition 2021` repair loop) on identical tasks with exact compiled
stdout verification.

## How to run

```sh
# Against Ollama (default http://localhost:11434/v1/chat/completions)
node tools/benchmark.mjs --model qwen2.5-coder:7b --max-iters 4 --out benchmarks/run.json

# Run only Ferrite or only a subset of tasks
node tools/benchmark.mjs --model qwen3.5:4b --mode ferrite --tasks wordfreq,shapes_enum
```

## Recorded Results — `qwen2.5-coder:7b` (2026-12-30, local Ollama, `max-iters=4`, `temp=0.1`)

Note that `qwen2.5-coder:7b` saw billions of tokens of Rust during pretraining
and **zero** tokens of Ferrite — Ferrite relies purely on `MODEL_CARD.md`,
deterministic `ferrite fix`, and structured `--json` diagnostics.

| Task | Raw Rust | Ferrite v0.3 (initial) | Ferrite v0.3 (final) | Key Ferrite v0.3 takeaway |
|---|---|---|---|---|
| `wordfreq` | PASS (1 iter, 4.3s) | PASS (3 iters, 31.9s) | **PASS** (3 iters, 13.3s) | Sorted `Map<Str, Int>` + `Maybe<T>` |
| `csv_stats` | PASS (2 iters, 9.0s) | FAIL (4 iters) | **PASS** (2 iters, 7.7s) | Adding `source_line` to `--json` fixed 7B line-number miscounting |
| `shapes_enum` | PASS (1 iter, 6.6s) | FAIL (4 iters) | **PASS@1** (1 iter, 6.6s, 6 auto-fixes) | Auto-fixed `List<T>{...}`, bare variants, `_` payload wildcard, tail `match` |
| `dedup_sort` | PASS (3 iters, 8.5s) | FAIL (4 iters) | **PASS** (2 iters, 10.4s, 3 auto-fixes) | Auto-fixed `List<T>{...}` and `.not()` → `not <expr>`; beat Rust in iterations |
| `graph_bfs` | FAIL (compiled, wrong output) | FAIL (4 iters, 9 auto-fixes) | Compiled (13 auto-fixes; 7B used LIFO `pop` instead of FIFO queue) | Both Ferrite and Rust compiled; failure was algorithmic, not ownership |
| **Total** | **4/5 (80%)** | **1/5 (20%)** | **4/5 (80%)** | **4× gain from empirical 7B error analysis + deterministic `ferrite fix`** |
