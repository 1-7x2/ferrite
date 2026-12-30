"""Minimal Language Server Protocol server for Ferrite (stdio, JSON-RPC).

Supports full-document sync, publishing the single Ferrite diagnostic on every
change (text, JSON, and editor squiggles all share the same error model), and
document formatting via the same formatter as `ferrite fmt`.
"""
import json
import sys

from . import compile_source
from .diagnostics import FerriteError, VERSION
from .formatter import format_source


def read_message(stream):
    headers = {}
    while True:
        line = stream.readline()
        if not line:
            return None
        line = line.decode("ascii", errors="replace").strip()
        if line == "":
            break
        if ":" in line:
            k, v = line.split(":", 1)
            headers[k.strip().lower()] = v.strip()
    try:
        length = int(headers.get("content-length", "0"))
    except ValueError:
        return None
    body = stream.read(length)
    if not body:
        return None
    try:
        return json.loads(body.decode("utf-8"))
    except ValueError:
        return None


def send_message(stream, obj):
    body = json.dumps(obj).encode("utf-8")
    stream.write(f"Content-Length: {len(body)}\r\n\r\n".encode("ascii") + body)
    stream.flush()


def diagnose(uri, text):
    try:
        compile_source(text, uri)
        return []
    except FerriteError as err:
        line = max(err.line - 1, 0)
        col = max(err.col - 1, 0)
        msg = err.message
        if err.why:
            msg += "\nwhy: " + err.why
        if err.fix:
            msg += "\nfix: " + err.fix
        if err.rule:
            msg += "\nrule: SPEC.md " + err.rule
        return [{
            "range": {"start": {"line": line, "character": col},
                      "end": {"line": line, "character": col + 1}},
            "severity": 1,
            "code": err.code,
            "source": "ferrite",
            "message": msg,
        }]
    except Exception as ex:  # never let a transpiler bug kill the editor session
        return [{
            "range": {"start": {"line": 0, "character": 0},
                      "end": {"line": 0, "character": 1}},
            "severity": 1,
            "code": "E000",
            "source": "ferrite",
            "message": f"internal compiler error: {ex}",
        }]


def publish_diagnostics(stream, uri, text):
    send_message(stream, {
        "jsonrpc": "2.0",
        "method": "textDocument/publishDiagnostics",
        "params": {"uri": uri, "diagnostics": diagnose(uri, text)},
    })


def run_lsp(stdin=None, stdout=None):
    inp = stdin or sys.stdin.buffer
    out = stdout or sys.stdout.buffer
    docs = {}
    shutdown = False
    while True:
        msg = read_message(inp)
        if msg is None:
            break
        method = msg.get("method")
        mid = msg.get("id")
        params = msg.get("params") or {}

        if method == "initialize":
            send_message(out, {
                "jsonrpc": "2.0", "id": mid,
                "result": {
                    "capabilities": {
                        "textDocumentSync": {"openClose": True, "change": 1},
                        "documentFormattingProvider": True,
                    },
                    "serverInfo": {"name": "ferrite-lsp", "version": VERSION},
                },
            })
        elif method == "initialized":
            pass
        elif method == "shutdown":
            shutdown = True
            send_message(out, {"jsonrpc": "2.0", "id": mid, "result": None})
        elif method == "exit":
            sys.exit(0 if shutdown else 1)
        elif method == "textDocument/didOpen":
            td = params.get("textDocument") or {}
            uri, text = td.get("uri", ""), td.get("text", "")
            docs[uri] = text
            publish_diagnostics(out, uri, text)
        elif method == "textDocument/didChange":
            td = params.get("textDocument") or {}
            uri = td.get("uri", "")
            changes = params.get("contentChanges") or []
            if changes:
                text = changes[-1].get("text", "")
                docs[uri] = text
                publish_diagnostics(out, uri, text)
        elif method == "textDocument/didClose":
            td = params.get("textDocument") or {}
            uri = td.get("uri", "")
            docs.pop(uri, None)
            send_message(out, {
                "jsonrpc": "2.0",
                "method": "textDocument/publishDiagnostics",
                "params": {"uri": uri, "diagnostics": []},
            })
        elif method == "textDocument/formatting":
            td = params.get("textDocument") or {}
            uri = td.get("uri", "")
            text = docs.get(uri)
            edits = []
            if text is not None:
                formatted = format_source(text)
                if formatted != text:
                    lines = text.split("\n")
                    edits.append({
                        "range": {
                            "start": {"line": 0, "character": 0},
                            "end": {"line": len(lines) - 1, "character": len(lines[-1])},
                        },
                        "newText": formatted,
                    })
            send_message(out, {"jsonrpc": "2.0", "id": mid, "result": edits})
        elif mid is not None:
            send_message(out, {
                "jsonrpc": "2.0", "id": mid,
                "error": {"code": -32601, "message": f"method not found: {method}"},
            })
