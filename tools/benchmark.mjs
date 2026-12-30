#!/usr/bin/env node
/**
 * Local-Model Benchmark Harness: Ferrite vs Rust (zero external dependencies, Node 20+).
 *
 * Evaluates small local LLMs (4B–35B via Ollama, llama.cpp server, LM Studio, vLLM)
 * on identical programming tasks in:
 *   1) Ferrite (with MODEL_CARD.md + deterministic `ferrite fix` + `--json` repair loop)
 *   2) Safe Rust (`rustc --edition 2021` repair loop)
 *
 * Verifies BOTH compilation AND exact stdout execution!
 *
 * Usage:
 *   node tools/benchmark.mjs --model qwen2.5-coder:7b
 *   node tools/benchmark.mjs --model qwen3.5:4b --tasks wordfreq,graph_bfs --max-iters 4
 *   node tools/benchmark.mjs --model qwen2.5-coder:7b --mode ferrite --out results.json
 */

import { spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const MODEL_CARD = fs.readFileSync(path.join(ROOT, "MODEL_CARD.md"), "utf8").trim();

function findFerriteBinary() {
  const exe = process.platform === "win32" ? "ferrite.exe" : "ferrite";
  const release = path.join(ROOT, "compiler", "target", "release", exe);
  if (fs.existsSync(release)) return { cmd: release, prefix: [] };
  const debug = path.join(ROOT, "compiler", "target", "debug", exe);
  if (fs.existsSync(debug)) return { cmd: debug, prefix: [] };
  return { cmd: process.platform === "win32" ? "py" : "python3", prefix: [path.join(ROOT, "ferrite.py")] };
}

const TASKS = [
  {
    id: "wordfreq",
    title: "Sorted word frequency counter",
    prompt:
      'Count word frequencies in the exact string "the cat and the hat and the bat" (split by " "). Print each unique word in alphabetical order as "<word>: <count>" (one per line), then print "distinct = <count>".',
    expectedStdout: "and: 2\nbat: 1\ncat: 1\nhat: 1\nthe: 3\ndistinct = 5\n",
  },
  {
    id: "csv_stats",
    title: "CSV integer parsing with error handling",
    prompt:
      'Write a function parse_sum(csv) that splits a comma-separated string of integers, trims whitespace, parses each integer, and returns their sum (or fails if any item is not a valid integer). In main, print the result for "10, 20, 30" (must print "60"), then call it on "10, bad, 30" catching the error and printing "-1".',
    expectedStdout: "60\n-1\n",
  },
  {
    id: "shapes_enum",
    title: "Tagged union enum + exhaustive match",
    prompt:
      'Define an enum Shape with Circle(Float), Rect(Float, Float), and Dot. Write area(s) returning Float (use 3.0 * r * r for Circle, w * h for Rect, 0.0 for Dot) and label(s) returning Str ("circle", "rect", "dot"). In main, create [Circle(2.0), Rect(3.0, 4.0), Dot] and for each shape print "<label>: <area>" (remember to clone/keep values if used twice!), then print "total: <sum>".',
    expectedStdout: "circle: 12\nrect: 12\ndot: 0\ntotal: 24\n",
  },
  {
    id: "graph_bfs",
    title: "Directed graph BFS traversal",
    prompt:
      'Build a directed graph with 4 nodes labeled "A", "B", "C", "D" and directed edges A->B, A->C, B->D, C->D. Run breadth-first search starting from A (visiting neighbors in insertion order and tracking visited nodes so D is visited once). Print a single line: "bfs: A -> B -> C -> D". (In Ferrite, use Arena<Node>, Handle<Node>, and Set<Handle<Node>>.)',
    expectedStdout: "bfs: A -> B -> C -> D\n",
  },
  {
    id: "dedup_sort",
    title: "Deduplicate and sort words",
    prompt:
      'Take the list ["pear", "apple", "fig", "apple", "pear", "banana"], remove duplicates, sort alphabetically, and print two lines: "count = <n>" and "items = <comma-space separated list>".',
    expectedStdout: "count = 4\nitems = apple, banana, fig, pear\n",
  },
  {
    id: "json_config",
    title: "Parse JSON config and extract fields",
    prompt:
      'Parse the JSON string `{"app":"ferrite","ports":[8080,8443],"tls":true}` without external crates. Extract `app` (string), `tls` (bool), and the first element of `ports` (integer). Print three lines: "app = ferrite", "tls = true", "port = 8080".',
    expectedStdout: "app = ferrite\ntls = true\nport = 8080\n",
  },
  {
    id: "parallel_sum",
    title: "Parallel workers over channel",
    prompt:
      'Spawn 4 worker threads for i = 1, 2, 3, 4. Each worker computes i * i and sends the result over a shared channel. Wait for all 4 workers to finish, collect the 4 numbers, sum them (1+4+9+16=30), and print a single line: "sum = 30".',
    expectedStdout: "sum = 30\n",
  },
  {
    id: "http_json_roundtrip",
    title: "Self-contained HTTP/1.1 + JSON server & client",
    prompt:
      'Bind a TCP listener on "127.0.0.1:0". Spawn a worker thread that accepts one connection, reads request header lines until an empty line, writes an HTTP/1.1 200 OK response with JSON body `{"status":"ok","value":123}` and closes the connection. In main, send an HTTP GET request to "http://" + addr + "/", parse the JSON response body, join the worker thread, and print two lines: "status = ok" and "value = 123". (No external crates.)',
    expectedStdout: "status = ok\nvalue = 123\n",
  },
];

function parseArgs(argv) {
  const opts = {
    model: process.env.FERRITE_MODEL || "",
    endpoint: process.env.FERRITE_ENDPOINT || "http://localhost:11434/v1/chat/completions",
    mode: "both", // ferrite | rust | both
    maxIters: 4,
    temperature: 0.1,
    autofix: true,
    tasks: null,
    out: "",
    timeoutMs: 120000,
  };
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i];
    if (a === "--model") opts.model = argv[++i];
    else if (a === "--endpoint") opts.endpoint = argv[++i];
    else if (a === "--mode") opts.mode = argv[++i];
    else if (a === "--max-iters") opts.maxIters = Number(argv[++i]);
    else if (a === "--temperature") opts.temperature = Number(argv[++i]);
    else if (a === "--no-autofix") opts.autofix = false;
    else if (a === "--tasks") opts.tasks = argv[++i].split(",").map((s) => s.trim());
    else if (a === "--out") opts.out = argv[++i];
    else if (a === "--timeout") opts.timeoutMs = Number(argv[++i]) * 1000;
    else if (a === "--help" || a === "-h") {
      console.log(
        "Usage: node tools/benchmark.mjs --model <name> [--endpoint URL] [--mode both|ferrite|rust] [--max-iters 4] [--no-autofix] [--tasks id1,id2] [--out report.json]"
      );
      process.exit(0);
    }
  }
  if (!opts.model) {
    console.error("error: pass --model <name> (e.g. --model qwen2.5-coder:7b)");
    process.exit(2);
  }
  return opts;
}

