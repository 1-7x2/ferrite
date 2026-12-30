#!/usr/bin/env node
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const wasmPath = path.join(root, "playground", "ferrite_wasm.wasm");
const bytes = fs.readFileSync(wasmPath);

const { instance } = await WebAssembly.instantiate(bytes, {});
const e = instance.exports;
const enc = new TextEncoder();
const dec = new TextDecoder();

function readResult() {
  return dec.decode(
    new Uint8Array(e.memory.buffer, e.wasm_result_ptr(), e.wasm_result_len())
  );
}

function callStr(fn, input) {
  const buf = enc.encode(input);
  const ptr = e.wasm_alloc(buf.length || 1);
  if (buf.length > 0) {
    new Uint8Array(e.memory.buffer, ptr, buf.length).set(buf);
  }
  try {
    fn(ptr, buf.length);
    return readResult();
  } finally {
    e.wasm_dealloc(ptr, buf.length || 1);
  }
}

e.wasm_version();
const ver = readResult();
assert.ok(ver.startsWith("0.5"), `unexpected WASM version: ${ver}`);

// Test auto-fix in WASM
const broken = [
  "// rust comment",
  "fn main() {",
  "    let x = 1;",
  "    x = 2;",
  '    let s = "hello";',
  "    let t = s;",
  "    print(s.lenght());",
  "    print(t);",
  "}",
  "",
].join("\n");

const fixed = JSON.parse(callStr((p, l) => e.wasm_autofix(p, l), broken));
assert.equal(fixed.clean, true, `expected WASM autofix clean, got ${JSON.stringify(fixed)}`);
assert.ok(fixed.applied.length >= 6, `expected >=6 fixes, got ${fixed.applied.length}`);

// Compile fixed source to safe Rust
const compiled = JSON.parse(callStr((p, l) => e.wasm_compile(p, l, 0), fixed.source));
assert.equal(compiled.ok, true);
assert.ok(compiled.rust.includes("fn main()"));
assert.ok(!compiled.rust.includes("unsafe"));

// Test canonical formatter in WASM
const formatted = callStr((p, l) => e.wasm_format(p, l), "fn main() {\nlet x=1\n}\n");
assert.equal(formatted, "fn main() {\n    let x = 1\n}\n");

// Test v0.4 Json + Channel/spawn compilation in WASM
const v04 = [
  "fn main() throws {",
  '    let doc = try json_parse("{\\"k\\":1}")',
  "    let ch = Channel<Int>()",
  "    let tx = ch.clone()",
  "    let t = spawn { tx.send(1) }",
  "    t.join()",
  "    print(json_stringify(doc))",
  "}",
  "",
].join("\n");
const comp04 = JSON.parse(callStr((p, l) => e.wasm_compile(p, l, 0), v04));
assert.equal(comp04.ok, true, `v0.4 WASM compile failed: ${JSON.stringify(comp04)}`);
assert.ok(comp04.rust.includes("__FerriteJson") && comp04.rust.includes("__FerriteChannel"));

// Test v0.5 linter in WASM
const deadlockSrc = [
  "fn main() throws {",
  "    let ch = Channel<Int>()",
  "    let x = try ch.recv()",
  "    print(x)",
  "}",
  "",
].join("\n");
const warns = JSON.parse(callStr((p, l) => e.wasm_lint(p, l), deadlockSrc));
assert.ok(warns.some((w) => w.code === "W001"), `expected W001 in WASM lint: ${JSON.stringify(warns)}`);

// Test GBNF in WASM
e.wasm_gbnf();
const gbnf = readResult();
assert.ok(gbnf.includes("Arena<") && gbnf.includes("Channel<") && gbnf.includes("HttpRes"));

console.log(`PASS  WASM compiler core v${ver} (${(bytes.length / 1024).toFixed(1)} KB): compile, autofix (${fixed.applied.length} fixes), fmt, gbnf`);
