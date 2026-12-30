// Ferrite WASM Playground driver — loads real ferrite_core.wasm (with offline base64 fallback).

const EXAMPLES = [
  {
    name: "Graph BFS (Arena + Handle + Set)",
    testMode: false,
    code: `# Graph BFS with Arena<T>, Copy Handle<T>, and Set<Handle<T>>.
# Zero lifetimes, zero Rc<RefCell<...>>, zero borrow-checker errors.
struct Node {
    label: Str,
    neighbors: List<Handle<Node>>,
}

fn add_edge(mut graph: Arena<Node>, from: Handle<Node>, to: Handle<Node>) -> Arena<Node> {
    let maybe_node = graph.get(from)
    match maybe_node {
        Maybe.Some(node) => {
            let mut next = node.neighbors.clone()
            next.push(to)
            graph.set(from, Node { label: node.label, neighbors: next })
        },
        Maybe.None => {},
    }
    return graph
}

fn main() {
    let mut graph = Arena<Node>()
    let a = graph.add(Node { label: "A", neighbors: List<Handle<Node>>() })
    let b = graph.add(Node { label: "B", neighbors: List<Handle<Node>>() })
    let c = graph.add(Node { label: "C", neighbors: List<Handle<Node>>() })
    let d = graph.add(Node { label: "D", neighbors: List<Handle<Node>>() })

    graph = add_edge(graph, a, b)
    graph = add_edge(graph, a, c)
    graph = add_edge(graph, b, d)
    graph = add_edge(graph, c, d)

    let mut visited = Set<Handle<Node>>()
    let mut queue = [a]
    let mut head = 0
    let mut order = List<Str>()
    visited.insert(a)

    while head < queue.len() {
        let cur = queue[head]
        head = head + 1
        match graph.get(cur) {
            Maybe.Some(n) => {
                order.push(n.label.clone())
                for nb in n.neighbors {
                    if not visited.contains(nb) {
                        visited.insert(nb)
                        queue.push(nb)
                    }
                }
            },
            Maybe.None => {},
        }
    }

    print("bfs = " + order.join(" -> "))
}
`,
  },
  {
    name: "HTTP + JSON Server & Client (Zero Crates)",
    testMode: false,
    code: `# Zero-crate HTTP/1.1 + JSON server & client in one file!
# Real OS threads (spawn) + TcpListener + http_get + resp.json().
fn serve_once(listener: TcpListener) -> Bool throws {
    let conn = try listener.accept()
    while true {
        let line = try conn.read_line()
        match line {
            Maybe.Some(h) => {
                if h.is_empty() { break }
            },
            Maybe.None => { break },
        }
    }
    let body = "{\\"status\\":\\"ok\\",\\"value\\":123}"
    let resp = "HTTP/1.1 200 OK\\r\\nContent-Length: " + body.len().to_str() + "\\r\\n\\r\\n" + body
    try conn.write_str(resp)
    conn.close()
    return true
}

fn main() throws {
    let listener = try tcp_listen("127.0.0.1:0")
    let addr = listener.local_addr()
    let srv = spawn {
        let ok = catch serve_once(listener) { e => false }
        if not ok { eprint("server failed") }
    }
    let resp = try http_get("http://" + addr + "/")
    let data = try resp.json()
    let status = data.get("status").unwrap_or(Json.Null).as_str().unwrap_or("?")
    let value = data.get("value").unwrap_or(Json.Null).as_int().unwrap_or(0)
    srv.join()
    print("status = " + status)
    print("value = " + value.to_str())
}
`,
  },
  {
    name: "Parallel Workers (Channel + spawn + Task)",
    testMode: false,
    code: `# Structured concurrency without async, lifetimes, or Arc<Mutex>!
# Real OS threads communicating over owned Channel<T> messages.
fn main() throws {
    let ch = Channel<Int>()
    let mut tasks = List<Task>()

    for i in range(1, 5) {
        let tx = ch.clone()
        let t = spawn {
            tx.send(i * i)
        }
        tasks.push(t)
    }

    for t in tasks {
        t.join()
    }
    ch.close()

    let mut sum = 0
    while true {
        match ch.try_recv() {
            Maybe.Some(v) => {
                sum = sum + v
            },
            Maybe.None => {
                break
            },
        }
    }
    print("parallel sum of squares = " + sum.to_str())
}
`,
  },
  {
    name: "Built-in Safe Json (Zero Crates)",
    testMode: false,
    code: `# Built-in Json enum + json_parse / json_stringify (0 external crates).
fn main() throws {
    let raw = "{\\"app\\":\\"ferrite\\",\\"ports\\":[8080,8443],\\"tls\\":true}"
    let doc = try json_parse(raw)
    let app = doc.get("app").unwrap_or(Json.Null).as_str().unwrap_or("?")
    let port = doc.get("ports").unwrap_or(Json.Null).at(0).unwrap_or(Json.Null).as_int().unwrap_or(0)
    print(app.clone() + ":" + port.to_str())

    let mut out = Map<Str, Json>()
    out.insert("ok", Json.Bool(true))
    out.insert("app", Json.Str(app))
    print(json_stringify(Json.Obj(out)))
}
`,
  },
  {
    name: "Broken Code (Click Auto-Fix!)",
    testMode: false,
    code: `// Typical 4B/7B model slip-ups: // comment, semicolons, missing mut,
// use-after-move, and hallucinated .lenght() method.
// Click "Auto-Fix" above to repair all 6 issues deterministically in <1ms!
fn main() {
    let count = 1;
    count = count + 1;
    let greeting = "Hello Ferrite";
    let moved_copy = greeting;
    print(greeting.lenght());
    print(moved_copy);
}
`,
  },
  {
    name: "Map + Maybe (Deterministic Word Frequency)",
    testMode: false,
    code: `# Ordered Map<K, V> + Maybe<T>: keys() is always sorted.
fn main() {
    let words = "the cat and the hat and the bat".split(" ")
    let mut counts = Map<Str, Int>()
    for w in words {
        let n = counts.get(w).unwrap_or(0)
        counts.insert(w, n + 1)
    }
    for k in counts.keys() {
        let v = counts.get(k).unwrap_or(0)
        print(k + ": " + v.to_str())
    }
}
`,
  },
  {
    name: "Effects: throws / try / catch",
    testMode: false,
    code: `fn parse_all(parts: List<Str>) -> List<Int> throws {
    let mut nums = List<Int>()
    for p in parts {
        nums.push(try p.parse_int())
    }
    return nums
}

fn mean(xs: List<Int>) -> Float throws {
    if xs.is_empty() {
        throw "mean of empty list"
    }
    let n = xs.len()
    let mut total = 0
    for x in xs {
        total = total + x
    }
    return total.to_float() / n.to_float()
}

fn main() {
    let nums = catch parse_all("10,20,30".split(",")) { e => List<Int>() }
    let avg = catch mean(nums) { e => 0.0 }
    print("mean = " + avg.to_str())
}
`,
  },
  {
    name: "Built-in Unit Tests (Test Mode)",
    testMode: true,
    code: `# Toggle "Test Mode" to compile & check libraries with test blocks!
fn clamp(x: Int, lo: Int, hi: Int) -> Int {
    return x.max(lo).min(hi)
}

test "clamp bounds" {
    try assert(clamp(-5, 0, 10) == 0, "below min")
    try assert(clamp(7, 0, 10) == 7, "in range")
    try assert(clamp(42, 0, 10) == 10, "above max")
}
`,
  },
];