function extractCode(text, lang) {
  // Strip <think>...</think> blocks from reasoning models (e.g., Qwen3.5)
  const cleaned = text.replace(/<think>[\s\S]*?<\/think>/gi, "").trim();
  const re = /```(?:ferrite|fer|rust|rs)?[ \t]*\n([\s\S]*?)```/g;
  const blocks = [];
  let m;
  while ((m = re.exec(cleaned)) !== null) {
    blocks.push(m[1]);
  }
  if (blocks.length > 0) {
    blocks.sort((a, b) => b.length - a.length);
    const withFn = blocks.find((b) => b.includes("fn "));
    return (withFn || blocks[0]).trim() + "\n";
  }
  const idx = cleaned.indexOf("fn ");
  if (idx >= 0) return cleaned.slice(idx).trim() + "\n";
  if (lang === "rust") {
    const u = cleaned.indexOf("use ");
    if (u >= 0) return cleaned.slice(u).trim() + "\n";
  }
  return cleaned + "\n";
}

async function callModel(opts, messages) {
  const controller = new AbortController();
  const timer = setTimeout(() => controller.abort(), opts.timeoutMs);
  try {
    const headers = { "Content-Type": "application/json" };
    if (process.env.OPENAI_API_KEY) {
      headers.Authorization = `Bearer ${process.env.OPENAI_API_KEY}`;
    }
    const resp = await fetch(opts.endpoint, {
      method: "POST",
      headers,
      body: JSON.stringify({
        model: opts.model,
        messages,
        temperature: opts.temperature,
        stream: false,
      }),
      signal: controller.signal,
    });
    if (!resp.ok) {
      throw new Error(`HTTP ${resp.status}: ${await resp.text()}`);
    }
    const data = await resp.json();
    return data.choices?.[0]?.message?.content || "";
  } finally {
    clearTimeout(timer);
  }
}

