import * as cp from "child_process";
import * as path from "path";
import * as vscode from "vscode";

interface LspRpcMessage {
  jsonrpc: "2.0";
  id?: number;
  method?: string;
  params?: Record<string, unknown>;
  result?: unknown;
  error?: { code: number; message: string };
}

class FerriteLspClient implements vscode.Disposable {
  private proc: cp.ChildProcessWithoutNullStreams | null = null;
  private nextId = 1;
  private buffer = Buffer.alloc(0);
  private pending = new Map<number, (msg: LspRpcMessage) => void>();
  private diagnostics: vscode.DiagnosticCollection;

  constructor(private readonly binaryPath: string, private readonly cwd: string) {
    this.diagnostics = vscode.languages.createDiagnosticCollection("ferrite");
  }

  public start(): void {
    const parts = this.binaryPath.split(/\s+/).filter(Boolean);
    const cmd = parts[0] || "ferrite";
    const baseArgs = parts.slice(1);
    this.proc = cp.spawn(cmd, [...baseArgs, "lsp"], { cwd: this.cwd });

    this.proc.stdout.on("data", (chunk: Buffer) => {
      this.buffer = Buffer.concat([this.buffer, chunk]);
      this.drain();
    });

    this.proc.on("exit", () => {
      this.proc = null;
    });

    void this.request("initialize", {
      processId: process.pid,
      rootUri: vscode.Uri.file(this.cwd).toString(),
      capabilities: {},
    }).then(() => {
      this.notify("initialized", {});
      for (const doc of vscode.workspace.textDocuments) {
        if (doc.languageId === "ferrite") {
          this.didOpen(doc);
        }
      }
    });
  }

  private drain(): void {
    while (true) {
      const sep = this.buffer.indexOf("\r\n\r\n");
      if (sep < 0) return;
      const header = this.buffer.subarray(0, sep).toString("ascii");
      const m = /content-length:\s*(\d+)/i.exec(header);
      if (!m) {
        this.buffer = this.buffer.subarray(sep + 4);
        continue;
      }
      const length = Number(m[1]);
      if (this.buffer.length < sep + 4 + length) return;
      const body = this.buffer.subarray(sep + 4, sep + 4 + length).toString("utf8");
      this.buffer = this.buffer.subarray(sep + 4 + length);
      try {
        const msg = JSON.parse(body) as LspRpcMessage;
        this.handleMessage(msg);
      } catch {
        // ignore malformed frame
      }
    }
  }

  private handleMessage(msg: LspRpcMessage): void {
    if (typeof msg.id === "number" && this.pending.has(msg.id)) {
      const resolve = this.pending.get(msg.id)!;
      this.pending.delete(msg.id);
      resolve(msg);
      return;
    }
    if (msg.method === "textDocument/publishDiagnostics" && msg.params) {
      const uri = vscode.Uri.parse(String(msg.params.uri || ""));
      const raw = (msg.params.diagnostics as Array<Record<string, unknown>>) || [];
      const items = raw.map((d) => {
        const r = d.range as {
          start: { line: number; character: number };
          end: { line: number; character: number };
        };
        const range = new vscode.Range(
          r.start.line,
          r.start.character,
          r.end.line,
          r.end.character
        );
        const diag = new vscode.Diagnostic(
          range,
          String(d.message || ""),
          vscode.DiagnosticSeverity.Error
        );
        diag.code = String(d.code || "");
        diag.source = "ferrite";
        return diag;
      });
      this.diagnostics.set(uri, items);
    }
  }

  private send(obj: LspRpcMessage): void {
    if (!this.proc || !this.proc.stdin.writable) return;
    const body = Buffer.from(JSON.stringify(obj), "utf8");
    const header = Buffer.from(`Content-Length: ${body.length}\r\n\r\n`, "ascii");
    this.proc.stdin.write(Buffer.concat([header, body]));
  }

  public request(method: string, params: Record<string, unknown>): Promise<LspRpcMessage> {
    const id = this.nextId++;
    return new Promise((resolve) => {
      this.pending.set(id, resolve);
      this.send({ jsonrpc: "2.0", id, method, params });
    });
  }

  public notify(method: string, params: Record<string, unknown>): void {
    this.send({ jsonrpc: "2.0", method, params });
  }

  public didOpen(doc: vscode.TextDocument): void {
    this.notify("textDocument/didOpen", {
      textDocument: {
        uri: doc.uri.toString(),
        languageId: "ferrite",
        version: doc.version,
        text: doc.getText(),
      },
    });
  }

  public didChange(doc: vscode.TextDocument): void {
    this.notify("textDocument/didChange", {
      textDocument: { uri: doc.uri.toString(), version: doc.version },
      contentChanges: [{ text: doc.getText() }],
    });
  }

  public didClose(doc: vscode.TextDocument): void {
    this.notify("textDocument/didClose", {
      textDocument: { uri: doc.uri.toString() },
    });
    this.diagnostics.delete(doc.uri);
  }