class FerriteWasm {
  constructor(instance) {
    this.exports = instance.exports;
    this.encoder = new TextEncoder();
    this.decoder = new TextDecoder("utf-8");
  }

  _readResult() {
    const ptr = this.exports.wasm_result_ptr();
    const len = this.exports.wasm_result_len();
    const bytes = new Uint8Array(this.exports.memory.buffer, ptr, len);
    return this.decoder.decode(bytes);
  }

  _withInput(str, fn) {
    const bytes = this.encoder.encode(str);
    const ptr = this.exports.wasm_alloc(bytes.length || 1);
    if (bytes.length > 0) {
      new Uint8Array(this.exports.memory.buffer, ptr, bytes.length).set(bytes);
    }
    try {
      fn(ptr, bytes.length);
      return this._readResult();
    } finally {
      this.exports.wasm_dealloc(ptr, bytes.length || 1);
    }
  }

  version() {
    this.exports.wasm_version();
    return this._readResult();
  }

  compile(src, testMode = false) {
    const raw = this._withInput(src, (ptr, len) =>
      this.exports.wasm_compile(ptr, len, testMode ? 1 : 0)
    );
    return JSON.parse(raw);
  }

  format(src) {
    return this._withInput(src, (ptr, len) => this.exports.wasm_format(ptr, len));
  }

