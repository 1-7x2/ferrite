"""Canonical line-based formatter for Ferrite.

The formatter preserves the source's line structure and comments, while
normalizing indentation (4 spaces per brace level), token spacing, trailing
whitespace, and blank lines. It is deterministic and idempotent, so it can be
used from the CLI (`ferrite fmt`) and from the LSP.
"""
from .lexer import KEYWORDS

SYMBOLS = ["->", "=>", "==", "!=", "<=", ">=", "{", "}", "(", ")", "[", "]",
           ",", ":", ".", "=", "<", ">", "+", "-", "*", "/", "%", ";"]
TYPE_CTORS = {"List", "Map", "Maybe"}
BINARY_OPS = {"=", "==", "!=", "<=", ">=", "<", ">", "+", "-", "*", "/", "%",
              "->", "=>", "and", "or"}


def tokenize_line(line):
    toks = []
    i, n = 0, len(line)
    while i < n:
        c = line[i]
        if c in " \t\r":
            i += 1
            continue
        if c == "#":
            toks.append(("comment", line[i:].rstrip()))
            break
        if c == '"':
            j = i + 1
            while j < n:
                if line[j] == "\\" and j + 1 < n:
                    j += 2
                    continue
                if line[j] == '"':
                    j += 1
                    break
                j += 1
            toks.append(("str", line[i:j]))
            i = j
            continue
        if c.isalpha() or c == "_":
            j = i
            while j < n and (line[j].isalnum() or line[j] == "_"):
                j += 1
            word = line[i:j]
            toks.append(("kw" if word in KEYWORDS else "ident", word))
            i = j
            continue
        if c.isdigit():
            j = i
            while j < n and line[j].isdigit():
                j += 1
            if j + 1 < n and line[j] == "." and line[j + 1].isdigit():
                j += 1
                while j < n and line[j].isdigit():
                    j += 1
            toks.append(("num", line[i:j]))
            i = j
            continue
        for sym in SYMBOLS:
            if line.startswith(sym, i):
                toks.append(("sym", sym))
                i += len(sym)
                break
        else:
            toks.append(("other", c))
            i += 1
    return toks


def _wordlike(tok):
    kind, _ = tok
    return kind in ("ident", "num", "str", "kw")


def _is_unary_minus(code, idx):
    if code[idx] != ("sym", "-"):
        return False
    if idx == 0:
        return True
    pk, pv = code[idx - 1]
    if pk == "kw":
        return True
    if pv in ("(", "[", "{", ",", ":"):
        return True
    if pv in BINARY_OPS:
        return True
    return False


def _space_between(prev, cur, prev_generic, cur_generic, prev_unary):
    pk, pv = prev
    ck, cv = cur

    # tight generic brackets: List<Int>, Map<Str, Int>
    if cur_generic and cv == "<":
        return False
    if prev_generic and pv == "<":
        return False
    if cur_generic and cv == ">":
        return False

    # closing punctuation never has space before it
    if cv in (",", ":", ")", "]", ".", ";"):
        return False
    # opening punctuation never has space after it
    if pv in ("(", "[", "."):
        return False
    if pv == ",":
        return True
    if pv == ":":
        return True
    if cv == ".":
        return False

    # braces
    if cv == "{":
        return pv not in ("(", "[", "{", ".")
    if pv == "{":
        return cv != "}"
    if cv == "}":
        return pv != "{"
    if pv == "}":
        return True

    # after a generic close: `List<Int>()` tight, `List<Int> throws` spaced
    if prev_generic and pv == ">":
        if cv in ("(", "[", ">"):
            return False
        return True

    # parentheses and brackets
    if cv == "(":
        if pk == "kw" or pv in BINARY_OPS:
            return True
        return False
    if cv == "[":
        if pk in ("ident", "num", "str"):
            return False
        return pv not in (")", "]", ">")

    # unary minus binds tightly to its operand
    if prev_unary:
        return False

    # binary operators have spaces on both sides
    if cv in BINARY_OPS or pv in BINARY_OPS:
        return True

    # closing delimiters followed by anything wordlike
    if pv in (")", "]", "}"):
        return _wordlike(cur) or ck == "kw"
    if _wordlike(prev) and _wordlike(cur):
        return True
    if _wordlike(prev) and ck == "kw":
        return True
    if pk == "kw" and _wordlike(cur):
        return True
    return False


def format_code_tokens(code):
    n = len(code)
    is_generic = [False] * n
    gdepth = 0
    for i, tok in enumerate(code):
        if tok == ("sym", "<") and i > 0 and code[i - 1][0] == "ident" and code[i - 1][1] in TYPE_CTORS:
            gdepth += 1
            is_generic[i] = True
        elif tok == ("sym", ">") and gdepth > 0:
            gdepth -= 1
            is_generic[i] = True

    out = []
    prev = None
    prev_generic = False
    prev_unary = False
    for i, tok in enumerate(code):
        cur_generic = is_generic[i]
        cur_unary = _is_unary_minus(code, i)
        if prev is not None and _space_between(prev, tok, prev_generic, cur_generic, prev_unary):
            out.append(" ")
        out.append(tok[1])
        prev = tok
        prev_generic = cur_generic
        prev_unary = cur_unary
    return "".join(out)


def format_source(src):
    if src.startswith("\ufeff"):
        src = src[1:]
    src = src.replace("\r\n", "\n").replace("\r", "\n")
    out = []
    depth = 0
    for raw in src.split("\n"):
        line = raw.strip()
        if not line:
            if out and out[-1] != "":
                out.append("")
            continue
        toks = tokenize_line(line)
        comment = None
        if toks and toks[-1][0] == "comment":
            comment = toks[-1][1]
            toks = toks[:-1]
        if not toks:
            out.append("    " * depth + (comment or ""))
            continue
        leading_closers = 0
        while leading_closers < len(toks) and toks[leading_closers] == ("sym", "}"):
            leading_closers += 1
        indent = max(depth - leading_closers, 0)
        opens = sum(1 for t in toks if t == ("sym", "{"))
        closes = sum(1 for t in toks if t == ("sym", "}"))
        depth = max(depth + opens - closes, 0)
        code = format_code_tokens(toks)
        if comment:
            code += "  " + comment
        out.append("    " * indent + code)
    while out and out[-1] == "":
        out.pop()
    return "\n".join(out) + ("\n" if out else "")