async function runFerriteTask(opts, task, bin) {
  const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), "ferrite-bench-"));
  const file = path.join(tmpDir, `${task.id}.fer`);
  const system =
    MODEL_CARD +
    "\n\nOutput ONLY one fenced Ferrite code block (```ferrite ... ```). No explanations. Do not use semicolons or `//` comments.";
  const messages = [
    { role: "system", content: system },
    { role: "user", content: task.prompt },
  ];

  const t0 = Date.now();
  let autofixesApplied = 0;
  let lastError = "";
  let compiled = false;

  try {
    for (let attempt = 1; attempt <= opts.maxIters; attempt++) {
      const reply = await callModel(opts, messages);
      const code = extractCode(reply, "ferrite");
      fs.writeFileSync(file, code, "utf8");

      if (opts.autofix) {
        const fx = spawnSync(bin.cmd, [...bin.prefix, "fix", file], {
          encoding: "utf8",
          cwd: ROOT,
        });
        const fixedCount = (fx.stdout.match(/^fixed:/gm) || []).length;
        autofixesApplied += fixedCount;
      }

      const chk = spawnSync(bin.cmd, [...bin.prefix, "check", "--json", file], {
        encoding: "utf8",
        cwd: ROOT,
      });

      if (chk.status === 0) {
        compiled = true;
        const run = spawnSync(bin.cmd, [...bin.prefix, "run", file], {
          encoding: "utf8",
          cwd: ROOT,
          timeout: 30000,
        });
        const actual = (run.stdout || "").replace(/\r\n/g, "\n");
        if (run.status === 0 && actual === task.expectedStdout) {
          return {
            task: task.id,
            lang: "ferrite",
            passed: true,
            compiled: true,
            attempts: attempt,
            autofixesApplied,
            elapsedMs: Date.now() - t0,
            lastError: "",
          };
        }
        lastError = `Output mismatch.\nExpected:\n${task.expectedStdout}\nGot (exit ${run.status}):\n${actual}${run.stderr || ""}`;
        messages.push({ role: "assistant", content: reply });
        messages.push({
          role: "user",
          content: `The program compiled, but its output did not match.\n${lastError}\nFix the logic and return the complete Ferrite program in one code block.`,
        });
      } else {
        lastError = (chk.stderr || chk.stdout || "").trim();
        messages.push({ role: "assistant", content: reply });
        messages.push({
          role: "user",
          content: `The Ferrite compiler rejected the program with this JSON diagnostic. Apply the \`fix\` exactly and return the complete corrected Ferrite program in one code block.\n${lastError}`,
        });
      }
    }
      return {
        task: task.id,
        lang: "ferrite",
        passed: false,
        compiled,
        attempts: opts.maxIters,
        autofixesApplied,
        elapsedMs: Date.now() - t0,
        lastError: lastError.slice(0, 400),
        lastCode: fs.existsSync(file) ? fs.readFileSync(file, "utf8").slice(0, 1200) : "",
      };
  } finally {
    fs.rmSync(tmpDir, { recursive: true, force: true });
  }
}

async function runRustTask(opts, task) {
  const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), "rust-bench-"));
  const rsFile = path.join(tmpDir, `${task.id}.rs`);
  const exeFile = path.join(tmpDir, process.platform === "win32" ? `${task.id}.exe` : task.id);
  const system =
    "You write standalone safe Rust (edition 2021, stdlib only, no external crates, no unsafe). Output ONLY one fenced Rust code block (```rust ... ```). No explanations.";
  const messages = [
    { role: "system", content: system },
    { role: "user", content: task.prompt },
  ];

  const t0 = Date.now();
  let lastError = "";
  let compiled = false;

  try {
    for (let attempt = 1; attempt <= opts.maxIters; attempt++) {
      const reply = await callModel(opts, messages);
      const code = extractCode(reply, "rust");
      fs.writeFileSync(rsFile, code, "utf8");

      const cc = spawnSync("rustc", ["--edition", "2021", "-A", "warnings", "-o", exeFile, rsFile], {
        encoding: "utf8",
        timeout: 30000,
      });

      if (cc.status === 0) {
        compiled = true;
        const run = spawnSync(exeFile, [], { encoding: "utf8", timeout: 15000 });
        const actual = (run.stdout || "").replace(/\r\n/g, "\n");
        if (run.status === 0 && actual === task.expectedStdout) {
          return {
            task: task.id,
            lang: "rust",
            passed: true,
            compiled: true,
            attempts: attempt,
            autofixesApplied: 0,
            elapsedMs: Date.now() - t0,
            lastError: "",
          };
        }
        lastError = `Output mismatch.\nExpected:\n${task.expectedStdout}\nGot (exit ${run.status}):\n${actual}${run.stderr || ""}`;
        messages.push({ role: "assistant", content: reply });
        messages.push({
          role: "user",
          content: `The Rust program compiled, but its output did not match.\n${lastError}\nFix the logic and return the complete Rust program in one code block.`,
        });
      } else {
        lastError = (cc.stderr || "").trim().slice(0, 1500);
        messages.push({ role: "assistant", content: reply });
        messages.push({
          role: "user",
          content: `rustc rejected the program with:\n${lastError}\nFix the errors and return the complete corrected Rust program in one code block.`,
        });
      }
    }
    return {
      task: task.id,
      lang: "rust",
      passed: false,
      compiled,
      attempts: opts.maxIters,
      autofixesApplied: 0,
      elapsedMs: Date.now() - t0,
      lastError: lastError.slice(0, 300),
    };
  } finally {
    fs.rmSync(tmpDir, { recursive: true, force: true });
  }
}