  autofix(src) {
    const raw = this._withInput(src, (ptr, len) => this.exports.wasm_autofix(ptr, len));
    return JSON.parse(raw);
  }

  gbnf() {
    this.exports.wasm_gbnf();
    return this._readResult();
  }

  lint(src) {
    if (!this.exports.wasm_lint) return [];
    const raw = this._withInput(src, (ptr, len) => this.exports.wasm_lint(ptr, len));
    return JSON.parse(raw);
  }
}

async function loadFerriteWasm() {
  let bytes = null;
  if (location.protocol !== "file:") {
    try {
      const resp = await fetch("./ferrite_wasm.wasm");
      if (resp.ok) {
        bytes = await resp.arrayBuffer();
      }
    } catch (_) {
      // fall back to offline bundle
    }
  }
  if (!bytes && typeof window.__FERRITE_WASM_B64 === "string") {
    const bin = atob(window.__FERRITE_WASM_B64);
    const arr = new Uint8Array(bin.length);
    for (let i = 0; i < bin.length; i++) arr[i] = bin.charCodeAt(i);
    bytes = arr.buffer;
  }
  if (!bytes) {
    throw new Error("Could not load ferrite_wasm.wasm or wasm_bundle.js");
  }
  const { instance } = await WebAssembly.instantiate(bytes, {});
  return new FerriteWasm(instance);
}

