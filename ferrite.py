#!/usr/bin/env python3
"""Ferrite v0.1 — an LLM-friendly language that compiles to safe Rust.

Usage:
  python3 ferrite.py check prog.fer [--json]
  python3 ferrite.py build prog.fer [-o out.rs] [--json]
  python3 ferrite.py run   prog.fer [--json] [-- prog args...]

Exit codes: 0 ok · 1 Ferrite compile error · 2 rustc/run failure · 3 usage.
Design: see SPEC.md. Every diagnostic carries code/why/fix/rule (P5).
"""
import argparse
import difflib
import json
import os
import subprocess
import sys
import tempfile
from dataclasses import dataclass

VERSION = "0.1"

# ---------------------------------------------------------------- diagnostics

class FerriteError(Exception):
    def __init__(self, code, message, line, col, why="", fix="", rule=""):
        super().__init__(message)
        self.code, self.message = code, message
        self.line, self.col = line, col
        self.why, self.fix, self.rule = why, fix, rule

    def render(self, path, source):
        lines = source.splitlines()
        src = lines[self.line - 1] if 0 < self.line <= len(lines) else ""
        pad = " " * (self.col - 1)
        numw = len(str(self.line))
        out = [f"error[{self.code}]: {self.message}",
               f"{' ' * numw}--> {path}:{self.line}:{self.col}",
               f"{' ' * numw} |",
               f"{self.line} | {src}",
               f"{' ' * numw} | {pad}^"]
        if self.why:
            out.append(f"{' ' * numw} = why: {self.why}")
        if self.fix:
            out.append(f"{' ' * numw} = fix: {self.fix}")
        if self.rule:
            out.append(f"{' ' * numw} = rule: SPEC.md {self.rule}")
        return "\n".join(out)

    def to_json(self, path):
        return json.dumps({"code": self.code, "file": path, "line": self.line,
                           "col": self.col, "message": self.message,
                           "why": self.why, "fix": self.fix, "rule": self.rule})

def suggest(name, candidates):
    hits = difflib.get_close_matches(name, list(candidates), n=3, cutoff=0.55)
    return f" did you mean: {', '.join(hits)}?" if hits else ""

# ---------------------------------------------------------------- lexer

KEYWORDS = {"fn", "let", "mut", "return", "if", "else", "while", "for", "in",
            "break", "continue", "struct", "enum", "match", "throws", "throw",
            "try", "catch", "and", "or", "not", "true", "false"}
SYMBOLS = ["->", "=>", "==", "!=", "<=", ">=", "{", "}", "(", ")", "[", "]",
           ",", ":", ".", "=", "<", ">", "+", "-", "*", "/", "%"]

@dataclass
class Tok:
    kind: str
    val: str
    line: int
    col: int

def lex(src, path):
    toks, i, line, col = [], 0, 1, 1
    n = len(src)
    while i < n:
        c = src[i]
        if c == "\n":
            i += 1; line += 1; col = 1; continue
        if c in " \t\r":
            i += 1; col += 1; continue
        if c == "#":
            while i < n and src[i] != "\n":
                i += 1
            continue
        if c.isalpha() or c == "_":
            j = i
            while j < n and (src[j].isalnum() or src[j] == "_"):
                j += 1
            word = src[i:j]
            kind = word if word in KEYWORDS else "ident"
            toks.append(Tok(kind, word, line, col))
            col += j - i; i = j; continue
        if c.isdigit():
            j = i
            while j < n and src[j].isdigit():
                j += 1
            isfloat = False
            if j < n and src[j] == "." and j + 1 < n and src[j + 1].isdigit():
                isfloat = True
                j += 1
                while j < n and src[j].isdigit():
                    j += 1
            toks.append(Tok("float" if isfloat else "int", src[i:j], line, col))
            col += j - i; i = j; continue
        if c == '"':
            j, buf = i + 1, []
            escapes = {'"': '"', "\\": "\\", "n": "\n", "r": "\r", "t": "\t"}
            while True:
                if j >= n or src[j] == "\n":
                    raise FerriteError("E001", "unterminated string literal",
                                       line, col, fix='close the string with `"`')
                if src[j] == '"':
                    break
                if src[j] == "\\":
                    if j + 1 >= n or src[j + 1] not in escapes:
                        raise FerriteError("E001", "unknown escape sequence",
                                           line, col + (j - i),
                                           fix=r"allowed escapes: \" \\ \n \r \t")
                    buf.append(escapes[src[j + 1]]); j += 2
                else:
                    buf.append(src[j]); j += 1
            toks.append(Tok("str", "".join(buf), line, col))
            col += j + 1 - i; i = j + 1; continue
        for sym in SYMBOLS:
            if src.startswith(sym, i):
                toks.append(Tok(sym, sym, line, col))
                i += len(sym); col += len(sym)
                break
        else:
            raise FerriteError("E001", f"unexpected character {c!r}", line, col,
                               fix="remove it; Ferrite has no such symbol")
    toks.append(Tok("eof", "", line, col))
    return toks

# ---------------------------------------------------------------- AST

class N:
    def __init__(self, kind, line, col, **kw):
        self.kind, self.line, self.col = kind, line, col
        self.__dict__.update(kw)
    def __repr__(self):
        return f"N({self.kind})"

# ---------------------------------------------------------------- types

INT, FLOAT, BOOL, STR, UNIT, RANGE = ("Int",), ("Float",), ("Bool",), ("Str",), ("Unit",), ("Range",)
def LIST(t): return ("List", t)
def USER(name): return ("User", name)

def tstr(t):
    if t[0] == "List":
        return f"List<{tstr(t[1])}>"
    return t[0] if t[0] != "User" else t[1]

def rtype(t):
    return {"Int": "i64", "Float": "f64", "Bool": "bool", "Str": "String",
            "Unit": "()"}.get(t[0]) or (f"Vec<{rtype(t[1])}>" if t[0] == "List" else t[1])

def is_copy(t):
    return t[0] in ("Int", "Float", "Bool", "Unit")

def comparable(t):
    if t[0] in ("Int", "Float", "Bool", "Str"):
        return True
    if t[0] == "List":
        return comparable(t[1])
    return False

def rust_str(s):
    out = []
    for ch in s:
        if ch == '"': out.append('\\"')
        elif ch == "\\": out.append("\\\\")
        elif ch == "\n": out.append("\\n")
        elif ch == "\r": out.append("\\r")
        elif ch == "\t": out.append("\\t")
        elif ord(ch) < 32: out.append(f"\\u{{{ord(ch):x}}}")
        else: out.append(ch)
    return '"' + "".join(out) + '"'