async function main() {
  const opts = parseArgs(process.argv.slice(2));
  const bin = findFerriteBinary();
  const selected = opts.tasks
    ? TASKS.filter((t) => opts.tasks.includes(t.id))
    : TASKS;
  if (selected.length === 0) {
    console.error("error: no matching tasks");
    process.exit(2);
  }

  console.log(`Ferrite Local-Model Benchmark`);
  console.log(`  model:    ${opts.model}`);
  console.log(`  endpoint: ${opts.endpoint}`);
  console.log(`  mode:     ${opts.mode} (max-iters=${opts.maxIters}, autofix=${opts.autofix})`);
  console.log(`  tasks:    ${selected.map((t) => t.id).join(", ")}\n`);

  const results = [];
  for (const task of selected) {
    if (opts.mode === "both" || opts.mode === "ferrite") {
      const r = await runFerriteTask(opts, task, bin);
      results.push(r);
      console.log(
        `  [ferrite] ${task.id.padEnd(12)} ${r.passed ? "PASS" : "FAIL"}  iters=${r.attempts}  autofix=${r.autofixesApplied}  ${(r.elapsedMs / 1000).toFixed(1)}s`
      );
    }
    if (opts.mode === "both" || opts.mode === "rust") {
      const r = await runRustTask(opts, task);
      results.push(r);
      console.log(
        `  [rust]    ${task.id.padEnd(12)} ${r.passed ? "PASS" : "FAIL"}  iters=${r.attempts}  ${(r.elapsedMs / 1000).toFixed(1)}s`
      );
    }
  }

  const summarize = (lang) => {
    const subset = results.filter((r) => r.lang === lang);
    if (subset.length === 0) return null;
    const pass1 = subset.filter((r) => r.passed && r.attempts === 1).length;
    const passN = subset.filter((r) => r.passed).length;
    const avgIters = subset.reduce((a, r) => a + r.attempts, 0) / subset.length;
    const totalAutofix = subset.reduce((a, r) => a + r.autofixesApplied, 0);
    return { total: subset.length, pass1, passN, avgIters: Number(avgIters.toFixed(2)), totalAutofix };
  };

  const summary = {
    model: opts.model,
    maxIters: opts.maxIters,
    autofix: opts.autofix,
    ferrite: summarize("ferrite"),
    rust: summarize("rust"),
    results,
  };

  console.log("\nSummary:");
  if (summary.ferrite) {
    console.log(
      `  Ferrite: pass@1=${summary.ferrite.pass1}/${summary.ferrite.total}, pass@${opts.maxIters}=${summary.ferrite.passN}/${summary.ferrite.total}, avg_iters=${summary.ferrite.avgIters}, autofix_saves=${summary.ferrite.totalAutofix}`
    );
  }
  if (summary.rust) {
    console.log(
      `  Rust:    pass@1=${summary.rust.pass1}/${summary.rust.total}, pass@${opts.maxIters}=${summary.rust.passN}/${summary.rust.total}, avg_iters=${summary.rust.avgIters}`
    );
  }

  if (opts.out) {
    fs.writeFileSync(opts.out, JSON.stringify(summary, null, 2) + "\n", "utf8");
    console.log(`\nwrote ${opts.out}`);
  }
}

main().catch((err) => {
  console.error("fatal:", err);
  process.exit(1);
});