(async function init() {
  const editor = document.getElementById("source-editor");
  const lineNums = document.getElementById("line-numbers");
  const select = document.getElementById("example-select");
  const testModeEl = document.getElementById("test-mode");
  const statusPill = document.getElementById("status-pill");
  const diagCard = document.getElementById("diagnostic-card");
  const outputCode = document.getElementById("output-code");
  const fixBanner = document.getElementById("fix-banner");
  const versionBadge = document.getElementById("version-badge");
  const btnFormat = document.getElementById("btn-format");
  const btnAutofix = document.getElementById("btn-autofix");
  const btnCopy = document.getElementById("btn-copy");
  const tabs = Array.from(document.querySelectorAll(".tab"));

  let activeTab = "rust";
  let lastResult = null;
  let ferrite = null;

  for (let i = 0; i < EXAMPLES.length; i++) {
    const opt = document.createElement("option");
    opt.value = String(i);
    opt.textContent = EXAMPLES[i].name;
    select.appendChild(opt);
  }

  function updateLineNumbers() {
    const count = editor.value.split("\n").length;
    const lines = [];
    for (let i = 1; i <= count; i++) lines.push(i);
    lineNums.textContent = lines.join("\n");
  }

  editor.addEventListener("scroll", () => {
    lineNums.scrollTop = editor.scrollTop;
  });

  function renderOutput() {
    if (!ferrite || !lastResult) return;

    if (activeTab === "gbnf") {
      diagCard.classList.add("hidden");
      outputCode.textContent = ferrite.gbnf();
      return;
    }

    if (lastResult.ok) {
      const warns = ferrite.lint(editor.value);
      statusPill.textContent = warns.length
        ? `Clean (${warns.length} lint warning${warns.length > 1 ? "s" : ""})`
        : "Checks Clean (0 errors)";
      statusPill.className = "pill pill-ok";
      diagCard.classList.add("hidden");
      if (activeTab === "rust") {
        outputCode.textContent = lastResult.rust;
      } else {
        outputCode.textContent = JSON.stringify({ status: "ok", errors: 0, warnings: warns }, null, 2);
      }
    } else {
      const err = lastResult.error;
      statusPill.textContent = `Error ${err.code} (line ${err.line}:${err.col})`;
      statusPill.className = "pill pill-err";
      diagCard.classList.remove("hidden");

      const canFix = Boolean(err.auto_fix);
      diagCard.innerHTML = "";
      const top = document.createElement("div");
      top.className = "diag-top";

      const left = document.createElement("div");
      const codeEl = document.createElement("span");
      codeEl.className = "diag-code";
      codeEl.textContent = err.code;
      const msgEl = document.createElement("span");
      msgEl.className = "diag-msg";
      msgEl.textContent = `${err.message} (line ${err.line}:${err.col})`;
      left.append(codeEl, msgEl);
      top.appendChild(left);

      if (canFix) {
        const quickBtn = document.createElement("button");
        quickBtn.className = "btn btn-accent";
        quickBtn.textContent = `Fix: ${err.auto_fix.description}`;
        quickBtn.addEventListener("click", runAutofix);
        top.appendChild(quickBtn);
      }

      const meta = document.createElement("div");
      meta.className = "diag-meta";
      if (err.why) {
        const d = document.createElement("div");
        d.innerHTML = `<span class="diag-label">why:</span> `;
        d.append(document.createTextNode(err.why));
        meta.appendChild(d);
      }
      if (err.fix) {
        const d = document.createElement("div");
        d.innerHTML = `<span class="diag-label">fix:</span> `;
        d.append(document.createTextNode(err.fix));
        meta.appendChild(d);
      }
      if (err.rule) {
        const d = document.createElement("div");
        d.innerHTML = `<span class="diag-label">rule:</span> `;
        d.append(document.createTextNode(`SPEC.md ${err.rule}`));
        meta.appendChild(d);
      }
      diagCard.append(top, meta);

      if (activeTab === "json") {
        outputCode.textContent = JSON.stringify(err, null, 2);
      } else {
        outputCode.textContent = lastResult.rendered;
      }
    }
  }

  function compileNow() {
    updateLineNumbers();
    if (!ferrite) return;
    const t0 = performance.now();
    lastResult = ferrite.compile(editor.value, testModeEl.checked);
    const ms = (performance.now() - t0).toFixed(2);
    renderOutput();
    if (lastResult.ok) {
      statusPill.textContent = `Clean · ${ms}ms`;
    }
  }

  function runAutofix() {
    if (!ferrite) return;
    const res = ferrite.autofix(editor.value);
    if (res.applied.length > 0) {
      editor.value = res.source;
      fixBanner.textContent = `Applied ${res.applied.length} auto-fix(es): ${res.applied.join(" · ")}`;
      fixBanner.classList.remove("hidden");
    } else if (res.clean) {
      fixBanner.textContent = "Already clean — no fixes needed.";
      fixBanner.classList.remove("hidden");
    } else {
      fixBanner.textContent = "No mechanical auto-fix available for remaining error — follow the fix: instruction.";
      fixBanner.classList.remove("hidden");
    }
    compileNow();
  }

  select.addEventListener("change", () => {
    const ex = EXAMPLES[Number(select.value)];
    editor.value = ex.code;
    testModeEl.checked = ex.testMode;
    fixBanner.classList.add("hidden");
    compileNow();
  });

  editor.addEventListener("input", () => {
    fixBanner.classList.add("hidden");
    compileNow();
  });

  editor.addEventListener("keydown", (e) => {
    if (e.key === "Tab") {
      e.preventDefault();
      const s = editor.selectionStart;
      const end = editor.selectionEnd;
      editor.value = editor.value.slice(0, s) + "    " + editor.value.slice(end);
      editor.selectionStart = editor.selectionEnd = s + 4;
      compileNow();
    }
  });

  testModeEl.addEventListener("change", compileNow);

  btnFormat.addEventListener("click", () => {
    if (!ferrite) return;
    editor.value = ferrite.format(editor.value);
    fixBanner.textContent = "Formatted canonically.";
    fixBanner.classList.remove("hidden");
    compileNow();
  });

  btnAutofix.addEventListener("click", runAutofix);

  btnCopy.addEventListener("click", async () => {
    try {
      await navigator.clipboard.writeText(outputCode.textContent);
      btnCopy.textContent = "Copied!";
      setTimeout(() => (btnCopy.textContent = "Copy"), 1200);
    } catch (_) {
      btnCopy.textContent = "Copy failed";
    }
  });

  for (const tab of tabs) {
    tab.addEventListener("click", () => {
      tabs.forEach((t) => t.classList.remove("active"));
      tab.classList.add("active");
      activeTab = tab.dataset.tab;
      renderOutput();
    });
  }

  try {
    ferrite = await loadFerriteWasm();
    versionBadge.textContent = `v${ferrite.version()}`;
    editor.value = EXAMPLES[0].code;
    testModeEl.checked = EXAMPLES[0].testMode;
    compileNow();
  } catch (err) {
    statusPill.textContent = "WASM load failed";
    statusPill.className = "pill pill-err";
    outputCode.textContent = String(err);
  }
})();
