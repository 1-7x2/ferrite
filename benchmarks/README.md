# Ferrite Local-Model Benchmarks

`tools/benchmark.mjs` compares **Ferrite** (with `MODEL_CARD.md` + deterministic
`ferrite fix` + single-error `--json` repair loop) against **raw Rust**
(`rustc --edition 2021`, stdlib-only repair loop) on identical tasks with exact
compiled stdout verification.

## How to run

```sh
# Against Ollama (default http://localhost:11434/v1/chat/completions)
node tools/benchmark.mjs --model qwen2.5-coder:7b --max-iters 4 --out benchmarks/run.json

# Test a 4B model on concurrent networking & JSON tasks
node tools/benchmark.mjs --model gemma4:e4b --tasks parallel_sum,http_json_roundtrip --max-iters 4
```

## Recorded Results (2026-12-30, local Ollama, `max-iters=4`, `temp=0.1`)

Both models saw billions of tokens of Rust during pretraining and **zero**
tokens of Ferrite — Ferrite relies purely on `MODEL_CARD.md`, deterministic
`ferrite fix`, and structured `--json` diagnostics (`source_line` + `fix`).

### 1. `qwen2.5-coder:7b` (7B, all 8 tasks)

| Task | Raw Rust | Ferrite v0.5 | Notes |
|---|---|---|---|
| `wordfreq` | PASS (1 iter, 4.3s) | **PASS** (3 iters, 13.3s) | Sorted `Map<Str, Int>` + `Maybe<T>` |
| `csv_stats` | PASS (2 iters, 9.0s) | **PASS** (2 iters, 7.7s) | `source_line` in `--json` fixed 7B line miscounting |
| `shapes_enum` | PASS (1 iter, 6.6s) | **PASS@1** (1 iter, 6.6s, 6 auto-fixes) | Auto-fixed `List<T>{...}`, bare variants, `_` wildcard, tail `match` |
| `dedup_sort` | PASS (3 iters, 8.5s) | **PASS** (2 iters, 10.4s, 3 auto-fixes) | Fewer iterations than Rust; auto-fixed `.not()` |
| `json_config` | **FAIL** (4 iters, 29.9s) | **PASS** (2 iters, 25.8s) | Built-in zero-crate `Json` vs raw `rustc` |
| `parallel_sum` | PASS (1 iter, 5.0s) | **PASS@1** (1 iter, 5.7s) | 4 real OS threads + `Channel<Int>` + `Task.join()` on try 1 |
| `http_json_roundtrip` | **FAIL** (4 iters, 47.9s) | **PASS** (2 iters, 35.7s) | Concurrent TCP/HTTP/1.1 + JSON server & client |
| `graph_bfs` | FAIL (compiled, wrong output) | FAIL (compiled, wrong output) | Both compiled; 7B used LIFO `pop` instead of FIFO queue |
| **Total** | **5/8 (62.5%)** | **7/8 (87.5%)** | **+25 pts over pretrained raw Rust on 7B!** |

### 2. `gemma4:e4b` (4B, 5 tasks)

| Task | Raw Rust | Ferrite v0.5 | Notes |
|---|---|---|---|
| `wordfreq` | PASS (2 iters, 14.8s) | FAIL (4 iters, 1 auto-fix) | Only task missed by 4B |
| `shapes_enum` | PASS (1 iter, 13.5s) | **PASS** (2 iters, 5 auto-fixes) | 5 deterministic auto-fixes saved turns |
| `json_config` | PASS (2 iters, 37.7s) | **PASS** (4 iters, 3 auto-fixes) | Zero-crate built-in JSON parsing |
| `parallel_sum` | PASS (1 iter, 9.1s) | **PASS@1** (1 iter, **7.5s**) | 4B model wrote safe 4-thread Ferrite on try 1, faster than Rust! |
| `http_json_roundtrip` | PASS (2 iters, 49.9s) | **PASS@1** (1 iter, **48.5s**) | 4B model wrote concurrent HTTP+JSON server & client on try 1! |
| **Total** | **5/5 (100%)** | **4/5 (80%)** | **PASS@1 on BOTH concurrency & HTTP+JSON systems tasks on a 4B model** |