  public dispose(): void {
    this.diagnostics.dispose();
    if (this.proc) {
      this.notify("exit", {});
      this.proc.kill();
      this.proc = null;
    }
  }
}

export function activate(context: vscode.ExtensionContext): void {
  const cfg = vscode.workspace.getConfiguration("ferrite");
  const binary = cfg.get<string>("binaryPath", "ferrite");
  const cwd = vscode.workspace.workspaceFolders?.[0]?.uri.fsPath || process.cwd();

  const client = new FerriteLspClient(binary, cwd);
  client.start();
  context.subscriptions.push(client);

  context.subscriptions.push(
    vscode.workspace.onDidOpenTextDocument((doc) => {
      if (doc.languageId === "ferrite") client.didOpen(doc);
    }),
    vscode.workspace.onDidChangeTextDocument((ev) => {
      if (ev.document.languageId === "ferrite") client.didChange(ev.document);
    }),
    vscode.workspace.onDidCloseTextDocument((doc) => {
      if (doc.languageId === "ferrite") client.didClose(doc);
    })
  );

  context.subscriptions.push(
    vscode.languages.registerDocumentFormattingEditProvider("ferrite", {
      async provideDocumentFormattingEdits(doc) {
        const res = await client.request("textDocument/formatting", {
          textDocument: { uri: doc.uri.toString() },
        });
        const edits = (res.result as Array<Record<string, unknown>>) || [];
        return edits.map((e) => {
          const r = e.range as {
            start: { line: number; character: number };
            end: { line: number; character: number };
          };
          return vscode.TextEdit.replace(
            new vscode.Range(r.start.line, r.start.character, r.end.line, r.end.character),
            String(e.newText || "")
          );
        });
      },
    })
  );

  context.subscriptions.push(
    vscode.languages.registerHoverProvider("ferrite", {
      async provideHover(doc, pos) {
        const res = await client.request("textDocument/hover", {
          textDocument: { uri: doc.uri.toString() },
          position: { line: pos.line, character: pos.character },
        });
        const r = res.result as { contents?: { value?: string } } | null;
        if (!r || !r.contents?.value) return null;
        return new vscode.Hover(new vscode.MarkdownString(r.contents.value));
      },
    })
  );

  context.subscriptions.push(
    vscode.languages.registerCodeActionsProvider("ferrite", {
      async provideCodeActions(doc, range) {
        const res = await client.request("textDocument/codeAction", {
          textDocument: { uri: doc.uri.toString() },
          range: {
            start: { line: range.start.line, character: range.start.character },
            end: { line: range.end.line, character: range.end.character },
          },
          context: { diagnostics: [] },
        });
        const list = (res.result as Array<Record<string, unknown>>) || [];
        return list.map((a) => {
          const action = new vscode.CodeAction(
            String(a.title || "Ferrite Quick Fix"),
            vscode.CodeActionKind.QuickFix
          );
          const editObj = a.edit as {
            changes?: Record<string, Array<{ range: { start: { line: number; character: number }; end: { line: number; character: number } }; newText: string }>>;
          };
          if (editObj?.changes) {
            const wsEdit = new vscode.WorkspaceEdit();
            for (const [uriStr, textEdits] of Object.entries(editObj.changes)) {
              const target = vscode.Uri.parse(uriStr);
              for (const te of textEdits) {
                wsEdit.replace(
                  target,
                  new vscode.Range(
                    te.range.start.line,
                    te.range.start.character,
                    te.range.end.line,
                    te.range.end.character
                  ),
                  te.newText
                );
              }
            }
            action.edit = wsEdit;
          }
          action.isPreferred = Boolean(a.isPreferred);
          return action;
        });
      },
    })
  );

  context.subscriptions.push(
    vscode.languages.registerCompletionItemProvider(
      "ferrite",
      {
        async provideCompletionItems(doc, pos) {
          const res = await client.request("textDocument/completion", {
            textDocument: { uri: doc.uri.toString() },
            position: { line: pos.line, character: pos.character },
          });
          const raw = (res.result as Array<Record<string, unknown>>) || [];
          return raw.map((it) => {
            const item = new vscode.CompletionItem(String(it.label || ""));
            item.detail = it.detail ? String(it.detail) : undefined;
            return item;
          });
        },
      },
      "."
    )
  );

  const runInTerminal = (subcmd: string) => {
    const doc = vscode.window.activeTextEditor?.document;
    if (!doc || doc.languageId !== "ferrite") return;
    const term = vscode.window.createTerminal("Ferrite");
    term.show();
    term.sendText(`${binary} ${subcmd} "${path.resolve(doc.uri.fsPath)}"`);
  };

  context.subscriptions.push(
    vscode.commands.registerCommand("ferrite.autoFix", () => runInTerminal("fix")),
    vscode.commands.registerCommand("ferrite.runFile", () => runInTerminal("run")),
    vscode.commands.registerCommand("ferrite.testFile", () => runInTerminal("test")),
    vscode.commands.registerCommand("ferrite.lintFile", () => runInTerminal("lint"))
  );
}

export function deactivate(): void {}
